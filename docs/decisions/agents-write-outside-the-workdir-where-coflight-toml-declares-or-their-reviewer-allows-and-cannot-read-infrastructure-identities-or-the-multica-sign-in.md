---
id: coflight-decision-agents-write-outside-the-workdir-where-coflight-toml-declares-or-their-reviewer-allows-and-cannot-read-infrastructure-identities-or-the-multica-sign-in
title: Agents write outside the workdir where coflight.toml declares or their reviewer allows, and cannot read infrastructure identities or the Multica sign-in
status: accepted
created: 2026-11-29
---

# Agents write outside the workdir where coflight.toml declares or their reviewer allows, and cannot read infrastructure identities or the Multica sign-in

## Context

The maintainer decided this on 2026-11-29, after deciding that a run's agent starts without permission prompts inside
its sandbox
([agents-run-without-permission-prompts-inside-their-sandbox.md](agents-run-without-permission-prompts-inside-their-sandbox.md)).
Four questions remained.

1. **Who declares write paths outside the workdir.** These are tool caches, such as a pnpm store or
   `~/.cargo/registry`. Setup commands run outside the sandbox, so only commands the agent runs itself need them. Of
   the repository's config file (recommended), the machine owner, or both, the maintainer chose the repository's
   config file. Codex reads only the `.codex/config.toml` of a project a person trusted, and a run's checkout is never
   trusted; the same paths would also be written once per agent CLI. So the file is `coflight.toml`.
2. **Whether to add deny rules for push and merge.** Deny rules such as `Bash(git push *)` exist only in Claude Code
   and stop only the common calls: `sh -c` or a full path passes.
   - Options: "더하지 않는다 (권장)", "Claude Code에 거부 규칙"
   - Chosen: "더하지 않는다 (권장)"
3. **Whether to block reading credential files.** With writes confined but reads and the network open, an agent that
   read someone's attached reference could read `~/.ssh` or cloud credentials and send them out. Both agent CLIs can
   hide given paths and environment variables.
   - Options: "정해 둔 자격을 막는다 (권장)", "막지 않는다", "홈 전체 읽기를 막는다"
   - Chosen: "정해 둔 자격을 막는다 (권장)"
4. **Which credentials to hide.** On macOS the keychain was readable inside both sandboxes, and `gh` and git keep
   credentials there, so hiding files did not stop push or merge ([premises.md](../premises.md#the-claude-code-sandbox),
   [premises.md](../premises.md#the-codex-sandbox)). Either way the daemon owner's Multica sign-in is hidden: writes with
   that personal token are recorded as `member`, so an agent that read it could move statuses and comment as if the
   owner had ([premises.md](../premises.md#the-actor-of-a-write)).
   - Options: "인프라 신원과 로그인 (권장)", "처음 고른 목록 그대로"
   - Chosen: "인프라 신원과 로그인 (권장)"

## Decision

1. **The repository contract's `[[writable]]` declares where an agent writes, without review, outside the workdir and
   the temporary folder.** Anywhere else, only a rerun the agent CLI's reviewer allows writes. The repository contract
   is read at the base commit, not the run's branch, so an agent that edits and commits `coflight.toml` widens nothing
   for that issue's runs.
2. **Coflight adds no deny rules for push and merge.** The agent commits and pushes by the repository's harness. What
   enters the base branch is bounded by the forge's branch protection and by what the credentials may do.
3. **The agent CLI's commands and file tools cannot read infrastructure identities or the Multica sign-in.**
   - Hidden: credential files and environment variables of shells, clouds, clusters, container registries and secret
     stores; both agent CLIs' own sign-in files and API keys; the daemon owner's Multica sign-in.
   - Open: forge and package registry credentials. Dependencies need them, and on macOS the keychain reaches them
     anyway.
   - Open: the run token. Multica's agent writes to the issue with it, and Multica records those writes as the
     agent's.

## Consequences

- A repository lists its agents' tool cache paths in `coflight.toml`, both the macOS and the Linux path where they
  differ. A command writing an unlisted path runs only as a rerun the reviewer allows, and opens without review only
  for runs after the edited `coflight.toml` reaches the base branch.
- An opened cache is shared with the owner's other runs. An agent that corrupts it affects them too.
- The agent cannot use kubectl, cloud CLIs, ssh or terraform as the owner. A run that needs them fails.
- The agent reaches Multica with the run token. It cannot read the owner's personal token file, but a deliberate
  attempt to pull the owner's session from an unhidden place, such as the keychain or a browser, is not stopped.

## Alternatives

| Alternative | Why not |
|---|---|
| The daemon owner declares write paths per machine | Every person must discover the repository's tool caches, and the same issue works on one machine and fails on another |
| Both the repository and the owner declare them | Two places to declare, so a blocked run means working out which one to fix |
| Add push and merge deny rules to Claude Code | A rule that can be bypassed looks like a boundary, and Codex has no equivalent |
| Hide no credentials | While the owner is away, the agent could act on the owner's clusters and clouds, and move issues in the owner's name |
| Block reading the whole home directory and open what is needed | Toolchains and caches must be opened one by one, so a first adoption keeps blocking runs |
| Hide forge credentials too | On Linux, push and private git dependencies break together; on macOS the keychain still reaches them. The same issue behaves differently per OS |

## What would reopen it

- Cache paths differ per person, so the paths in `coflight.toml` often block runs.
- An agent acts on an outside system with a credential outside the hidden list.
- An agent acts with the owner's Multica identity.
- The agents' sandboxes gain a way to hide the keychain.
