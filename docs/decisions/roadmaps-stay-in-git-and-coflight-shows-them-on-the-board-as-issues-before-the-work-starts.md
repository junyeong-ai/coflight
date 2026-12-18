---
id: coflight-decision-roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts
title: Roadmaps stay in git, and Coflight shows them on the board as issues before the work starts
status: accepted
created: 2026-12-06
---

# Roadmaps stay in git, and Coflight shows them on the board as issues before the work starts

## Context

The maintainer decided this on 2026-12-06, added closing reasons and how the work moves an item issue on
2026-12-10, and what becomes of work left under a finished item on 2026-12-14.

**2026-12-06: one-way sync.** The maintainer asked:

> 그리고 작업할때만 이슈를 게시하는거야? 전체 로드맵을 올려둬야 남은 작업도 파악할수 있지 않아?
>
> 다음 사람이 작업을 이어가거나 이해하거나 조정하거나 의견을 제출하기에도 효과적인지 심층 분석해서 개선영역 검토해

- Where an issue is created only when work starts, the remaining work lives only in git. Planners cannot see it
  without a checkout, and work not yet started has no issue to comment on.
- A roadmap in git is material a repository's harness reads and may guard with checks. Moving it to Multica would mean
  rebuilding those checks there and splitting the commit that finishes the work from the item's closing.

The question was how people see the work not started while the roadmap stays in git.

- Options: "한 방향 동기화 명령을 설계 (권장)", "각 저장소가 자기 도구로 동기화", "로드맵을 Multica로 옮김", "지금처럼 진행
  중인 일만"
- Chosen: "한 방향 동기화 명령을 설계 (권장)"

A repository may run several items of one plan in parallel branches, or make one batch one issue, and landed and
dropped items may vanish from its roadmap alike, so that only git history tells them apart. Where the roadmap cannot
say what became of an item, people closed its issue by hand. The question was whether Coflight closes it once every
sub-issue is finished, which is wrong when part of an item was postponed with no sub-issue yet, and is undone when the
key comes back.

- Options: "닫음 (권장)", "지금처럼 사람이 닫음"
- Chosen: "닫음 (권장)"

**2026-12-10: why an item closed, and items waiting for their next work.** An item issue closed without a comment let
nobody read why, so people wrote the reason by hand. An item issue whose sub-issues were all finished showed only as
in progress, which looked like stalled work.

- Whether a roadmap gives a one-line reason with an item it finished or dropped. Chosen: "근거 한 줄을 받아 댓글로 남긴다
  (권장)"
- Whether the work-in-flight doc tells apart an item whose sub-issues are all finished while the roadmap still plans it.
  Chosen: "문서에 '진행 중인 하위 이슈 없음'을 보인다 (권장)"

**2026-12-14: work left under a finished item.** Closing an item issue left an unfinished issue under it as it was,
and nothing said so. Such an issue could go on asking a person for an approval that the item, given up, no longer
needed. The maintainer had Coflight tell people of it.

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
   issue's title and description follow the source until it records a branch. One exception: an item that comes back
   under its key reopens its closed issue, unless Coflight closed that issue on a done answer, so the item's comments
   and history do not split into a new issue.
5. **The repository answers for every item Coflight tracks:** done, dropped, or unknown. If an answer is missing,
   Coflight writes nothing. Coflight closes an item issue only on a done or dropped answer, or on an unknown answer
   once every sub-issue the work was split into is finished. One defect in the command must not close the board's work
   at once.
6. **Closing an item issue says why.** A roadmap may give a one-line reason with a done or dropped item, and Coflight
   puts it in the note it leaves on closing. Closing because every sub-issue finished says so. A reason is optional.
7. **The work under an item moves the item issue.** Starting work under it moves it to in progress. It closes once the
   roadmap no longer plans it and every sub-issue is finished, whichever of the two comes later. While the roadmap
   still plans an item whose sub-issues are all finished, the issue stays in progress, and the work-in-flight doc says
   no sub-issue of it is in progress, or
   [what it waits for](a-roadmap-says-what-an-item-waits-for-and-coflight-shows-it-without-judging-it.md) when the
   roadmap names it.
8. **Work left under a finished item issue is a person's to decide.** The roadmap says what became of the item, not of
   work under it that was not over. Coflight moves none of it, and lists it among what waits on a person.

## Consequences

- A repository with no roadmap of its own does not use this command. Its roadmap is Multica's issues from the start.
- Tooling and sessions that start work do not create a new issue. They link the item issue or create a sub-issue
  under it.
- Closing an item by its sub-issues is wrong when part of an item was done and the rest postponed with no sub-issue
  yet. If that key comes back, the issue reopens.
- Without a reason from the roadmap, the closing note says only that the item was done or dropped. What fills the
  reason is the repository's choice.
- What the roadmap leaves to a person shows among what waits on a person in the work in flight once
  `coflight roadmap` has run: an item issue it no longer plans that Coflight did not close, and the finished issue of
  an item it still plans.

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
