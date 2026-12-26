# Language

Everything in this repository is English: instructions, documents, decision records, guides, code,
comments, contracts, commit messages and pull request bodies. Two kinds of text are not:

| The text | Language |
|---|---|
| `crates/coflight-cli/src/board_text/ko.ftl`: what Coflight writes on Multica where a repository declares Korean, or a doc is asked for in it | Korean, 합니다체 |
| A person's words, and the questions and answer labels they were shown, quoted in a decision record | as they were said |

What Coflight writes on Multica is in `en.ftl` and `ko.ftl` there and nowhere else in the code. The two say
the same: a change of one changes the other.

Korean terms stay Korean inside an English document where they are values: the glossary's Korean
column, a quoted string.

In Korean text, what git and GitHub name is written as they write it, neither translated nor
transliterated: repository, branch, commit, push, fetch, merge, rebase, tag, remote, worktree, working
tree, trailer, hook, pull request, review, merge queue, release. A particle follows the word's sound
(`branch를`, `commit을`, `repository는`). A state or an ordinary word stays Korean (충돌, 변경, 경로), and
work that reaches its base branch is 반영, not 착지.
