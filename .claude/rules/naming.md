---
paths:
  - "crates/**"
  - "xtask/**"
  - "docs/glossary.md"
  - "Cargo.toml"
---

# Naming

| Position | Form | Example |
|---|---|---|
| Crate | `coflight-<part>`, kebab-case | `coflight-contract` |
| Binary | `coflight`; another command a runtime profile names is `coflight-<what it runs>`, one token, since a runtime profile's command is one: a wrapper names its agent CLI | `coflight-claude`, `coflight-codex` |
| Wire value (JSON field, TOML key, enum tag) | snake_case, via `#[serde(rename_all = "snake_case")]` | `pull_request` |
| Environment variable | `COFLIGHT_<CONCERN>` | `COFLIGHT_BASE_COMMIT` |
| Directory and non-Rust file | kebab-case, English, ASCII | `implementation-plan.md` |

A name says what the thing is in the domain, not how it is built. Do not abbreviate (`message`, not `msg`)
except where the glossary or an outside contract does (`sha`, `url`, `cli`). A file or folder never
carries a date or a counter; order lives in git.

Multica's own values keep Multica's spelling where they cross into Coflight (`MULTICA_TASK_ID`,
`actor_type`); the Rust name for what they hold follows the glossary (`RunId`).
