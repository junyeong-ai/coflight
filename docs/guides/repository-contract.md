# Write the repository contract

A repository declares in `coflight.toml` what Coflight follows: the language of its board, the commands
that print its scopes, its roadmap items and its branch facts, and an unattended run's setup commands and
writable paths.

- The format is what `coflight schema coflight-toml.v0.schema.json` prints for the installed version.
- That schema holds each field's values and defaults, and the environment variables and standard input
  each command receives.

## Where the contract is read

The contract is read from commits already made. A `coflight.toml` changed on a branch applies only once the
change reaches the base branch, so no branch widens the contract alone.

| Section | Used by | Read at |
|---|---|---|
| `language` | Every command that writes on an issue | The head of the base branch, as last fetched |
| `[scopes]` | `coflight publish` | The base commit. The command itself runs in the working tree |
| `[roadmap]` | `coflight roadmap` | The head of the base branch |
| `[branches]` | `coflight branches` | The head of the base branch |
| `[[setup]]`, `[[writable]]` | The wrappers, in a Multica run | The base commit |

## Adopt Coflight in a repository

Adopt it one step at a time, as far as you need; the first step alone already shows the work on the board.

- Commit the contract with the repository's tooling, through review, into the base branch.
- A command that reads the contract fails, saying why, when it cannot read it.
- Where people read the board in Korean, declare [the language](#declare-the-language) in that first
  contract, so that nothing is written in English before it.

1. **Link work to issues.** The repository's tooling that starts work, hands it to review and lands it
   calls `coflight work start`, `review`, `wait`, `land` and `drop` at each of those moments
   ([Move work with the work verbs](local-sessions.md#move-work-with-the-work-verbs)). Where `work start`
   creates the issue, it passes `--parent <item>` for work under a roadmap item, or `--no-parent`
   and a brief saying why the work is done for work under none the board shows, such as work its
   roadmap plans no item for or keeps off the board
   ([Write issues for people outside the session](local-sessions.md#write-issues-for-people-outside-the-session)).
2. **Publish unpushed work.** Declare [scopes](#declare-scopes), and publish whenever a branch changes
   ([Publish work before you push](local-sessions.md#publish-work-before-you-push)). Nothing renews a
   snapshot and a publish writes only what changed, so how the repository triggers it is its own choice:

   | Trigger | What it gives |
   |---|---|
   | The repository's git hooks (recommended) | A commit in an agent session names that session; every clone and run checkout that has the hooks publishes; no process must stay alive |
   | A scheduler | Works, since nothing needs renewing; a change shows later, and it names no session of its own, keeping those a hook recorded |

   ```sh
   # In each of the repository's post-commit, post-merge and post-rewrite hooks
   command -v coflight >/dev/null 2>&1 && coflight publish --hook
   ```

   - A clone or CI without Coflight skips the line.
   - `--hook` ends within a bounded time, prints only a failure, on one line of standard error, and always
     exits 0, so it never holds or fails a commit for long.
   - Keep the line in the foreground. In the background, a failure is printed after the commit has
     returned, outside what the command that committed reports, and a `coflight work` call in the same
     worktree waits for the publish all the same.
   - The hooks' `PATH` must find `coflight` and `multica`.
   - A Multica run's checkout runs the hooks only if a
     [setup command](#declare-setup-commands-and-writable-paths) configures them. Have it write them into
     the checkout's `.git/hooks`, which the run's sandbox keeps the agent from writing. Pointing
     `core.hooksPath` at files in the working tree would let the agent change hooks that git outside the
     sandbox runs ([multica-runs.md](multica-runs.md)).

3. **Let sessions hear the board.** Hook `coflight new-comments --hook` into the agent CLI to bring the
   board's comments into the session, and to tell it once when its work is on no issue
   ([Watch and steer](local-sessions.md#watch-and-steer)). Have the repository's instructions say which work
   needs an issue. The session's
   agent runs `coflight ask` and `coflight note` from the shell to ask another issue or record an agreement
   ([Ask another issue](local-sessions.md#ask-another-issue)).
4. **Put the roadmap on the board.** Declare the [roadmap command](#declare-the-roadmap), and run
   `coflight roadmap` on every change to the base branch.
5. **Derive progress from git.** Declare the [branch facts command](#declare-branch-facts), and run
   `coflight branches` from any checkout of the repository when the work changes or on a schedule.
6. **Validate before it lands.** The repository's gate passes the contract and the commands' output to
   `coflight validate` ([Validate before it lands](#validate-before-it-lands)).

## Validate before it lands

`coflight validate` judges a document as Coflight does when it reads that format, so a gate refuses before
landing what Coflight would refuse later.

- It applies the rules a JSON Schema cannot hold too, reports every problem, and exits 1 when there is one.
- With `--format json`, it reports each broken rule as a rule code, the items it is broken in and where
  ([What repository tooling relies on](local-sessions.md#what-repository-tooling-relies-on)).

```sh
coflight validate coflight-toml.v0.schema.json < coflight.toml
scripts/roadmap-items < /dev/null | coflight validate coflight-roadmap-items.v1.schema.json
```

## Declare the language

```toml
language = "ko"
```

- `"en"`, the default, or `"ko"`: the language of what Coflight writes on the issues of the repository's
  work, such as its comments and the headings of a brief. Coflight translates nothing the repository or its
  sessions write, so have them write in the same language.
- It holds for the work on every branch once the commit that declares it is on the base branch and fetched.
  What is on an issue already stays as it is, except what Coflight keeps up to date: `coflight roadmap`
  rewrites the descriptions of the items whose work has not started, and a scope notice changes with its
  next edit.
- A work in flight doc may gather several repositories, so it has [a language of its
  own](work-in-flight.md#as-a-multica-doc).
- What a command prints in the terminal is in English, except the work in flight shown with `--language`.
- A run a wrapper refuses before it has a checkout, such as one of a project with several repositories, is
  refused in English, since no contract could be read.

## Declare scopes

A scope is a name [`coflight publish`](local-sessions.md#publish-work-before-you-push) puts in the issue's
snapshot; the repository decides what it means. Declare the command that prints scopes.

```toml
[scopes]
run = "scripts/scopes"
timeout = "30s"
prefixes = ["api:", "unit:payments/"]
```

- The command receives the changed paths and prints the scopes, one per line. It may derive them from the
  paths, or read those declared in the repository's plan file; reading a plan file shows the scopes before
  any edit.
- Scopes are compared across repositories within a project, so a repository that provides an API and one
  that uses it name that API with the same scope.
- The command runs in the working tree, so a branch can change it. `prefixes` is read at the base commit,
  so with prefixes declared, no branch widens its scopes alone.
- A snapshot holds the scopes, not the changed paths. Everyone who can see the issue sees the scope names,
  so never print a name that must not be shown.
- A branch that left the base branch before the contract arrived prints no scopes until it merges the base
  branch or rebases onto it.

## Declare the roadmap

A repository that keeps its roadmap in git declares the command that prints its items.
[`coflight roadmap`](local-sessions.md#put-the-roadmap-on-the-board) keeps one not-yet-started issue per
item. A repository with no roadmap of its own declares none; its roadmap is its Multica issues.

```toml
[roadmap]
run = "scripts/roadmap-items"
timeout = "1m"
```

- The command reads the roadmap at the fetched commit of the base branch
  (`git show "$COFLIGHT_BASE_BRANCH_HEAD:<path>"`). What it receives and prints:
  [What repository tooling relies on](local-sessions.md#what-repository-tooling-relies-on).
- `title` and `brief` are what people read on the board; the spec goes in `source`
  ([Write issues for people outside the session](local-sessions.md#write-issues-for-people-outside-the-session)).
- The repository decides what one item is; one piece of work that can start on its own per item works
  best. A changed key creates a new issue under the new key, so answer the old key `dropped` or `unknown`.
- `done` and `dropped` take a `reason`: one line saying why it ended, holding a link a person opens
  without a checkout, such as the pull request that landed it. Coflight puts that line in the comment it
  leaves when it closes the issue; without it, the comment says only that the item was done or dropped.
- `refs` are other names the repository's tooling knows an item by. Tooling on a branch that knows only
  the plan's slug puts the slug in `refs`, and puts the work under that item with
  `coflight work start --parent <slug>`.
- `area` names the part of the roadmap an item belongs to, such as a product or a program, as the people
  following the board know it. Give it from the one place the repository keeps it; Coflight reads no
  title prefix or scope to find one. It becomes a workspace label of the same name on the item issue and
  the sub-issues under it ([Put the roadmap on the board](local-sessions.md#put-the-roadmap-on-the-board)).
  A name has no whitespace at either end, and spell each area one way: Multica takes names that differ
  only in case for one label.
- `decisions` names what people have to decide before work on the item starts or goes on, and who decides,
  one line a decision. The [work in flight](work-in-flight.md#what-waits-on-a-person) asks for each first, so
  give one only once it can be decided: while it waits for something else, such as a measurement, name that
  in `awaits`. Stop printing one once it is made.
- `awaits` names what the item waits for before work on it starts or goes on, and who brings it, one
  line a wait: a release, another repository's step. Without it, an item whose landed work
  waits for a release reads on the board just as one whose next step nobody has taken up. Give it from
  where the roadmap already keeps its waits, and stop printing one once it is over: Coflight never
  judges whether it came. A wait that an issue finishing ends is a blocker of the item's issue, set on
  Multica; an issue of another repository finishes when its work lands there, often before what you
  wait for reaches you, and then the wait goes here.
- `"ordered": true` says each area's items are listed in the order work takes them, so each item issue
  records its place in its area, counted from 1. Leave it out where the order is only the order rows were
  added: a place would state a priority nobody set.
- The gate passes the command's output to `coflight validate coflight-roadmap-items.v1.schema.json`. It
  checks rules a JSON Schema cannot hold, such as a key listed twice and [`[scopes]` prefixes](#declare-scopes).
  Whether every key received was answered needs the board, so it is not checked.

**Done or dropped, when finished plans vanish from the file.** Tell the two apart from git history:

- Have the commit that takes an item out of the plan record the result in a fixed form, such as a
  `Roadmap-Item: sign-in done` trailer, and hold that form with the gate. The command then answers without
  parsing commit message prose.
- When it cannot tell, it answers `unknown`. That issue closes once all its sub-issues are finished, or a
  person closes it. An item taken out of the plan because it lost its schedule is `unknown` too.

```json
{"version": 1, "ordered": true, "items": [
  {"state": "planned", "key": "sign-in", "title": "Accounts: people can sign in with a link sent by email",
   "area": "Accounts", "decisions": ["The product owner picks 10 minutes or 1 hour for how long a link lasts."],
   "awaits": ["The mail team opens the new sending domain."], "source": "https://example.com/acme/app/blob/main/ROADMAP.md#sign-in",
   "brief": {"background": ["Only a password signs people in, so whoever forgets it must reset it first."],
             "goal": ["Entering an email address on the sign-in screen sends a link that signs the person in."],
             "non_goals": ["Signing in with a password stays as it is."],
             "impact": ["App users", "The authentication API"],
             "acceptance_criteria": ["A link sent by email signs in.", "A link used once does not sign in again."]},
   "scopes": ["api:auth"], "refs": ["plan-auth"]},
  {"state": "done", "key": "export", "reason": "Landed with [#42](https://example.com/acme/app/pull/42)."}
]}
```

## Declare branch facts

A repository that derives from git where each branch's work stands declares the command that prints it,
branch by branch. `coflight branches` brings each branch's issue there by the rules of the `coflight work`
verbs. A repository whose tooling calls the verbs as the work moves declares none.

```toml
[branches]
run = "scripts/branch-facts"
timeout = "1m"
```

- What the command receives and prints:
  [What repository tooling relies on](local-sessions.md#what-repository-tooling-relies-on).
- It answers one `state` per branch received; each `state` moves the issue as the work verb of the same
  name does. `message` is the comment's first line
  ([Write issues for people outside the session](local-sessions.md#write-issues-for-people-outside-the-session)).
- `commit`, when given, is the commit's full hash as git prints it. A revision such as `HEAD` or a
  shortened hash names another commit as the repository moves, so the answer is refused.
- A branch this checkout does not know, or cannot judge, is `unknown`. A missing branch alone is no reason
  for `dropped`. For an `unknown` branch the command answered for before, which neither the checkout running
  `coflight branches` holds, as a local or fetched branch, nor the remote does, its issue records so, and the
  work in flight lists it for a person to decide, and the hook asks the session that last published it
  ([Watch and steer](local-sessions.md#watch-and-steer)). Each run asks the remote again, so the record goes once
  either holds the branch or the command answers for it. A branch the command never answered for may be in a
  checkout before its first push, so it is not judged.
- A landed answer is trusted: the repository, which knows the signals, judges landing.
- Answer a branch's `state` from one place only. When two checkouts answer differently, the later run
  wins; a checkout that does not know the branch answers `unknown`.

```json
{"version": 1, "branches": [
  {"state": "review", "branch": "feature/reset", "round": 2, "pull_request": "https://example.com/acme/app/pull/12"},
  {"state": "waiting", "branch": "feature/export", "message": "the decision record to be accepted"},
  {"state": "unknown", "branch": "feature/spike"}
]}
```

## Declare who links a branch to its issue

A local session links its branch to an issue with `coflight work start`, and the agent CLI hook tells it
once when no issue records a branch with commits of its own. A repository whose own tooling links every
branch that holds work, such as a scheduled job that starts the issue of each branch it finds, declares
so, and the hook says nothing of a branch no issue records yet.

```toml
branch_linking = "tooling"
```

- Declare it only when the tooling covers every branch, wherever it is checked out. A session on a branch
  the tooling misses is then told nothing, and its work stays off the board.
- The default is `"session"`.

## Declare setup commands and writable paths

A repository that uses unattended Multica runs ([multica-runs.md](multica-runs.md)) declares the commands
that prepare a fresh checkout, and the paths outside the workdir that the agent's commands may write.

- The wrapper runs the setup commands in the run's checkout, outside the sandbox, before the agent starts.
- The wrapper opens the writable paths in the run's sandbox.
- Local sessions read neither.

```toml
version = 0

# Run in order at the checkout's root, outside the sandbox, before the agent starts.
[[setup]]
run = "npm ci"
timeout = "15m"

# A path the agent's commands may write outside the workdir and the temporary folder, such as a tool's cache.
[[writable]]
path = "~/.npm"
```

- A tool that writes to a different place on each OS gets both paths (`~/Library/pnpm/store` and
  `~/.local/share/pnpm/store`). A path missing on the machine does not hold the run.
- The home directory or root as a whole, relative paths and patterns are refused.
