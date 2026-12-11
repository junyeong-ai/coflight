---
id: coflight-decision-coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository
title: Coflight centers on showing and coordinating the work in flight, and leaves commits to the repository
status: accepted
created: 2026-12-04
---

# Coflight centers on showing and coordinating the work in flight, and leaves commits to the repository

## Context

The maintainer decided this on 2026-12-04, 2026-12-06 and 2026-12-10. Each time, the session first read the two
repositories trialling Coflight and the Multica board they used.

**2026-12-04: what Coflight owns.** In both repositories one person ran many agent sessions, and planning, approval,
review and checks lived in the repository's own harness. Most of Coflight overlapped that harness. Two things did not:
the work in flight seen beyond one clone, and a screen shared with people outside the session. Their merge conflicts
came from three sources: many records in one file (roadmaps, work plans), numbers a branch claimed early (contract
versions, migration numbers), and lanes changing the same code. The maintainer asked whether moving the roadmap to
Multica and replacing each repository's overlapping parts with Coflight would help. Moving the roadmap solves only the
first source. Replacing tuned engineering with a general tool loses the tuning, or makes Coflight carry every
repository's specifics.

- Question: "Coflight의 방향을 어떻게 정할까? 분석 결과: 충돌의 근본 원인은 '한 파일에 여러 기록'과 '브랜치 시점의 번호
  선점'이라 로드맵을 Multica로 옮겨도 일부만 풀리고, 저장소마다 실측으로 맞춘 엔지니어링 장치를 범용 도구로 바꾸면
  퇴보하거나 Coflight가 비대해진다."
- Options: "세 층 경계로 정리 (권장)", "로드맵·중복 영역까지 흡수", "관찰만 하고 결정은 미루기"
- Chosen: "세 층 경계로 정리 (권장)"

**2026-12-06: the center.** Of 97 issues in the trial workspace, 72 recorded a branch and a snapshot. Only publishing,
the work in flight and questions were used. The parts of Coflight that committed and the unattended runs were never
used in real work. One repository recorded that Coflight's commit procedure could not keep its per-decision commits
and reviewed merges.

- Question: "실사용 기록(dev 이슈 97개, 12-04~12-06)으로 보면 Coflight는 게시·작업 현황·문의 쪽만 쓰이고, 단계
  도구(커밋·push·보고·승인)와 무인 실행 래퍼는 실사용이 0이다. 두 소비 저장소는 결정 기록에 이유를 적고 이것들을
  보류했다. coflight-cli 코드 2.5만 줄 중 53%가 쓰이지 않는 쪽이다. Coflight의 다음 방향을 어떻게 할까?"
- Options: "보이기·조정에 집중, 단계 도구는 동결 (권장)", "지금 범위 유지, 채택을 기다림", "단계 도구·래퍼를 걷어냄"
- Chosen: "보이기·조정에 집중, 단계 도구는 동결 (권장)"

**2026-12-10: removal and unattended runs.** The workspace now held 643 issues and 1,061 comments: 770 from work verbs,
12 scope notices, 2 questions and 9 notes. The commit tools were still unused, and the MCP server was registered
nowhere. Asked when to remove the commit tools, the maintainer chose "지금 걷어낸다 (권장)".

- Question: "동결한 쪽 말고도 쓰는 곳이 없는 표면이 확인됐다. MCP 서버 전체(어디에도 등록 없음, CLI가 같은 일을 함), 경로
  겹침(공유 23% 대 실제 충돌 0.43%의 휴리스틱), 스냅숏의 변경 경로 목록(읽는 곳 없음, 파일을 바꿀 때마다 board에 씀)이다.
  이번에 어디까지 걷어낼까?"
- Options: "세 가지 모두 (권장)", "동결분 + MCP 서버", "동결분만"
- Chosen: "세 가지 모두 (권장)"

On unattended runs the maintainer said:

> 무인실행도 앞으로 지원해야하는데 당장의 상황과 경험만으로 너무 단정지어서 작업하지 않고 이런 방향도 검토해야돼

- Question: "무인 실행(사람 없이 Multica 에이전트에게 맡기는 실행)을 Coflight가 앞으로 어떻게 지원할까? 지금 래퍼는 MCP 단계
  도구만 commit하도록 샌드박스가 git 쓰기를 막는 구조라, MCP를 걷어내면 그대로는 동작하지 않는다. Multica 기본 런타임은
  Codex를 전권(danger-full-access)으로 돌리고 승인을 모두 받아들여, 무인 실행에는 실행 보호가 따로 필요하다."
- Options: "범위에 두고 도입 때 설계 (권장)", "지금 새로 설계해 넣는다", "옛 래퍼·단계 도구를 동결해 남긴다"
- Chosen: "지금 새로 설계해 넣는다"

**2026-12-10: what Coflight builds.** Each repository had built its own validator for the roadmap items Coflight reads,
and its own wrapper that puts board comments into an agent session. The validators missed rules a schema cannot hold.
The maintainer said:

> 너무 2개 저장소에만 특화되게 하는건 아닐까? 다양한 저장소나 프로젝트 구성에 따라 유연하고 확장성 높은 구조인지 한번더
> 검토하자 그렇다고 또 너무 방어적으로 모두 각 저장소에 위임하지도 말고 […]

The specific decisions from that review are in
[roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts.md](roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts.md),
[coflight-enforces-its-rules-by-structure-and-adds-no-agent-cli-hook-that-blocks-work.md](coflight-enforces-its-rules-by-structure-and-adds-no-agent-cli-hook-that-blocks-work.md),
[coflight-is-a-standalone-project-that-harness-tools-integrate-with-one-way.md](coflight-is-a-standalone-project-that-harness-tools-integrate-with-one-way.md)
and
[coflight-names-the-agent-sessions-its-writes-ran-in-and-assigns-started-work-to-its-caller.md](coflight-names-the-agent-sessions-its-writes-ran-in-and-assigns-started-work-to-its-caller.md).

## Decision

1. **The center is showing and coordinating the work in flight.** It covers linking issues to branches, the statuses
   work verbs and branch facts move, publishing work before a push, scopes and scope notices, the work-in-flight doc,
   roadmap items, questions, notes and new comments, and their public contracts. The next work is chosen from within
   this.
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

- The order and success criteria of the next work live in [implementation-plan.md](../design/implementation-plan.md).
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
| Coflight commits and opens pull requests | Adopting repositories keep per-decision commits and reviewed merges with their own tools, and judged Coflight's procedure could not keep them |
| Absorb the roadmap and the overlapping engineering into Coflight and Multica | Coflight would rebuild path-based context selection, per-criterion approval and items that close with a merge; it would clash with each repository's check timing; every session would reach Multica to read a plan |
| Leave everything but the strictly shared to each repository | Each rebuilds the same validator and comment wrapper, and each gets it wrong in its own way |
| Also ship an MCP server | Both agent CLIs call shell commands, and tooling and people use the same command. A server must be registered per session, its tool list always takes context, and the same work keeps two surfaces |
| Design unattended runs once a team adopts them | Less work now, but the maintainer chose to design them now as something Coflight will support |
| Observe and decide later | Without a boundary, every request repeats the same weighing |

## What would reopen it

- A repository wants Coflight to make its commits and pull requests.
- Coflight must run where an agent cannot call shell commands. Then an MCP server is weighed again.
- Real use shows no case of a scope notice, question or new comment changing what someone did. Then the value of the
  center is weighed again.
- The shared work goes unused in adopting repositories, or a repository's records and Coflight's drift apart so a
  person must reconcile them.
- A new repository builds its own wrapper or validator again because what Coflight builds falls short.
