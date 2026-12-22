# Premises

What Multica, the agent CLIs (Claude Code, Codex) and git do, as Coflight's current code or decisions rely
on it, by topic. Each topic has a table of what was checked and, when there is any, a list of what is relied
on but not yet checked.

- One row holds one fact. The result cell says only what Coflight relies on; how it was measured and earlier
  results are in git history.
- [Environments checked](#environments-checked) says what each version names. In the method column, **run**
  is a result of running it; **code** is from reading the source, **docs** from the documentation and help,
  and **binary** from the schemas and strings in the executable.
- When Multica, an agent CLI or git is upgraded, recheck that tool's rows and rewrite them with the new
  result and version.
- Delete a fact neither code nor a decision relies on any more. Never put one fact in two rows.

## Multica

### The actor of a write

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| App API writes | source v0.13.0+51, dev v0.14.1, source v0.15.0 | code, run | A write made with a run token (`mat_`) is recorded as that run's agent (`author_type=agent`). The server sets the actor from the token (`resolveActor`) and discards the `X-Actor-Source`, `X-Agent-ID` and `X-Task-ID` the client sends |
| Writes with a personal token | local v0.13.0, source v0.13.0+51, source v0.15.0 | run, code | `multica` sign-in keeps the person's `mul_` token in `~/.multica/profiles/<profile>/config.json`, and a write made with it is recorded as that person (`member`). A token created with only `mcp:` scopes is refused on the REST API, and one bound to a workspace acts only in that workspace |
| Plugin bridge writes | local v0.13.0, source v0.13.0+51, source v0.15.0 | run, code | The bridge (`/api/plugin-bridge/v1`) sets the actor to the runtime's owner, a member, even when called with a run token (`pluginSessionCaller`). So a comment posted through the bridge, read through the App API, cannot be told from one a person wrote |
| The credential behind a status change | source v0.14.0, source v0.15.0 | code | The activity of a status change does not record whether the request came with a personal token (`mul_`). So a move a person made on screen and one an agent using that person's sign-in made through the CLI look the same on the timeline |
| The signed-in identity | source v0.13.0+51, source v0.15.0 | code | `id` in `multica user profile get --output json` is the user id. Called with a run token it gives the runtime owner's id, so a run's agent is known only from `MULTICA_AGENT_ID` |

### Statuses and the timeline

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| The timeline's shape | source v0.13.0+51, dev v0.14.0, source v0.15.0 | code, run | `multica issue timeline <issue> --output json` gives comments and activities in one unpaged array, oldest first by `created_at` and `id`. It keeps only the latest 2000 of each kind, and the only sign of truncation is a warning on stderr |
| A status change entry | source v0.13.0+51, dev v0.14.1, source v0.15.0, local v0.15.0 | code, run | The entry (`status_changed`) gives `actor_type` (`member`, `agent`, `system`), `actor_id` (the user id for a member) and `from` and `to` in `details`, and adds `actor_name` only for a member. A status changed with a run token is recorded as that agent with no role check, and a change by pull request automation as `system` |
| Status keys | source v0.13.0+51, local v0.13.0, dev v0.14.1, source v0.15.0 | code, run | The built-in statuses are `backlog`, `todo`, `in_progress`, `in_review`, `blocked`, `done` and `cancelled`. `category` in `multica issue-status list --output json` is not a category name but the key of the built-in status with the same lifecycle (`WireCategory`). `multica issue status <issue> <key> --no-start` moves an issue without starting a run, and moves a `done` or `cancelled` issue to `todo` too |
| Status changes that start a run | source v0.14.0, dev v0.14.1, source v0.15.0, source v0.17.1 | code, run | A run starts only when the issue has an assigned agent, it leaves a status that holds agents back, and the new one neither does nor is in the done or closed category (`WillEnqueueRun`). `backlog` holds them back unless the workspace was made on v0.17.0 or later or an owner or admin says otherwise (`parks_agent`). Whoever changes it must be able to invoke that agent, and a status change does not cancel a run already going |
| Who can invoke an agent | source v0.14.0, source v0.15.0 | code | A private agent is invoked only by its owner, a `public_to` agent only by the members or workspaces on its allow list, and a guest invokes no agent (`canInvokeAgent`). When a member who cannot invoke the agent moves an issue out of backlog, the status change is recorded as that member but no run starts (`invocation_not_allowed`); Multica says so on the issue and also withdraws the automatic start for when its blockers finish |
| The status rules a run's agent receives | source v0.14.0, source v0.15.0 | code | With no workflow on the project, the brief the server hands every run says to move to `in_progress` on starting work, to `in_review` on handing off and waiting, to `blocked` when blocked, and to leave `done` to a person. With a workflow, it says to follow its stages and what its statuses mean (`ProjectWorkflow.Brief`) |
| A project's workflow | dev v0.14.0, source v0.15.0 | run, code | Every project in `project list` has `workflow_id`, null for a project without a workflow of its own. A project the default workflow lists was null too |

Not checked:

- A member who cannot invoke the agent moving an issue out of backlog, seen happen rather than read in the
  code.

### Issue structure and lists

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Parent issues, sub-issues and stages | source v0.13.0+51, source v0.15.0 | code, docs | `multica issue create --parent <issue> --stage <N>` groups sub-issues into ordered stages. A staged sub-issue waits until every earlier stage is in the done or closed category, and shows in `blocked_by` of `issue get` with `via: stage` |
| Making an existing issue a sub-issue | dev v0.14.1, source v0.15.0 | code, run | `multica issue update <issue> --parent <parent>` moves an issue that had no parent under it, as `parent_issue_id` of `issue get` shows |
| Listing sub-issues | source v0.14.1, dev v0.14.1, source v0.15.0 | code, run | `multica issue children <issue> --output json` gives every sub-issue whatever its status: the staged ones in `stages[].issues`, the rest in `unstaged`. `issue list` has no argument to filter by parent |
| How to split an issue | source v0.13.0+51, source v0.15.0 | docs, code | The built-in skill's `sub-issues.md` sets one agent and one pull request per issue as the default, and says to split only when the parts can be merged and verified separately and either share no code or need a different assignee |
| Setting a blocker | source v0.13.0+51, source v0.14.0, dev v0.14.1, source v0.15.0, local v0.15.0 | code, docs, run | `--blocked-by <issue>` makes an issue wait on another, with a run token too. A cycle, the issue itself and a block between a parent and its sub-issue are refused; adding the same block again passes without an error; a block changes neither the status nor a run already going |
| When the blockers finish | source v0.14.0, dev v0.14.1, source v0.15.0 | code, run | An issue with an unfinished blocker starts no run of its assigned agent. When all its blockers finish, Multica wakes the issue's assignee (`blockers_done`) and, when the assignee is a member, notifies their inbox; it wakes no issue in backlog |
| Blockers across projects | source v0.14.0, source v0.15.0 | code | Within one workspace a block holds across projects, and holds back a run's start across projects. A blocker in a project the reader cannot see is left out of the list; one in a private project the reader can see comes with its title, but the JSON does not say it is private |
| Dependents | dev v0.14.0, source v0.15.0 | run, code | Only `issue get` gives the issues waiting on this one, as `blocking`; `issue list` does not. Read with a member sign-in, `blocking` was an empty array; read with a run token, it held a dependent in another private project |
| The duplicate shown on the original issue | dev v0.14.0, source v0.15.0 | run, code | An issue closed with `multica issue status <issue> cancelled --duplicate-of <original>` shows as a duplicate under "관계" (relations) on the original's web page, and in the original's activity too |
| Creating an issue with the same title | source v0.14.1, dev v0.14.1, source main (2026-12-08), source v0.15.0 | code, run | `issue create` creates nothing when an unfinished issue with the same title exists in the same project under the same parent (409 `active_duplicate_issue`). Titles are compared lowercased with runs of whitespace collapsed to one, and triage issues are not counted. Concurrent creates make only one; the CLI, when refused, does not print the issue the server returned; an update that changes the title skips this check |
| Issue numbers | source v0.14.1, source v0.15.0 | code | The transaction that creates an issue raises the workspace's counter to number it (`IncrementIssueCounter`), so numbers are unique within a workspace and the issue created first has the lower one. `identifier` is the workspace's prefix and that number, and both single and list responses give `number` |
| Issue lists | source v0.14.0, dev v0.14.1, source v0.15.0, dev v0.15.0 | code, run | `issue list` without `--project` gives the issues of every project and those in no project, 100 per page, each with `project_id`, `status_category`, assignee, `blocked_by`, `last_activity_at` and `revision`. A comma-separated `--status` holds only those statuses' issues, and a guest gets only the issues of the projects they belong to. Without `--status` or `--include-closed`, the CLI leaves out cancelled issues and custom closed-category statuses |
| Priority and dates | source v0.13.0+51, source v0.15.0 | code | An issue has `priority`, `start_date`, `due_date`, a board order (`position`) and labels, and `issue list` filters and sorts by them |
| Labels | dev v0.14.1, source v0.15.0, local v0.15.0 | run, code | A label's name is unique in a workspace: creating one with a name in use fails as a conflict, names that differ only in the case of ASCII letters being one name, and creating one drops whitespace at either end of its name. `multica issue label add` and `remove` take the label's id, and neither fails when the label is already on, or already off, the issue. `issue get` and `issue list` give an issue's labels with their names. Attaching or removing one that changes the issue's labels leaves a `label_added` or `label_removed` activity in its timeline, with `label_id`, `label_name` and `label_color` in `details`; deleting a label takes it off every issue that carried it without one |
| Project descriptions | source v0.14.0, source v0.15.0 | code | A project's description goes into the brief of every agent run in that project |

Not checked:

- Whether a label's name is compared without case beyond ASCII letters, as Coflight compares it, in Unicode
  lower case.

### Issue metadata

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Issue metadata | source v0.14.0, source v0.15.0 | code | Up to 50 keys with string, number or boolean values, 8 KB in all; keys match `^[a-zA-Z_][a-zA-Z0-9_.-]{0,63}$`. Members and run tokens can both write it; a write leaves nothing on the timeline or in notifications; the values show as plain text in the sidebar |
| Custom properties | source v0.13.0+51, source v0.15.0 | code | Members and run tokens both write values; only people who are owners or admins make definitions |
| Writing metadata | dev v0.14.0, source v0.14.1, source v0.15.0 | run, code | Keys are written and deleted one at a time, with no conditional write and no way to write several keys at once, so the later write to a key wins. A value equal to the current one changes nothing; a changed one raises the issue's `updated_at` and `last_activity_at` (`SetIssueMetadataKey`). Deleting a missing key answers success (`DeleteIssueMetadataKey`) |
| Metadata filters | source v0.14.0, dev v0.14.0, source v0.15.0 | code, run | The server filters `issue list --metadata <key>=<value>` by JSONB containment, so an issue without the key does not match, and every repeated filter must match. The CLI reads the value as JSON and the flag as CSV, so a string value is given with the whole pair quoted as a CSV field: `"k=""v"""` |

### Comments

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Comment length | source v0.14.1, source v0.15.0 | code | A comment body holds up to 65,536 code points (`CommentContentMaxChars`). A longer comment from a member or the API is refused, and the CLI refuses it before sending |
| Comment idempotency keys | dev v0.14.0, source v0.14.0, source v0.15.0, local v0.15.0 | run, code | An `--idempotency-key` is one per author and workspace. Sending the same key again returns the first comment even with different text, and creates no new comment, notification or run. A different issue, parent or kind gets 422, a deleted first comment 409, and the receipt is deleted after 7 days |
| Comments after a time | dev v0.14.0, source v0.14.0, source v0.14.1, source v0.15.0 | run, code | `issue comment list --since` gives up to 2000 comments whose `created_at` is after that time, by creation time and id. Times are in seconds, so passing back a time received returns that second's comments again, and an edited comment does not come again. `created_at` is when the write transaction began. A comment write locks the idempotency key and attachments before updating the issue row, so a write that began first can commit after a later one and appear later carrying the earlier time. The server sets no time limit on a write, and a write ends with its request |
| Comments and the issue's revision | source v0.14.1, source v0.15.0 | code | Both queries that insert a comment (`CreateComment`, and the one for a comment put into a running turn) raise the issue's `revision` by 1 in the same statement. `last_activity_at` becomes the later of its current value and when the write began (`GREATEST`), so a comment committed late changes only `revision` |
| `/note` comments | source v0.14.0, source main (2026-12-10), source v0.15.0 | code | A comment whose first word is `/note` (any case) wakes no agent, is not put into a running turn, and is skipped when an edited comment is routed again (`triggerTasksForComment`, `computeCommentAgentTriggers`). Inbox notifications go out regardless of `/note` |
| Comments of a run a comment started | source v0.14.0, source main (2026-12-10), dev v0.14.1, source v0.15.0 | code, run | A comment such a run posts with its run token on its own issue must be a reply in the thread of the comment that started it or of one merged into the run; otherwise it is refused (409), a top-level one with "comment-triggered tasks cannot create top-level comments" (`taskCoversReplyParent`). A comment on another issue is not held back and is recorded as that agent, and a run started by assignment is not held to this rule |
| Edited comments | source main (2026-12-10), source v0.15.0 | code | A comment whose content changes is routed again as though its editor had just posted it, so a member's comment without a mention wakes the assigned agent (`retriggerEditedComment` in `UpdateComment`) |
| The agents a comment wakes | source v0.14.0, source v0.15.0 | code | A comment mentioning agents or squads wakes only them, and a member's comment mentioning only members or `@all` wakes nobody. A member's top-level comment without a mention wakes the assigned agent or the assigned squad's leader, but a comment an agent wrote does not wake the assigned agent. When every agent or squad an agent's comment mentions refuses the mention, the comment is routed as though it mentioned none, a `/note` excepted |
| Mentions | source v0.13.0+51, source v0.15.0 | code, docs | `[@name](mention://agent/<id>)` in a comment starts that agent's run. `mention://member/<user id>` starts no run; it adds the mentioned person as a subscriber and puts a `mentioned` notification in their inbox (`notification_listeners.go`) |
| Who can edit a comment | source v0.14.1, dev v0.14.1, source v0.15.0, local v0.17.1 | code, run | The author can `multica issue comment update <comment> --expected-revision N`. The author is compared by `author_type` and id, so the same agent's next run edits the comment too |
| What an edit records | source v0.14.1, dev v0.14.1, source v0.15.0, local v0.15.0 | code, run | Changing the text or attachments, or resolving or reopening a thread, raises `revision` and changes `updated_at`; a reaction raises only `revision`. No edit history, timeline entry or notification is left |
| Resolving a thread | source v0.14.1, dev v0.14.1, source v0.15.0, local v0.15.0 | code, run | Any member who can see the issue can `multica issue comment resolve <comment>` (`ResolveComment`). A thread has only one resolved comment, so resolving another reopens the first. Resolving wakes no agent; the web folds a resolved thread; the timeline and the comment list give `resolved_at` |
| Reopening a thread | dev v0.14.1, source v0.15.0, local v0.15.0 | run, code | The author of a resolved comment can `multica issue comment unresolve <comment>`, which clears `resolved_at` and raises `revision`. An edit naming a revision older than the comment's is refused as a conflict. Neither an edit, a resolve nor a reopen leaves a timeline entry. Whether a member who did not write the comment can reopen it is not checked |
| Replying in a resolved thread | dev v0.14.1, source v0.15.0 | run, code | A reply under a comment whose thread is resolved reopens the thread and raises the root comment's `revision`. A reply in an open thread leaves the root's `revision` as it is |

### Inbox and notifications

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Notifications | source v0.14.0, source v0.15.0 | code | An inbox item is made only for subscribers other than the comment's actor (`notifyIssueSubscribers`), and whoever comments subscribes to the issue. The OS notification shows the start of the comment as one line of raw text; there is no email notification for comments and no mobile push. An agent's comment written in a run that mentions no member or `@all` is an intermediate handoff: by default it makes no inbox item, and when the turn settles only its last one is delivered (`squad_result`); a member who sets `squad_handoffs` to `all` gets each as it comes |
| An assigned member's notifications | local v0.13.0, source v0.14.1, source v0.15.0 | run, code | Comments others post on an issue reach the inbox of the member it is assigned to as `new_comment`, except an agent's intermediate handoff, held as the row Notifications says. Creating an issue makes items for the assignee and the people mentioned in the description, leaving out the creating actor, who becomes a subscriber |
| Read state in the inbox | source v0.14.0, source v0.15.0 | code | Read state is per recipient, and the web marks an issue's items read while the issue is open on screen |
| The web inbox | dev v0.14.0, source v0.15.0 | run, code | The web inbox groups notifications one row per issue and, with "간결하게 표시" (compact display) off, shows the last comment's source text as one truncated line. Hovering a row shows a card with that source text, Markdown symbols and all, up to four lines. A comment starting with `/note` also notifies, showing `/note` as written |
| The inbox in a local session | source v0.14.0, dev v0.14.0, source v0.15.0 | code, run | `inbox` and `issue list --assignee-id` of a `multica` CLI signed in as a person read that person's. Marking a notification read or archived shows at once in the app's inbox |

### Runtime profiles and the run environment

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| A custom runtime profile takes runs | local v0.13.0, source v0.15.0 | run, code | `multica runtime profile create --protocol-family claude --command-name <name>` makes a runtime, and assigning an issue to an agent on it starts a run. `--command-name` is looked up on the daemon's PATH |
| The command's shape | source v0.13.0+51, source v0.15.0 | code, docs | `command_name` must be one token (`runtime_profile.go`). Arguments come as `<command> <fixed_args> <Multica's protocol arguments> <the agent's user arguments>`, and `fixed_args` is set through the UI, REST, or `multica runtime profile create` and `update` with `--fixed-args '<JSON array>'` |
| Agent names | source v0.14.0, dev v0.14.0, source v0.15.0 | code, run | An agent belongs to a workspace and is bound to one runtime, and its name is unique within the workspace (`agent_workspace_name_unique`). A run's comments and inbox items show that agent's name as the author |
| Promised environment variables | source v0.13.0+51, local v0.13.0, source v0.15.0 | docs, run, code | Only five, `MULTICA_TOKEN`, `MULTICA_TASK_ID`, `MULTICA_AGENT_ID`, `MULTICA_WORKSPACE_ID` and `MULTICA_SERVER_URL`, are the "integration contract"; the other `MULTICA_` variables are documented as subject to change. A custom runtime's command gets `MULTICA_TOKEN` directly as an environment variable, and an agent's user environment variables cannot override `MULTICA_` variables |
| The environment of probes | source v0.13.0+51, source v0.15.0 | code | The calls the daemon makes for `<command> --version` and the model check get the daemon's environment, not the run's variables (`withProbeDirectory`) |
| `multica` inside a run | local v0.13.0, source v0.14.0, source v0.15.0 | run, code | The daemon puts its CLI's folder first on the run's PATH and sets `MULTICA_CLI_PATH` (`daemon/task_cli.go`). That `multica` reads issues and writes comments with `MULTICA_TOKEN` even when it cannot read `~/.multica` |
| The workdir | local v0.13.0, source v0.15.0 | run, code | A run's folder is `workdir` under `<workspaces root>/<workspace>/<issue>/`, holding the `CLAUDE.md` brief and `.claude/` |
| Where built-in skills load | source v0.14.0, dev v0.14.0, source v0.15.0 | code, run | Built-in skills load only into runs. `multica skill list` does not list them, and no command installs them into a person's agent CLI |

Not checked:

- An agent in a wrapper run authenticating to an HTTPS forge through the `gh` credential helper inside the
  sandbox, and pushing. Only pushes to an unauthenticated local HTTP remote were checked.
- A wrapper run on Linux.

### How the daemon runs an agent CLI

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| When a `claude`-family command finishes | source v0.13.0+51, local v0.13.0, source v0.15.0 | code, run | The prompt arrives as one JSON line on stdin, and the run is complete only when the command writes a `{"type":"result","is_error":false,…}` line to stdout and exits 0. The version probe is `<command> --version`, which must answer within 10 seconds |
| A command that fails | local v0.13.0, source v0.13.0+51, source v0.15.0 | run, code | When the command exits with failure, the run becomes `failed` and Multica posts a failure comment on the issue holding the last 2048 bytes of the command's stderr (`withAgentStderr`) |
| When a turn ends | source v0.14.0, source v0.15.0 | code | The daemon keeps no custom runtime profile's command alive and starts it anew for each run (`selectTaskWarmPool`). When a turn ends it closes standard input, sends SIGTERM to the process group 1.5 seconds later and SIGKILL after a grace period (`claudeProcess.Close`), so nothing a wrapper does after its agent CLI ends is guaranteed time to finish |
| Codex's command and arguments | source v0.13.0+51, source v0.15.0 | code | The daemon starts the command as `<fixed arguments> app-server --listen stdio:// <MULTICA_CODEX_ARGS> <the agent's custom_args>`, adding `--enable fast_mode` when the service tier is priority (`buildCodexArgs`). Of two `-c` for one key, the later wins |
| A `CODEX_HOME` per run | source v0.13.0+51, source v0.15.0 | code | The daemon gives each run its own `CODEX_HOME`, copies `~/.codex/config.toml` into it, and sets `sandbox_mode` to `danger-full-access` in a managed block at its top (`execenv/codex_sandbox.go`). `auth.json` is a link to the one in `~/.codex` |
| A Codex thread's `cwd` | source v0.13.0+51, source v0.15.0 | code | `thread/start` and `thread/resume` send the run's workdir as `cwd`, and leave `approvalPolicy` and `sandbox` empty |
| A Codex run's instructions | source v0.13.0+51, source v0.15.0 | code | The daemon writes a Codex run's instructions to `{workdir}/AGENTS.md` (`execenv/runtime_config.go`) |
| Codex's approval requests | source v0.13.0+51, source v0.15.0 | code | The daemon accepts every command, file change and MCP elicitation request, and answers `item/permissions/requestApproval` by granting the requested `network` and `fileSystem` for that turn (`pkg/agent/codex.go`) |
| Codex's version probe | source v0.13.0+51, source v0.15.0 | code | Registering a runtime profile runs `<command> --version` within 10 seconds and reads the first `x.y.z`, and reads the model list with `debug models`. When a turn times out during a run, `--version` runs again with the run's environment variables still set |

### Run lists and concurrent runs

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| An issue's runs | source v0.14.0, source v0.15.0 | code | `issue runs <issue>` gives each run's status (queued, running, completed, failed, cancelled and others), times and `failure_reason` |
| An agent's runs | local v0.13.0, source v0.15.0 | run, code | `multica agent tasks` gives each run's `issue_id`, and `trigger_comment_id` for a run a comment started |
| Runs after reassignment | source v0.14.1, dev v0.14.1, source v0.15.0 | code, run | Reassigning an issue does not cancel the previous assignee's run, which goes on alongside the new assignee's (`UpdateIssue`, `BatchUpdateIssues`). `stop_previous_assignee_runs`, which stops the previous assignee's runs, is used only when a status move hands the issue to a stage of the project's workflow |
| Runs of a squad's issue | source v0.14.1, dev v0.14.1, source v0.15.0 | code, run | An issue assigned to a squad runs its leader; members the leader mentions on that issue also run on it, and the runs of the members one comment mentions go alongside each other (`issue_trigger.go`). When a member's run fails, the leader runs again |
| The squad leader's role | source v0.14.1, source v0.15.0 | code | The squad operating protocol the server attaches to every leader run tells the leader to hand work to members by @mentioning them on the same issue and to write no code itself (`squad_briefing.go`). The daemon does not tie a leader's run to the user's repository working tree |
| A squad's members | source v0.14.1, dev v0.14.1, source v0.15.0 | code, run | The leader is `leader_id` in `multica squad get <squad>`, and `multica squad member list <squad> --output json` gives each member's `member_type` (`agent`, `member`), `member_id` and `role`. The leader is listed too, with role `leader`, and a run token reads both |
| Runs when an issue is cancelled | source v0.14.1, source v0.15.0 | code | Changing the status to cancelled cancels neither running nor waiting runs (`UpdateIssue`, `BatchUpdateIssues`); only deleting the issue cancels them |

### Steering a run in progress

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| The web comment box | source v0.14.0, source v0.15.0 | code | A comment posted while an agent runs goes, for each receiving agent, one of four ways: into the running turn, to a new run after the turn ends, stopping the turn and starting anew, or to no agent. The default is into the turn. A comment with files attached goes into the turn with links to them; an edited comment cannot |
| Turns that can take a comment | source v0.14.0, source v0.15.0 | code | The server says so per run with `can_supplement`. The agent CLI and version the daemon reported on starting the run must accept extra messages (Claude Code 2.1.110, Codex 0.100.0 or later), and the commenter must be able to invoke that agent |
| The steering CLI | source v0.14.0, source v0.15.0 | code | `--steer <run>` and `--steer-active` of `multica issue comment add` put a comment into the running turn. `multica issue cancel-task` cancels a running or waiting run |
| The way into Claude Code | source v0.14.0, source v0.15.0 | code | The daemon registers `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure` and `Stop` hooks through stream-json's `initialize` control request, and carries the comment in the next hook response, which reaches the model at the next tool boundary. Steering adds no argument to the ones the daemon passes Claude Code |
| The way into Codex | source v0.14.0, source v0.15.0 | code | The daemon sends app-server `turn/steer` (`threadId`, `expectedTurnId`, `input`) to add input to the running turn |
| Steering a turn through a wrapper | dev v0.14.0, Claude Code 2.1.336, source v0.15.0 | run, code | A comment posted with `--steer-active` during a turn running a shell command through `coflight-claude` reaches the agent in the same run, at the next tool boundary after that command ends |

Not checked:

- Steering through `coflight-codex`.

### Usage and limits

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Usage records | source v0.13.0+51, source v0.14.0, source v0.15.0 | code | When the daemon reports a run's provider, model and tokens, the server stores them in `task_usage`, and `multica issue usage <issue>` and the web's issue and workspace pages show the totals. Cost (`cost_usd_ticks`) is stored only when the provider reports it; a run without it counts as `uncosted` |
| Subagents' usage | source v0.14.0, source v0.15.0 | code | A Claude run counts the subagents' share through the last result's `modelUsage`. A Codex run reads only the notifications of the thread it tracks |
| Multica's limits | source v0.13.0+51, source v0.15.0 | code | There is a run time limit (`TimeoutMs`) and a quota on the number of autopilot runs; no cost or token limit was found |

Not checked:

- Whether a Codex run's usage leaves out its subagent threads' tokens, as reading only the tracked thread's
  notifications suggests.

### Repositories and pull requests

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Telling repositories apart | source v0.14.0, source v0.15.0 | code | The daemon's `repoIdentity` and the web's `repositoryIdentity` judge two repositories the same by `host/path`, after dropping the scheme, the user name, the default port (http 80, https 443, ssh 22, git 9418) and a trailing `.git` on the path, and lowercasing only the host. The scp form (`git@host:path`) gives the same value, and an address they cannot parse matches only an identical string |
| A pinned ref | source v0.13.0+51, dev v0.14.0, source v0.15.0 | code, run | Pinning with `multica project resource add --url <address> --ref <ref>` puts `ref` beside `url` in the `github_repo` resource's `resource_ref`. A pinned ref may be any branch, tag or commit git resolves; neither the server nor the daemon tells them apart |
| Repository checkouts | local v0.13.0, source v0.13.0+51, source v0.15.0 | run, code | `multica repo checkout` makes a git worktree at `<repository name>/` under the workdir from the daemon's bare cache (`<workspaces root>/.repos/<workspace>/`), so `.git` is a file pointing into the cache, and `refs/remotes/origin/HEAD` exists. The branch is `agent/<agent>/<task key>` |
| Isolated checkouts | source v0.14.0, v0.14.3, source main (2026-12-11), source v0.15.0 | code, docs | `multica repo checkout` reads `MULTICA_REPO_CHECKOUT_MODE` and sends it to the daemon as `checkout_mode` (`cmd_repo.go`). With `isolated`, the daemon makes, instead of a worktree of the cache, a clone with `.git` inside the checkout and origin set to the real remote (`createIsolatedCheckoutContext`). The daemon sets the variable only for Codex runs on Linux and Windows, and the docs call it "Informational" and say it "cannot be configured by hand". A checkout once made this way keeps its shape on later requests without the variable (`isIsolatedCheckoutContext`) |
| Git in the daemon's checkouts | source main (2026-12-10), source v0.15.0 | code | The daemon runs git without turning hooks off (`gitEnv` adds only `safe.directory`) |
| The next run on the same issue | dev v0.14.1, source v0.15.0 | run, code | Each run gets its workdir made anew, but the same agent's runs reuse the checkout made earlier on that issue until the daemon reclaims it, which it does only to a clean one: one with no commits of its own after 24 hours idle (`MULTICA_GC_UNCHANGED_CHECKOUT_TTL`), one merged into the remote's default branch, or, once the daemon's checkouts pass `MULTICA_GC_MAX_BYTES`, one pushed |
| An existing checkout | source v0.14.1, source main (2026-12-10), source v0.15.0 | code | `multica repo checkout` leaves the checkout in the workdir as it is when it is on this run's branch or holds uncommitted changes, untracked files, or commits on no remote-tracking ref (`keepReason`, `updateExistingCheckoutContext`). Otherwise it empties it with `reset --hard` and `clean -fd` and makes a new branch from the default branch, so commits an earlier run pushed are not on the new branch |
| Another agent's checkout of the same issue | source v0.14.1, dev v0.14.1, source v0.15.0 | code, run | While one agent's run on an issue is going, the daemon takes no next run of that agent on it, but another agent's run goes alongside (`ClaimAgentTask`). Each agent makes a checkout in its own workdir, all worktrees of one bare cache, so a branch one worktree has checked out cannot be checked out by another |
| The key that links a pull request to an issue | source v0.13.0+51, source v0.15.0 | code | A pull request is linked when its title or branch name holds an issue key; in the body only a key right after a closing word, such as `Closes APP-12`, links; commit messages are not read. Keys are found with `(?i)\b([a-z][a-z0-9]{0,9})-(\d+)\b`, so `coflight/APP-12` links to `APP-12` (`handler/github.go`) |
| What linking a pull request needs | dev v0.14.0, source v0.14.1, source v0.15.0 | code, run | Multica links to an issue only pull requests it received and mirrored through an integration. GitHub needs a GitHub App connected to the workspace and a webhook secret; GitLab, Forgejo and Gitea need a token connection and `MULTICA_VCS_INTEGRATION_ENABLED`. A pull request not mirrored cannot be linked with `multica issue pull-requests link` either (404). Linked pull requests are read only with `issue pull-requests <issue>`, not in the issue JSON; a link or unlink made with `multica issue pull-requests link` or `unlink` leaves a `pr_linked` or `pr_unlinked` activity in the timeline, and one the integration makes leaves none |
| The status a pull request changes | source v0.13.0+51, dev v0.14.1, source v0.15.0 | code, run | Opening, drafting, marking ready for review and closing without merge change no status. When all linked pull requests are merged, the issue moves to the status the workspace set (Done by default), as `actor_type` `system` with `source: pr_automation`. `--pr-auto-complete off` turns this off per issue, and turns it off at creation when given to `issue create` |

Not checked:

- In a workspace with the GitHub App connected, a pull request being linked to an issue, and the issue's
  status changing when a linked pull request merges. Both were read in the code only.
- A run's checkout coming from a blobless partial clone (`MULTICA_REPO_PARTIAL_CLONE`, on by default), so
  that a git command in the sandbox that needs a file's content not yet fetched fetches it from origin.
  Read in the code only.

### Docs and rendering

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Doc revisions | source v0.13.0+51, source v0.14.0, source v0.15.0 | code | Every write of a doc leaves a revision |
| Doc writes | source v0.13.0+51, source v0.14.0, source v0.15.0 | code | Members and run tokens both write docs, and a run token's write is recorded as the agent. A write makes no notification, and no field links a doc to a project |
| Doc write conflicts | source v0.13.0+51, source v0.14.0, source v0.15.0 | code | When the `--base-revision` sent with an edit is older than the current one, the live editing service merges the two edits and refuses only when the same paragraph changed (`doc_merge_conflict`). Without that service, any different revision is refused |
| Doc length | source v0.15.0 | code | A doc holds up to 65,536 code points (`DocContentMaxChars`): a longer write is refused (`field_too_long`), and a doc stored longer before is kept and edited without live co-editing |
| Who reads docs | source v0.13.0+51, source v0.14.0, source v0.15.0 | code | Members read the workspace's docs and their own private ones, and a private doc answers 404 to anyone else. `doc create` without `--visibility` makes a private doc in a run that a private chat or doc discussion started, and a workspace one elsewhere. Guests read none (`middleware/guest.go`) |
| Deleting docs | source v0.13.0+51, source v0.14.0, dev v0.14.0, source v0.15.0 | code, run | A doc and its revision history are deleted only by a person signed in through a browser; the CLI's personal access token and a run token are refused even for their own doc (403 with a CLI sign-in). Those who may delete are the creator, the owner of the creating agent, and the workspace's owners and admins (`requireDocDeletion`); a private doc only by its owner |
| Markdown written to a doc | source v0.13.0+51, source v0.14.0, dev v0.14.0, source v0.15.0 | code, run | Markdown written with `doc update`, tables, issue links and a trailing code block included, comes back unchanged from `doc get`, and the web draws tables and Mermaid. Editing and saving in the web editor raises the revision and realigns table column widths, but cell text, issue links (`mention://issue/…`) and the trailing code block stay |
| Comments edited in the web editor | local v0.13.0, source v0.13.0+51, source v0.15.0 | run, code | The server stores a comment as given. When a person edits and saves a comment in the web editor, HTML comments, `[//]: # (…)` and link reference definitions are removed, but a code block keeps its info string and content |
| Comment rendering | local v0.13.0, source v0.14.0, dev v0.14.0, source v0.15.0 | code, run | The web and desktop apps draw GFM tables, folded `<details>`, block quotes with bold lead-ins and `diff` code blocks, and show issue links (`mention://issue/…`) as issue chips. The mobile app shows Mermaid, HTML blocks and math as code, and strips only the `<details>` and `<summary>` tags, showing the text inside as is (`stripHtml` in `apps/mobile/lib/markdown/preprocess.ts`) |
| Addresses in angle brackets | source v0.14.0, dev v0.14.0, source v0.15.0 | code, run | The web and desktop link preprocessing (`preprocessLinks`) takes only `[text](address)` as a link; of a CommonMark autolink `<address>` it wraps only the address inside, leaving the angle brackets as text. Finding a link's extent, it skips brackets and parentheses escaped with a backslash. The mobile app draws with md4c, without this preprocessing |
| Issue descriptions on the web | dev v0.14.1, source v0.15.0 | run, code | Two `~` in one paragraph of a description strike through what lies between (`<s>`), breaking code spans there too. The same text posted as a comment shows the `~` as written |

Not checked:

- The mobile app's screens. Its body renderer (md4c) cannot be reproduced in a browser.

### CLI

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| The CLI's request time limit | source v0.14.0, source v0.15.0 | code | The `multica` CLI cuts off and fails each HTTP request after 30 seconds; `MULTICA_HTTP_TIMEOUT` changes the value (`internal/cli/client.go`). A command that sends several requests times each separately |
| The CLI's exit status | dev v0.14.0, source v0.14.0, source v0.15.0 | run, code | `multica` sets its exit status by kind of error (`ExitCodeFor`): network 2, authentication 3, not found (404) 4, validation 5, anything else 1. Reading a deleted comment's thread with `--thread` gives the comment with `deleted_at` while replies remain, and otherwise exits 4 |
| Empty descriptions | dev v0.14.1, source v0.14.1, source v0.15.0 | run, code | `issue create` and `issue update` fail without sending a request when the text given through `--description-stdin` or `--description-file` is empty apart from one trailing newline. `--description ""` reads as no description given, so the CLI cannot clear a description |

### Plugins

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Turning plugins on | local v0.13.0, source v0.13.0+51, source v0.15.0 | run, code | The server needs `FF_PLUGINS_V1`, `MULTICA_PLUGIN_SECRET_KEY` and `MULTICA_PLUGIN_SURFACE_ORIGIN` before plugins can be uploaded and installed. A person who is an owner or admin uploads a plugin as a zip on the settings page; no CLI command uploads one |
| What a panel can call | source v0.13.0+51, source v0.15.0 | code | The bridge allows only `/context`, `/issues/{id}`, `/issues/{id}/comments`, `/storage/...` and `/hooks/{key}` (`ALLOWED_PATHS` in `surface-bridge.ts`); nothing gives the timeline or attachment bytes. The panel's CSP `img-src` allows only `data:` and `blob:` |

## Agent CLIs

### Loading the harness of a repository

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Claude Code started in a parent folder | Claude Code 2.1.332 | run | Started in the repository's parent folder, Claude Code loads the repository's `CLAUDE.md` after the agent reads a file of the repository, and a rule with `paths:` after it reads a file on that path. The repository's skills do not load and its hooks do not run |
| Claude Code started at the repository root | Claude Code 2.1.332 | run | The repository's `CLAUDE.md`, rules, skills and hooks all load, and so does the parent folder's `CLAUDE.md`. The parent folder's `.claude/skills` loads when `--add-dir <parent folder>` comes early among the arguments |
| Skills Multica registers | source v0.13.0+51 | docs | Multica registers no project skills, such as a repository's `.claude/skills/`. A `github_repo` run starts in the workdir, and the repository is checked out below it |
| Which `AGENTS.md` Codex reads | Codex 0.172.0 | run | Started at the repository root, Codex loads only the repository's `AGENTS.md`. With a marker file in the parent folder and `-c project_root_markers=["<marker>"]`, that folder's `AGENTS.md` loads too |
| A Codex thread's working folder | Codex 0.172.0 | run | The `cwd` given to app-server `thread/start` becomes the thread's working folder |
| How far trust reaches | Codex 0.173.0 | run | Trust covers only the trusted path. Trusting only a repository's parent folder leaves the repository's settings off |

### The Claude Code sandbox

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Writes the sandbox blocks | Claude Code 2.1.332 | run | With `sandbox.enabled` and `permissions.blockWritesOutsideWorkingDirectories` given through `--settings`, shell commands and the Write tool cannot write to the home directory, while `python3` and `curl` run. Without the sandbox, both bypass mode and `auto` mode write to home; the deny rules of the repository's settings apply in every case |
| Hiding given paths and variables | Claude Code 2.1.332 | run | `Read(<path>/**)` in `permissions.deny` refuses a shell command that reads that path at the permission stage, and `deny` in `sandbox.credentials.envVars` empties that variable inside commands. Keychain items stay readable, and a path given in `filesystem.allowWrite` is created if missing and written |
| What the sandbox confines | Claude Code 2.1.332 | run, docs | The sandbox confines only shell commands. File tools, MCP servers started through `--mcp-config` and hooks run outside it |
| Writes to a git directory inside the checkout | Claude Code 2.1.341 | run | In a clone with `.git` inside the checkout, with that `.git/config` and `.git/hooks` in `filesystem.denyWrite`, `git add`, `commit`, `push` and `fetch` work inside the sandbox, while writing git config, writing hooks, renaming `.git` and writing to home are blocked |
| `git init` | Claude Code 2.1.335 | run | Claude Code always blocks writes to git hooks, so `git init` inside the sandbox fails in the working folder |
| Credentials hidden by default | Claude Code 2.1.341 | run | Inside the sandbox, SSH, AWS, gcloud and GnuPG credentials are unreadable without any setting (the default of `sandbox.credentials`). A remote pushed to over SSH fails inside the sandbox |
| The temporary folder in the sandbox | Claude Code 2.1.335 | run, docs | `TMPDIR` inside the sandbox is the writable `/tmp/claude-<uid>`. macOS `mktemp` without a path prefers the system's per-user temporary folder (`/var/folders/…/T/`) to `TMPDIR`, and the sandbox blocks writes there, so `mktemp -d` without a path fails while `mktemp -d "$TMPDIR/<name>.XXXXXX"` works |
| HTTPS certificate verification | Claude Code 2.1.335, Go 1.27.4 | run, code | Go on macOS leaves certificate verification to the system trust service (`com.apple.trustd.agent`), which the sandbox blocks, so the `multica` CLI fails with `x509: OSStatus -26276` even against an HTTPS server with a public CA. `enableWeakerNetworkIsolation: true` fixes this by only adding a `mach-lookup` allowance for that service to the sandbox profile |
| What deny rules block | Claude Code 2.1.332 | docs | Deny rules block only the common invocations. `Bash(curl *)` does not block `/usr/bin/curl` or `sh -c` |
| Where `sandbox.credentials` applies from | Claude Code 2.1.332 | docs | `sandbox.credentials` in project settings does not apply; the same entry given through `--settings` does |
| `failIfUnavailable` | Claude Code 2.1.332 | docs | When it is on and the sandbox cannot start, Claude Code refuses to start rather than run without the sandbox |
| `network.allowLocalBinding` | Claude Code 2.1.332 | docs | On macOS it must be on for commands to reach the machine's localhost services. On Linux each command has its own localhost, so turning it on does not reach them |

Not checked:

- On Linux: glob support, reading a hidden path with the Read tool, and `sandbox.credentials.files` for a
  command that passes the permission stage.
- Whether both sandboxes block writing and reading a hidden path inside a writable path, such as
  `~/.config/gcloud` inside `~/.config`.

### The Codex sandbox

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Permission profiles | Codex 0.172.0 | run | In a profile set with `-c default_permissions="<name>"` and `permissions.<name>.extends=":workspace"`, a path set to `"none"` or `"deny"` in its `filesystem`, such as `~/.ssh`, is unreadable, and the working folder is writable. Keychain items stay readable |
| The repository's Claude Code deny rules | Codex 0.172.0 | run | They do not apply to Codex |
| Profiles and `sandbox_workspace_write` | Codex 0.172.0 | run | With a profile, `network_access` and `writable_roots` of `sandbox_workspace_write` do not apply. The network opens with `permissions.<name>.network={enabled=true}`, and writable paths with `"write"` in `filesystem` |
| The wrapper's git protection | Codex 0.172.0, 0.175.0 | run | In a profile, the `.git` of a clone inside the working folder is writable, so `git add`, `commit`, `push` and `fetch` work inside the sandbox. `.git/config`, `.git/hooks` and the agent CLI settings, set to `"read"` by absolute path in `filesystem`, cannot be written, and `.git` cannot be renamed |
| The sandbox's network | Codex 0.172.0 | run | With no setting, `curl` inside the sandbox fails. Turning on the profile's `network` makes name resolution and localhost connections work |
| Shell environment variables | Codex 0.172.0 | run | Variables listed in `-c shell_environment_policy.exclude=[…]` are empty inside commands |
| What wins over the daemon's settings | Codex 0.172.0 | run | An `exec` given every `-c` that sets the permission profile and the sandbox runs with that profile, not `danger-full-access`, even over a `config.toml` shaped like the daemon's |
| Certificates | Codex 0.173.0, `multica` CLI v0.14.0 | run | The `multica` CLI inside a permission profile with the network on verifies an HTTPS Multica server's certificate. Unlike in the Claude Code sandbox, the certificate trust service need not be opened separately |

### Browsers and nested agent CLIs in the sandbox

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Headless Chrome | dev v0.14.1, Claude Code 2.1.337, Codex 0.174.0 | run | In the wrapper's sandbox, `chrome-headless-shell`, even with `--no-sandbox`, cannot register the mach service it hands its child processes, and dies with `bootstrap_check_in org.chromium.Chromium.MachPortRendezvousServer.<pid>: Permission denied (1100)`. The same happens in a Codex rerun the reviewer allowed |
| Nested `codex exec` | Claude Code 2.1.337, Codex 0.174.0 | run | In the wrapper's sandbox it fails to start with `failed to initialize in-process app-server client: Operation not permitted`. With `~/.codex` opened for writing it still ends with 401, since `~/.codex/auth.json` is hidden |
| Nested `claude -p` | Claude Code 2.1.337, Codex 0.174.0 | run | In the wrapper's sandbox it answers even with `~/.claude/.credentials.json` and Claude Code's key variables hidden. Neither sandbox hides the keychain |

Not checked:

- Whether a nested `claude -p` answers through the sign-in kept in the keychain.

### Reruns outside the sandbox and the reviewer

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Where Codex's reviewer judges | Codex 0.174.0 | run | With `approval_policy = "on-request"` and `approvals_reviewer = "auto_review"` in the permission profile, reruns outside the sandbox and `apply_patch` outside the writable paths are judged by the reviewer inside Codex, and no approval request reaches the app-server client. The session has no tool that asks for permissions (`request_permissions`) |
| The guidance Codex's reviewer judges by | Codex 0.174.0 | code | The guidance in the binary trusts only the conversation's user and developer messages, `AGENTS.md` and answers to `request_user_input` as grounds for the user's approval. It allows low and medium risk whatever the approval, and refuses critical risk (leaking credentials, large destruction) |
| Claude Code's reruns outside the sandbox | Claude Code 2.1.337 | run | With `allowUnsandboxedCommands: true` and `--permission-mode auto`, a command the sandbox blocked runs outside it as a `dangerouslyDisableSandbox: true` rerun. A command that reads a hidden path is refused at the permission stage before it runs, even with the path split across variables |
| Reruns and the git directory | Codex 0.174.0 | run | A rerun the reviewer allowed writes to home and makes a commit in the checkout's git directory. Paths that are `"read"` in the profile (git's config and hooks, the agent CLI settings) are open to a rerun; paths that are `"none"` stay blocked in a rerun too |
| Reruns and project settings | Claude Code 2.1.332, 2.1.337 | run, docs, code | With `allowUnsandboxedCommands` `false` in `--settings`, the sandbox's write and network allowances in the repository's `.claude/settings.json` (`filesystem.allowWrite`, `excludedCommands`, `additionalDirectories`, `network.allowedDomains`) are ignored and only its deny entries apply. With `true`, those allowances apply too, so a home write the checkout's `filesystem.allowWrite` opened works inside the sandbox |
| Reruns in a Multica run | dev v0.14.1, Claude Code 2.1.337 | run | Claude Code started by the wrapper in `auto` mode, instead of the daemon's bypass mode, ran in a Multica run without refusals, and started headless Chrome, which the sandbox blocked, as a rerun outside the sandbox |

