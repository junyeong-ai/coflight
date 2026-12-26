---
id: coflight-decision-a-roadmap-says-what-an-item-waits-for-and-coflight-shows-it-without-judging-it
title: A roadmap says what an item waits for, and Coflight shows it without judging it
status: accepted
created: 2026-12-14
---

# A roadmap says what an item waits for, and Coflight shows it without judging it

## Context

The maintainer decided this on 2026-12-14, and on 2026-12-26 that the decisions left to people are told apart.

A started item issue with no sub-issue in progress read the same on the board whatever it stood still for: a
release, an answer, another team's step, or nothing at all, its next step there for anyone to take up. An item that
had not started and could not yet read as ready. A person who does not open git could tell neither whose turn it was
nor what to take up next. A repository that plans in git writes such waits down there already, for its own sessions.

The question was whether a roadmap item gets a field that says, in one line, what it waits for and on whom, which
adds an optional field to a public contract.

- Options: "선택 칸을 더한다 (권장)", "기존 배경 칸에 적는다", "더하지 않는다"
- Chosen: "선택 칸을 더한다 (권장)"

On 2026-12-26 the question was how a decision people have to make reaches them. Written as a wait, it stood in the
roadmap's table among other teams' steps and releases, while what waits on a person to decide, which the work in
flight opens with, held none of it: one line of words does not say whether a person reading the board can end it.

- Question: "로드맵에서 사람의 답을 기다리는 항목[…]이 '사람이 정할 일'에 나오지 않는다. 지금 형식은 사람의 결정과 다른 팀의 작업을
  구분하지 못하기 때문이다. 로드맵 형식에 '사람이 정할 것' 칸을 더할까?"
- Options: "선택 칸을 더하기 (권장)", "기다리는 항목을 모두 위로", "지금대로 두기"
- Chosen: "선택 칸을 더하기 (권장)"

## Decision

1. **A roadmap item may say what it waits for and who brings it**, in the repository's words, one line a wait.
   The repository gives it from where it already keeps its waits and stops giving one that is over.
2. **A decision people have to make, and can make now, is given apart from what the item waits for.** The work in
   flight asks for each first among what waits on a person. One that something else has to come before is a wait until
   then, so the repository says when to ask and Coflight never works it out.
3. **Coflight shows it and never judges it.** It does not read whether a wait is over, nor act on one: an item that
   waits is started, closed and compared as any other.
4. **The work in flight tells apart an item that waits from one whose next step nobody has taken up**, and counts
   the items not started that wait. An item under which work moves is under way, whatever it names.

## Consequences

- A person sees whose turn it is without opening git, and an item that names nothing is one to take up.
- What waits on a person holds the decisions a roadmap asks for, so whoever decides need not read the roadmap's table.
- A wait or a decision a repository forgets to take away stays on the board. Its own gate can hold that the wait it prints is one
  its roadmap still has; nobody but people can tell whether it came.

## Alternatives

| Alternative | Why not |
|---|---|
| List every item that waits among what waits on a person | Most waits are on another team or a release, which nobody reading can end, and they bury the decisions |
| Read from the words of a wait whether a person decides it | A guess over people's writing, wrong in any other phrasing or language |
| A flag saying an item is on hold | The repository would have to judge whether the hold is over, which takes a person reading the condition |
| The waits in the brief's background | Only a person who opens the issue sees them, and the work in flight cannot tell a wait from any other line |
| A blocking relation to the issue waited on | An issue finishes when its work lands, often before the release that is waited for, so the wait would end early; and many waits are on no issue |
| A comment each time a wait starts or ends | One more comment on issues whose comments few read; the board's reader needs the state, not its history |
| A check that an item's closing condition is met | It takes a person reading the condition, as the end of a wait does, and it would find the item someone forgot to close rather than say why the others stand still |

## What would reopen it

- Waits that are over stay on the board long enough to mislead the people reading it.
- People need the other waits sorted by who brings them too, which one line of words does not give.
