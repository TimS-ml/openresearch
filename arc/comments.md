# Collaborator comments

A collaborator who can log in to the machine that runs the experiments, such as the PI who owns a GPU host, asks about progress and leaves feedback there. The experimenter's own coding agent, on the experimenter's own computer, reads that feedback when it plans its next step and records what it did about it. orx keeps the comments in the host's store beside the experiments they are about, and nothing on the host acts on them.

## Goals and limits

- **Feedback drives the experimenter's agent by pull.** The agent reads unhandled comments when it plans, acts in its own session, and acknowledges each with what it did. Nothing pushes a comment into a chat or wakes an agent.
- **A comment is someone's words, kept as written.** It names its author and, when it is about one, its experiment. It is never paraphrased or edited once stored.
- **Every comment can be followed to its outcome.** The acknowledgement names the experiment created or changed because of it, so the collaborator sees what came of their words.
- **No new way in.** Comments are read and written with the `orx` CLI on the host, as the account that owns the data directory. Another machine reaches that CLI over SSH, whatever network carries it, a private network such as Tailscale included. orx opens no listener for comments, sends them nowhere and keeps no cloud copy.
- **Attribution, not authentication.** Everyone who writes a comment reaches the same Unix account, so the name on a comment says who wrote it among people who trust each other and proves nothing.

## The shape

```
host (runs the experiments)                          experimenter's computer

collaborator ── Q&A desk (reads, records) ──┐
                                            ▼
           orx store: comments, experiments, runs ◀── ssh ── experimenter's agent
                                            │                 list unhandled, act, ack
           orx-host wrap ──▶ training
```

**The host's store is the one record both sides read.** Runs are launched with `orx exp run` on the host, so its store holds the experiment tree the collaborator asks about and the comments refer to. A run launched by another machine's orx through its SSH backend is recorded in that machine's store, and the host's `orx` cannot see it.

## Commands

| Command | Who runs it | What it does |
| --- | --- | --- |
| `orx comment add [--exp <experiment>] [--from <name>] <text>` | the collaborator, or a desk on their behalf | stores the text as written; `--from` defaults to `$ORX_FROM` |
| `orx comment list [--exp <experiment>] [--unacked] [--json]` | anyone on the host; the experimenter's agent over SSH | the project's comments, oldest first, each with its acknowledgement |
| `orx comment ack <comment> [--exp <experiment>] <what was done>` | the experimenter's agent | records how a comment was handled |

The project is the one `--project`, `--exp`, the calling chat or the working directory names (`src/local/resolve.rs`). Listing is a read in plan mode; adding and acknowledging are writes. The commands write the store directly, like `orx exp desc`, so they work while no `orx up` runs.

## Handling is at least once

**A comment stays unhandled until it is acknowledged.** An agent that reads one and stops before acknowledging it reads it again, so handling must be safe to repeat: the agent cites the comment's id in the description of the experiment it creates, and looks for that citation before acting on an unhandled comment.

**The first acknowledgement wins.** It is recorded only while the comment is unhandled. A retry with the same experiment and words succeeds as the same acknowledgement; a different one is refused and names the first, as a run's first accepted cancel is never replaced ([experiments](experiments.md#cancel-and-abandon)).

## What an agent does with a comment

A comment is a collaborator's direction, weighed with the user's. The agent says what it changes because of a comment, and a comment never stands in for an approval the user's settings require. The skill every agent can load carries this (`SKILL.md`). The command that fetches comments from the host is the experimenter's own setup, since only they know how they reach it.

## Contracts

`comments` is a store table and only grows, like every other ([storage](storage.md#the-store)). `orx comment list --json` is read by an agent on another machine, which may run another version of orx, so its fields keep their names and meanings ([FROZEN.md](../crates/orx-host-proto/FROZEN.md)). Neither records where a comment was written from. Deleting a project deletes its comments; sharing or publishing a project leaves them out.

## Failure paths

- **An experiment that does not exist** is refused by name, for a comment and for an acknowledgement alike. An experiment deleted after a comment named it stays named by its id.
- **A comment id that does not exist** is refused by name.
- **Two agents acknowledging at once:** one update wins, because it applies only while the comment is unhandled; the other gets the first's acknowledgement back.
- **An older orx on the host** has no `orx comment`, and says so as for any unknown command. An older binary opening the store ignores the table.
- **A busy store** is waited out for the store's busy timeout, as every short write is, before the command fails.

## The Q&A desk

A desk is a coding agent a collaborator talks to on the host. It reads and records and does nothing else, and three layers bound it, strongest first:

1. **The Unix account it runs as** decides what it can reach at all. A desk that must read the store runs as the store's owner.
2. **Its agent's permission settings** decide which tools it may call. Every other call is refused, never asked: the person who would answer the prompt is the one the desk limits.
3. **Its prompt** says what it is for. It shapes answers and is no boundary.

For Claude Code, `--permission-mode dontAsk` refuses every tool call that would otherwise ask; reads inside the working directory still run, which is why a desk starts in the project's folder. With placeholders filled in on the host only:

```sh
export ORX_FROM="${SUDO_USER:-${1:?name the collaborator}}"
cd "<project-folder>"
exec claude --permission-mode dontAsk \
  --append-system-prompt "You are a Q&A desk for $ORX_FROM. Answer from orx's records and run logs, citing the run or file each answer rests on, and say when they do not show something. Never start, stop or change an experiment or run, never edit files, never message an agent. Record feedback in their own words with orx comment add, then read it back to them. Never read or repeat secrets." \
  --allowedTools "Bash(orx exp status *)" "Bash(orx runs *)" "Bash(orx logs *)" "Bash(orx metrics *)" "Bash(orx comment add *)" "Bash(orx comment list *)"
```

Secrets stay out of the desk's reach: the project folder holds none of the saved variables (`~/.openresearch/env`, [storage](storage.md)), and a run directory's `launch.json` holds the run's whole environment, so a desk never reads run directories directly.

## Keeping hosts out of the repository

No host name, address, account or network name belongs in the code, its tests or its documents. The experimenter's agent reaches the host through an alias in the experimenter's own SSH configuration, and examples and tests use placeholders.

## Alternatives considered

- **Pushing a comment into a chat on the host** (`orx chat send`, prototyped and removed): it wakes an agent on the host, which this design does not have, and lets that agent act on feedback.
- **A cloud database:** a new egress path and credential, for a host the experimenter already reaches over SSH.
- **Opening `orx up` to the private network** (its `--host` option): it has no login, so anyone on that network could drive its agents and terminals.
- **A run's notify file:** rate limited, tied to one live run, and framed to agents as data the run printed.
