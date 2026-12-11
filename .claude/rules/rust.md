---
paths:
  - "crates/**/*.rs"
  - "xtask/**/*.rs"
  - "Cargo.toml"
  - "crates/*/Cargo.toml"
  - "xtask/Cargo.toml"
---

# Rust

`rustfmt`, `clippy` and `[workspace.lints]` hold what they can; this rule is what they cannot.

## Errors

- A library crate returns its own `thiserror` enum whose variants name what the caller can act on.
  `anyhow` appears only in a binary's `main` and in `xtask`.
- No `unwrap` or `expect` outside tests, except on an invariant the code just established, with an
  `expect` message stating it.
- A fallback that changes the meaning of a result is a distinct variant or `Option`, never a default
  value that looks like success.
- An error names its cause in its message, since the command line, the JSON reports and the comments
  on an issue show the message alone. It does not also return the cause from `source()`, which a
  reporter walking the chain shows again: a named field holding the cause is `cause`, and a
  conversion `?` needs is an explicit `From`. `cargo xtask check` refuses `#[source]`,
  `#[from]` outside `#[error(transparent)]` and a field named `source`.

## Types

- A value with its own rules gets a newtype (`CommitSha`, `Timeout`); a raw `String` or `u64` that
  could be confused with another field does not cross a module boundary.
- A state with distinct cases is an enum, not booleans or an optional field that means "the other case".
- A serialized type lives in the crate that owns its format; a crate does not serialize another crate's
  internal types.

## Shape

- A crate has one responsibility, which its `lib.rs` doc comment states; its `Cargo.toml` `description`
  names it in a phrase, without a list.
- `pub` is the crate's contract; prefer `pub(crate)`.

## Dependencies

- Add a dependency to `[workspace.dependencies]` at the version the registry reports that day, then
  `name.workspace = true` in the crate.
- Prefer a crate already in `Cargo.lock` to a new one for the same job.

## Tests

- Test the behaviour a caller sees: a file's parse error, a check's refusal, a command's exit code.
- A guard's test exercises the rejected input and asserts the rejection.
- Integration tests go in `tests/`; unit tests sit in a `#[cfg(test)] mod tests` at the end of the file.
- A test that needs an agent CLI, a network or a Multica server does not run in `mise run check`; the
  change that needs it is verified against the real thing, and `docs/premises.md` keeps what was found.
