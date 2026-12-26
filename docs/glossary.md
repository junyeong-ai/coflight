# Glossary

One concept, one word. This file owns the words; `.claude/rules/naming.md` owns the form they take in
code. To name a new concept, add it here first.

Multica's words are used as Multica uses them, so a reader moves between Multica and Coflight without
translating. `run` is the one exception; its row says why.

The `Avoid` column lists words that name the same concept and must not appear in identifiers.
`cargo xtask check` refuses them, as `xtask/src/glossary.rs` says; prose is held by review.

## Platform

| 한국어 | English | In code | Meaning | Avoid |
|---|---|---|---|---|
| Multica | Multica | `multica` | The platform Coflight runs on. It owns issues, agents, runs, sign-in, notifications and the screens the team shares. | |
| 이슈 | issue | `issue` | Multica's unit of work: what people write, assign to an agent and move through statuses. | |
| 이슈 키 | issue key | `IssueKey` | What people read and type for an issue, such as `APP-12`: Multica's `identifier`. | |
| 이슈 번호 | issue number | `IssueNumber` | The number an issue's key ends with: Multica's `number`. | |
| 에이전트 | agent | `agent` | A Multica agent: what an issue is assigned to, with the runtime it runs on. Not the agent CLI. | |
| 스쿼드 | squad | `squad`, `SquadId` | A group of Multica agents with a leader. An issue assigned to a squad is taken by its leader. | |
| 에이전트 CLI | agent CLI | `agent_cli` | The coding agent command line a run starts or a person opens: Claude Code or Codex, as the runtime profile's protocol family (`claude`, `codex`) names it. | |
| 에이전트 세션 | agent session | `session`, `Sessions` | A session of an agent CLI, known by the id it gives its shell commands and its hooks. What Coflight posts names the ones it ran in. | |
| 멤버 | member | `member` | A person in a Multica workspace, and the `actor_type` Multica records for what a person does, with their user id (`UserId`) as the actor. The other actor types are `agent` and `system`. | |
| 상태 | status | `status` | The column an issue is in on Multica's board. A change of it is a timeline activity (`status_changed`) with its actor. | |
| 상태 카탈로그 | status catalog | `StatusCatalog` | A workspace's statuses, each with its category: unstarted, started, done or closed. The built-in ones are fixed; owners and admins add custom ones. `multica issue-status list` reads it. | |
| 차단 이슈 | blocker | `Blocker` | An issue another one waits on, set by hand (`--blocked-by`) or by an earlier stage among a parent's sub-issues. Multica starts no run of the waiting issue until its blockers are finished or dropped; the wait itself is the blocking relation (차단 관계). | |
| 기다리는 이슈 | dependent | `Dependent` | An issue that waits on another: the other end of a blocker. | |
| 타임라인 | timeline | `timeline` | An issue's history in Multica: its comments and activities, each with who did it (`actor_type`, `actor_id`) and when. `multica issue timeline` reads it. | |
| 라벨 | label | `label`, `LabelId` | A Multica label of a workspace's issues: a name, unique in the workspace, and a colour. Putting one on an issue or taking it off is recorded in its timeline. | |
| 문서 | doc | `Doc`, `DocId` | A Multica doc: a Markdown page of the workspace, not of a project, kept with its revisions. | |
| 공개 범위 | visibility | `Visibility` | Who can see a Multica project: the whole workspace (`workspace`) or only the members it is shared with (`private`). | |
| 데몬 | daemon | `daemon` | The Multica process on a machine that takes runs for the runtimes there and starts their commands. | worker |
| 데몬 소유자 | daemon owner | `owner` | The person whose machine and Multica sign-in a daemon runs on, and who owns the runtimes it registers. A run there uses that machine, its agent CLI subscriptions and its forge credentials. | |
| 런타임 프로필 | runtime profile | `runtime_profile` | Multica's registration of a command that daemons start for agents, in one protocol family. Coflight's wrappers are registered as custom runtime profiles. | |
| 실행 | run | `run`, `Run` | One execution of an agent on an issue. Multica calls it a task (`MULTICA_TASK_ID`); here it is a run, because "task" reads as the work itself, which is the issue. | task |
| 플러그인 브리지 | plugin bridge | | The API a Multica plugin's panel calls (`/api/plugin-bridge/v1`). It records what it is asked as a member even when asked with a run token, so nothing written through it counts as a person's act. | |
| repository | repository | `repo`, `Repository`, `RepositoryIdentity` | A git repository a project lists as a `github_repo` resource, with the ref the project pins, if any. Two URLs name one repository when Multica's rule makes them one, and a checkout's repository is its `origin`'s. | |
| 작업 폴더 | workdir | `workdir` | The folder a daemon prepares for each run: the agent CLI starts there and the repository is checked out inside it. The same agent's later runs on an issue reuse the checkout made there earlier until the daemon reclaims it, which it does only to a clean one. | |
| 실행 토큰 | run token | `run_token` | The `mat_` token Multica gives a run in `MULTICA_TOKEN`. Through the App API, Multica records what it writes as the run's agent. The sandbox leaves it to the agent. | |
| 앱 API | App API | | The HTTP API Multica's apps and the `multica` CLI call. Multica does not version it, so Coflight reaches it only through the `multica` CLI. | |

