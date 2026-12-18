---
id: coflight-decision-checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions
title: Checkouts publish their work to their issues before a push, and issues tell each other of shared scopes and questions in comments
status: accepted
created: 2026-12-04
---

# Checkouts publish their work to their issues before a push, and issues tell each other of shared scopes and questions in comments

## Context

The maintainer decided this on 2026-12-04 and 2026-12-05, on 2026-12-11 decided when a snapshot is published
and how long it holds, and on 2026-12-14 that a pair keeps one notice.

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

**2026-12-11: published on change, for the work's lifetime.** A snapshot held for a time its publisher gave, so a
periodic job had to renew it. The maintainer asked whether such a job is worth keeping, and then said:

> 지금 측정되었거나 우리가 다양한 시나리오 관점으로 심층 분석 규명해서 지금 장기적 관점으로 부채를 남기지 않고 최적으로 재설계
> 하자

In use, snapshots expired on issues still in progress or blocked, while finished issues kept theirs. No snapshot named
an agent session, since a job publishes outside any, and no checkout took over another's work.

- Options: "바뀔 때 게시 + 일의 수명 (권장)", "Coflight hook이 바뀔 때 게시", "스냅숏·범위 알림을 접는다"
- Chosen: "바뀔 때 게시 + 일의 수명 (권장)"

**2026-12-14: one notice for each pair.** In use, scope notices, their withdrawals and their replies
buried the other comments on an issue, and nobody answered one. A pair was told again each time its overlap stopped and
started, as it does on every rebase of branches that name a shared resource they renumber, such as migration revisions.

- Options: "처음과 새 범위만 새 댓글 (권장)", "지금대로 두고 다시 잰다", "댓글을 없애고 표로만"
- Chosen: "처음과 새 범위만 새 댓글 (권장)"

## Decision

1. **`coflight` commands share a checkout's work on Multica.** They publish the work to its issue, ask other issues,
   and read unseen comments. People and repository tooling decide when to call them. Coflight runs no daemon.
2. **A checkout publishes its work to the issue's metadata as a snapshot whenever its branch changes, before a
   push.**
   - A snapshot holds the scopes the branch changes and the agent sessions that last published it. It holds no paths.
   - Its lifetime is the work's: it holds while its issue is unfinished, and nothing expires it. `coflight publish
     --clear`, `coflight work land` and `drop`, and branch facts that say landed or dropped withdraw it. Coflight
     compares a finished issue's snapshot with nothing and shows it nowhere.
   - A checkout publishes when its branch changes, from whatever the repository runs: its git hooks `post-commit`,
     `post-merge` and `post-rewrite` do it, and a scheduler works too. Nothing renews a snapshot, so a publish writes
     only what changed. Planned scopes declare the work before its first commit.
   - Whichever checkout of the branch publishes writes the snapshot; no checkout takes the work over from another.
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
   - A pair keeps one notice, and only what it has not told takes a new comment: the notice when the two first share
     a scope, and a reply in its thread with each scope it has not told yet. When they share none, the notice says
     so, and when they share scopes again, it shows them: its author edits it, which notifies nobody, and resolves or
     reopens its thread. A publisher who did not write it, and so cannot edit it, replies to withdraw it, and posts a
     new notice when they share scopes again, since whether a member may reopen a thread someone else resolved is
     not known.
   - A notice left by an issue that dropped out of the comparison is withdrawn by the remaining side, by reply.
   - Nothing is blocked.
4. **A question is a comment on the other issue, and the answer is its thread.** New comments are read from the read
   position a checkout keeps per issue. There is one read position per clone, shared by that clone's sessions and
   tools. Inbox read state belongs to people and is not used.
5. **Repositories are told apart by the rule Multica uses to call two the same.** Same-named branches of different
   repositories stay apart, and issues recording the same repository are compared even across projects.

## Consequences

- How a repository triggers publishing is its own choice. Its git hooks `post-commit`, `post-merge` and
  `post-rewrite` show each branch's scopes from its first commit until it lands or is dropped, name the agent sessions
  of commits made in them, publish from every clone and run checkout that has them, and keep no process alive. A
  scheduler works too, since nothing needs renewing, but it shows a change later and names no session of its own,
  keeping those an earlier publish recorded.
- A checkout that does not publish shows only through its issue's status and comments.
- Work that pauses keeps its snapshot. Whether it is still going shows by its status, assignee and runs, not by its
  snapshot.
- A commit waits for the publish its hook runs, which ends within a bounded time and never fails the commit. Edits not
  yet committed show at the next commit, or at a publish by hand.
- Two checkouts of one branch overwrite each other's snapshot; the last to publish is shown.
- No file name leaves for the workspace. The repository names the scopes, so it decides what is exposed.
- Scope notices and questions post under the name of the person who published or asked. Multica notifies people by its
  subscription and inbox rules. A person asking an issue assigned to an agent wakes that agent.
- A session reading new comments learns of a pair from its notice and of each scope first told in a reply. That the
  pair stopped or started sharing again shows in the notice itself and in the work in flight, not in a new comment.
- Coflight keeps a read position per issue in the checkout. Losing it leaves Multica's and git's facts intact; a
  checkout that lost a read position rereads from Coflight's last report on that issue. There is still no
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
| Keep time validity, renewed by a periodic job | Liveness by time drops snapshots of work still in progress from comparison, a job publishes outside any agent session so no snapshot names one, and a job covers only the machine it runs on |
| Publish from Coflight's agent CLI hook when the branch changes | Adds latency to the agent's tool calls, and misses commits made outside a session |
| Drop snapshots and scope notices | Coordination stays as it is until others work on the board ([coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md](coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md)), and they are the only signal of overlap between checkouts |
| A new comment for every change of a pair's overlap | Notices and their withdrawals, which nobody answered, buried the issues' own comments |
| Show overlap in the work in flight only, posting no notice | The other issue's session would learn of a pair only by reading the work in flight, which nothing puts in its context |

## What would reopen it

- Multica offers conditional or multi-key metadata writes, or metadata writes stop changing the activity time.
- Multica's CLI offers events to read on from a position. Then the read position is revisited.
- Once people other than the one who runs the sessions work on the board, scope notices still change nothing, such as
  none leading the other side to change its order or scope. Then dropping them is weighed.
- One consumer per clone is not enough to share new comments. Then a read that leaves the position is weighed again.
