//! `orx comment`: feedback a collaborator leaves on the machine that holds a project's store,
//! which the experimenter's own agent reads, acts on and acknowledges (`arc/comments.md`).
//! Nothing here wakes or steers an agent.

use std::io::Read;

use serde_json::{json, Value};

use crate::error::{anyhow, bail, Context, Result};
use crate::local::fmt_ago;
use crate::local::resolve::{resolve_experiment, resolve_project, resolve_project_or_current};
use crate::store::{now_ms, CommentAck, Store, StoredComment};
use crate::{CommentArgs, CommentCommand};

/// Who `orx comment add` signs a comment with when `--from` is not given, such as a desk a
/// collaborator logs in to.
pub const FROM_ENV: &str = "ORX_FROM";
const MAX_AUTHOR_CHARS: usize = 64;
const MAX_BODY_CHARS: usize = 4000;
const MAX_NOTE_CHARS: usize = 500;
const MAX_LIST: usize = 200;

pub async fn run(args: CommentArgs) -> Result<()> {
    println!("{}", answer(args.command)?);
    Ok(())
}

/// What `command` prints.
pub(crate) fn answer(command: CommentCommand) -> Result<String> {
    match command {
        CommentCommand::Add {
            project,
            experiment,
            from,
            text,
        } => add(project, experiment, from, text),
        CommentCommand::List {
            project,
            experiment,
            unacked,
            limit,
            json,
        } => list(project, experiment, unacked, limit, json),
        CommentCommand::Ack {
            id,
            experiment,
            note,
        } => ack(&id, experiment, &note),
    }
}

