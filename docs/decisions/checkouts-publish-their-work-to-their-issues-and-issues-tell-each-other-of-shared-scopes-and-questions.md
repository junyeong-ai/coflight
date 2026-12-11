---
id: coflight-decision-checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions
title: Checkouts publish their work to their issues before a push, and issues tell each other of shared scopes and questions in comments
status: accepted
created: 2026-12-04
---

# Checkouts publish their work to their issues before a push, and issues tell each other of shared scopes and questions in comments

## Context

The maintainer decided this on 2026-12-04 and 2026-12-05, and on 2026-12-11 decided when a snapshot is published
and how long it holds.

**2026-12-04: the design.** A pilot repository's control session tried Coflight and sent three formal requests:
publish a checkout's work to its issue before a push; tell both issues once when they share a scope; ask another issue
from the terminal, and read unseen comments across restarts. The maintainer accepted all three as one design. The
session read what it relies on in Multica ([premises.md](../premises.md#issue-metadata),
[premises.md](../premises.md#comments)):

- Metadata is written one key at a time, with no conditional write.
- Inbox read state is per recipient, and opening the issue on the web marks it read.
- A commenter gets no inbox item for their own comment.
- A person's top-level comment wakes the agent assigned to the issue.

Both pilot repositories' sessions reviewed the design.

- Question: "게시·범위 알림·문의(21~23번)의 설계를 브랜치 docs/sharing-work-across-issues에 썼고, [들이려는 두 저장소의
  세션]의 검토를 모두 반영했다. 핵심은 다섯이다. ① `coflight publish`가 push 전의 바뀐 경로와 계약의 [scopes] 명령이 낸
  범위를 이슈 메타데이터에 스냅숏으로 쓴다. 주기는 저장소의 훅이나 launchd가 정하고, 유효 기간은 호출자가 준다. ② 범위가
  같은 이슈끼리 상대 이슈에 댓글로 한 번씩 알리고, 범위가 늘면 그 스레드에 답글을, 안 겹치면 철회를 단다. 경로 겹침만으로는
  알리지 않는다. 공용 파일 때문에 거의 모든 쌍이 겹치기 때문이고, 요청한 쪽 운영자도 같은 결정을 했다. ③ `coflight ask`가
  다른 이슈에 출처를 밝힌 문의를 단다. 답은 그 스레드에 달리고, 물은 세션의 새 댓글이 된다. ④ 새 댓글은 세션 메모리가 아니라
  checkout에 둔 '읽은 자리'부터 읽는다. 그래서 재시작하거나 다른 세션이 보고해도 놓치지 않는다. ⑤ 저장소를 Multica의 동일성
  규칙으로 구별해, 다른 저장소의 같은 이름 브랜치를 따로 본다. Coflight가 checkout에 남기는 것(읽은 자리, clone id)이 늘고,
  공개 계약 coflight.toml에 [scopes]가 더해진다. 이 설계를 받아들일까?"
- Options: "받아들이고 21번 구현 시작 (권장)", "설계를 더 다듬는다"
- Chosen: "받아들이고 21번 구현 시작 (권장)"

**2026-12-05: in use.** The repositories raised more once they published:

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

- Question: "[들이려는 다른 저장소의 세션]이 요청했다. 묶음이 아직 손대지 않은 단위를 착수 전에 선언할 길이 없어서, 두 묶음이
  같은 단위를 고칠 계획이어도 한쪽이 실제로 바꾸기 전까지는 범위 알림과 work-in-flight가 겹침을 보지 못한다. 지금은 이슈
  설명에 단위를 적고 조정자가 손으로 대조한다. 예정 범위를 어떻게 다룰까?"
- Options: "이슈에 선언하는 길을 27번으로 (권장)", "저장소의 범위 명령에 맡긴다", "지금은 받지 않는다"
- Chosen: "이슈에 선언하는 길을 27번으로 (권장)"

On 2026-12-10 the maintainer dropped changed paths from the snapshot; why is in
[coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing.md](coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing.md).

**2026-12-11: published on change, for the work's lifetime.** The maintainer asked:

> 주기 게시 작업은 뭐야/ [한 repository]에만 있는거야? [다른 repository]에는 왜 없어? 장기적 관점으로 실제 유의미한 가치나
> 효과가 있는지 검토해줘

- Question: "주기 게시 작업([한 repository] 10분·[다른 repository] 5분 launchd)은 스냅숏 유효 시간을 연장하려고 있고, 그
  가치는 아직 입증되지 않은 범위 알림(2026-12-10까지 12건)에 달려 있다. 두 작업 모두 지금 매번 실패하고 있다. 어떻게 할까?"
- Chosen: "지금 재설계를 시작"

Of the two jobs, one repository's exited 1 on every run because one of its worktrees was on a branch that renamed the
file its scopes command runs, a state that lasts only while that repository moves to Coflight; the other's failures had
no cause recorded. The maintainer then said:

> 지금 측정되었거나 우리가 다양한 시나리오 관점으로 심층 분석 규명해서 지금 장기적 관점으로 부채를 남기지 않고 최적으로 재설계
> 하자

The session read the board on 2026-12-11, 703 issues:

| Measured | Count |
|---|---|
| Snapshots on unfinished issues | 10, of which 5 had expired though their issues were in progress or blocked |
| Snapshots on finished issues | 86 of 96 |
| Snapshots naming an agent session | 0 of 96 |
| Take-overs | 0 |
| Scope notices | 34, of which 22 in real work; none answered by a person or an agent |

- Question: "측정 결과 시간 만료가 진행 중 스냅숏의 절반(10개 중 5개)을 범위 비교에서 빼고 있고, take-over는 0건이다. 게시를
  어떻게 재설계할까?"
- Options: "바뀔 때 게시 + 일의 수명 (권장)", "Coflight hook이 바뀜 때 게시", "스냅숏·범위 알림을 접는다"
- Chosen: "바뀔 때 게시 + 일의 수명 (권장)"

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
   - When the shared scopes grow, a reply goes in the notice's thread. When none are shared, the notice is withdrawn.
     A notice left by an issue that dropped out of the comparison is withdrawn by the remaining side, by reply.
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
| Keep time validity, renewed by a periodic job | Liveness by time dropped half of the snapshots of work in progress from comparison, a job publishes outside any agent session so no snapshot names one, and a job covers only the machine it runs on |
| Publish from Coflight's agent CLI hook when the branch changes | Adds latency to the agent's tool calls, and misses commits made outside a session |
| Drop snapshots and scope notices | Loses the only signal of overlap between checkouts before the 2026-12-20 measurement judges it |

## What would reopen it

- Multica offers conditional or multi-key metadata writes, or metadata writes stop changing the activity time.
- Multica's CLI offers events to read on from a position. Then the read position is revisited.
- The 2026-12-20 measurement finds that scope notices change nothing, such as none leading the other side to change its
  order or scope. Then dropping them is weighed.
- One consumer per clone is not enough to share new comments. Then a read that leaves the position is weighed again.
