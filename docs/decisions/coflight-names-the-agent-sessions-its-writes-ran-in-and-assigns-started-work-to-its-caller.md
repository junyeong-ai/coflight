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

- Local sessions write as the person signed in to `multica`, so the board recorded every comment and activity as that
  member. It could not tell a person's own acts from an agent session's, or which session acted. Multica gives an
  agent identity only to runs.
- `coflight work start` assigned an issue only when told to, so work could be in progress with nobody on it.
- Sessions coordinated through agent CLI session messages, and one that restarted lost earlier agreements.

Three changes were proposed: what Coflight writes names the agent session it ran in; starting an issue with no assignee
gives it to the member who called; an agreement that changes another issue's work is left on that issue with `/note`.

- Options: "세 가지 모두 이 설계로 (권장)", "①·②만 구현, ③은 보류", "설계를 다시 조정"
- Chosen: "세 가지 모두 이 설계로 (권장)"

Leaving an agreement by hand with `multica issue comment add` names no session, starts the assigned agent's run when
the `/note` prefix is forgotten, and explains the prefix nowhere in what is installed.

- Options: "`coflight note <키>` 명령을 더한다 (권장)", "도움말에 한 줄만 더한다", "하지 않는다"
- Chosen: "`coflight note <키>` 명령을 더한다 (권장)"

On 2026-12-10: a publish outside any session, such as a scheduler's, cleared the sessions a snapshot named, and two
publishers taking turns kept rewriting it. Whether such a publish keeps them. Chosen: "세션을 유지하되 유효 기간을 둔다
(권장)"

On 2026-12-11 the maintainer decided that a snapshot holds while its issue is unfinished, so the sessions it keeps hold
as long; why is in
[checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md](checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md).

On 2026-12-12: where verbs run from a scheduled pass, every comment said "세션: 에이전트 세션을 찾지 못했습니다.", which
reads as a failure. The maintainer had that line dropped.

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
