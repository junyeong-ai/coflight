# See the work in flight

`coflight work-in-flight` shows the unfinished work of a Multica workspace at once. Use it to find what
waits on a person and what has stopped, without opening issues one by one. It prints Markdown to the
terminal, or writes a Multica doc the team reads together.

## Before you start

- `coflight`, installed as [local-sessions.md](local-sessions.md#install) says.
- The `multica` CLI signed in as a member (`multica login`). It gathers only the issues that sign-in can
  see, and a doc names that person as who gathered it.

## In the terminal

```bash
coflight work-in-flight                          # every project you can see, and the issues in none
coflight work-in-flight --project <project>      # that project only; repeat it to gather several
```

The output is in Korean, as everything Coflight posts is, in this order:

1. What waits on a person to decide (`사람이 정할 일`), each kind under a line saying what the person can
   do.
2. Each project's roadmap by area (`영역별 로드맵`), for a project with an item issue.
3. Issues waiting on other issues (`다른 이슈를 기다리는 이슈`).
4. Issues naming the same scopes (`같은 범위를 내는 이슈`).
5. Work under way (`프로젝트별 진행 중인 작업`), a section per project.

It tells work from plan. A roadmap item stays started from its first piece of work until the roadmap drops it,
so a started item issue that records no branch and that nobody has is only its plan: its work is its
sub-issues, and it shows in the roadmap alone. One somebody has, or that records a branch, is work.

### What waits on a person

Only what nothing but a person ends: the decisions a roadmap leaves people, then what is out of order.

| Kind | What it holds |
|---|---|
| Roadmap items waiting for a decision (`결정을 기다리는 로드맵 항목`) | Item issues whose roadmap [names a decision](repository-contract.md#declare-the-roadmap), started or not, with each decision. Answer in a comment on the issue; it leaves the list once the roadmap stops naming the decision. A `blocked` one is listed here alone |
| Stopped runs (`멈춘 실행`) | Issues an agent or squad holds with no run going, whose last run failed or was cancelled |
| Waiting on no blocker (`차단 이슈 없이 기다리는 이슈`) | Issues in `blocked` with no unfinished blocker, and their latest comment, which says what they wait for when a `coflight work wait` or the branch facts put them there. Do what it says when it is yours to do; no issue finishing frees them. Where the repository's tooling moves the status, it moves on by itself once that is done |
| Issues whose branch is gone (`branch를 찾을 수 없는 이슈`) | Issues whose branch the repository's branch facts told about before and now cannot, while neither the checkout that ran `coflight branches` nor the remote holds it, and since when. Close the issue if its work is over, or move its record to the branch the work went on with `coflight work start --issue <key> --rebind` there |
| Issues left under a finished item (`끝난 로드맵 항목 아래에 남은 이슈`) | Unfinished issues right under an item issue that is done or cancelled, with that item, as when the roadmap gave an item up while work under it waited. Close the issue if its work is over too, or move it with `multica issue update <issue> --parent <item issue>` to the item it goes on under. What such an issue waits on is not listed as waiting on no blocker |
| Roadmap items for a person to close (`로드맵에서 빠져 사람이 닫을 항목`) | Item issues the roadmap no longer plans and which have no unfinished sub-issue, with their status, left open by Coflight because the roadmap cannot tell whether they were done or dropped, or because a person keeps one in `backlog` or in a status of its project's own workflow. Sub-issues outside the gathered projects are not seen |
| Planned items whose issue ended (`계획에 남았는데 이슈가 끝난 로드맵 항목`) | Finished item issues whose roadmap still plans the item, as `coflight roadmap` last found them: people ended the issue, or the work that took it over landed. Reopen it if work remains, or take the item off the roadmap; the next `coflight roadmap` stops listing it either way, so it shows only where `coflight roadmap` runs, such as on a schedule |

An issue left under a finished item is asked about there alone, since whether its work goes on at all
comes before what it waits on, where its branch went or how its run ended.

### Issues naming the same scopes

Pairs of issues naming the same scope, by the rules of scope notices, at least one of them with a
snapshot. Scope notices already tell both issues of each other and nobody is asked to decide anything, so
they are not counted among what waits on a person. Whose scope it is stays undecided.

### The roadmap by area

It sums up the unfinished item issues, by the area each records, those with none last as "영역 없음". An
item the roadmap no longer plans is not counted.

- Per area, how many are under way, waiting (`기다림`), started with nothing under way
  (`진행 중인 하위 이슈 없음`) and not started, and, when the roadmap is ordered, the next item
  (`다음 항목`): the one not started with the lowest place in its area.
- An item is under way while a sub-issue of it is, while it records a branch, or while somebody has it. With
  no work moving, one whose roadmap names [what it waits for](repository-contract.md#declare-the-roadmap) is
  waiting, as a `blocked` one is. One left over is there to take up, may be done, or waits on something the
  roadmap does not say.
- Of the items not started, those whose roadmap names what they wait for follow in brackets: `5 (기다림 2)`.
- The last row, `로드맵 항목 밖의 작업`, is the work under no item issue: work the roadmap plans no item for, or
  linked to none by mistake. Its area is not known, so an area with nothing under way may still have work
  there. Work with an issue above it that was not gathered, finished or in a project not gathered, is not
  counted, and sub-issues in a project not gathered are not seen.
- Then every started item, and every item not started that waits for something, with all it waits for, its
  last record and latest comment, and the scopes it plans. The other items not started are only counted; the board lists
  them.

### Reading the rest

- "(앞 단계)" on an issue waiting on another means the parent's stage order created the wait: it is the
  planned order.
- A blocker in a project not gathered shows only its key and link, since Coflight cannot tell whether the
  doc's readers can see that project.
- An issue not started that records no branch is planned work, so only their count shows.
- The latest comment leaves out what a work verb said of a status the issue is no longer in, so a wait someone
  ended on the board does not show as one that holds.
- The last record is the timeline's last status change or comment, so a publish writing the snapshot does
  not change it. The last run shows only for issues an agent or squad holds.
- The published column shows the scopes of the issue's snapshot with the agent sessions that last
  published it, and its planned scopes
  ([Publish work before you push](local-sessions.md#publish-work-before-you-push)). A snapshot holds while
  its issue is unfinished, so whether its work is still going shows by its status, assignee and runs.
- An item issue somebody has whose roadmap names what it waits for says so in its status column (`기다림: …`):
  the first wait and how many more there are. The roadmap lists them all.
- It reads the timeline of every issue under way, and runs only for those an agent or squad holds. What
  Multica did not give shows as "읽을 수 없음", and the doc's head gives their count.

## As a Multica doc

```bash
coflight work-in-flight --project <project> --new-doc            # create a doc and print its id
coflight work-in-flight --project <project> --doc <doc id>       # rewrite that doc
```

- Every member of the workspace reads a doc, and a guest does not. So a doc needs a chosen project, and is
  refused when any of them is private.
- When the facts gathered match what it last wrote, it writes nothing, so the doc's versions do not pile
  up.
- The `coflight` code block at the doc's end marks a doc Coflight wrote; a doc without it is never
  overwritten. What is added by hand is lost when changed facts rewrite the doc, so leave notes on issues.
- If a write is refused because someone else edited the same paragraph meanwhile, run it again.
- Delete a doc on the Multica web app: Multica lets no CLI sign-in delete docs.
- It gathers only when called. A doc is a copy from that moment, so rewrite it as often as its readers
  need a fresh one, by hand or from a scheduled job whose `PATH` finds `coflight` and `multica`.
