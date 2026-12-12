---
id: coflight-decision-roadmaps-show-their-areas-on-the-board-and-a-started-issue-says-where-it-goes
title: Roadmaps show their areas on the board, and a started issue says where it goes
status: accepted
created: 2026-12-12
---

# Roadmaps show their areas on the board, and a started issue says where it goes

## Context

The maintainer decided this on 2026-12-12, after a read of the dev workspace and two adopting repositories
asked whether the board lets people grasp the progress of the work and the roadmap.

- 816 issues in six days; 135 of 163 unfinished issues were item issues, and no issue had a label, a
  priority, a date or a stage. In one repository the to-do column held 85 items with nothing to sort or
  filter them by but an area name each title started with.
- In the other, 24 of 143 issues recording a branch sat under an item; some had missed `--parent`.
- Both repositories' harness sessions, asked what a person who plans, a developer and a peer agent need,
  agreed that a summary by area and an area label are worth having. One repository's order within an
  area is the order work takes them; the other's is only the order rows were added.

The session asked three questions, and the maintainer chose these answers:

| Question | Answer |
| --- | --- |
| "roadmap을 묶음([한 repository]의 영역, [다른 repository]의 홈) 단위로 보이게 하는 일을 어디까지 할까? 두 harness 모두 문서의 요약 절과 라벨에 가치가 있다고 답했다. 라벨은 workspace 전체가 함께 쓰는 객체라, 한 번 저장된 보기에 쓰이면 되돌리기 어렵다." | "계약+문서 절+라벨 (권장)" |
| "묶음 안의 순서를 문서에 보일까? [다른 repository]의 `## Next` 순서는 규칙으로 정해진 작업 순서이고, [한 repository]의 행 순서는 추가한 순서일 뿐 우선순위가 아니다." | "선언한 곳만 보인다 (권장)" |
| "`coflight work start`가 새 이슈를 만들 때 roadmap 항목 연결을 반드시 고르게 할까? [다른 repository]에서는 항목 밖 실행이 143개 중 119개이고, 그중 일부는 `--parent`를 빠뜨린 것이다. CLI 계약 변경이라 [한 repository]의 pass도 명시 인자를 더해야 한다." | "반드시 고르게 한다 (권장)" |

## Decision

1. **A roadmap item may name its area, and a roadmap may say its order is the order work takes them.**
   The repository names an area in one place and gives it with each item. Coflight reads no title
   prefix and no scope to find one.
2. **An area shows as a workspace label of the same name** on the item's issue and its unfinished
   sub-issues, and on an issue `coflight work start --parent` starts. Coflight creates a missing label
   and never deletes, renames or recolours one.
3. **The work-in-flight doc sums up each project's roadmap by area:** the items under way, waiting and
   not started, the next item where the roadmap is ordered, the started items with their unfinished
   sub-issues, and how many issues recording a branch sit under no item.
4. **`coflight work start` creates an issue only when told where it goes:** `--parent <item>`, or
   `--no-parent` for work under no item the board shows. The flag names the one fact Coflight records,
   that the issue has no parent, since work under a row a repository keeps off the board is roadmap
   work all the same.

## Consequences

- A person who plans filters the board to their area with a saved view and reads one summary per
  project. Sub-issues carry the label too, so their titles are read by people who plan.
- Repositories that share a workspace and an area name share its label; each project keeps its issues
  apart. Multica takes names that differ only in case for one label and drops whitespace at either end,
  so a roadmap spells each area one way, with no such whitespace.
- Each repository's roadmap command gives `area`, and `ordered` where its order is the order of work;
  each `work start` that creates an issue passes `--parent` or `--no-parent`.

## Alternatives

| Alternative | Why not |
| --- | --- |
| Board column order (`position`) from the roadmap | Where the order is not the order work takes them, showing it states a priority nobody set |
| A note on the item when a sub-issue lands | The two repositories disagreed; the item already lists its sub-issues, and its closing note gives the reason |
| Items finished this week | Multica gives no finishing time but the timeline, and `updated_at` moves on any write; reading every finished item's timeline on each pass costs too much |
| An area for work under no item, from its scopes or branch name | Only the repository knows it, and reading either would guess |
| Coflight reads the area from each title's prefix | Ties Coflight to one repository's title grammar, and leaves the name in two places |
| `--outside-roadmap` for work under no item | Misreads work under a row a repository keeps off the board |

## What would reopen it

- A person who plans, using the board for a week, needs what the summary or the label leaves out, such
  as the work finished lately or a note on each landing.
- Multica gives an issue's finishing time without its timeline.
