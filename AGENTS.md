# Coflight

Coflight shows and coordinates the work in flight across checkouts, people and repositories, on Multica.
People work in Claude Code or Codex sessions at the root of their own checkouts, where the repository's
harness applies; the repository's own tooling commits, checks and opens pull requests; the `coflight`
command keeps each piece of work on its Multica issue, where the team follows it. Unattended runs, sessions
with no person in them, start through wrappers that check the issue's branch out and confine the agent CLI.
`docs/decisions/coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md`,
`docs/decisions/people-work-in-local-sessions-and-the-multica-issue-is-what-the-team-shares.md` and
`docs/decisions/coflight-runs-on-multica-through-the-surfaces-it-promises.md` set the product's scope.

This repository is built mostly by agents. Its structure is chosen so an agent can find the one place a
fact lives, and so a mistake is caught by a check rather than by a reader.

## Map

Each kind of fact has one home, chosen by how often it changes
(`docs/decisions/documents-keep-each-kind-of-fact-in-one-home-chosen-by-how-often-it-changes.md`). Find it
before writing a fact again, and point to it instead.

| The fact | Its home |
|---|---|
| The word for a concept | `docs/glossary.md` (below) |
| How a name, a file or a commit is formed | `.claude/rules/naming.md`, `.claude/rules/commits.md` |
| Which language a sentence is written in | `.claude/rules/language.md` |
| How Rust here is written | `.claude/rules/rust.md` |
| How a public contract changes | `.claude/rules/contracts.md` |
| How the rules, hooks and checks are kept | `.claude/rules/harness.md` |
| How a document is kept | `.claude/rules/documents.md`, `.claude/rules/decision-records.md` |
| Why the scope or a boundary is as it is | `docs/decisions/`, at the level of the decision, not its mechanism |
| What comes next | `docs/design/implementation-plan.md`, until it lands |
| What a milestone not yet landed weighs | its design record in `docs/design/`, until it lands |
| The parts, where a new one goes, and why the crates depend as they do | `docs/architecture.md` |
| A public format | its type in `coflight-contract`, rendered into `contracts/` |
| What a person does with Coflight | `docs/guides/`, one guide per task |
| What Multica and the agent CLIs do, as Coflight relies on it | `docs/premises.md`, by topic |
| Exactly how a part behaves | its doc comments and tests, and `coflight --help` |

## Vocabulary

@docs/glossary.md

## How to work

- **Find the sibling first.** Mirror the closest pattern here; say so when there is none.
- **Couple to nothing but what Coflight runs on.** Multica and the agent CLIs (Claude Code, Codex) are
  named. Code, documents and commits neither name nor describe any other repository: not its paths or
  identifiers, how it works or what was counted in it. What its use shows is written as the need any
  repository could have. No organization's domain, address or network detail appears in them either; an
  example uses `example.com`, and an issue key `APP-12`.
- **Small reversible steps.** Change one thing and commit it. Committing on a branch is pre-authorized;
  never commit on `main`.
- **Implement as though it had always been this way.** Delete what a change replaces, update every
  consumer in the same change, and leave no compatibility shim or comment about what the code used to do.
- **A recurring, checkable mistake earns a check.** Add it to `xtask` or a lint rather than a sentence,
  when the check costs less than the mistakes it stops.
- **Change approach after two failures from the same cause.** Report instead of trying a third time.
- **Never bypass a check.** No `--no-verify`, no deleting or weakening a test to get past it.

## Verification

```bash
mise run setup        # once per clone
mise run check:fast   # what a commit runs
mise run check        # before a push
mise run contracts    # after changing a type a contract is rendered from
```

A release is a version tag. Raise `version` in `[workspace.package]`, push that commit to `main`, and once
its check passes, push an annotated tag `v<version>` whose subject is the release's title and whose body
is its notes.
