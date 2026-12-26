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
| Multica | Multica | `multica` | The platform Coflight runs on: issues, agents, runs, sign-in, notifications and the screens the team shares. | |
| 이슈 | issue | `issue` | Multica's unit of work, which people write, assign and move through statuses. | |
| 이슈 키 | issue key | `IssueKey` | What people read and type for an issue, such as `APP-12`: Multica's `identifier`. | |
| 이슈 번호 | issue number | `IssueNumber` | The number an issue's key ends with: Multica's `number`. | |
| 에이전트 | agent | `agent` | A Multica agent: what an issue is assigned to, with the runtime it runs on. Not the agent CLI. | |
| 스쿼드 | squad | `squad`, `SquadId` | A group of Multica agents with a leader, who takes the issues assigned to it. | |
| 에이전트 CLI | agent CLI | `agent_cli` | The coding agent command line a run starts or a person opens: Claude Code or Codex. | |
| 에이전트 세션 | agent session | `session`, `Sessions` | A session of an agent CLI, known by the id it gives its shell commands and its hooks. | |
| 멤버 | member | `member` | A person in a Multica workspace, and the `actor_type` of what a person does. The other actor types are `agent` and `system`. | |
| 상태 | status | `status` | The column an issue is in on Multica's board. | |
| 상태 카탈로그 | status catalog | `StatusCatalog` | A workspace's statuses, built-in and custom, each with its category: unstarted, started, done or closed. | |
| 차단 이슈 | blocker | `Blocker` | An issue another one waits on, set by hand or by an earlier stage among a parent's sub-issues. The wait itself is the blocking relation (차단 관계). | |
| 기다리는 이슈 | dependent | `Dependent` | An issue that waits on another: the other end of a blocker. | |
| 타임라인 | timeline | `timeline` | An issue's history in Multica: its comments and activities, each with who did it and when. | |
| 라벨 | label | `label`, `LabelId` | A Multica label of a workspace's issues: a name, unique in the workspace, and a colour. | |
| 문서 | doc | `Doc`, `DocId` | A Multica doc: a Markdown page of the workspace, not of a project, kept with its revisions. | |
| 공개 범위 | visibility | `Visibility` | Who can see a Multica project: the whole workspace (`workspace`) or only the members it is shared with (`private`). | |
| 데몬 | daemon | `daemon` | The Multica process on a machine that takes runs for the runtimes there and starts their commands. | worker |
| 데몬 소유자 | daemon owner | `owner` | The person whose machine and Multica sign-in a daemon runs on, and so whose agent CLI subscriptions and forge credentials its runs use. | |
| 런타임 프로필 | runtime profile | | Multica's registration of a command that daemons start for agents, in one protocol family, `claude` or `codex`. A custom one names a wrapper. | |
| 실행 | run | `run`, `Run` | One execution of an agent on an issue. Multica calls it a task (`MULTICA_TASK_ID`); here it is a run, because "task" reads as the work itself, which is the issue. | task |
| repository | repository | `repo`, `Repository`, `RepositoryIdentity` | A git repository a project lists as a `github_repo` resource. Two URLs name one repository when Multica's rule makes them one, and a checkout's repository is its `origin`'s. | |
| 작업 폴더 | workdir | `workdir` | The folder a daemon prepares for a run, where the agent CLI starts and the repository is checked out. | |
| 실행 토큰 | run token | `MULTICA_TOKEN` | The `mat_` token Multica gives a run. What is written with it is recorded as the run's agent. | |
| 앱 API | App API | | The HTTP API Multica's apps and the `multica` CLI call. Multica does not version it, so Coflight reaches it only through the CLI. | |

## Parts

