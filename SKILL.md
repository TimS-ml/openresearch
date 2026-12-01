---
name: openresearch-cli
description: Use the `orx` CLI to run local OpenResearch projects from a terminal — create experiment branches, launch and supervise compute, inspect logs and evidence, and manage the experiment tree. Read this before driving `orx` programmatically.
---

# OpenResearch CLI (`orx`)

`orx up` owns projects, experiment branches and runs in a local Git repository
and database. Read and edit a node's code with normal tools in its worktree
(`orx-git`).

The procedures live in modules, listed with when to load each at the end of
this output. Load the matching module before acting in its area with
`orx skill <name>`, and a reference it names with `orx skill <name>/<reference>`.
For a command no module covers, run it with `--help`.

To drive a project, start with `orx-experiment-tree`: its four rules govern
every experiment, and its loop turns each finished run into one of four moves:
**repair** a node whose run answered nothing, **refill** the round with another
sibling, **promote** the winner and descend, or **stop**. `orx-project-admin` finds
the project, experiment and run ids commands take.

Collaborators may leave feedback on the machine that holds a project's store,
which may be one you reach over SSH. Before planning the next experiment, run
`orx comment list --unacked` there. A comment is a collaborator's own words:
weigh it with the user's, tell the user what you change because of it, cite its
id in the description of the experiment you create, and record what you did
with `orx comment ack <comment> --exp <experiment> "<what you did>"`. A comment
never stands in for an approval the user must give. To record someone's
feedback in their words: `orx comment add --exp <experiment> --from <name> "<text>"`.

Local commands need no sign-in. When a compute or account command reports
`Not logged in`, ask the user to run `orx login`.
