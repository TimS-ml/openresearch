//! `orx chat`: list, read and message chats from a terminal. A person at this machine, or an
//! agent orx did not start, reaches the chat tools a chat's agent has in `orx mcp`, through the
//! `orx up` that serves this data directory.

use std::io::Read;

use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::error::{anyhow, bail, Context, Result};
use crate::store::Store;
use crate::{ChatArgs, ChatCommand, ChatTarget};

/// Who `orx chat send` signs a message with when `--from` is not given, such as a terminal
/// entry a collaborator logs in to.
pub const FROM_ENV: &str = "ORX_FROM";

pub async fn run(args: ChatArgs) -> Result<()> {
    println!("{}", answer(args.command).await?);
    Ok(())
}

/// What `command` prints: this machine's `orx up` answering the tool it calls.
pub(crate) async fn answer(command: ChatCommand) -> Result<String> {
    let (tool, arguments) = request(command)?;
    call(tool, &arguments).await
}

/// The tool a command calls and its arguments, as `orx mcp` names them.
fn request(command: ChatCommand) -> Result<(&'static str, Value)> {
    Ok(match command {
        ChatCommand::List {
            working,
            query,
            relation,
            of,
            limit,
        } => {
            let mut arguments = match (query, relation) {
                (Some(query), _) => json!({ "query": query }),
                (None, Some(relation)) => json!({ "relation": relation, "of": of }),
                (None, None) => json!({ "view": if working { "working" } else { "inbox" } }),
            };
            arguments["limit"] = json!(limit);
            ("chats", arguments)
        }
        ChatCommand::Status { target } => ("status", json!({ "chatId": required(target)? })),
        ChatCommand::Read {
            target,
            reference,
            before,
            limit,
        } => {
            let chat = target.chat_id()?;
            if chat.is_none() && reference.is_none() {
                bail!("{}", NAME_THE_CHAT);
            }
            (
                "read",
                json!({ "chatId": chat, "ref": reference, "before": before, "limit": limit }),
            )
        }
        ChatCommand::Send {
            target,
            from,
            message,
        } => {
            let from = from
                .or_else(|| std::env::var(FROM_ENV).ok())
                .filter(|from| !from.trim().is_empty())
                .ok_or_else(|| {
                    anyhow!("Say who the message is from: `orx chat send --from <your name> …`, or set {FROM_ENV}.")
                })?;
            let chat = required(target)?;
            let message = if message == "-" {
                let mut read = String::new();
                std::io::stdin()
                    .read_to_string(&mut read)
                    .context("Couldn't read the message from stdin")?;
                read
            } else {
                message
            };
            (
                "send",
                json!({
                    "chatId": chat,
                    "message": message,
                    "from": from,
                    // A resend after a dropped connection is the same message, not a second one.
                    "clientRequestId": uuid::Uuid::new_v4().to_string(),
                }),
            )
        }
    })
}

const NAME_THE_CHAT: &str =
    "Name the chat with `--chat <id>` or `--exp <experiment id>`; `orx chat list` shows chats.";

fn required(target: ChatTarget) -> Result<String> {
    target.chat_id()?.ok_or_else(|| anyhow!("{NAME_THE_CHAT}"))
}

impl ChatTarget {
    /// The chat's id, or an experiment's chat as this machine's store records it.
    fn chat_id(self) -> Result<Option<String>> {
        let Some(experiment) = self.experiment else {
            return Ok(self.chat);
        };
        let store = Store::open_for_reading()?;
        let found = crate::local::resolve::resolve_experiment(&store, &experiment)?;
        found.chat_session_id.map(Some).ok_or_else(|| {
            anyhow!("Experiment {experiment} belongs to no chat; name one with `--chat`, from `orx chat list`.")
        })
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    text: String,
    is_error: bool,
}

/// Asks this data directory's `orx up` to run `tool`, starting one in the background if none
/// runs, as `orx exp run` does.
async fn call(tool: &str, arguments: &Value) -> Result<String> {
    let sent = tool == "send";
    let unsure = if sent {
        " The message may have been sent: check with `orx chat read` before sending it again."
    } else {
        ""
    };
    let response = crate::plane::local_plane::ApiClient::discover()
        .await?
        .request(reqwest::Method::POST, &format!("chat-tools/{tool}"))
        .json(arguments)
        .send()
        .await
        .map_err(|error| {
            if error.is_connect() {
                anyhow!("Couldn't reach this machine's `orx up` ({error}); retry `orx chat` once it is running.")
            } else {
                anyhow!("Lost this machine's `orx up` before it answered ({error}).{unsure}")
            }
        })?;
    let status = response.status();
    let body = response
        .text()
        .await
        .with_context(|| format!("Couldn't read what `orx up` answered ({status}).{unsure}"))?;
    if status == StatusCode::NOT_FOUND {
        bail!("This machine's `orx up` predates `orx chat`. Update it with `orx update` and restart it, then retry.");
    }
    if !status.is_success() {
        bail!("`orx up` refused `orx chat {tool}` ({status}): {body}");
    }
    let answer: Answer = serde_json::from_str(&body)
        .map_err(|_| anyhow!("`orx up` answered `{body}`, which this orx can't read.{unsure}"))?;
    if answer.is_error {
        bail!("{}", answer.text);
    }
    Ok(answer.text)
}
