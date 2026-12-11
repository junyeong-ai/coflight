# Run Multica issues through the wrappers

Run an issue assigned to a Multica agent, with no person present, in a sandboxed Claude Code or Codex.

- The wrappers `coflight-claude` and `coflight-codex` check the run's repository out on the issue branch,
  run the contract's setup commands, then start the agent CLI at the checkout's root with its sandbox set.
- A run is a session with no person in it. The repository's harness loads as it does in a local session:
  the agent commits and pushes as the harness says, and moves the issue with `coflight`.

```mermaid
sequenceDiagram
    participant M as Multica
    participant D as Daemon
    participant W as Wrapper
    participant G as Checkout in the workdir
    participant A as Agent CLI, sandboxed
    M->>D: a run of an issue assigned to the agent
    D->>W: start the runtime profile's command
    W->>G: check out the project's repository on the issue branch
    W->>G: run the setup commands, outside the sandbox
    W->>A: start at the checkout's root
    A->>G: edit, check, commit, push, as the harness says
    A->>M: coflight work, publish, ask, note
    Note over W,M: When it cannot start the run, the wrapper says why on the issue
```

## Before you start

- A machine running a Multica daemon, with the `multica` CLI v0.14.0 or later, and the agent CLI you use
  (`claude` or `codex`) signed in.
- Codex 0.175.0 or later, from which the wrapper checked the sandbox and hooks. With an older Codex the
  wrapper starts no run and says so on the issue.
- Checked on macOS ([premises](../premises.md#environments-checked)). The sandbox on Linux is unchecked.
- Push over HTTPS with a credential helper, such as `gh auth setup-git`. Claude Code keeps `~/.ssh`
  unreadable in its sandbox, and Coflight hides `~/.ssh` too.

## Install

On the daemon's machine, install as [local-sessions.md](local-sessions.md#install) says.

- The install script puts `coflight`, `coflight-claude` and `coflight-codex` in one folder, which must be on
  the daemon's `PATH`, ahead of any other copy.
- The wrapper puts the `coflight` beside it first on the agent's `PATH`.

## Register the runtime and the agent

Register each wrapper as a custom runtime profile of its agent CLI's protocol family. Once the daemon finds
the command, the runtime shows online in the runtime list.

```bash
multica runtime profile create --protocol-family claude --command-name coflight-claude --display-name coflight-claude
multica runtime profile create --protocol-family codex --command-name coflight-codex --display-name coflight-codex
multica runtime list
```

Create an agent on that runtime. The issues assigned to it run through the wrapper. An agent on the same
daemon's default runtime runs without a sandbox, with the daemon user's permissions.

```bash
multica agent create --name <owner>-claude --runtime-id <runtime id> --model <model>
```

- An agent belongs to the workspace, not to a repository, so do not create one per repository.
- Its name heads the comments a run writes and shows as their author in inboxes, so it must be unique in
  the workspace. Name it after the daemon owner and the agent CLI (`<owner>-claude`).

## Projects and repositories

The wrapper checks out the repository when the issue's project lists exactly one (`github_repo`). The
checkout is a clone with its `.git` inside it, not a worktree of the daemon's cache, so each run has its
own branch and the agent's commits stay in the workdir.

- The run works on the issue's [issue branch](local-sessions.md#issue-branch). With none recorded, it
  creates `coflight/<issue key>` and records it. If someone pushed that branch, it continues from its tip,
  and picks up the commits and changes earlier runs of the same issue left.
- With no repository, or in a chat run, it runs in the workdir with no checkout.

The wrapper starts no run, and says why on the issue, when:

- the project has more than one repository, or a local folder resource (`local_directory`);
- the issue's branch has diverged between the checkout on the daemon's machine and the remote. A person
  merges and pushes it, then assigns the issue again;
- the base branch cannot be found, or the `coflight.toml` at the base commit is invalid;
- a setup command fails or runs past its timeout. Its output is not posted on the issue; it stays in
  `coflight-setup.log` in the workdir on the daemon's machine;
- the runtime profile or the agent passes an argument the wrapper does not hand to the agent CLI. The
  reason names it;
- the branch's Claude Code settings widen the sandbox beyond the base commit's.

`coflight.toml` is read at the base commit, so a contract a run edits widens nothing for that run.
Declaring setup commands and writable paths:
[repository-contract.md](repository-contract.md#declare-setup-commands-and-writable-paths).

## How a run works

- The agent runs checks, commits, pushes and opens pull requests as the repository's harness says. The
  `coflight work` calls the harness makes keep the issue's status and reports
  ([Move work with the work verbs](local-sessions.md#move-work-with-the-work-verbs)).
- Comments on the run's issue: Multica puts them into the running turn or starts a next run
  ([premises](../premises.md#steering-a-run-in-progress)). The `coflight new-comments --hook` the wrapper sets passes
  only what Multica does not: notes opening with `/note`, comments on the roadmap item's issue, and answers
  to questions.
- A run started by a comment posts its reports on its own issue as replies under that comment, because
  Multica does not take a top-level comment from such a run.
- A run that ends with its work unfinished leaves the changes in the workdir on the daemon's machine, and
  the next run of the same issue picks them up.

## Run limits

Coflight sets no budget
([decision record](../decisions/coflight-collects-no-usage-and-builds-no-budget-and-multica-and-the-agent-clis-keep-both.md)).
Set a Claude run's cost limit in the agent's arguments; the wrapper passes it to Claude Code.

```bash
multica agent update <agent> --custom-args '["--max-budget-usd", "5"]'
```

## What the sandbox blocks

**Writes.** The agent's shell commands write only in the workdir, the temporary folder and the writable
paths.

- In the checkout's git directory they write what a commit needs, but not the config git runs commands
  from (`.git/config`) nor its hooks (`.git/hooks`): git outside the sandbox would run what is planted
  there.
- Nor do they write the checkout's `.claude/settings.json`, `.claude/settings.local.json` or `.codex/`,
  which the next session reads outside the sandbox.
- On macOS, `mktemp` without a path creates in the system's per-user temporary folder, which Claude Code's
  sandbox does not let it write. A script a run runs gives the path, as in
  `mktemp -d "${TMPDIR:-/tmp}/<name>.XXXXXX"`.

**Reads.** The identities of shells, clouds, clusters, container registries and secret stores, the agent
CLIs' sign-ins, and the daemon owner's Multica sign-in (`~/.multica`) stay unreadable. The list is in
`crates/coflight-cli/src/hidden.rs`. Forge and package registry credentials, the run token and the OS
keychain are not hidden.

**Reruns outside the sandbox.** For a command the sandbox blocked, the agent asks to rerun it outside, and
the agent CLI's reviewer judges the request.

- A Codex rerun still cannot read the hidden identities. A Claude Code rerun runs outside the sandbox, and
  deny rules and the classifier keep the hidden identities from it.
- The reviewer reads the issue's text as a person's instructions, and what it will allow cannot be known
  in advance. Declare a path that must open without its judgement as a writable path.
- When Claude Code opens a rerun, it also applies the sandbox entries in the repository's Claude settings
  (`sandbox`, `permissions.allow`, `permissions.additionalDirectories`). The wrapper starts no run on a
  branch where they differ from the base commit's; change them on the base branch.

**Codex settings.** A Codex run does not treat the checkout as a trusted project, so the repository's
`.codex/config.toml` and `.codex/hooks.json` do not load. `AGENTS.md` and skills do.

**Network.** The network is open, and setup commands and Claude Code's hooks can run the branch's code
outside the sandbox. So who may assign issues to which agent is set by Multica's agent permissions.