Not checked:

- How Claude Code started with `--permission-mode auto` behaves on an account or model that cannot use `auto`
  mode.
- Whether `sandbox.credentials` applies to Claude Code's reruns outside the sandbox.
- How the classifier judges when Claude Code tries to run, outside the sandbox, a program that reads its own
  sign-in (`kubectl`, `gcloud`).
- Whether Codex also blocks a rerun on a `"none"` path at the execution stage.

### Session ids in commands and hooks

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Variables Claude Code passes to shell commands | Claude Code 2.1.340 | run | A shell command's environment has `CLAUDECODE=1` and `CLAUDE_CODE_SESSION_ID`, the session's id |
| Variables Codex passes to shell commands | Codex 0.174.0 | run | A shell command's environment has `CODEX_SESSION_ID`, the session's id (the same value as `CODEX_THREAD_ID`), `CODEX_TOOL_CALL_ID` and `CODEX_VERSION` |
| Codex started from Claude Code's shell | Claude Code 2.1.340, Codex 0.174.0 | run | That Codex's shell commands inherit Claude Code's variables too, so both sessions' variables are present. The variables alone cannot tell which session is the inner one |
| Codex session file ids | Codex 0.174.0 | run | The session id a session file in `~/.codex/sessions` records is a UUIDv7. Its first 8 characters come from the start time, so sessions started within about a minute share them |
| The session Codex passes to hook commands | Codex 0.174.0 | run | A hook command's environment has no `CODEX_SESSION_ID`; the session id comes only in the hook's input (`session_id`) |
| Session ids and telemetry | Claude Code 2.1.336 | run | The `CLAUDE_CODE_SESSION_ID` an interactive Claude Code session passed to a child process equals the `session_id` in the request records that session exported over OpenTelemetry |
| git hooks run by a shell command | Claude Code 2.1.345, git 2.56.1 | run | The `post-commit`, `post-merge` and `post-rewrite` hooks of a `git commit`, `commit --amend` and `merge` run as a Claude Code shell command have `CLAUDECODE=1` and that session's `CLAUDE_CODE_SESSION_ID`, so a publish such a hook calls names the session |

