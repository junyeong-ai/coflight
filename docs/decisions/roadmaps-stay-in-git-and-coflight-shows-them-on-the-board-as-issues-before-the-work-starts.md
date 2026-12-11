---
id: coflight-decision-roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts
title: Roadmaps stay in git, and Coflight shows them on the board as issues before the work starts
status: accepted
created: 2026-12-06
---

# Roadmaps stay in git, and Coflight shows them on the board as issues before the work starts

## Context

The maintainer decided this on 2026-12-06, and added closing reasons and how the work moves an item issue on
2026-12-10.

**2026-12-06: one-way sync.** The maintainer asked:

> 각 관점 영역 기반으로 개선 영역 검토해 [도입을 시험하는 한 저장소] 에서는 제목이나 댓글도 개선해야하지 않을까?
>
> 그리고 작업할때만 이슈를 게시하는거야? 전체 로드맵을 올려둬야 남은 작업도 파악할수 있지 않아?
>
> 다음 사람이 작업을 이어가거나 이해하거나 조정하거나 의견을 제출하기에도 효과적인지 심층 분석해서 개선영역 검토해
>
> […]

The session found:

- The pilot repositories created issues only when work started, so most of the remaining work lived only in git.
  Planners could not see it without a checkout, and work not yet started had no issue to comment on.
- The roadmap is material the repositories' harnesses read, and one repository guards its rows with checks. Moving it
  to Multica would mean rebuilding those checks on Multica and splitting the commit that finishes the work from the
  item's closing.

- Question: "두 도입 저장소는 일을 시작할 때만 Multica 이슈를 만들어서, 남은 일([도입을 시험하는 한 저장소]의 활성 계획 37개 중
  29개 이상, [도입을 시험하는 다른 저장소]의 대기 항목 39개)이 보드에 없다. 로드맵은 저장소 검사가 읽는 하네스 자료라 git에 둔
  채로는 기획자가 남은 일을 보지 못하고, 시작 전 일에 의견을 낼 자리도 없다. 어떻게 할까?"
- Options: "한 방향 동기화 명령을 설계 (권장)", "각 저장소가 자기 도구로 동기화", "로드맵을 Multica로 옮김", "지금처럼 진행
  중인 일만"
- Chosen: "한 방향 동기화 명령을 설계 (권장)"

Shown the design, the repositories answered from their own structure. One runs several items of one plan in parallel
branches; in the other, one batch is one work issue. In both, landed and dropped items vanish from the roadmap alike,
so only git history tells them apart. The same day one repository reported people closing, every day, items that had
left the roadmap without saying they were done.

- Question: "[도입을 시험하는 한 저장소] 요청: 로드맵이 `unknown`으로 답한 항목 이슈에 하위 이슈가 있고 모두 끝났으면, 사람 대신
  Coflight가 닫아도 될까? 예를 들어 패키지 항목 아래 계획 브랜치 3개가 모두 착지해 done이고 로드맵에서 그 항목이 지워졌다면,
  지금은 '닫아 달라'는 댓글만 달린다. 요청대로라면 항목 이슈가 done으로 닫힌다. 틀릴 수 있는 경우는 일부만 끝낸 항목을 미루고
  남은 부분은 아직 하위 이슈가 없을 때다. 같은 키로 돌아오면 다시 열린다."
- Options: "닫음 (권장)", "지금처럼 사람이 닫음"
- Chosen: "닫음 (권장)"

**2026-12-10: why an item closed, and items waiting for their next work.** Reading the board as collaborators would,
the session found item issues closed without a comment, so nobody could read why; people had closed twelve with
reasons by hand in one day. Five item issues whose sub-issues were all finished showed only as in progress, which
looked like stalled work.

- Question: "Coflight의 roadmap이 항목을 done이나 dropped로 닫을 때 근거 한 줄을 댓글로 남기게 할까? 지금은 roadmap 계약의
  done/dropped가 key만 받고, Coflight는 댓글 없이 상태만 바꾼다. 그래서 보드를 보는 사람은 왜 닫혔는지 읽지 못한다. 오늘 [한
  repository의 하네스 세션]가 손으로 닫은 12건처럼 근거 댓글을 사람이 달아야 했다."
