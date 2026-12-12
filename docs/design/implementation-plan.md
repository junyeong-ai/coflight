# Implementation plan

Only what has not landed, in order.
[coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md](../decisions/coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md)
sets what lies at the center.

## Roadmap areas on the board

Comes first: a person who plans reads the board by area, and a trial with one rests on it.
[roadmap-areas-on-the-board.md](roadmap-areas-on-the-board.md) weighs it.

## Board text in English and Korean

Comes next.

Decided on 2026-12-11. The person said:

> 멀티카를 지원하다보니까 다국어도 지원하면 좋을 것 같은데 이건 작업이 많이 복잡할까? 일단 영어, 한국어로만 하고

> 그리고 설정기반으로 언어 템플릿도 사용자가 지정해서 오버라이드 하게 하면 어떨까?

The session asked two questions, and the person chose these answers:

| Question | Answer |
| --- | --- |
| "Coflight가 Multica에 쓰는 문구(지금은 한국어 고정, 제품 코드 134줄)를 영어·한국어로 고를 수 있게 할 때, 언어는 어디서 정할까? Multica에는 언어 설정이 없다. […]" | "coflight.toml의 language, 기본 영어 (권장)" |
| "사용자가 설정으로 문구 템플릿을 덮어쓰는 기능을 언제 만들까? 만들면 문구의 이름과 변수가 공개 계약이 돼서, Coflight가 문장을 고칠 때마다 덮어쓴 파일이 깨질 수 있고 버전·판정·대체 규칙이 함께 필요하다." | "지금은 형식만 열어 둠 (권장)" |

What this means:

- `language` in `coflight.toml` picks the language Coflight writes on Multica in. The default is English.
- The English and Korean catalogs are built in, in Project Fluent format, embedded in the binary.
- A test holds that both catalogs have the same messages with the same variables.
- What a machine reads stays outside the catalogs: the ```` ```coflight ```` marker block, `/note` and
  mention links.
- A Korean particle is chosen by the final sound of the word before it. This also fixes `ended` in
  `crates/coflight-cli/src/scope_notice.rs`, which always writes "이" after an issue key, wrong for a key
  such as `APP-12`.
- Overriding a catalog from configuration is not built now. The Fluent format keeps it a small later step.
- Scale: about 134 lines of product text in 10 files, and 92 lines of tests.

## Measure real use again

On 2026-12-20, read again the issues and timelines of a workspace in use, and the git history of the repositories in
it. What is found is written here and in the decision records as the need it shows, naming and describing none of them.

- **Count the cases where scope notices, questions and new comments changed what the work did.** Count scope
  notices together with the snapshots that carried scopes: where branches that print such scopes are rare
  or absent, notices are zero even though the feature works. In a repository that publishes as scopes the
  conflicts that cost something real, such as migration numbers, see whether a scope notice caught those
  conflicts before they landed.
- **Count the real conflicts.** Merge each merge in the period again from its two parents
  (`git merge-tree`) to find the merges that conflicted, and judge whether each conflict could have been
  seen in advance: both issues were in progress together and both branches were pushed. Count them and the
  kinds of paths (work plans, source and tests, rules, generated files), and count separately the conflicts
  that, seen in advance, would have changed the landing order or when work started, such as source and rule
  conflicts where two branches changed the same unit or the same decision in different directions.
- **Judge.** Compare the first count with what would reopen the decision record that set the center. From
  the second count, and from where a prediction would be read, decide
  whether to build conflict prediction between branches in progress.
