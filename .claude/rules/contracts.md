---
paths:
  - "crates/coflight-contract/**"
  - "contracts/**"
---

# Contracts

The public contracts are the formats `coflight-contract` owns, as `schemas()` lists them; harness tools
read their schemas under `contracts/`
(`docs/decisions/coflight-is-a-standalone-project-that-harness-tools-integrate-with-one-way.md`).

- **The Rust types are the source.** Change a type, run `mise run contracts`, and commit the files it
  rewrites under `contracts/` with it.
- **A format Coflight reads from git history stays readable in every version it had.** The repository
  contract is read from commits already made, the base commit or the base branch's head, which cannot
  be rewritten, so a new major version is read beside the earlier ones, never in their place.
- **Every other format changes in place.** Only repositories the maintainer controls read or write
  them, and every checkout runs the one Coflight installed globally, so such a format becomes what it
  should be in the release that needs it: nothing is kept for an older reader or writer, and its
  version stays. What tooling relies on beside the formats changes the same way; the guide's
  `docs/guides/local-sessions.md` § What repository tooling relies on states it
  (`docs/decisions/contracts-change-in-place-while-only-repositories-the-maintainer-controls-use-them.md`).
- **Release notes name every change to a contract**, so that the repositories change their tooling with
  the release that needs it.
- **Add a field when the code that reads it lands**, not before.
- A field's or a variant's doc comment becomes its schema description, which editors show the person
  writing the file.
- A format Coflight reads refuses unknown keys and reads `version` before anything else, so a newer
  file is reported as newer rather than as unknown keys.
