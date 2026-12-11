---
paths:
  - "AGENTS.md"
  - "CLAUDE.md"
  - ".claude/**"
  - ".githooks/**"
  - ".github/**"
  - "mise.toml"
  - "xtask/**"
---

# Harness

The files that tell agents how to work here and the checks that hold it.

- `AGENTS.md` is the one entry document; Codex reads it directly and `CLAUDE.md` imports it. Put a
  convention in `.claude/rules/` with `paths:` naming the files whose edits need it; only a rule for a
  surface with no file (conversation, commit message) has no `paths:`. Codex loads no rule by itself,
  so `AGENTS.md` § Map names every rule file.
- Every `paths:` glob matches at least one tracked file. A rule for a folder that does not exist yet is
  written in the commit that adds the folder's first file.
- A rule states what holds now, in as few lines as the next reader needs, and leaves what a lint or a
  config file holds to them. Name a rule for its concern (`contracts.md`), not its kind.
- A check belongs in `mise run check:fast` when it is fast and in `mise run check` otherwise. One that
  refuses names the file and what to do; one that costs more time than the mistakes it stops is removed.
- CI (`.github/workflows/`) runs the mise tasks a clone runs, so a check is defined once. Each action is
  pinned to its latest release's full commit SHA, with the tag in a comment.
