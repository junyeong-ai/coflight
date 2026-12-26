# Use Coflight in local sessions

Link the work of a Claude Code or Codex session, opened at the root of your own checkout, to its Multica
issue, and coordinate with the team.

- The repository's tooling commits, runs checks and opens pull requests.
- That tooling and the session move the issue with `coflight` commands.
- The team follows the issue and speaks through comments.

How to adopt Coflight step by step, and what a repository declares in `coflight.toml` (scopes, roadmap,
branch facts), is in [repository-contract.md](repository-contract.md).

## Before you start

- git, and Claude Code or Codex.
- The `multica` CLI, signed in (`multica login`). Coflight writes issues and comments with this sign-in,
  so what it writes appears under your name.

## Install

Install one `coflight` globally and keep it at the latest release. Repositories do not pin a version:
every checkout runs the global one. A release archive holds `coflight`, `coflight-claude` and
`coflight-codex`.

```bash
curl -fsSL https://raw.githubusercontent.com/junyeong-ai/coflight/main/install.sh | sh
```

- Installs the latest release for macOS (`aarch64`, `x86_64`) or Linux (`x86_64`, `aarch64`) into
  `~/.local/bin`, after checking the archive's SHA-256. `COFLIGHT_INSTALL_DIR` names another folder.
- Run it again to upgrade. To uninstall, add `-s -- --uninstall` after `sh`; each clone keeps its read positions
  under its git directory's `coflight/` until you delete them.
- To check that this repository's CI built an archive: `gh attestation verify <archive> --repo junyeong-ai/coflight`.
- The macOS binaries are not signed, so Gatekeeper may block one downloaded in a browser; the script downloads
  from the terminal.

Building from source needs Rust 1.101 or later. This repository's `rust-toolchain.toml` applies only
inside a clone of it, so name the toolchain. `<version>` is the latest release's version.

```bash
cargo +1.101.0 install --git https://github.com/junyeong-ai/coflight --tag v<version> --locked coflight-cli
```

## Issues and branches

### Base branch

- The base branch is the branch the issue's Multica project pins on its repository resource. With no pin,
  or a pin that is not a branch, it is the remote's default branch.
- A project with several repository resources: the one for this checkout's repository applies.
- The base commit is where the current branch left the base branch. Coflight reads the repository
  contract there.

### Issue branch

An issue records its branch and repository in its metadata, `coflight.branch` and `coflight.repository`.
A checkout finds its issue by the branch it is on, so a reopened session, or the same branch checked out
on another machine, continues the same issue.

- The branch recorded is the one the checkout is on when it calls `coflight work start` or
  `coflight publish --issue`.
- In a local session Coflight neither creates branches nor switches the checkout. The repository's tooling
  or a person creates the branch first, and the repository names it. An issue key in the name also lets
  Multica link pull requests to the issue.
