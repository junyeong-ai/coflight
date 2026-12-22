---
id: coflight-decision-roadmaps-show-their-areas-on-the-board-and-a-started-issue-says-where-it-goes
title: Roadmaps show their areas on the board, and a started issue says where it goes
status: accepted
created: 2026-12-12
---

# Roadmaps show their areas on the board, and a started issue says where it goes

## Context

The maintainer decided this on 2026-12-12, after asking whether the board lets people grasp the progress of the work
and the roadmap.

- A roadmap of any size puts tens of items in one column, with nothing to sort or filter them by but an area name
  each title starts with.
- A started issue that gave no parent read the same whether its work belonged under no item or the parent had been
  forgotten.
- Some roadmaps list an area's items in the order work takes them; in others the order is only the order rows were
  added.

Three questions followed:

| Question | Answer |
| --- | --- |
| How far to go in showing a roadmap by area, given that a label is shared by the whole workspace and hard to take back once a saved view uses it | "계약+문서 절+라벨 (권장)" |
| Whether the doc shows the order within an area | "선언한 곳만 보인다 (권장)" |
| Whether `coflight work start` must be told which item a new issue goes under, a change to the CLI's contract | "반드시 고르게 한다 (권장)" |

On 2026-12-18 the maintainer weighed a view of the work finished lately again, while no one outside the sessions read
the board, and chose "둘 다 보류하고 이유 기록 (권장)".

On 2026-12-22 the maintainer had the doc tell work from plan. An item stays started from its first piece of work until
the roadmap drops it, so at any time most started items have nobody on them. Counted as issues under way, and each
listed for a person to settle, they read as work, hid the few things only a person ends, and left an area whose work
sits under no item looking still. The maintainer said:

> 우리는 범용도구로서 가치가 있어야돼 특정 요구사항이나 저장소에 너무 특화되거나 의존적이지 않도록 한번더 심층 분석하고 최종 작업 계획해

## Decision

1. **A roadmap item may name its area, and a roadmap may say its order is the order work takes them.**
   The repository names an area in one place and gives it with each item. Coflight reads no title
   prefix and no scope to find one.
2. **An area shows as a workspace label of the same name** on the item's issue and its unfinished
   sub-issues, and on an issue `coflight work start --parent` starts. Coflight creates a missing label
   and never deletes, renames or recolours one.
3. **The work-in-flight doc sums up each project's roadmap by area:** the items under way, waiting,
   started with nothing under way and not started, the next item where the roadmap is ordered, how much
   work sits under no item, and each item started or waiting with all it awaits.
   - An item nobody has and no branch carries is plan, not work. It shows in the roadmap alone, and one
     that rests between its pieces of work is asked of nobody.
   - One somebody has is work with or without a branch, since people work on items no branch carries.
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
| A note on the item when a sub-issue lands | The item already lists its sub-issues, and its closing note gives the reason |
| Items finished this week | A finished issue says its work landed on the base branch, not that its users have it, so the view would be read as what shipped; work under no item would show under no area; and Multica gives no finishing time but the timeline, and `updated_at` moves on any write, so each pass would read every finished issue's timeline |
| An area for work under no item, from its scopes or branch name | Only the repository knows it, and reading either would guess |
| An area given to `coflight work start` for work under no item | One change often reaches several areas, so each start would guess one, and a repository with no areas gains nothing |
| Ask a person about each started item with nothing under way | It is a plan's ordinary state, so the list grows with the roadmap, and what is out of order is passed over in it |
| Coflight reads the area from each title's prefix | Ties Coflight to a title grammar, and leaves the name in two places |
| `--outside-roadmap` for work under no item | Misreads work under a row a repository keeps off the board |

## What would reopen it

- A person who plans, using the board for a week while most work sits under an item, needs what the summary
  or the label leaves out, such as the work finished lately or a note on each landing.
- Multica gives an issue's finishing time without its timeline.
