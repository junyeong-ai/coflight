---
id: coflight-decision-repositories-give-what-an-issue-brief-says-and-coflight-draws-it-on-the-board
title: Repositories give what an issue's brief says, and Coflight draws it on the board
status: accepted
created: 2026-12-08
---

# Repositories give what an issue's brief says, and Coflight draws it on the board

## Context

The maintainer decided this on 2026-12-08. The board's brief template (field names, heading shape, what each field
means) lived only in Coflight's guide. Each time it changed, both adopting repositories' harnesses rebuilt their
projection and checks. The maintainer asked:

> 지금 각 저장소에 개별로 기록하는 지침이나 가이드는 어떻게돼?
> 이걸 우리 쪽 도구(mcp, cli, 스킬) 로 제공하는게 가치있을지 검토해줘
> 아니면 유연하게 하기 위해 각 저장소에서 관리하는게 적절할지 경계 분리가 잘 되어있는지 검토해

One repository restated the fields and their meanings in a rules document and judged their shape with a lint, already
out of step with the guide. The other projected the brief from its work plan with its own tool. Both chose their own
source format, whether to publish, area names and glossary. How Multica renders text follows Multica's version, the
board template follows Coflight, and the source format and glossary follow the repository; of these, only the board
template was being reimplemented in every repository.

- Question: "보드 글의 틀(Background, Goal, Non-goals, Impact, Acceptance criteria의 모양과 칸의 뜻)을 누가 맡게 할까? 지금은
  Coflight 가이드에만 있고, [도입을 시험하는 한 repository]과 [도입을 시험하는 다른 repository]가 각자 규칙 문서와 검사로 다시
  구현한다. 그래서 오늘처럼 틀이 바뀔 때마다 두 하네스가 따로 고치고, [도입을 시험하는 한 repository] 규칙은 이미 어긋났다."
- Options: "칸은 저장소, 모양은 Coflight (권장)", "Coflight는 검사만 제공", "지금처럼 가이드만"
- Chosen: "칸은 저장소, 모양은 Coflight (권장)"

## Decision

1. **The repository gives a brief's content as a list per field, and Coflight draws it on the board.** Every path that
   creates an issue takes a brief.
2. **Coflight owns the shape:** the fields' names and order, how they are drawn, whether a field is empty, and whether
   an entry is one line. Coflight does not edit what a field says.
3. **The repository owns the rest:** the source format and its checks, whether to publish, areas and glossary, and
   whether each field reads well to people.

## Consequences

- When the template changes, one Coflight release changes every repository's board. Repositories rebuild no
  projection.
- Repositories need no shape check and no rules restating what the fields mean. The contract schema's descriptions
  and the guide say what each field means.

## Alternatives

| Alternative | Why not |
|---|---|
| Coflight only provides the check | The check lives in one place, but each template change still rebuilds every repository's projection |
| The guide alone | Every template change is reimplemented per repository, and drift piles up |
| Teach the template with a skill | Codex sessions and the repositories' projection scripts do not read it, and it is one more copy of the guide |
| A board title field in the brief | The item's title is already the board's title; two places would drift apart |

## What would reopen it

- A repository needs a field or shape on the board that Coflight does not draw. Then whether to add a field or reopen
  free-form text is decided.