fn add(
    project: Option<String>,
    experiment: Option<String>,
    from: Option<String>,
    text: String,
) -> Result<String> {
    let author = from
        .or_else(|| std::env::var(FROM_ENV).ok())
        .map(|author| author.trim().to_string())
        .filter(|author| !author.is_empty())
        .ok_or_else(|| {
            anyhow!("Say who the comment is from: `orx comment add --from <your name> …`, or set {FROM_ENV}.")
        })?;
    if author.chars().count() > MAX_AUTHOR_CHARS || author.chars().any(char::is_control) {
        bail!("`--from` is a name on one line, at most {MAX_AUTHOR_CHARS} characters.");
    }
    let text = if text == "-" {
        let mut read = String::new();
        std::io::stdin()
            .read_to_string(&mut read)
            .context("Couldn't read the comment from stdin")?;
        read
    } else {
        text
    };
    let body = text.trim();
    if body.is_empty() {
        bail!("Write the comment: `orx comment add --from <your name> \"<text>\"`, or pass `-` to read it from stdin.");
    }
    let chars = body.chars().count();
    if chars > MAX_BODY_CHARS {
        bail!("A comment is at most {MAX_BODY_CHARS} characters; this one has {chars}. Split it into several.");
    }
    let store = Store::open()?;
    let (project_id, experiment_id) = target(&store, project.as_deref(), experiment.as_deref())?;
    for _ in 0..8 {
        let comment = StoredComment {
            id: format!("cmt_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
            project_id: project_id.clone(),
            experiment_id: experiment_id.clone(),
            author: author.clone(),
            body: body.to_string(),
            created_at: now_ms(),
            ack: None,
        };
        if store.insert_comment(&comment)? {
            let about = experiment_id
                .as_deref()
                .map(|id| format!(" about {id}"))
                .unwrap_or_default();
            return Ok(format!(
                "Saved comment {} from {author}{about}. It waits for the experimenter's agent, which acknowledges it with `orx comment ack {}`.",
                comment.id, comment.id
            ));
        }
    }
    bail!("Couldn't pick an unused comment id; retry `orx comment add`.")
}

/// The project and experiment a command names: an experiment's own project, else `--project`
/// or the project the command runs in.
fn target(
    store: &Store,
    project: Option<&str>,
    experiment: Option<&str>,
) -> Result<(String, Option<String>)> {
    let Some(experiment) = experiment else {
        return Ok((resolve_project_or_current(store, project)?.id, None));
    };
    let experiment = resolve_experiment(store, experiment)?;
    if let Some(project) = project.filter(|project| *project != experiment.project_id) {
        bail!(
            "Experiment {} belongs to project {}, not {project}.",
            experiment.id,
            experiment.project_id
        );
    }
    Ok((experiment.project_id, Some(experiment.id)))
}

fn list(
    project: Option<String>,
    experiment: Option<String>,
    unacked: bool,
    limit: usize,
    json: bool,
) -> Result<String> {
    let store = Store::open_for_reading()?;
    let (project_id, experiment_id) = target(&store, project.as_deref(), experiment.as_deref())?;
    let comments = store.list_comments(
        &project_id,
        experiment_id.as_deref(),
        unacked,
        limit.clamp(1, MAX_LIST),
    )?;
    if json {
        let comments: Vec<Value> = comments.iter().map(comment_json).collect();
        return Ok(serde_json::to_string_pretty(
            &json!({ "projectId": project_id, "comments": comments }),
        )?);
    }
    let name = resolve_project(&store, &project_id)?.name;
    let which = if unacked {
        "Unhandled comments"
    } else {
        "Comments"
    };
    let about = experiment_id
        .as_deref()
        .map(|id| format!(" about {id}"))
        .unwrap_or_default();
    if comments.is_empty() {
        return Ok(format!("No {}{about} on {name}.", which.to_lowercase()));
    }
    let blocks: Vec<String> = comments.iter().map(comment_text).collect();
    Ok(format!(
        "{which}{about} on {name}, oldest first:\n\n{}",
        blocks.join("\n\n")
    ))
}

/// One comment as `orx comment list --json` prints it, a contract with agents on other
/// machines (`crates/orx-host-proto/FROZEN.md`).
fn comment_json(comment: &StoredComment) -> Value {
    json!({
        "id": comment.id,
        "experimentId": comment.experiment_id,
        "author": comment.author,
        "body": comment.body,
        "createdAt": comment.created_at,
        "ack": comment.ack.as_ref().map(|ack| json!({
            "at": ack.at,
            "experimentId": ack.experiment_id,
            "note": ack.note,
        })),
    })
}

fn comment_text(comment: &StoredComment) -> String {
    let about = comment
        .experiment_id
        .as_deref()
        .map(|id| format!(" · about {id}"))
        .unwrap_or_default();
    let body: Vec<String> = comment
        .body
        .lines()
        .map(|line| format!("  {line}"))
        .collect();
    let handled = match &comment.ack {
        Some(ack) => {
            let experiment = ack
                .experiment_id
                .as_deref()
                .map(|id| format!(" in {id}"))
                .unwrap_or_default();
            format!("  Handled {}{experiment}: {}", fmt_ago(ack.at), ack.note)
        }
        None => "  Not handled yet.".to_string(),
    };
    format!(
        "{} · {} · {}{about}\n{}\n{handled}",
        comment.id,
        comment.author,
        fmt_ago(comment.created_at),
        body.join("\n")
    )
}

fn ack(id: &str, experiment: Option<String>, note: &str) -> Result<String> {
    let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
    if note.is_empty() || note.chars().count() > MAX_NOTE_CHARS {
        bail!("Say what was done in at most {MAX_NOTE_CHARS} characters: `orx comment ack {id} \"<what was done>\"`.");
    }
    let store = Store::open()?;
    let comment = store.get_comment(id)?.ok_or_else(|| {
        anyhow!(
            "No comment {id} in the orx store at {}. `orx comment list` shows their ids.",
            store.data_dir().display()
        )
    })?;
    let experiment_id = match experiment {
        Some(experiment) => {
            let experiment = resolve_experiment(&store, &experiment)?;
            if experiment.project_id != comment.project_id {
                bail!(
                    "Experiment {} belongs to project {}, but comment {id} is on project {}.",
                    experiment.id,
                    experiment.project_id,
                    comment.project_id
                );
            }
            Some(experiment.id)
        }
        None => None,
    };
    let handled = CommentAck {
        at: now_ms(),
        experiment_id,
        note,
    };
    if store.ack_comment(id, &handled)? {
        return Ok(format!("Recorded how comment {id} was handled."));
    }
    let first = store
        .get_comment(id)?
        .and_then(|comment| comment.ack)
        .ok_or_else(|| anyhow!("Comment {id} was deleted while it was acknowledged."))?;
    if first.experiment_id == handled.experiment_id && first.note == handled.note {
        return Ok(format!(
            "Comment {id} was already recorded as handled this way."
        ));
    }
    let experiment = first
        .experiment_id
        .as_deref()
        .map(|id| format!(" in {id}"))
        .unwrap_or_default();
    bail!(
        "Comment {id} was handled {}{experiment}, and that first acknowledgement stands: {}",
        fmt_ago(first.at),
        first.note
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::chat::CHAT_SESSION_ENV;
    use clap::Parser;

    fn orx(args: &[&str]) -> Result<String> {
        let cli = crate::Cli::try_parse_from(["orx", "comment"].iter().chain(args).copied())
            .unwrap_or_else(|error| panic!("{args:?}: {error}"));
        let Some(crate::Command::Comment(comment)) = cli.command else {
            panic!("comment command")
        };
        answer(comment.command)
    }

    fn refusal(args: &[&str]) -> String {
        orx(args).unwrap_err().to_string()
    }

    fn project(store: &Store, id: &str, experiments: &[&str]) {
        store
            .create_local_project(&crate::store::tests::local_project_fixture(id))
            .unwrap();
        for experiment in experiments {
            store
                .create_local_experiment(&crate::local::model::LocalExperiment {
                    id: (*experiment).into(),
                    project_id: id.into(),
                    parent_experiment_id: None,
                    slug: (*experiment).into(),
                    branch_name: format!("orx/{experiment}"),
                    title: None,
                    description: None,
                    run_command: "train".into(),
                    agent_status: "idle".into(),
                    created_at: 1,
                    updated_at: 1,
                    chat_session_id: None,
                    archived: false,
                })
                .unwrap();
        }
    }

    fn listed(args: &[&str]) -> Value {
        let mut args = args.to_vec();
        args.extend(["--json"]);
        serde_json::from_str(&orx(&args).unwrap()).unwrap()
    }

    #[test]
    fn comments_keep_their_words_and_list_oldest_first_with_how_each_was_handled() {
        if !crate::config::in_test_child(&[FROM_ENV, CHAT_SESSION_ENV]) {
            return;
        }
        let store = Store::open().unwrap();
        project(&store, "proj", &["baseline", "lr-half"]);
        let saved = orx(&[
            "add",
            "--exp",
            "baseline",
            "--from",
            "Ana",
            "Halve the learning rate.\nKeep the seed.",
        ])
        .unwrap();
        assert!(saved.contains("Ana"), "{saved}");
        std::env::set_var(FROM_ENV, "Ben");
        orx(&["add", "--project", "proj", "Plot the reward curve."]).unwrap();

        let comments = listed(&["list", "--project", "proj"]);
        let comments = comments["comments"].as_array().unwrap();
        assert_eq!(comments.len(), 2);
        assert_eq!(
            comments[0]["body"], "Halve the learning rate.\nKeep the seed.",
            "kept as written, oldest first"
        );
        assert_eq!(comments[0]["experimentId"], "baseline");
        assert_eq!(comments[1]["author"], "Ben", "signed from {FROM_ENV}");
        assert_eq!(comments[1]["experimentId"], Value::Null);
        let first = comments[0]["id"].as_str().unwrap().to_string();

        let shown = orx(&["list", "--project", "proj"]).unwrap();
        assert!(
            shown.find("Halve").unwrap() < shown.find("Plot").unwrap()
                && shown.contains("\n  Keep the seed.")
                && shown.contains("Not handled yet."),
            "{shown}"
        );
        let about = orx(&["list", "--exp", "baseline"]).unwrap();
        assert!(
            about.contains("Halve") && !about.contains("Plot"),
            "{about}"
        );

        orx(&[
            "ack",
            &first,
            "--exp",
            "lr-half",
            "Halved the rate in lr-half and launched it.",
        ])
        .unwrap();
        let open = listed(&["list", "--project", "proj", "--unacked"]);
        assert_eq!(
            open["comments"].as_array().unwrap().len(),
            1,
            "only the unhandled one: {open}"
        );
        assert_eq!(open["comments"][0]["author"], "Ben");
        let shown = orx(&["list", "--project", "proj"]).unwrap();
        assert!(
            shown.contains("in lr-half: Halved the rate in lr-half and launched it."),
            "{shown}"
        );
    }

    #[test]
    fn the_first_acknowledgement_stands_and_a_retry_of_it_succeeds() {
        if !crate::config::in_test_child(&[FROM_ENV, CHAT_SESSION_ENV]) {
            return;
        }
        let store = Store::open().unwrap();
        project(&store, "proj", &["baseline", "lr-half", "wd-up"]);
        orx(&[
            "add",
            "--exp",
            "baseline",
            "--from",
            "Ana",
            "Try a lower rate.",
        ])
        .unwrap();
        let id = listed(&["list", "--project", "proj"])["comments"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let first = [
            "ack",
            &id,
            "--exp",
            "lr-half",
            "Lowered the rate in lr-half.",
        ];
        orx(&first).unwrap();
        assert!(
            orx(&first).unwrap().contains("already"),
            "a retry is the same"
        );
        let second = refusal(&["ack", &id, "--exp", "wd-up", "Raised weight decay."]);
        assert!(
            second.contains("Lowered the rate in lr-half.") && second.contains("stands"),
            "{second}"
        );
        let ack = &listed(&["list", "--project", "proj"])["comments"][0]["ack"];
        assert_eq!(ack["experimentId"], "lr-half");
        assert_eq!(ack["note"], "Lowered the rate in lr-half.");
    }

    #[test]
    fn each_mistake_is_refused_with_its_own_reason() {
        if !crate::config::in_test_child(&[FROM_ENV, CHAT_SESSION_ENV]) {
            return;
        }
        let store = Store::open().unwrap();
        project(&store, "proj", &["baseline"]);
        project(&store, "other", &["elsewhere"]);
        let long = "x".repeat(MAX_BODY_CHARS + 1);
        for (args, reason) in [
            (&["add", "--exp", "baseline", "words"][..], "--from"),
            (
                &["add", "--exp", "baseline", "--from", "Ana\nLi", "words"],
                "one line",
            ),
            (
                &["add", "--exp", "baseline", "--from", "Ana", "  "],
                "Write the comment",
            ),
            (
                &["add", "--exp", "baseline", "--from", "Ana", &long],
                "at most 4000",
            ),
            (
                &["add", "--exp", "missing", "--from", "Ana", "words"],
                "missing was not found",
            ),
            (
                &[
                    "add",
                    "--exp",
                    "baseline",
                    "--project",
                    "other",
                    "--from",
                    "Ana",
                    "words",
                ],
                "belongs to project proj",
            ),
            (&["add", "--from", "Ana", "words"], "Name a project"),
            (
                &["list", "--project", "nowhere"],
                "nowhere is not registered",
            ),
            (&["ack", "cmt_00000000", "done"], "No comment cmt_00000000"),
        ] {
            let said = refusal(args);
            assert!(said.contains(reason), "{args:?}: {said}");
        }
        orx(&["add", "--exp", "baseline", "--from", "Ana", "words"]).unwrap();
        let id = listed(&["list", "--project", "proj"])["comments"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(refusal(&["ack", &id, " "]).contains("Say what was done"));
        assert!(refusal(&["ack", &id, "--exp", "elsewhere", "done"]).contains("project other"));
        assert!(
            listed(&["list", "--project", "proj"])["comments"][0]["ack"].is_null(),
            "a refused acknowledgement records nothing"
        );
        let other = listed(&["list", "--project", "other"]);
        assert_eq!(other["comments"], json!([]), "each project keeps its own");
    }

    #[test]
    fn deleting_a_project_deletes_its_comments() {
        if !crate::config::in_test_child(&[FROM_ENV, CHAT_SESSION_ENV]) {
            return;
        }
        let store = Store::open().unwrap();
        project(&store, "proj", &[]);
        orx(&["add", "--project", "proj", "--from", "Ana", "words"]).unwrap();
        let id = listed(&["list", "--project", "proj"])["comments"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        store.delete_local_project("proj").unwrap();
        assert_eq!(store.get_comment(&id).unwrap(), None);
    }

    /// Whether `actual` holds every field `shipped` has, with the same value.
    fn holds(actual: &Value, shipped: &Value) -> bool {
        match (actual, shipped) {
            (Value::Object(actual), Value::Object(shipped)) => shipped
                .iter()
                .all(|(key, value)| actual.get(key).is_some_and(|got| holds(got, value))),
            (Value::Array(actual), Value::Array(shipped)) => {
                actual.len() == shipped.len()
                    && actual
                        .iter()
                        .zip(shipped)
                        .all(|(got, value)| holds(got, value))
            }
            _ => actual == shipped,
        }
    }

    /// An agent on another machine parses this output, possibly from an older orx.
    #[test]
    fn listing_as_json_keeps_every_field_agents_were_shipped() {
        if !crate::config::in_test_child(&[FROM_ENV, CHAT_SESSION_ENV]) {
            return;
        }
        let shipped: Value =
            serde_json::from_str(include_str!("../../tests/contracts/comment-list.json")).unwrap();
        let store = Store::open().unwrap();
        let project_id = shipped["projectId"].as_str().unwrap();
        project(&store, project_id, &["baseline", "lr-half"]);
        for comment in shipped["comments"].as_array().unwrap() {
            let text = |key: &str| comment[key].as_str().map(str::to_string);
            assert!(store
                .insert_comment(&StoredComment {
                    id: text("id").unwrap(),
                    project_id: project_id.into(),
                    experiment_id: text("experimentId"),
                    author: text("author").unwrap(),
                    body: text("body").unwrap(),
                    created_at: comment["createdAt"].as_i64().unwrap(),
                    ack: None,
                })
                .unwrap());
            if let Some(ack) = comment["ack"].as_object() {
                assert!(store
                    .ack_comment(
                        comment["id"].as_str().unwrap(),
                        &CommentAck {
                            at: ack["at"].as_i64().unwrap(),
                            experiment_id: ack["experimentId"].as_str().map(str::to_string),
                            note: ack["note"].as_str().unwrap().into(),
                        },
                    )
                    .unwrap());
            }
        }
        let printed = listed(&["list", "--project", project_id]);
        assert!(holds(&printed, &shipped), "{printed}");
    }
}