| 한국어 | English | In code | Meaning | Avoid |
|---|---|---|---|---|
| Coflight | Coflight | `coflight` | What this repository builds: the `coflight` command and the wrappers. | |
| 로컬 세션 | local session | | A Claude Code or Codex session a person opens at the root of their own checkout, as opposed to a run. | |
| 래퍼 | wrapper | `wrapper`, `coflight-claude`, `coflight-codex` | The command a custom runtime profile names, one per agent CLI, which prepares and confines a run before its agent CLI starts. | |
| 샌드박스 | sandbox | `sandbox` | The agent CLI's own sandbox, as the wrapper sets it for a run. | |
| 리뷰어 | reviewer | | What judges a command the agent asks to rerun outside the sandbox in a run: Codex's automatic review, or Claude Code's auto mode classifier. | |
| repository 계약 | repository contract | `coflight.toml`, `RepoContract` | What a repository declares in `coflight.toml` for Coflight to follow, read from commits of the base branch. | |
| 언어 | language | `language`, `Language` | The language Coflight writes in on Multica, English or Korean: the repository contract's on issues, and a work in flight doc's own in the doc. | |
| base commit | base commit | `base_commit` | The commit on the base branch that a branch started from. | |
| base branch | base branch | `base_branch`, `BaseBranch` | The branch an issue branch starts on and its pull request goes into: the branch the issue's project pins the repository to, or else the remote's default branch. | |
| 준비 명령 | setup command | `setup`, `SetupCommand` | A command the repository contract declares to prepare a run's fresh checkout, such as installing dependencies. | |
| 쓰기 경로 | writable path | `WritablePath`, `[[writable]]` | A path outside the workdir and the temporary folder that a run's commands may write without the reviewer, as the repository contract declares it. | |
| 가려 둔 신원 | hidden identities | `hidden` | The credentials the sandbox keeps a run from reading, such as the sign-ins of clouds and secret stores and the daemon owner's Multica sign-in. Forge credentials and the run token are not among them. | |
| 공개 계약 | public contract | `contract` | A format Coflight versions because something built apart from it reads or writes it. `schemas()` in `coflight-contract` lists them. | |
| 이슈 branch | issue branch | `issue_branch` | The branch an issue's work is on, as the issue records it with its repository. One branch holds one unfinished issue. | |
| 진행 중인 작업 | work in flight | `work_in_flight` | The unfinished issues of a workspace, with who has them, what they wait on and what they change. Who works on what stays Multica's assignment. | |
| 스냅숏 | snapshot | `Snapshot`, `coflight publish` | What an issue's branch changes, as a checkout last published it to the issue: its scopes, and the agent sessions that published them. It holds while the issue is unfinished. | |
| 판정 | validation | `coflight validate` | Judging a document a repository gives Coflight to read, such as what its roadmap command prints, as Coflight does when it reads that format. | |
| 판정 결과 | validation report | `ValidationReport` | What `coflight validate --format json` prints for the repository's gate. | |
| 게시 결과 | publish report | `PublishReport` | What `coflight publish --format json` prints for the repository's tooling. | |
| 작업 동사 | work verb | `coflight work`, `Verb` | One of `coflight work start`, `review`, `wait`, `note`, `land` and `drop`, which a repository's tooling calls as the work on a branch moves on. | |
| 작업 결과 | work report | `WorkReport` | What `coflight work --format json` prints for the repository's tooling. | |
| 로드맵 항목 | roadmap item | `RoadmapItem`, `[roadmap]` | One piece of work a repository's roadmap plans, under a key the repository keeps. | |
| 영역 | area | `area` | The part of a roadmap an item belongs to, such as a product or a program, as the repository names it. The board shows it as a label. | |
| 정할 것 | decision | `decisions` | What a roadmap leaves people to decide, and they can decide now, before work on an item starts or goes on. | |
| 기다리는 것 | awaited | `awaits` | What a roadmap says an item waits for, and who brings it: a release, another team's step. A wait that an issue finishing ends is a blocker. | |
| 종료 이유 | reason | `reason` | The one line a roadmap gives for why an item was done or dropped, such as the pull request that landed it. | |
| 항목 이슈 | item issue | | The issue `coflight roadmap` keeps for a roadmap item, which the work becomes or goes under. | |
| 개요 | brief | `Brief`, `brief` | What a piece of work is for, in the fields a repository gives and Coflight draws on the issue: background, goal, non-goals, impact and acceptance criteria. | |
| branch 사실 | branch facts | `BranchFacts`, `[branches]` | Where the work on each branch stands, as a repository's branches command prints it: under way, in review, waiting, landed, dropped or unknown. | |
| 범위 | scope | `Scope`, `[scopes]` | A name the repository's scopes command prints for the work a checkout holds, such as an API or a migration chain. The repository decides what one means. | |
| 예정 범위 | planned scopes | `PlannedScopes`, `--planned` | The scopes an issue's work plans to touch, declared on the issue before it changes them. | |
| 범위 접두 | scope prefix | `ScopePrefix`, `prefixes` | A beginning the repository contract allows a scope to have. | |
| 범위 알림 | scope notice | `scope_notice`, `Notice` | The comment a publish puts on another unfinished issue whose scopes its own issue shares. A pair of issues keeps one. | |
| pull request | pull request | `pull_request` | The review request for an issue branch, which the repository's own tooling opens. | pr |
| 새 댓글 | new comments | `new_comments` | The comments on a checkout's issue, on the item issue it goes under and in its questions' threads that the checkout has not read, other than Coflight's own. | |
| 문의 | question | `Question`, `coflight ask` | A comment `coflight ask` puts on another issue for a checkout's issue, answered in its thread. | |
| 노트 | note | `coflight note` | A comment `coflight note` puts on another issue, such as an agreement that changes its work. Not the work verb `note`, which comments on the branch's own issue. | |

