---
id: coflight-decision-coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository
title: Coflight centers on showing and coordinating the work in flight, and leaves commits to the repository
status: accepted
created: 2026-12-04
---

# Coflight centers on showing and coordinating the work in flight, and leaves commits to the repository

## Context

The maintainer decided this on 2026-12-04, 2026-12-06, 2026-12-10 and 2026-12-18.

**2026-12-04: what Coflight owns.** A repository where one person runs many agent sessions keeps planning, approval,
review and checks in its own harness, and most of Coflight overlapped that. Two things did not: the work in flight seen
beyond one clone, and a screen shared with people outside the session. Merge conflicts in such a repository come from
many records in one file, numbers a branch claims early, and branches changing the same code. Moving its roadmap to
Multica solves only the first. Replacing tuned engineering with a general tool loses the tuning, or makes Coflight
carry every repository's specifics.

- Options: "세 층 경계로 정리 (권장)", "로드맵·중복 영역까지 흡수", "관찰만 하고 결정은 미루기"
- Chosen: "세 층 경계로 정리 (권장)"

**2026-12-06: the center.** In use, only publishing, the work in flight and questions were called, and a commit
procedure of Coflight's own cannot keep a repository's per-decision commits and reviewed merges. The maintainer
centered Coflight on showing and coordinating.

**2026-12-10: unattended runs.** Asked whether to design them now or once a team adopts them, the maintainer chose
"지금 새로 설계해 넣는다", having said:

> 무인실행도 앞으로 지원해야하는데 당장의 상황과 경험만으로 너무 단정지어서 작업하지 않고 이런 방향도 검토해야돼

**2026-12-10: what Coflight builds.** Left to itself, each repository builds its own validator for the roadmap items
Coflight reads, which misses rules a schema cannot hold, and its own wrapper that puts board comments into an agent
session. The maintainer said:

> […] 다양한 저장소나 프로젝트 구성에 따라 유연하고 확장성 높은 구조인지 한번더 검토하자 그렇다고 또 너무 방어적으로 모두 각
> 저장소에 위임하지도 말고 […]

The specific decisions from that review are in
[roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts.md](roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts.md),
[coflight-enforces-its-rules-by-structure-and-adds-no-agent-cli-hook-that-blocks-work.md](coflight-enforces-its-rules-by-structure-and-adds-no-agent-cli-hook-that-blocks-work.md),
[coflight-is-a-standalone-project-that-harness-tools-integrate-with-one-way.md](coflight-is-a-standalone-project-that-harness-tools-integrate-with-one-way.md)
and
[coflight-names-the-agent-sessions-its-writes-ran-in-and-assigns-started-work-to-its-caller.md](coflight-names-the-agent-sessions-its-writes-ran-in-and-assigns-started-work-to-its-caller.md).

**2026-12-18: showing comes first.** The maintainer weighed where the next work goes. Where one person runs every
session, the sessions coordinate with each other directly, and what the board carries between them, scope notices,
questions and notes, is acted on by no one. What such a workspace needs is a board from which a person outside the
sessions reads what is under way and what waits on them to decide.

- Options: "보여 주기에 집중 (권장)", "12-20 측정까지 유지", "조율 기능 강화"
- Chosen: "보여 주기에 집중 (권장)"

## Decision

1. **The center is showing the work in flight, and coordinating it as far as that already goes.** It covers linking
   issues to branches, the statuses work verbs and branch facts move, publishing work before a push, scopes and scope
   notices, the work-in-flight doc, roadmap items, questions, notes and new comments, and their public contracts.
   Showing comes first: a person outside the sessions reads from the board what is under way, what waits on whom, and
   what waits on them to decide. Scope notices, questions, notes and new comments stay as they are, and conflicts
   between branches in flight are not predicted. The next work is chosen from within this, showing first.
2. **What crosses checkouts, people and repositories is Coflight's.** It needs a place everyone shares, so no
   repository can do it alone.
3. **A repository's engineering is the repository's.** That covers planning, approval, checks, merges, review, commit
   conventions, commits and pull requests. Coflight commits nothing, runs no checks and opens no pull request. It keeps
   no plans, approvals or evidence of its own. The repository says where its work stands, and Coflight moves the board
   to match.