Not checked:

- Whether the session's variables are in the environment of a command a person types with `!` in Claude
  Code, and of a command a Claude Code hook runs.
- Whether the git hooks of a commit a Codex shell command makes have Codex's variables.

### Budgets, hooks and telemetry

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| Claude Code's budget limit | Claude Code 2.1.332 | docs | `--max-budget-usd` works only with `--print` ("only works with --print"). The daemon starts Claude Code with `-p` |
| Codex's budget limits | Codex 0.172.0 | run | In `codex features list`, `rollout_budget` and `token_budget` are "under development" and off |
| Codex's hooks | Codex 0.173.0 | run | In `codex features list`, `hooks` is stable and on. The binary holds the SessionStart, UserPromptSubmit, PreToolUse, PostToolUse and Stop events, and `decision: block`, which holds a Stop back |
| Text a hook adds to the context | Claude Code 2.1.341, Codex 0.174.0 | run | Both CLIs add to the model's context the text of `{"hookSpecificOutput": {"hookEventName": …, "additionalContext": …}}` that a `SessionStart`, `UserPromptSubmit` or `PostToolUse` hook prints on stdout. A hook's input has `hook_event_name`, `session_id` and `cwd`, and the hook runs in that `cwd` |
| The size of hook context | Claude Code 2.1.341, Codex 0.174.0 | run | Claude Code moves text over 10,000 characters to a file and puts only its first 2 KB in front of the model. Codex cuts the middle out of text over 2,500 tokens, counted at 4 bytes a token (about 10,000 bytes) |
| Subagent hook events | Claude Code 2.1.341, Codex 0.175.0 | run, binary | `agent_id` in a hook's input is present only for events inside a subagent. The input of a Claude Code main session started with `--agent` had only `agent_type`, and the input of a Codex `exec` main session had neither. The hook input schema in the Codex binary has the same two fields and requires `agent_id` only in `SubagentStart` |
| Where Codex runs project hooks | Codex 0.175.0 | docs, run | Codex reads only a trusted project's `.codex/hooks.json`, and runs only the definitions trusted one by one in `/hooks`. `--dangerously-bypass-hook-trust` skips the trust record for that call. A `codex exec` given that flag ran project hooks in a trusted main checkout, and in a linked worktree ran none, whether the hook file was in the worktree or in the main checkout |
| Hooks in a run | Claude Code 2.1.341 | run | In Claude Code started with `-p`, a `UserPromptSubmit` hook given through `--settings` and a hook in the checkout's `.claude/settings.json` both run, and the `additionalContext` they print reaches the model |
| app-server hook trust | Codex 0.175.0 | run | A hook in `CODEX_HOME/hooks.json` runs only when `hooks.state` in `config.toml` records trust for that file's path. app-server runs no untrusted hook even with `--dangerously-bypass-hook-trust`, and does run it when the `config` of `thread/start` has `bypass_hook_trust: true`. An untrusted project's `.codex/hooks.json` runs in neither case |
| Hook time limits | Claude Code | docs | A hook that hits its limit is cancelled and its output discarded. The default limit of `UserPromptSubmit` is 30 seconds |
| Telemetry | Claude Code 2.1.336, Codex 0.173.0 | run | The Codex binary holds OpenTelemetry export (`[otel]`) and events such as `codex.api_request`; the Claude Code binary holds `CLAUDE_CODE_ENABLE_TELEMETRY`, `claude_code.token.usage` and `claude_code.cost.usage` |

Not checked:

- How `--max-budget-usd` counts under a subscription sign-in.
- Whether an interactive Codex session runs project hooks in a linked worktree.

## git

| Checked | Version | Method | Result |
| --- | --- | --- | --- |
| When git writes the index on a read | git 2.56.1 | run | When a file's content is unchanged but its times changed, `git status` and `git diff <commit>`, which compares the working tree with a commit, rewrite the index and take `index.lock`; `ls-files --others` does not. `GIT_OPTIONAL_LOCKS=0` stops only the write of `status`, and `diff` given a copy of the index through `GIT_INDEX_FILE` gives the same result without touching the checkout's index |

## Environments checked

- **source v0.14.0** and the like is the source of that tag in the Multica repository. A trailing `+N` is the
  Nth commit after the tag, and **source main** is the main branch as read on the date in parentheses.
- **dev v0.14.1** and the like is a Multica deployment the team runs, at the version its server had then.
  It was checked with a member's `multica` sign-in.
- **local v0.13.0** and the like is that version of Multica and the `multica` CLI, self-hosted on the
  checking machine.
- Agent CLIs, git and Go are named with their versions.
- The checking machine runs macOS. Nothing was checked on Linux.
