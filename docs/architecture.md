# Architecture

The parts, where a new one goes, and why the crates depend on each other as they do. Each part's code
says how it behaves.

## Parts

| Part | Where | Its job |
|---|---|---|
| Contracts | `crates/coflight-contract` | The public contracts' types, each with its JSON Schema (`schemas()`) |
| Rendered contracts | `contracts/` | The schemas `mise run contracts` renders from `coflight-contract`; never edited by hand |
| Multica surfaces | `crates/coflight-multica` | Everything Coflight reads and writes of Multica, through the `multica` CLI alone |
| Processes | `crates/coflight-process` | Running a command within a time limit and ending every process it started; every command Coflight runs goes through it |
| Commands | `crates/coflight-cli`: the `coflight` binary and the wrappers `coflight-claude`, `coflight-codex` | What a person, an agent session, its hooks or a repository's tooling runs in a checkout or for a workspace, and what prepares and confines a Multica run before its agent CLI starts |
| Installer | `install.sh` | Installs the latest release's binaries for the machine it runs on |
| Repository checks | `xtask` | The checks no linter covers, and contract rendering, run as `cargo xtask` |

## Where a new part goes

| New part | Goes in | Its first commit also |
|---|---|---|
| A Rust crate | `crates/coflight-<part>/`, inheriting `[workspace.package]` and `[lints]` | lists it in `ALLOWED` in `xtask/src/boundaries.rs`, with its reason below |
| A public contract | a type in `coflight-contract` with an entry in `schemas()` | the file `mise run contracts` renders into `contracts/` |

## Why the crates depend as they do

`ALLOWED` in `xtask/src/boundaries.rs` says which workspace crate may depend on which.

- `coflight-cli` is where the parts meet: it reads the contract, calls Multica and git, and answers the
  agent CLI's hooks. Nothing depends on it.
- `coflight-contract` depends on no workspace crate: tools built apart from Coflight read its formats,
  so it carries no code that runs anything.
- `coflight-multica` is where Coflight follows Multica, which changes quickly, so the rest of Coflight
  reaches Multica only through it. It depends on `coflight-process` alone, to run the `multica` CLI
  within a time limit as every other command runs.
- `coflight-process` depends on no workspace crate: running a process knows nothing of Coflight's parts.
- `xtask` depends on `coflight-contract` alone, to render the contracts from the crate that owns them.