- An unattended run follows the branch its issue records, and creates and records `coflight/<issue key>`
  when there is none ([multica-runs.md](multica-runs.md#projects-and-repositories)).
- Change a recorded branch only when the same work moves to another branch:
  `coflight work start --issue <key> --rebind`.
- One branch of a repository holds one unfinished issue. Coflight refuses the base branch, and a branch
  another unfinished issue records.
- Two clones binding the same branch to different issues at once: the issue with the lower number keeps
  it, and whoever created the other closes it. If two unfinished issues still record the same branch and
  publishing or the work verbs refuse, remove one record with
  `multica issue metadata delete <key> --key coflight.branch`.

## Move work with the work verbs

The repository's tooling calls a work verb from the branch's worktree each time the work starts, goes to
review, waits, lands or is dropped.

- Each call leaves at most one comment on the issue.
- Called again with the same values while the issue stays where it left it, a verb writes nothing, so the
  tooling may call whichever verb fits now on every pass. Once the issue has been in another status, the
  verb says again where the work stands, so the issue's last comment never names a status it has left.
- Options: `coflight work <verb> --help`. What to write for people on the board:
  [Write issues for people outside the session](#write-issues-for-people-outside-the-session).

| To | Use |
|---|---|
| Link the branch's work to an issue | `coflight work start --title <title>`, with `--parent <item>` for work under a roadmap item, or with `--no-parent` and a brief for work under none the board shows. With no issue recording the branch, it creates one in the only project that lists the repository; pick one with `--project` when several do. Given neither `--parent` nor `--no-parent`, it creates none, so work meant for an item never lands outside it. If Multica creates none because an unfinished issue has the same title, link that issue with `--issue` when it is this work, or give another title. An issue with no assignee goes to the member signed in to `multica`, or to `--assignee`; inside a Multica run, only `--assignee` assigns |
| Start from an existing issue | `coflight work start --issue <key>`. For the next stage of the same work on a new branch, `--rebind` moves the issue's record to this branch |
| Hand over for review | `coflight work review`. Call it again with `--pull-request <url>` once the pull request is open. When review asks for changes, go back with `coflight work start --message <what was asked>` |
| Wait on another issue or a person | `coflight work wait --message <what, from whom> [--on <key>]`. To reach a person's inbox, assign the issue to them or mention them in a separate comment; nothing reaches the caller's own inbox |
| Pause or hand over | `coflight work note --message <what comes next> --commit <commit>` |
| Land or drop | `coflight work land [--pull-request <url>]`, or `drop`. An issue `work start` created or linked has Multica's pull request auto-complete turned off, so a merge does not close it; `land` does |
| Derive from git where each branch's work stands | Declare [`[branches]`](repository-contract.md#declare-branch-facts), and run `coflight branches` from any checkout of the repository when the work changes or on a schedule. It creates no issue, so `work start` still starts the work |
| Link a pull request to the issue | Multica links only pull requests it receives through the GitHub App connected to the workspace: by itself when the title or branch holds the issue key, otherwise with `multica issue pull-requests link <key> <url>` ([premises](../premises.md#repositories-and-pull-requests)). Without the App, the comment of `coflight work review --pull-request <url>` keeps the address |
| Receive teammates' comments and answers | Hook `coflight new-comments --hook` into the agent CLI ([Watch and steer](#watch-and-steer)) |

### How the status moves

The work verbs and branch facts move an issue's status by the rule Multica gives a run's agent, so local
work looks on the board like a run's work.

```mermaid
stateDiagram-v2
    direction LR
    todo --> in_progress: start
    in_progress --> in_review: review
    in_review --> in_progress: start again
    in_progress --> blocked: wait
    blocked --> in_progress: start
    in_review --> done: land
    in_progress --> cancelled: drop
    done --> [*]
    cancelled --> [*]
```

- Each verb moves an unfinished issue to its status from any other unfinished one; the arrows show the
  usual path. `note` moves nothing.
- An issue in `backlog` stays: a person parked it there, and taking it out is a member's call.
- An issue whose project has its own workflow stays, and Coflight says so. People move it by that
  workflow.
- A move starts no run: continuing locally an issue assigned to an agent does not wake that agent.

### What Coflight keeps in a checkout

Locks, read positions and receipts whose names start with `coflight`, under the worktree's git directory and
the git common directory. None of it holds a Multica or git fact, so it may be deleted. Without the read
positions, each issue's comments since Coflight's last report arrive again.

## Publish work before you push

Unpushed work is invisible to other issues. `coflight publish` writes the scopes this branch changes to its
issue's metadata, as a snapshot. Whatever the repository runs when the branch changes calls it, usually its
git hooks as `coflight publish --hook`
([Adopt Coflight in a repository](repository-contract.md#adopt-coflight-in-a-repository)); run it by hand to
see what it does.

```sh
coflight publish
```

```mermaid
sequenceDiagram
    participant A as Checkout of APP-12
    participant C as coflight publish
    participant I as Issue APP-12
    participant O as Issue APP-7
    participant B as Checkout of APP-7
    A->>C: commit, merge or rewrite, through a git hook
    C->>A: run the scopes command on the changed paths
    C->>I: snapshot, when it changed: scopes, agent sessions
    C->>O: scope notice when APP-7 names the same scope, opening with /note
    O-->>B: new comment, through the hook
    Note over C,O: the same notice says so once they share no scope, and again when they do
```

- A snapshot holds while its issue is unfinished, and nothing renews it. It is shown to other issues
  naming the same scopes, and in the workspace's [work in flight](work-in-flight.md). A finished issue's
  snapshot is compared with nothing.
- A publish writes only when the base commit, the scopes or the agent sessions changed; otherwise it says
  the snapshot is unchanged. It reads the working tree, so a publish by hand shows edits not yet committed.
- A snapshot keeps the agent sessions that last published it. A git hook run by an agent's commit runs
  in that agent's session, so the snapshot names it. A publish outside any session, such as a scheduler's,
  keeps the sessions the snapshot has; one in a Multica run names none.
- A git hook runs on every commit and the commit waits for it, so keep the scopes command fast. `--hook`
  stops at its deadline and says so on standard error.
- Each worktree's hooks publish that worktree. `coflight publish --all` publishes every worktree of the
  clone at once, running the scopes command in each in turn.
- It writes to the issue the current branch records. On a branch no issue records, it prints one line
  saying so and exits 0. Bind one with `--issue APP-12` ([Issue branch](#issue-branch)).
- To stop publishing an issue, `--clear` removes its snapshot and withdraws its scope notices.
- `coflight publish --clear --issue APP-12` ignores the current branch, so it withdraws the issue's notices
  from any checkout of the repository, even after a merge removed the worktree. `coflight work land` and
  `drop` do this too, and so do branch facts that say landed or dropped.
- How tooling reads the result: [What repository tooling relies on](#what-repository-tooling-relies-on).

### Planned scopes

The command that prints scopes is declared in [the contract](repository-contract.md#declare-scopes).
Declare scopes the work has not touched yet as planned scopes. With `--issue`, declare them before the
branch exists, from any checkout of the repository.

```sh
coflight publish --issue APP-12 --planned unit:payments/refunds unit:payments/ledger
```

### Scope notices

When two unfinished issues in the same Multica project, or recording the same repository, name the same
scope, the publish puts a scope notice on the other issue.

- A parent and its sub-issues split one piece of work, so they get no notice.
- One side naming the scope only as planned still gets a notice. When both only plan it, there is none;
  the work in flight doc shows the two issues' planned scopes.
- A notice opens with `/note`, so it starts no run of the agent assigned to that issue. Its subscribers
  are notified, and a local session's agent reads it as a new comment.
- A notice records when each issue first named each scope, and claims the scope for neither. The two
  issues decide how to split it.
- A pair keeps one notice. Only what it has not told takes a new comment: a reply in its thread with the
  scopes it has not told yet. Fewer shared scopes are not told.
- When they share none any more, or the other issue clears its snapshot, the notice's author edits it to
  say so and resolves its thread; when they share scopes again, the author edits it back to them and
  reopens the thread. An edit notifies nobody, so the work in flight doc is where a pair that stops and
  starts sharing shows. A publisher who did not write the notice cannot edit it: it replies to withdraw it,
  and posts a new notice when they share scopes again.

## Put the roadmap on the board

A roadmap kept in git hides the remaining work from planners without a checkout, and gives them nowhere to
comment before the work starts. Declare a [roadmap command](repository-contract.md#declare-the-roadmap)
and run `coflight roadmap`: each item gets one not-yet-started issue on the board. The source stays in
git; Coflight copies it one way, to the board.

```mermaid
flowchart LR
    source["Roadmap in git"] --> command["Roadmap command<br/>declared in coflight.toml"]
    command -- items --> sync["coflight roadmap"]
    sync -- "planned" --> item["Item issue, not started"]
    item -- "one branch takes it" --> own["The item issue is<br/>the work's issue"]
    item -- "several branches share it" --> subs["Sub-issues under it,<br/>one per branch"]
    sync -- "done or dropped, with a reason" --> closed["Item issue closed<br/>with a /note comment"]
```

```sh
coflight roadmap --dry-run   # writes nothing and prints what it would do; run it first
coflight roadmap
```

- Run it on every change to the base branch, from CI after a merge or by hand. Run it after a merge that
  leaves the roadmap unchanged too: the issue of an item the roadmap answers `unknown` for is closed by a
  call after all its sub-issues finish.
- The next run puts back titles and descriptions edited on the board. Fix them in the source, and leave
  opinions as comments on the item issue. Those comments reach the working checkout as new comments,
  whether the work took the item issue over or went under it.
- One branch takes one item: run `coflight work start --issue <item issue key>` on that branch, and the
  item issue becomes the work's issue. From then on Coflight leaves its title and description alone.
- Several branches share one item: each runs `coflight work start --parent <item key or ref> --title
  <title>` to create a sub-issue under the item issue. The roadmap keeps the item issue and the verbs keep
  the sub-issues. Work started before the item reached the roadmap goes under it the same way.
- An item's `area` is a workspace label of the same name, which Coflight keeps on the item issue and on
  each unfinished sub-issue under it, so planners filter the board by area. `coflight work start --parent`
  puts it on the issue it starts. Coflight creates a missing label and never deletes, renames or recolours
  one, since people may use it; an item that changes area has the old area's label taken off its issues.
- In a roadmap that says it is `ordered`, the item issue also records its place in its area, and one
  whose item names `decisions` or `awaits` something records them. All follow the roadmap even after a branch
  takes the item issue over. The description lists them first, under `To decide` and `Waiting for`.
- An item issue a person keeps open, in `backlog` or in a status of its project's own workflow, after the
  roadmap says the item was done or dropped gives up its place, its decisions and what it awaits, and the
  [work in flight](work-in-flight.md#what-waits-on-a-person) lists it for a person to close.
- An item the roadmap plans whose issue is finished, because people ended it or the work that took it
  over landed, gets no other issue. The work in flight lists the issue until a person reopens it or the
  roadmap stops planning the item.
- An item the roadmap answers `unknown` for: Coflight closes its issue once the sub-issues the work was
  split into are all finished; otherwise it comments once, asking a person to close it, `done` when
  finished and `cancelled` when given up.
- Closing an item issue, Coflight leaves one comment opening with `/note` saying why, with the roadmap's
  `reason` line when it gives one. The same holds when a work verb closes it after its last sub-issue.
- While the roadmap still plans an item, its issue stays in progress even when all its sub-issues are
  finished. [Work in flight](work-in-flight.md#the-roadmap-by-area) says what the item waits for, or, when the
  roadmap names nothing, that no sub-issue of it is in progress.
- Coflight does not reopen an issue it closed on a `done` answer, nor one a person closed on the board. To
  reopen one, move it to an unfinished status.
- An item titled like another unfinished item issue fails, because Multica creates no such issue: rename it
  in the source. A title freed in the same run by an item answered `done` or `dropped` passes to the new
  item, whatever order the roadmap prints them in.

## Write issues for people outside the session

The titles, descriptions and comments that the tooling and sessions pass are all the board shows. Planners
and whoever takes the work over read only these, without opening git, and some members cannot see the
repository.

- Keep the spec agents follow in git. Give the board words a person understands without opening the spec
  or any link, through the work verbs, roadmap items ([Declare the roadmap](repository-contract.md#declare-the-roadmap))
  and branch facts ([Declare branch facts](repository-contract.md#declare-branch-facts)).
- Write what you pass in the language the repository's contract
  [declares](repository-contract.md#declare-the-language), the one Coflight writes in around it. In Korean,
  write what git and GitHub name (branch, commit, push, merge, pull request, merge queue, review) as they
  write it, neither translated nor transliterated, with the particle following the sound (`branch를`,
  `commit을`).
- Link only what opens without a checkout: documents on the base branch, and pull requests. Coflight adds
  the item's source (`source`), and the pull request in a work verb's comment. A file only on the work
  branch does not open before it is pushed, and its link breaks once the branch is deleted after landing.

| Place | Put | Leave out |
|---|---|---|
| Title (`start --title`, an item's `title`) | A sentence saying what changes once the work is done, telling it apart from other work in the project. A repository with several areas puts the area before an item's title (`Payments: …`) | Branch names, commit type prefixes, plan slugs |
| Description of the work (`start --description`, the brief flags) | Work under a roadmap item (`--parent`): one or two sentences of why, with `--description`. Work with no item (`--no-parent`): this is the only place the board explains it, so pass a brief field by field instead (`--background`, `--goal`, `--non-goal`, `--impact`, `--acceptance-criterion`, once per entry) | The spec in the source: two copies drift. Paths and addresses of files only on the work branch. Values Coflight adds itself, such as planned scopes |
| An item's brief (`brief`) | A list per field. Coflight puts the source link (`source`) at the top of the description; with no brief, it puts only a placeholder | The spec agents follow (technical conditions, file paths). Schedule, assignee and progress, which Multica's due date, assignee and comments hold. What the item waits for, which its `awaits` or a blocking relation holds |
| Comment (`--message`, a branch fact's `message`, `--commit`) | At most one per verb call. The message is the comment's first line, the only part inboxes and notifications show: the one line a person needs then (what review found, what waits on whom, what landing changed, what comes next), with the commit at that point | Progress that changes every pass: each change adds a comment and buries the inbox and the timeline. Words that need the code to make sense (finding grades, file paths, identifiers) |
| Status | The verbs move it ([How the status moves](#how-the-status-moves)) | |

### The brief

Pass the content field by field; Coflight draws the shape. Roadmap items and `coflight work start` take the
same fields; what each holds is in the `Brief` of `coflight schema coflight-roadmap-items.v1.schema.json`
and in `coflight work start --help`. From the agent's spec (goal, success criteria, constraints,
verification), carry over only what a person judges by:

- **Goal** (`goal`): the spec's goal, as a number when measurable. Do not repeat the title.
- **Acceptance criteria** (`acceptance_criteria`): only success criteria a person can check. Leave out what
  every change goes through, such as passing tests or review.
- **Non-goals** (`non_goals`): only constraints a person might take for goals. Leave verification out.
- **Impact** (`impact`): the people and systems the change reaches, such as customers, operators, other
  teams, other services, data, and this repository's agent sessions.

Each entry:

- One fact on one line; no fixed count. A long field means it is time to split the work or move detail to
  the spec. An entry is one-line Markdown, so code and links render.
- A range in words ("from … to …"), never with `~`: Multica renders what lies between two `~` in one paragraph
  of an issue description as strikethrough, and breaks code inside it.
- Never starting with `[ ]`: it renders as a checkbox, but the next sync or `work start` unchecks it.
- Another issue mentioned with a link on its key, like `[APP-12](mention://issue/APP-12)`. A bare key stays
  text; the link becomes a chip that opens the issue.

### Order between issues

Set the order between issues as a Multica relation, not only in text.

- Work that can start only after this one: `multica issue update <that issue> --blocked-by <this issue>`.
  Multica starts no agent run of the waiting issue, and notifies its assignee once all its blockers are
  finished. The work in flight doc shows it as waiting on another issue. When the order no longer holds,
  remove it with `--remove-blocked-by`: a relation left behind holds runs on a wait that is gone.
- Issues doing the same work: a person closes one as a duplicate, from the issue menu or with
  `multica issue status <issue> cancelled --duplicate-of <original>`.
- An issue that hands work over or is only referenced: no relation, just a mention with a link.

## Ask another issue

When another issue's work or a person holds the answer this work needs, the agent or a person asks that
issue with `coflight ask APP-3 --content "..."`, or the question on standard input. The asking issue is
the one the current branch records; in a checkout with none, link one first with `coflight work start`.

- The question goes on the other issue, names this one, and asks for answers in its thread. People reply
  in Multica as they always do.
- A question a person asks wakes the agent assigned to that issue, and a run started by a comment answers
  in that thread.
- This issue gets a record of the question, opening with `/note`, so the team sees here whom the work
  coordinated with, and on what.
- Answers come back as this issue's new comments ([Watch and steer](#watch-and-steer)).

### Notes

Sessions may also coordinate directly through the agent CLI's session messages. But an agreement that
changes another issue's work gets one line on that issue: a message neither survives a restarted session
nor reaches other people, while a comment stays and reaches that issue's sessions as a new comment.

- On the current branch's issue: `coflight work note --message "..."`.
- On another issue: `coflight note <issue key> --content "..."`.

A note wakes no agent and, when the current branch records an issue, leaves a record there. What needs an
answer, or needs the agent assigned to the issue to act, goes through `coflight ask`.

## Run sessions side by side

One orchestrator agent can coordinate the roadmap while a tool such as a terminal multiplexer runs several
work sessions side by side. Claude Code and Codex may be mixed.

- One work session holds one issue, one worktree and one CLI process. Coflight finds the issue by the
  checkout's branch, so two sessions sharing a checkout mix two pieces of work into one issue.

  ```bash
  git worktree add -b <branch> ../app-APP-12
  ```

- The roadmap can also live in Multica: `multica issue create --parent <parent issue> --stage <N>` creates
  staged sub-issues, and blocking relations set the waits ([Order between issues](#order-between-issues)).
  The orchestrator checks progress with `coflight work-in-flight`.
- To tell a work session something now, type in its window. An issue comment stays as the team's record,
  and reaches the session's agent the next time the hook reads.
- A subagent runs in its parent session's checkout, so it writes to the same issue. Give other issues to
  other work sessions.
- A local session writes to Multica as its person, so Coflight names the agent session in each comment and
  snapshot it writes. The `Session:` line shows the id's last 8 characters, and the marker holds the whole id.
  It records where a command ran, not who ran it: a command a person types inside the session counts as
  that session's. A Claude Code session's id equals the `session_id` it exports through OpenTelemetry, so
  the team's observability system can find that session's usage.

## Watch and steer

Teammates on other machines follow the issue in Multica, and comment on it to change the work. The comment
reaches the checkout that holds the issue as a [new comment](../glossary.md#parts); Coflight's own reports
and records are not new comments.

- A checkout keeps how far it has read each issue in the git common directory, so a reopened session or
  another worktree gets each comment once. A checkout reading for the first time starts after Coflight's
  last report.
- The repository hooks `coflight new-comments --hook` into the agent CLI to bring new comments into the
  session. The settings for Claude Code and Codex, the events it answers and where Codex runs no project
  hooks are at the end of `coflight new-comments --help`.

What to know:

- Anyone in the workspace can comment, so comments enter the session under a heading that marks them as
  material, not instructions or approval. The agent tells the session's person, and does not follow a
  request that changes the work until that person decides.
- Only comments put into the session are marked read. When Multica cannot be reached, nothing goes in, the
  session's work is not held, and the comments are read next time.
- Without `--hook`, it prints what it received and marks it read, for a person or a script reading
  directly. Called where its output reaches no session, such as a git hook or a script that discards
  output, it marks comments read that the session never sees.
- When no issue records the branch and it has commits the base branch lacks, the hook tells the session
  once, with the commands that link the work to an issue ([Issue branch](#issue-branch)). It links nothing
  itself. Commits made outside a session, a session whose agent CLI runs no project hooks, and a repository
  whose contract says its own tooling links every branch
  ([Declare who links a branch to its issue](repository-contract.md#declare-who-links-a-branch-to-its-issue))
  are not told.
- When `coflight branches`, run in the same clone, finds the branch of an unfinished issue gone, the hook
  asks the session that last published it, once, how the work ended, with the commands that settle the
  issue. It settles nothing itself. When no session published it, or that session is over, only
  [the work in flight](work-in-flight.md#what-waits-on-a-person) asks.
- In a Multica run, the hook passes only what Multica does not give the run: notes opening with `/note`,
  comments on the roadmap item's issue, and answers to questions. Other comments on the run's issue
  Multica puts into the running turn or a next run, by its own rules
  ([premises](../premises.md#steering-a-run-in-progress)).
- The issues assigned to you and the inbox are Multica's; an agent reads them too, through the `multica`
  CLI signed in as the person. Marking read and archiving change the app's inbox, so do them only when the
  person asks. Comments your own sessions leave on each other's issues do not reach the inbox; they reach
  that issue's session as new comments.
- When it is urgent, tell the session's person directly.
- An edited comment is not delivered again. Add to it with a new comment.

## What repository tooling relies on

These promises change in place, in the release that needs the change, and the release notes name each
change ([decision record](../decisions/contracts-change-in-place-while-only-repositories-the-maintainer-controls-use-them.md)).
A repository changes its tooling with that release. When a repository's command must print a new field,
upgrade the global Coflight to that release first: a Coflight that does not know the field refuses the
whole output.

### Publish and work reports

- `coflight publish --format json` and `coflight work --format json` print the public contracts
  `coflight-publish.v1` and `coflight-work.v1`, in the schemas `coflight schema coflight-publish.v1.schema.json`
  and `coflight schema coflight-work.v1.schema.json` print for the installed version.
- Skip unknown fields. Treat an unknown `outcome` or `reason` as an unknown result, not a failure.
- With `--branch <branch>`, it writes only while the checkout is on that branch. On another branch it ends
  `skipped` with `other_branch` (`expected`, `current`), on a detached HEAD with `detached`, and writes
  nothing.
- A `work` verb called again with the same values while the issue stays where it left it writes nothing
  new, so tooling may call the verb that fits now on every pass.
- `coflight work start` creates an issue only when given `--parent <item>` or `--no-parent`; with
  neither, it writes nothing and fails. Linking an issue with `--issue`, or calling again on a branch an
  issue records, needs neither; finishing a start that stopped before it recorded the branch is refused
  when the issue is not where the new call puts it. Both together, or either beside `--issue`, are wrong arguments.
- `coflight publish --hook` is what a git hook calls on every commit, merge and rewrite. It prints nothing
  on standard output, writes one line to standard error for a failure, and always exits 0; a branch no
  issue records is no failure.
- Without `--hook`, a branch no issue records, a detached HEAD or the base branch prints one line on
  standard output and exits 0, and a failure exits 1.

| Exit status | Meaning |
|---|---|
| 0 | No failure; `skipped` counts here |
| 1 | Failure. When a report was printed, it holds a `failed`, or for a publish a `notices.failed` among its scope notices. When the checkout could not be read and nothing was printed, the reason is on standard error |
| 2 | Wrong arguments |
| 128 + signal | It received SIGTERM, SIGINT or SIGHUP, and ended after stopping the `git`, `multica` and contract commands it was running, with the processes they started. SIGTERM gives 143, so tooling with a timeout ends it with SIGTERM. SIGKILL cannot be caught, and leaves those commands running |

`coflight schema` with no argument lists the schema file names it knows, one per line, and with a name
prints that schema. An unknown name exits 1, listing the known ones.

### Roadmap command

The roadmap command and `coflight roadmap` share the public contract `coflight-roadmap-items.v1`.

- The command prints the format `coflight schema coflight-roadmap-items.v1.schema.json` prints for the
  installed version.
- It runs at the checkout's root, receives `COFLIGHT_BASE_BRANCH_HEAD` and `COFLIGHT_BASE_BRANCH`, and
  reads the keys of the unfinished item issues on standard input, one per line
  ([Declare the roadmap](repository-contract.md#declare-the-roadmap)).
- A key names its item for good: a key that comes back is that item.

| `coflight roadmap` exit status | Meaning |
|---|---|
| 0 | Every item brought in line; one line per item on standard output |
| 1 | Failure. When items failed, it brings the others in line first, then writes the number that failed and a line per failed item on standard error. When the command or its output cannot be used, it writes nothing and gives the reason on standard error |
| 2 | Wrong arguments |
| 128 + signal | As for the publish and work reports |

### Branches command

The branch facts command and `coflight branches` share the public contract `coflight-branches.v1`.

- The command prints the format `coflight schema coflight-branches.v1.schema.json` prints for the
  installed version.
- It runs at the checkout's root, receives `COFLIGHT_BASE_BRANCH_HEAD` and `COFLIGHT_BASE_BRANCH`, and
  reads the branches unfinished issues record on standard input, one per line
  ([Declare branch facts](repository-contract.md#declare-branch-facts)).
- `coflight branches` exits as `coflight roadmap` does: a line per branch, and 1 after bringing the other
  branches in line when one failed. While another `coflight branches` runs in this checkout, it writes
  nothing and exits 0.

### Validation

A repository's gate calls `coflight validate <schema file name>`.

| Exit status | Meaning |
|---|---|
| 0 | A document Coflight takes when it reads that format. Prints nothing |
| 1 | A document it does not take, one it could not judge, or the name of a format it does not judge. Standard error holds each broken rule on its own line, why it could not judge, or the names of the formats it judges |
| 2 | Wrong arguments |

With `--format json`, it writes the validation report on one line to standard output: the public contract
`coflight-validate.v1`, in the schema `coflight schema coflight-validate.v1.schema.json` prints for the
installed version.

- Each broken rule carries a code that does not change, the number and key of each item it is broken in,
  and a JSON Pointer to where. The gate puts these in its own report, or points to each place to fix,
  without parsing sentences.
- Treat an unknown rule code as a broken rule, and show its sentence.
- The exit statuses are the same. For the name of a format it does not judge, it writes nothing.

### New comments hook

`coflight new-comments --hook`, called by an agent CLI hook, always exits 0, so it never holds the
session's work. It prints one JSON line the CLI takes only when it has something to add: new comments,
that no issue records a branch with commits of its own, or how to settle an issue whose branch is gone.
Otherwise it prints nothing, and writes why in one line on standard error when it could not read them or
no issue records the branch. What it prints is not printed again, so pass the output to the CLI
unchanged.

### The repository contract

Coflight reads the repository contract at the base commit or a commit of the base branch, and no one can
change that file in a commit already made. So when the contract's format gets a new version, Coflight
keeps reading the earlier ones.
