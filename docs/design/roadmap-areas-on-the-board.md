# Roadmap areas on the board

People who plan read the board by area: a product, a program, a home. Today the board holds no area,
order or label, so a planner sees one flat column of items, and a run is linked to its item only when
the caller remembers `--parent`.

## Evidence

Read on 2026-12-12 from the dev workspace and two adopting repositories, read only.

- 816 issues in six days; 135 of 163 unfinished issues are item issues. No issue has a label, a
  property, a priority, a date or a stage.
- In one repository the to-do column holds 85 items with nothing to sort or filter them by but the area
  name each title starts with. The roadmap's 20 area files and their order never reach the board.
- In the other, 24 of 143 run issues sit under an item; some missed `--parent` by mistake.
- Both repositories' harness sessions, asked what a planner, a developer and a peer agent need, agreed
  that an area summary in the work-in-flight doc and an area label are worth having. One repository's
  order within an area is the order work takes them; the other's order is only the order rows were
  added.

## Decisions

Decided on 2026-12-12. The session asked four questions, and the person chose these answers:

| Question | Answer |
| --- | --- |
| "roadmap을 묶음([한 repository]의 영역, [다른 repository]의 홈) 단위로 보이게 하는 일을 어디까지 할까? 두 harness 모두 문서의 요약 절과 라벨에 가치가 있다고 답했다. 라벨은 workspace 전체가 함께 쓰는 객체라, 한 번 저장된 보기에 쓰이면 되돌리기 어렵다." | "계약+문서 절+라벨 (권장)" |
| "묶음 안의 순서를 문서에 보일까? [다른 repository]의 `## Next` 순서는 규칙으로 정해진 작업 순서이고, [한 repository]의 행 순서는 추가한 순서일 뿐 우선순위가 아니다." | "선언한 곳만 보인다 (권장)" |
| "`coflight work start`가 새 이슈를 만들 때 roadmap 항목 연결을 반드시 고르게 할까? [다른 repository]에서는 항목 밖 실행이 143개 중 119개이고, 그중 일부는 `--parent`를 빠뜨린 것이다. CLI 계약 변경이라 [한 repository]의 pass도 명시 인자를 더해야 한다." | "반드시 고르게 한다 (권장)" |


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
| A note on the item when a sub-issue lands | The two repositories disagreed; the item already lists its sub-issues, and its closing note gives the reason. Weighed again after a planner has used the board |
| Items finished this week | Multica gives no finishing time but the timeline, and `updated_at` moves on any write; reading every finished item's timeline on each pass costs too much |
| An area for work under no item | Only its repository knows it, and reading branch names or scopes for it would guess |

## What the adopting repositories change

- Each roadmap command gives `area` for its items, from one place. One repository moves the area name
  from its titles' prefix into a declaration per area; the other gives its home's board name and
  `"ordered": true`.
- Each caller of `coflight work start` that creates an issue passes `--parent` or `--no-parent`.
- Tests that hold a copy of a schema record the new one with the release.