- Chosen: "근거 한 줄을 받아 댓글로 남긴다 (권장)"
- Question: "Coflight의 '진행 중인 작업' 문서에서, 하위 이슈가 모두 끝났지만 로드맵이 아직 계획하는 항목을 구별해 보일까? 지금
  [항목 이슈 다섯]가 'in_progress · 담당 없음 · 최근 댓글 없음'으로만 보여서 멈춘 일과 구별되지 않는다. 실제로는 다음 하위
  작업을 기다리는 중이다."
- Chosen: "문서에 '진행 중인 하위 이슈 없음'을 보인다 (권장)"

## Decision

1. **The roadmap's source is the repository's git, and Coflight moves it to the board one way.** When the command the
   repository contract declares prints roadmap items, Coflight keeps one issue per item. Nothing brings roadmap edits
   from the board back to git.
2. **The repository decides what an item is.** Coflight reads no roadmap format, only the items the command prints.
   The repository also gives each item the key that names it for good.
3. **The work is the item issue itself or sub-issues under it.** When one branch takes an item, the item issue is the
   work's issue. When several share it, each branch gets a sub-issue under the item issue. Either way, comments made
   before the work started reach it.
4. **A status a person moved on the board is not moved back.** Coflight says so when it disagrees with git. An item
   issue's title and description follow the source until it records a branch. One exception: an item that left the
   roadmap undone and comes back under its key reopens its closed issue, so the item's comments and history do not
   split into a new issue.
5. **The repository answers for every item Coflight tracks:** done, dropped, or unknown. If an answer is missing,
   Coflight writes nothing. Coflight closes an item issue only on a done or dropped answer, or on an unknown answer
   once every sub-issue the work was split into is finished. One defect in the command must not close the board's work
   at once.
6. **Closing an item issue says why.** A roadmap may give a one-line reason with a done or dropped item, and Coflight
   puts it in the note it leaves on closing. Closing because every sub-issue finished says so. A reason is optional.
7. **The work under an item moves the item issue.** Starting work under it moves it to in progress. It closes once the
   roadmap no longer plans it and every sub-issue is finished, whichever of the two comes later. While the roadmap
   still plans an item whose sub-issues are all finished, the issue stays in progress, and the work-in-flight doc says
   no sub-issue of it is in progress.

## Consequences

- A repository with no roadmap of its own does not use this command. Its roadmap is Multica's issues from the start.
- Tooling and sessions that start work do not create a new issue. They link the item issue or create a sub-issue
  under it.
- Closing an item by its sub-issues is wrong when part of an item was done and the rest postponed with no sub-issue
  yet. If that key comes back, the issue reopens.
- Without a reason from the roadmap, the closing note says only that the item was done or dropped. What fills the
  reason is the repository's choice.

## Alternatives

| Alternative | Why not |
|---|---|
| Each repository syncs with its own tooling | Every repository writes the same work: create, update, close, prevent duplicates, write planned scopes. Planned scopes are metadata whose format Coflight sets, so a repository writing them directly is bound to that format |
| Move the roadmap to Multica | One source, but the repository's roadmap checks and the harness's context selection must be rebuilt on Multica, and every plan read must reach Multica |
| Coflight reads common roadmap formats itself | Formats differ per repository and change, so reading them becomes guesswork that cannot be kept right |
| Sync both ways | The `multica` CLI's writes have no conditional update, so concurrent edits cannot be told apart, and changes that skipped the repository's checks enter git |
| Only one issue per item | Does not fit a repository that runs several items of one plan in parallel branches |
| Require every item to say done or dropped | A repository where only commit bodies say so must invent a new marker to adopt Coflight |
| Require a reason with every done or dropped item | A repository that cannot give one is blocked from its whole roadmap |
| Coflight moves unknown items to backlog, or only reports them in the command's output | Whether work was done, abandoned or postponed is for people to decide, and nobody reads the output of a command that runs on a schedule |
| Link a new item with a similar title to one that left | A guess, and it gives false positives |
| Move an item issue back to unstarted when its sub-issues finish, or add a "waiting for next work" status | Moving back makes landed work look absent and flips the status with every piece of work, adding notifications. A new status means more setup per workspace and tangles with projects' own workflows |
| Show only the work in flight, as before | Remaining work and comments before work starts still have no place |

## What would reopen it

- People edit the roadmap on the board so much that the edits must come back to git.
- So many items that the board no longer reads.
- Multica gains its own way to sync issues with an outside source.
