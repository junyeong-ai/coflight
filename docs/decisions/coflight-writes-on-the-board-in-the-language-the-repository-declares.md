---
id: coflight-decision-coflight-writes-on-the-board-in-the-language-the-repository-declares
title: Coflight writes on the board in the language the repository declares
status: accepted
created: 2026-12-11
---

# Coflight writes on the board in the language the repository declares

## Context

The maintainer decided this on 2026-12-11. Coflight writes on Multica for the people who follow the board, and text in
one language keeps every team that reads another from adopting it. The maintainer asked:

> 멀티카를 지원하다보니까 다국어도 지원하면 좋을 것 같은데 이건 작업이 많이 복잡할까? 일단 영어, 한국어로만 하고

> 그리고 설정기반으로 언어 템플릿도 사용자가 지정해서 오버라이드 하게 하면 어떨까?

- Question: "Coflight가 Multica에 쓰는 문구(지금은 한국어 고정, 제품 코드 134줄)를 영어·한국어로 고를 수 있게 할 때,
  언어는 어디서 정할까? Multica에는 언어 설정이 없다. […]"
- Chosen: "coflight.toml의 language, 기본 영어 (권장)"
- Question: "사용자가 설정으로 문구 템플릿을 덮어쓰는 기능을 언제 만들까? 만들면 문구의 이름과 변수가 공개 계약이 돼서,
  Coflight가 문장을 고칠 때마다 덮어쓴 파일이 깨질 수 있고 버전·판정·대체 규칙이 함께 필요하다."
- Chosen: "지금은 형식만 열어 둠 (권장)"

## Decision

1. **The repository contract declares the language**, English or Korean, and English is the default. It is read at the
   head of the base branch, not where a branch started, so that a board is not written in two languages until every
   branch is rebased.
2. **A work in flight doc has a language of its own**, given when it is made and kept until it is changed. It may gather
   several repositories and is rewritten where there is no checkout, so no one contract says it.
3. **Each language's words are one Project Fluent file built into the binary.** The two files hold the same messages
   with the same variables.
4. **What a machine reads is the same in every language:** the markers, `/note`, mention links and the reports.
5. **Coflight translates nothing people write.** A title, a message or a brief's entry is shown as given.
6. **What a command prints in the terminal is in English**, like the rest of the repository, except the work in flight,
   which is what a doc holds.

## Consequences

- A repository whose board is read in Korean declares it before Coflight first writes there.
- A Korean sentence is worded so that no particle that changes with the sound before it follows a variable. The rule
  costs a rewording now and then, and no sentence is wrong for a key or a branch name that ends in an unforeseen sound.
- A contract that cannot be read at the head of the base branch stops every command that writes on an issue, not only
  those that need its commands, until it is fixed there. `coflight validate` in the repository's gate keeps such a
  contract from landing.

## Alternatives

| Alternative | Why not |
|---|---|
| Let a repository override the words | Every message's name and variables become a public contract, and rewording one breaks the files that override it. The Fluent format keeps this a small later step |
| Choose a Korean particle by the last sound of the word before it | A key, a branch or an English word has no spelling that tells its sound, so the choice is a guess |
| The machine's locale | Hooks and scheduled jobs run with no locale of a reader's, and one issue would be written in as many languages as people work on it |
| Fall back to English when the contract cannot be read | The board turns to another language with nobody told why |

## What would reopen it

- A team needs a third language, or a wording of its own.
- One repository's board is read by people who share no language.
