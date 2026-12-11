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

1. What waits on a person to decide (`사람이 정할 일`).
2. Issues waiting on other issues (`다른 이슈를 기다리는 이슈`).
3. Issues under way, a section per project.
4. Per project, after its issues under way: issues whose publish expired (`게시가 만료되었습니다`).

### What waits on a person

| Kind | What it holds |
|---|---|
| Stopped runs (`멈춘 실행`) | Issues an agent or squad holds with no run going, whose last run failed or was cancelled |
| Waiting on no blocker (`차단 이슈 없이 기다리는 이슈`) | Issues in `blocked` with no unfinished blocker, and their latest comment. Like a `coflight work wait` with only a reason and no `--on`, no issue finishing frees them |
| Roadmap items for a person to close (`로드맵에서 빠져 사람이 닫을 항목`) | Item issues the roadmap no longer plans, which Coflight left because it cannot tell whether they were done or dropped, and which have no unfinished sub-issue. Sub-issues outside the gathered projects are not seen |
| Issues naming the same scopes (`같은 범위를 내는 이슈`) | Pairs of issues naming the same scope, by the rules of scope notices, with at least one snapshot holding. Whose scope it is stays undecided |

### Reading the rest

- "(앞 단계)" on an issue waiting on another means the parent's stage order created the wait: it is the
  planned order.
- A blocker in a project not gathered shows only its key and link, since Coflight cannot tell whether the
  doc's readers can see that project.
- Under way, an issue not started that records no branch is planned work, like a roadmap item, so only
  their count shows.
- The last record is the timeline's last status change or comment, so a publish refreshing the snapshot
  does not change it. The last run shows only for issues an agent or squad holds.
- The published column shows the scopes of a snapshot that holds, and the agent sessions that published
  the work while their publish holds ([Publish work before you push](local-sessions.md#publish-work-before-you-push)).
- An expired publish is work whose checkout did not publish again by the time its last publish promised.
- An item issue the roadmap still plans, in progress with no sub-issue in progress, gets "진행 중인 하위
  이슈 없음" in its status column: the work under it finished and the item waits for the next. Sub-issues
  outside the gathered projects are not seen.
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
- It gathers only when called. A doc is a copy from that moment, so run the `--doc` command from the same
  cron or launchd job as the periodic publish, and readers do not see a stale copy
  ([Adopt Coflight in a repository](repository-contract.md#adopt-coflight-in-a-repository)). That job's
  `PATH` must find `multica`.
