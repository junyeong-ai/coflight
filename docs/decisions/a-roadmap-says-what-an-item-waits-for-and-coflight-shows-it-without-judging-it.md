---
id: coflight-decision-a-roadmap-says-what-an-item-waits-for-and-coflight-shows-it-without-judging-it
title: A roadmap says what an item waits for, and Coflight shows it without judging it
status: accepted
created: 2026-12-14
---

# A roadmap says what an item waits for, and Coflight shows it without judging it

## Context

The maintainer decided this on 2026-12-14.

A started item issue with no sub-issue in progress read the same on the board whatever it stood still for: a
release, an answer, another team's step, or nothing at all, its next step there for anyone to take up. An item that
had not started and could not yet read as ready. A person who does not open git could tell neither whose turn it was
nor what to take up next. A repository that plans in git writes such waits down there already, for its own sessions.

The question was whether a roadmap item gets a field that says, in one line, what it waits for and on whom, which
adds an optional field to a public contract.

- Options: "선택 칸을 더한다 (권장)", "기존 배경 칸에 적는다", "더하지 않는다"
- Chosen: "선택 칸을 더한다 (권장)"

## Decision

1. **A roadmap item may say what it waits for and who brings it**, in the repository's words, one line a wait.
   The repository gives it from where it already keeps its waits and stops giving one that is over.
2. **Coflight shows it and never judges it.** It does not read whether a wait is over, nor act on one: an item that
   waits is started, closed and compared as any other.
3. **The work in flight tells apart an item that waits from one whose next step nobody has taken up**, and counts
   the items not started that wait. An item under which work moves is under way, whatever it names.

## Consequences

- A person sees whose turn it is without opening git, and an item that names nothing is one to take up.
- A wait a repository forgets to take away stays on the board. Its own gate can hold that the wait it prints is one
  its roadmap still has; nobody but people can tell whether it came.

## Alternatives

| Alternative | Why not |
|---|---|
| A flag saying an item is on hold | The repository would have to judge whether the hold is over, which takes a person reading the condition |
| The waits in the brief's background | Only a person who opens the issue sees them, and the work in flight cannot tell a wait from any other line |
| A blocking relation to the issue waited on | An issue finishes when its work lands, often before the release that is waited for, so the wait would end early; and many waits are on no issue |
| A comment each time a wait starts or ends | One more comment on issues whose comments few read; the board's reader needs the state, not its history |
| A check that an item's closing condition is met | It takes a person reading the condition, as the end of a wait does, and it would find the item someone forgot to close rather than say why the others stand still |

## What would reopen it

- Waits that are over stay on the board long enough to mislead the people reading it.
- People need waits sorted by who brings them, which one line of words does not give.
