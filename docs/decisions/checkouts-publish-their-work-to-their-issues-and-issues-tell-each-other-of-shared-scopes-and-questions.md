---
id: coflight-decision-checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions
title: Checkouts publish their work to their issues before a push, and issues tell each other of shared scopes and questions in comments
status: accepted
created: 2026-12-04
---

# Checkouts publish their work to their issues before a push, and issues tell each other of shared scopes and questions in comments

## Context

The maintainer decided this on 2026-12-04 and 2026-12-05.

**2026-12-04: the design.** Three needs came together: publish a checkout's work to its issue before a push; tell both
issues once when they share a scope; ask another issue from the terminal, and read unseen comments across restarts. The
maintainer accepted all three as one design. It rests on what Multica does ([premises.md](../premises.md#issue-metadata),
[premises.md](../premises.md#comments)):

- Metadata is written one key at a time, with no conditional write.
- Inbox read state is per recipient, and opening the issue on the web marks it read.
- A commenter gets no inbox item for their own comment.
- A person's top-level comment wakes the agent assigned to the issue.

A path two issues both change is no ground for a notice: shared files make nearly every pair overlap.

- Options: "받아들이고 21번 구현 시작 (권장)", "설계를 더 다듬는다"
- Chosen: "받아들이고 21번 구현 시작 (권장)"

**2026-12-05: in use.** Publishing raised more:

- An issue that posted a scope notice may land and lose its worktree, leaving the notice live on the other issue. Only
  the author or an admin can edit a Multica comment, so the open side cannot correct it. Chosen: "열린 쪽이 답글로
  알린다 (권장)".
- One read position per clone means a coordinator reading with `--all` takes the comments meant for that clone's other
  agents. Asked whether to add a read that leaves the position where it is, the maintainer chose "지금은 두지 않는다
  (권장)".
- Four findings on publishing: the scopes command accepted any string; `--clear` could neither name its issue nor clear
  a finished one; two clones recording the same branch at once both succeeded; a notice whose metadata write failed
  could never be withdrawn. The maintainer had Coflight fix all four, as the chosen answer explained:

  > ① 기준 커밋의 계약 [scopes]가 받는 범위 접두를 선언하고 그 밖의 범위가 나오면 게시가 아무것도 쓰지 않는다(coflight.toml에
  > 필드 추가). ② publish --clear --issue <키>를 같은 저장소의 어느 checkout에서나, 끝난 이슈에도 부를 수 있게 한다. ③ 브랜치를
  > 기록한 뒤 다시 읽어, 같은 브랜치를 기록한 다른 이슈가 있으면 번호가 작은 이슈가 갖고 진 쪽은 기록을 지우고 거절한다(진
  > 이슈를 닫는 것은 만든 쪽). ④ 알림을 달기 전에 의도를 스냅숏에 기록하고, clear는 상대 이슈의 실제 알림을 찾아 거둔다.

- Two pieces of work may both plan to change something neither has touched yet, and no notice or work in flight shows
  the overlap until one of them does. How to handle planned scopes.
  - Options: "이슈에 선언하는 길을 27번으로 (권장)", "저장소의 범위 명령에 맡긴다", "지금은 받지 않는다"
  - Chosen: "이슈에 선언하는 길을 27번으로 (권장)"

On 2026-12-10 the maintainer dropped changed paths from the snapshot; why is in
[coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing.md](coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing.md).

## Decision

1. **`coflight` commands share a checkout's work on Multica.** They publish the work to its issue, ask other issues,
   and read unseen comments. People and repository tooling decide when to call them. Coflight runs no daemon.
2. **Before a push, a checkout publishes its work to the issue's metadata as a snapshot.**
   - A snapshot holds the scopes and the agent sessions that published it, and holds until the time the publisher
     gives. It holds no paths.
   - One checkout writes an issue's snapshot. A checkout taking the work over says so explicitly.
   - Any checkout of the same repository can clear an issue's snapshot and withdraw its notices by naming the issue,
     finished issues included.
   - Anyone can write metadata, so a snapshot only shows and tells. Nothing allows or refuses by it.
3. **The repository defines scopes, and issues sharing a scope tell each other in comments.**
   - The repository contract declares the command that prints scopes. The contract at the base commit may declare the
     prefixes a scope must have; a publish printing any other scope writes nothing, so a branch cannot widen them.
   - An issue may declare planned scopes before it changes them. They are compared beside the snapshot's scopes and
     told apart from them.
   - An issue is compared with issues in the same project and issues recording the same repository, not with its
     parent or sub-issues.
   - Each issue posts its notice on the other issue only. The notice gives when each issue first named each scope and
     claims a scope for neither.
   - When the shared scopes grow, a reply goes in the notice's thread. When none are shared, the notice is withdrawn.
     A notice left by an issue that dropped out of the comparison is withdrawn by the remaining side, by reply.
   - Nothing is blocked.
4. **A question is a comment on the other issue, and the answer is its thread.** New comments are read from the read
   position a checkout keeps per issue. There is one read position per clone, shared by that clone's sessions and
   tools. Inbox read state belongs to people and is not used.
5. **Repositories are told apart by the rule Multica uses to call two the same.** Same-named branches of different
   repositories stay apart, and issues recording the same repository are compared even across projects.

## Consequences

- The repository decides when to publish. A checkout that does not publish shows only through its issue's status and
  comments.
- No file name leaves for the workspace. The repository names the scopes, so it decides what is exposed.
- Scope notices and questions post under the name of the person who published or asked. Multica notifies people by its
  subscription and inbox rules. A person asking an issue assigned to an agent wakes that agent.
- Coflight keeps a read position per issue and a clone id in the checkout. Losing them leaves Multica's and git's facts
  intact; a checkout that lost a read position rereads from Coflight's last report on that issue. There is still no
  shared state such as locks, claims or ledgers.

## Alternatives

| Alternative | Why not |
|---|---|
| Compare scopes across the whole workspace | Teams in other projects and repositories that happen to use the same name get notices for unrelated issues |
| List every allowed scope by name or pattern | A repository whose scopes come per unit of work must edit its contract for every unit, and a pattern makes the reader work out what matches. A prefix sets the namespace; the branch names what is in it |
| Run the scopes command on the base commit's content | Every publish needs a temporary worktree, and the branch's changes the command must read are not there |
| Read scope lines in the issue description as planned scopes | The description is people's writing; parsing lines in it gives false positives |
| Block starting work while the same scope is in flight | Multica's assignment decides who starts what and when, and a scope is a name the repository chooses, not grounds to block |
| Keep the snapshot in a comment or a Multica doc | A comment piles up on the timeline with every update and wakes agents; a doc per issue fills the workspace's doc list |
| Have answers posted on the asking issue | The person answering must go to another issue, and a Multica run started by a comment can reply only in that comment's thread |
| Use inbox read state as the read position | What a person read and what an agent was shown mix, and marking read changes the person's inbox |
| Add a read that leaves the read position | More CLI, and the caller must decide which consumer marks comments read |

## What would reopen it

- Multica offers conditional or multi-key metadata writes, or metadata writes stop changing the activity time.
- Multica's CLI offers events to read on from a position. Then periodic publishing and the read position are revisited.
- Most scope notices end withdrawn, or none leads the other side to change its order or scope.
- One consumer per clone is not enough to share new comments. Then a read that leaves the position is weighed again.
