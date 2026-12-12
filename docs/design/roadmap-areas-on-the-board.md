# Roadmap areas on the board

People who plan read the board by area: a product, a program, a home. Today the board holds no area,
order or label, so a planner sees one flat column of items, and a run is linked to its item only when
the caller remembers `--parent`.

## What a planner meets

- A roadmap of any size puts tens of items in one column, with nothing to sort or filter them by but an area name
  each title starts with.
- A started issue that gave no parent read the same whether its work belonged under no item or the parent had been
  forgotten.
- Some roadmaps list an area's items in the order work takes them; in others the order is only the order rows were
  added.

## Decisions

Decided on 2026-12-12. Three questions, and what the maintainer chose:

| Question | Answer |
| --- | --- |
| How far to go in showing a roadmap by area, given that a label is shared by the whole workspace and hard to take back once a saved view uses it | "계약+문서 절+라벨 (권장)" |
| Whether the doc shows the order within an area | "선언한 곳만 보인다 (권장)" |
| Whether `coflight work start` must be told which item a new issue goes under, a change to the CLI's contract | "반드시 고르게 한다 (권장)" |

## Design

### The roadmap gives each item its area

- `coflight-roadmap-items.v1` changes in place. A planned item gains `area`: one line, the name people
  know the item's part of the roadmap by, such as a product or a program. It is optional, so a roadmap
  that gives none keeps working; its items show under no area.
- The document gains `ordered`, `false` when absent. `true` says that within an area the items are listed
  in the order work takes them.
- The repository owns the name in one place. Coflight reads neither a title's prefix nor a scope's
  syntax to find an area.

### The board carries it

- An item issue records its area as `coflight.roadmap_area`, and, when the roadmap is ordered, its place
  in its area, counted from 1, as `coflight.roadmap_order`. The roadmap pass writes them like the other
  fields, only when they differ.
- Each area is a workspace label of the same name. The pass creates a missing one, with one colour, and
  never deletes or recolours a label: people may use it, and a name is unique in a workspace.
- The pass keeps the area's label on each item issue and on its unfinished sub-issues, and takes the
  label of an area the item left off them. `coflight work start --parent` puts the item's area label
  on the issue it starts. Work under no item gets none.
- Attaching a label leaves nothing in an issue's timeline, so the labels add no comment or notice.

### The work-in-flight doc summarises it

- A section per project: for each area, how many items are under way, waiting and not started, and,
  for an ordered roadmap, the next item not started.
- The items under way or waiting are listed by area with how many of their sub-issues are unfinished.
  Items not started are counted, not listed: the board lists them.
- How many unfinished runs sit under no item, per project.

### A new issue says whether it is roadmap work

`coflight work start` refuses to create an issue unless it is given `--parent <item>` or
`--no-parent`, which states only that the issue goes under no item the board shows, so it fits work
the roadmap plans no item for and work under a row kept off the board. Linking an existing issue, or
calling again on a branch an issue records, asks for neither.

## Not done

| What | Why |
| --- | --- |
| Board column order (`position`) | Where the order is not the order work takes them, showing it states a priority nobody set |
| A note on the item when a sub-issue lands | The item already lists its sub-issues, and its closing note gives the reason. Weighed again after a planner has used the board |
| Items finished this week | Multica gives no finishing time but the timeline, and `updated_at` moves on any write; reading every finished item's timeline on each pass costs too much |
| An area for work under no item | Only its repository knows it, and reading branch names or scopes for it would guess |

## What a repository changes

- Its roadmap command gives `area` for its items, from one place, and `"ordered": true` where its order is
  the order of work.
- Each caller of `coflight work start` that creates an issue passes `--parent` or `--no-parent`.
- Tests that hold a copy of a schema record the new one with the release.