## Parts

| 한국어 | English | In code | Meaning | Avoid |
|---|---|---|---|---|
| Coflight | Coflight | `coflight` | What this repository builds: the `coflight` command, which a person, an agent session or a repository's tooling runs to show and coordinate the work in flight on Multica. | |
| 로컬 세션 | local session | | A Claude Code or Codex session a person opens at the root of their own checkout, where the repository's harness applies. Its `coflight` commands link its branch to an issue and write to Multica as that person. Where people work. | |
| 래퍼 | wrapper | `wrapper`, `coflight-claude`, `coflight-codex` | The command a custom runtime profile names, one per agent CLI. In a run it checks out the repository, prepares the sandbox and starts the agent CLI at the checkout's root; outside a run it is the agent CLI unchanged. | |
| 샌드박스 | sandbox | `sandbox` | The agent CLI's own sandbox, as the wrapper sets it for a run: its commands write only in the workdir, the temporary folder and the writable paths, never the checkout's git config or hooks, and read none of the hidden identities. A blocked command reruns outside it only when the reviewer allows. | |
| 리뷰어 | reviewer | | What judges a command the agent asks to rerun outside the sandbox in a run: Codex's automatic review, or Claude Code's auto mode classifier. The wrappers turn it on so that no such request reaches the daemon, which grants every one. | |
| repository 계약 | repository contract | `coflight.toml`, `RepoContract` | What a repository declares in `coflight.toml` for Coflight to follow: its language, the commands that print its scopes, roadmap and branch facts, who links a branch to its issue, and a run's setup commands and writable paths. It is read from the base branch's commits, so no branch widens it alone. | |
| 언어 | language | `language`, `Language` | The language Coflight writes in on the issues of a repository's work, English or Korean, as its contract at the head of the base branch declares it. A work in flight doc has one of its own, kept in the marker that ends it. | |
| base commit | base commit | `base_commit` | The commit on the base branch that HEAD's branch started from, where the repository contract is read. | |
| base branch | base branch | `base_branch`, `BaseBranch` | The branch an issue branch starts on and its pull request goes into: the branch the issue's project pins the repository to, or else the remote's default branch. | |
| 준비 명령 | setup command | `setup`, `SetupCommand` | A command the repository contract declares to prepare a fresh checkout, such as installing dependencies. The wrapper runs it outside the sandbox before the agent CLI starts. | |
| 쓰기 경로 | writable path | `WritablePath`, `[[writable]]` | A path outside the workdir and the temporary folder that the agent CLI's commands may write without the reviewer, such as a tool's cache, as the repository contract declares it. | |
| 가려 둔 신원 | hidden identities | `hidden` | The credentials the sandbox keeps the agent CLI from reading, such as the sign-ins of clouds, clusters and secret stores, the agent CLIs' own keys and the daemon owner's Multica sign-in. Forge credentials and the run token are not among them. | |
| 공개 계약 | public contract | `contract` | A format Coflight versions because something built apart from it reads or writes it, such as the repository contract, with a JSON Schema `coflight schema` prints. `schemas()` in `coflight-contract` lists them. | |
| 이슈 branch | issue branch | `issue_branch` | The branch an issue's work is on, which the issue records in `coflight.branch` with its repository when `coflight work start` or `coflight publish --issue` links it from a checkout on that branch. One branch holds one unfinished issue. | |
| 진행 중인 작업 | work in flight | `work_in_flight` | The unfinished issues of a workspace, with their assignees, statuses, blockers, snapshots and what they last recorded, gathered by `coflight work-in-flight` with what waits on a person first. Who works on what stays Multica's assignment. | |
| 스냅숏 | snapshot | `Snapshot`, `coflight publish` | The scopes an issue's branch changes, as a checkout last published them with `coflight publish` in the issue's metadata `coflight.snapshot`, with the agent sessions that last published it. It holds while the issue is unfinished. Nothing allows or refuses by it. | |
| 판정 | validation | `coflight validate` | What `coflight validate` does to a document a repository gives Coflight to read, such as what its roadmap command prints: judges it as Coflight does when it reads that format, writing nothing and reaching no Multica. | |
| 판정 결과 | validation report | `ValidationReport` | What `coflight validate --format json` prints for the repository's gate: whether Coflight takes the document, and each rule it breaks by a code that does not change, with the items it is broken in and JSON Pointers to where. A public contract. | |
| 게시 결과 | publish report | `PublishReport` | What `coflight publish --format json` prints for the repository's tooling: what the publish did in each worktree, and why. A public contract. | |
| 작업 동사 | work verb | `coflight work`, `Verb` | One of `coflight work start`, `review`, `wait`, `note`, `land` and `drop`, which a repository's tooling calls as the work on a branch moves on: it moves the issue the branch records to the verb's status and leaves at most one comment, not again for the same values while the issue stays there. | |
| 작업 결과 | work report | `WorkReport` | What `coflight work --format json` prints for the repository's tooling: what the call did to the issue the branch records, or why it wrote nothing. A public contract. | |
| 로드맵 항목 | roadmap item | `RoadmapItem`, `[roadmap]` | One piece of work a repository's roadmap plans, as the command its contract declares prints it under a key the repository keeps. `coflight roadmap` keeps an issue for each, which the work becomes or goes under. | |
| 영역 | area | `area` | The part of a roadmap an item belongs to, such as a product or a program, as the repository names it. Coflight shows it as a workspace label on the item's issue and its sub-issues, and sums up the work in flight by it. | |
| 정할 것 | decision | `decisions` | What a roadmap leaves people to decide before work on an item starts or goes on, and they can decide now. The work in flight asks for it first among what waits on a person, until the repository stops naming it. | |
| 기다리는 것 | awaited | `awaits` | What a roadmap says an item waits for before work on it starts or goes on, and who brings it: a release, another team's step. The repository stops naming it once it came; Coflight never judges whether it did. A wait an issue finishing ends is a blocker. | |
| 종료 이유 | reason | `reason` | The one line a roadmap gives with an item it says was done or dropped, such as the pull request that landed it, which Coflight puts in the note it leaves on closing the item's issue. | |
| 항목 이슈 | item issue | `item_issue` | The issue `coflight roadmap` keeps for a roadmap item, recording its key. Its title and description follow the roadmap until it records a branch, and it closes and reopens as the roadmap and its sub-issues say. | |
| 개요 | brief | `Brief`, `brief` | What a piece of work is for, in fields a repository gives and Coflight draws on its issue under headings: background, goal, non-goals, impact and acceptance criteria, each a list of one-line entries. A roadmap item and `coflight work start` take it. | |
| branch 사실 | branch facts | `BranchFacts`, `[branches]` | What a repository's branches command prints for each branch its unfinished issues record: that the work is under way, in review, waiting, landed or dropped, or that it cannot tell. `coflight branches` brings each branch's issue there as the work verbs would. A public contract. | |
| 범위 | scope | `Scope`, `[scopes]` | A name the repository's scopes command prints for the work a checkout holds, such as an API or a migration chain. The repository decides what one means. | |
| 예정 범위 | planned scopes | `PlannedScopes`, `--planned` | The scopes an issue's work plans to touch, declared on the issue before it changes them and kept in its metadata until declared again. Compared beside a snapshot's scopes and told apart from them. | |
| 범위 접두 | scope prefix | `ScopePrefix`, `prefixes` | A beginning a scope may have, as the repository contract at the base commit declares under `[scopes]`. A publish whose scopes command prints a scope with none of them writes nothing, so a branch cannot widen them alone. | |
| 범위 알림 | scope notice | `scope_notice`, `Notice` | The comment a publish puts on another unfinished issue, other than its parent or sub-issues, whose snapshot names scopes its issue's does, with when each issue first named each. It opens with `/note`, claims a scope for neither, and is one per pair, edited to say when they share none or share again. | |
| pull request | pull request | `pull_request` | The review request for an issue branch, which the repository's own tooling opens. `coflight work review` and `land` can name it on the issue; Coflight never opens or merges one. | pr |
| 새 댓글 | new comments | `new_comments` | The comments on a linked issue, on the item issue it goes under and in its questions' threads that a checkout has not read, other than Coflight's own reports and records. A read position per issue in the git common directory reads each once; `--hook` puts them in an agent session. | |
| 문의 | question | `Question`, `coflight ask` | A comment `coflight ask` puts on another issue for the issue the checkout's branch records, asking for answers in its thread. It is recorded on the asking issue, whose checkouts read the answers as new comments. | |
| 노트 | note | `coflight note` | A comment `coflight note` puts on another issue, such as an agreement changing its work. It opens with `/note`, so it starts no agent; that issue's checkouts read it as a new comment. It is recorded on the checkout's issue, if any. Not the work verb `note`, which comments on the branch's own issue. | |

