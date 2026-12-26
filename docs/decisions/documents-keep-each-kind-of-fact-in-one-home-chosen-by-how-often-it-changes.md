---
id: coflight-decision-documents-keep-each-kind-of-fact-in-one-home-chosen-by-how-often-it-changes
title: Documents keep each kind of fact in one home, chosen by how often it changes
status: accepted
created: 2026-12-05
---

# Documents keep each kind of fact in one home, chosen by how often it changes

## Context

The maintainer decided this on 2026-12-05, sharpened it on 2026-12-08, and set the language and style on 2026-12-11.

**2026-12-05: one home per fact.** The maintainer asked:

> 문서들이너무 누적되고 길어지는건 아니야? 모두 현재 기준으로 가치있고 효과적인 정보들이 기록 관리되는건지도 확인해

The glossary, loaded in every session, and `docs/architecture.md` repeated behaviour detail. Changing one behaviour
meant editing six places: guide, design record, decision record, glossary, `docs/architecture.md` and
`docs/premises.md`. `docs/premises.md` was ordered by milestone date, so one topic was scattered. The maintainer chose
"역할대로 한 곳에 모은다 (권장)". On how to keep design records, the maintainer wrote:

> 자주 바뀌지 않는 정보와 바뀌는 정보를 구분해서 관리해야 하지 않아?

The documents' main readers are agents, which read code directly. Code, tests and `--help` already hold behaviour in
one place, and the compiler and tests keep it true.

- Question: "문서가 불어난 근본 원인은 잘 바뀌지 않는 자리(용어집, architecture.md, 설계 기록)에 변경마다 바뀌는 동작의 세부가
  실려, 동작 하나를 바꾸면 그 모두를 고쳤다는 것이다. 정보를 바뀌는 주기로 나눠 한 곳씩 두는 오른쪽 구조로 정리할까? 정리는 이
  구조를 담은 결정 기록과 AGENTS.md 규칙부터 커밋하고, 용어집 → architecture.md → 설계 기록 → premises → 안내서 순서로, 옮기는
  사실마다 새 자리에 있는지 대조하며 한다."
- Options: "바뀌는 주기로 나눈다 (권장)", "기능마다 살아 있는 문서 하나"
- Chosen: "바뀌는 주기로 나눈다 (권장)"

**2026-12-08: what code already says.** The maintainer asked for a review of every document, adding:

> 코드나 디렉토리 파일에서 알수 있는정보는 지침으로 다루지 않아야돼

Several design records of landed milestones contradicted the code, and the rest mostly repeated other places.

**2026-12-11: language and style.** The maintainer asked:

> 우리 모든 기록 문서는 영어로 하는게 어때?

- Question: "repository의 기록 문서(결정 기록, premises, 가이드, README)를 영어로 바꿀까? commit 메시지도 기록이라 함께 정해야
  한다. 대화는 어느 쪽이든 한국어로 남는다."
- Chosen: "문서와 commit 모두 영어 (권장)"

On how documents should read, the maintainer said:

> readme 등의 가이드에 머메이드등도 효과적으로 활용해서 실제 사용자가 이해하기 쉽고 용이하게

> 장황한 산문형식이 아니라 간결하고 핵심기반으로 쉽게 이해할수 잇게 작성해

## Decision

1. **Each kind of fact has one home, chosen by how often it changes.** Other places point to it. `AGENTS.md` § Map
   and `.claude/rules/documents.md` name the homes.
2. **Code is the one home of exact behaviour.** Documents say what the code, the tree, `--help`, the schemas and the
   tests cannot: why, the constraints, upstream facts, the words, the map of parts, and what a person does.
3. **A design record lives only while its milestone is in progress.** It is written when a milestone with something to
   weigh starts, and the plan links to it. It is deleted in the change that lands the milestone. Before that:
   - the maintainer's decisions move into decision records;
   - a rejected alternative that still holds moves to the Alternatives of its decision, or, for a mechanism, to a doc
     comment at the code;
   - what is left to check moves to `docs/premises.md`.
4. **Documents state what holds now, as though it had always been so.** Decision records stay at the level of the
   decision. One that a later decision changes is rewritten to what holds and points to that decision. Git keeps what
   changed and when. Outside a quote, no milestone number or Coflight version appears.
5. **`docs/premises.md` is ordered by topic.** Each row gives the version and the method it was checked by; a row
   checked again is rewritten.
6. **The repository's text is English:** documents, decision records, guides and commit messages. Two kinds of text are
   not: the Korean Coflight writes on Multica where a repository declares it
   ([coflight-writes-on-the-board-in-the-language-the-repository-declares.md](coflight-writes-on-the-board-in-the-language-the-repository-declares.md)),
   and verbatim quotes. `.claude/rules/language.md` holds the rule.
7. **Documents are concise and key-point based.** The point comes first, sentences are short, lists and tables beat
   prose, and a Mermaid diagram stands in where a flow is easier seen than read.

## Consequences

- Changing a behaviour changes code and tests, and the guide when people use that behaviour. A change in a part's
  responsibility also changes its line in `docs/architecture.md`.
- What a landed milestone weighed stays in git. Documents keep the decisions, the rejected alternatives likely to come
  back, and what is still unchecked.
- An agent reading documents as current facts does not revive an old setting or a rejected alternative from a record
  that drifted from the code.
- The conversation with the maintainer stays in Korean; only what is written into the repository is English.

## Alternatives

| Alternative | Why not |
|---|---|
| One living document per feature | Fewer documents, but what was weighed lives only in git, and behaviour sits in both the code and the document, which drift apart |
| A small cleanup only | Stale pins and open lists go, but the per-session cost and the many places to edit stay |
| Update design records on every behaviour change | Design records stay current, but every behaviour change must also edit them |
| Keep landed design records unchanged | Their text drifts from the code, so agents read an earlier weaker setting, or something later accepted, as a rejected alternative. The rule not to edit them was not kept either |

## What would reopen it

- Agents cannot find a part's behaviour from the code alone and keep writing the same explanation into documents.
- The length limits of the glossary and `docs/architecture.md` keep a word or a part from being stated exactly.
- A reason known only from a deleted design record keeps being needed, sending people back through git history.