4. **Where a record lives follows who must see it.**
   - Records that people outside the session, other teams or other repositories see and act on go in Multica:
     priorities, work waiting on a person or a team, dependencies across repositories.
   - Work records that agents read and that change with the code may stay in git. Coflight does not ask to move them.
   - A record both need, such as a roadmap in git, keeps git as its source, and Coflight shows it on the board.
5. **Consistency across repositories lives in what people see.** Every repository's work shows as the same shape of
   issue, comment and work in flight. How each repository works inside is not aligned.
6. **Coflight builds what every repository would build the same way.** Something with one right answer, which each
   adopting repository would otherwise rebuild and could get wrong, is Coflight's. What differs by repository comes
   through the commands its repository contract declares: where a roadmap lives and in what shape, how landing is
   known, where titles come from.
7. **Coflight ships as one command, `coflight`.** People, agent sessions and repository tooling call the same command.
   It reaches agent sessions through the shell and hooks. There is no MCP server.
8. **Unattended runs are in scope.** A run is a session with no person in it. It uses the same commands and hooks as a
   local session, plus preparation (checkout, issue branch, setup commands) and protection (sandbox, hidden
   identities). Multica's built-in runtime runs Codex with `danger-full-access` and accepts every approval request
   ([premises.md](../premises.md#how-the-daemon-runs-an-agent-cli)), so Coflight's wrappers add the protection
   ([agents-run-without-permission-prompts-inside-their-sandbox.md](agents-run-without-permission-prompts-inside-their-sandbox.md)).

## Consequences

- Coflight changes no repository's commit and review procedure. Work verbs or branch facts move the board.
- Conflicts from many records in one file go away when the record moves to Multica or each record gets its own file;
  decision 4 lets the repository choose. Conflicts over early-claimed numbers go away when the repository numbers at
  merge. Coflight can only announce a claimed number through a scope.
- A request to replace a repository's records or engineering with Coflight is declined. Such a repository needs a
  contract command that links its records.
- No Coflight tool list sits in an agent session's context. Sessions call commands through the shell, and a hook brings
  in new comments.
- A `coflight` command called inside a Multica run writes as the run's agent. Preparation and protection apply only to
  agents whose runtime profile is a Coflight wrapper.

## Alternatives

| Alternative | Why not |
|---|---|
| Keep the full scope and wait for adoption | Unused code keeps following Claude Code, Codex and Multica versions, and the next work splits between used and unused parts |
| Coflight commits and opens pull requests | A repository keeps per-decision commits and reviewed merges with its own tools, which a procedure of Coflight's could not |
| Absorb the roadmap and the overlapping engineering into Coflight and Multica | Coflight would rebuild path-based context selection, per-criterion approval and items that close with a merge; it would clash with each repository's check timing; every session would reach Multica to read a plan |
| Leave everything but the strictly shared to each repository | Each rebuilds the same validator and comment wrapper, and each gets it wrong in its own way |
| Also ship an MCP server | Both agent CLIs call shell commands, and tooling and people use the same command. A server must be registered per session, its tool list always takes context, and the same work keeps two surfaces |
| Design unattended runs once a team adopts them | Less work now, but the maintainer chose to design them now as something Coflight will support |
| Observe and decide later | Without a boundary, every request repeats the same weighing |
| Grow coordination: predict conflicts between branches in flight, or widen scope notices | Where one person's sessions coordinate directly, one more signal on the board goes unused like the others; it is weighed once others work on the board |

## What would reopen it

- A repository wants Coflight to make its commits and pull requests.
- Coflight must run where an agent cannot call shell commands. Then an MCP server is weighed again.
- People other than the one who runs the sessions work on the board, or a scope notice, question or new comment
  changes what someone does. Then growing coordination, conflict prediction included, is weighed again.
- The shared work goes unused in adopting repositories, or a repository's records and Coflight's drift apart so a
  person must reconcile them.
- A new repository builds its own wrapper or validator again because what Coflight builds falls short.
