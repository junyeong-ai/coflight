---
id: coflight-decision-coflight-names-the-agent-sessions-its-writes-ran-in-and-assigns-started-work-to-its-caller
title: Coflight names the agent sessions its writes ran in and assigns started work to its caller
status: accepted
created: 2026-12-09
---

# Coflight names the agent sessions its writes ran in and assigns started work to its caller

## Context

The maintainer decided this on 2026-12-09, and kept sessions across publishes made outside a session on 2026-12-10. On
2026-12-09 the maintainer asked:

> 그리고 현재 잘 작업이 되어 멀티카 기반으로 사람과 에이전트 모두 식별하고 작업 가시성 높게 이해하고, 필요시 스티어링이나 조정할수
> 있는지 검토하고 추가 개선 영역 검토해

The session read 521 issues of the trial workspace updated over three days, with their timelines:

- All 759 comments and 2,093 activities were recorded as one member. Local sessions write as the person signed in to
  `multica`, so the board could not tell a person's own acts from an agent session's, or which session acted. Multica
  gives an agent identity only to runs.
- Three in-progress issues that recorded a branch had no assignee: `coflight work start` assigned only when told to.
- Sessions coordinated only through agent CLI session messages. People wrote no comments or questions, and a
  restarted session lost earlier agreements.

- Question: "세 개선을 다시 검토한 설계로 진행할까? ① 세션 식별: Coflight가 쓰는 댓글, 스냅숏, 범위 알림, 문의에 '어디서
  돌았는지'(Claude Code 세션, Codex 세션, 에이전트 세션 밖)와 세션 id를 싣는다. Codex는 실행으로 먼저 확인한다. ② work start의
  담당 기본값: 담당 없는 이슈를 부른 member에게 맡긴다. ③ 합의 기록: 다른 이슈의 일을 바꾸는 합의는 그 이슈에 /note로 남기라는
  가이드만 둔다. 0.21.0으로 내고, 내기 전에 세션들에 미리 알린다."
- Options: "세 가지 모두 이 설계로 (권장)", "①·②만 구현, ③은 보류", "설계를 다시 조정"
- Chosen: "세 가지 모두 이 설계로 (권장)"

A repository's session then asked that the meaning of `/note` be findable in the installed Coflight's help.

- Question: "[다른 repository]가 '/note 댓글은 에이전트를 깨우지 않는다'는 근거를 설치되는 Coflight 도움말에서 찾을 수 있게 해
  달라고 했다. 지금 안내서는 다른 이슈에 합의를 남길 때 `multica issue comment add <키> --content "/note …"`를 직접 쓰라고 한다.
  그런데 이 방식에는 세 가지 빈틈이 있다. 0.21.0의 세션 줄이 붙지 않고, 접두를 빠뜨리면 에이전트가 담당인 이슈에서 실행이
  시작되며, 그 뜻이 설치되는 곳 어디에도 없다. 어떻게 할까?"
- Options: "`coflight note <키>` 명령을 더한다 (권장)", "도움말에 한 줄만 더한다", "하지 않는다"
- Chosen: "`coflight note <키>` 명령을 더한다 (권장)"

On 2026-12-10 one repository published only from a periodic job, so the work-in-flight doc's publish column showed no
session.

- Question: "세션 밖(launchd)에서 한 게시가 스냅숏에 적힌 에이전트 세션을 지우지 않게 할까? 지금 [한 repository]는 launchd로만
  게시해서 '진행 중인 작업' 문서의 게시 칸에 세션이 없다. [다른 repository]도 launchd로 옮기면 같아진다. 세션 안 게시와 세션 밖
  게시가 번갈아 돌면 서로 스냅숏을 다시 쓰기도 한다. [두 repository의 하네스 세션]는 모두 유지하자고 했다."
- Chosen: "세션을 유지하되 유효 기간을 둔다 (권장)"

On 2026-12-11 the maintainer decided that a snapshot holds while its issue is unfinished, so the sessions it keeps hold
as long; why is in
[checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md](checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md).

On 2026-12-12 a review of both repositories' boards found that a repository whose verbs run from a scheduled pass put
"세션: 에이전트 세션을 찾지 못했습니다." on 135 of its 143 comments that name where they ran.

- Question: "[도입한 두 repository]의 사용 기록을 검토한 결과 Coflight에서 결함 세 가지가 나왔다. … ② [한 repository]
  댓글 135개에 '세션: 에이전트 세션을 찾지 못했습니다.'가 붙어 실패처럼 읽힌다. … 무엇을 고칠까?"
- Options: "셋 다 고친다 (권장)", "①과 ③만 고친다", "지금은 고치지 않는다"
- Chosen: "셋 다 고친다 (권장)"

## Decision

1. **What Coflight writes to the board names the agent sessions it ran in.** That covers the comments of work verbs,
   scope notices, questions and the roadmap, snapshots, and the work-in-flight doc.
   - It names where the write ran, not who acted. A command a person calls inside an agent session runs in that
     session.
   - With more than one session, all are named, without guessing which is the inner one.
   - Inside a Multica run nothing is named: Multica records the run's agent as the actor.
   - Outside any agent session nothing is named either: there is no session to name, and a line saying so reads
     as a failure.
2. **A snapshot keeps the agent sessions that last published it.** A publish outside any session, such as one a
   scheduler starts or a commit made outside a session, keeps them; a publish in a Multica run names none.
3. **Started work with no assignee goes to the member who started it.** An existing assignee, whether person, agent
   or squad, stays. Multica's assignee says who holds what.
4. **An agreement between sessions that changes another issue's work is recorded on that issue.** Sessions may
   coordinate directly, but the record goes on the board. `coflight note` posts it opening with `/note`, so it wakes no
   agent; it names the session and records the note on the caller's issue too. What needs an answer, or needs the
   assigned agent to act, is asked with `coflight ask`. Coflight does not force agreements to be recorded.

## Consequences

- The board shows which session holds which issue, and session ids join agent CLI telemetry to issues.
- A long-lived process started from a session inherits its id, so what it writes names that session. A git hook run
  by a commit in a session inherits it too, so the snapshot that commit publishes names the session.
- Started work shows in Multica's assignee filter and the person's own issues. One person running many sessions has
  all of it.
- A person's inbox gets no updates from their own agent sessions, since the actor is that person. The work-in-flight
  doc's list of what waits on a person gathers what they need to see.
- A session that has ended still shows in the publish column until another session or a run publishes the branch, or
  its issue finishes.

## Alternatives

| Alternative | Why not |
|---|---|
| Keep the session in a Multica custom property | One value per issue, a property to create in every workspace, and an activity entry on every change |
| Sign agent sessions in as a separate member account | People and agents separate and notifications arrive, but it contradicts local sessions writing as the person ([people-work-in-local-sessions-and-the-multica-issue-is-what-the-team-shares.md](people-work-in-local-sessions-and-the-multica-issue-is-what-the-team-shares.md)), and every person gets two accounts |
| Follow process ancestry to pick only the inner session | OS-specific code that tells no more than naming both |
| The guide has people post `/note` with `multica issue comment add` | No session is named, a missing prefix starts the assigned agent's run, and the meaning of `/note` is nowhere in what is installed |
| Send questions between issues as agent CLI session messages | Bound to an undocumented agent CLI channel, and still no record on the board |

## What would reopen it

- Multica gives local sessions an agent identity.
- An ended session left in the publish column is seen misleading people about who is working.
