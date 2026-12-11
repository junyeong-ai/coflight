---
id: coflight-decision-agents-run-without-permission-prompts-inside-their-sandbox
title: Agents in a run start without permission prompts inside their own sandbox
status: accepted
created: 2026-11-29
---

# Agents in a run start without permission prompts inside their own sandbox

## Context

The maintainer decided this on 2026-11-29 and opened reruns on 2026-12-05. It concerns the runs a wrapper starts: work
handed to a Multica agent with no person present. Coflight puts no sandbox on local sessions
([people-work-in-local-sessions-and-the-multica-issue-is-what-the-team-shares.md](people-work-in-local-sessions-and-the-multica-issue-is-what-the-team-shares.md)).

**2026-11-29: no prompts, inside the sandbox.** While setting how the agent CLI starts, the maintainer asked:

> 그리고 우리도 작업할때 --dangerously-skip-permissions 로 클로드코드나 코덱스가 동작하게 할순 없어? 그게 전체 작업에 유리할것 같은데
>
> 작업에 따라서 지정된 권한보다 더 필요할수도 있고 한데
> 그리고 로컬에서는 바이패스모드로 사용하는게 친숙하고
>
> 클로드코드나 코덱스의 샌드박스만 적용하면 되지 않을까? 그리야 린트나 인터프리터도 동작시킬수 있잖아 그리고 샌드박스에서도 네트워크모드는 허용해야해 작업간에 네트워크 접근도 필요할거야
>
> […] 작업 효율성을 좀더 가치있게 다루자

Relying on the repository's allow list alone, Claude Code runs interpreters and network commands only when they are
listed and the checkout is trusted, and Codex has no network. In bypass mode the repository's deny rules and hooks
still apply, and the agent CLI's sandbox confines shell writes while leaving interpreters and the network open. The
session confirmed this on both agent CLIs ([premises.md](../premises.md#the-claude-code-sandbox),
[premises.md](../premises.md#the-codex-sandbox)).

- Options: "개발자 기계는 샌드박스 (권장)", "어디서나 우회", "Claude Code는 auto 모드"
- Chosen: "개발자 기계는 샌드박스 (권장)"

**2026-12-05: reruns the reviewer allows.** Headless browsers and nested agent CLIs were measured failing inside the
sandbox ([premises.md](../premises.md#browsers-and-nested-agent-clis-in-the-sandbox)). The maintainer said:

> 도구로 하는것도 좋지만 동시에 에이전트도 너무 엄격하지 않게 [들이려는 다른 저장소] 처럼 풀어도되지 않을까?
>
> 우리가도 너무 엄격하게 할 필요는 없을것 같아

The session measured letting each agent CLI's reviewer judge the rerun of a blocked command outside the sandbox
([premises.md](../premises.md#reruns-outside-the-sandbox-and-the-reviewer)).

- Options: "두 CLI 모두 리뷰어 판정으로 푼다 (권장)", "Codex만 푼다", "저장소가 켠다 (기본은 엄격)", "풀지 않는다"
- Chosen: "두 CLI 모두 리뷰어 판정으로 푼다 (권장)"

With reruns open, Claude Code does not lock the sandbox entries of project settings committed on the branch. Told
this, the maintainer chose to compensate and open them anyway.

- Options: "보완해서 두 CLI 모두 푼다 (권장)", "Codex만 푼다", "풀지 않는다"
- Chosen: "보완해서 두 CLI 모두 푼다 (권장)"

What a run's agent does is in
[coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md](coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md).

## Decision

1. **The wrapper starts the agent CLI without permission prompts and does not rely on the repository's allow list.**
   The repository's deny rules and hooks still apply.
2. **The boundary is the agent CLI's sandbox.**
   - Shell commands write only in the workdir, the temporary folder, the writable paths the repository contract
     declares, and the checkout's git directory, which commits need. They do not write the git directory's config and
     hooks, because git outside the sandbox runs what is planted there.
   - A command the sandbox blocks reruns outside it only when the agent CLI's reviewer allows. The daemon accepts every
     approval request it gets, so no setting sends the request to the daemon.
   - Agent CLI settings committed on the branch cannot widen the sandbox. If they widen it beyond the base commit's,
     the run does not start.
   - If the sandbox cannot start, the run fails rather than running without it.
   - The network is open.
3. **A run's agent works by the repository's harness, as in a local session.** The agent runs checks, commits, pushes
   and opens pull requests as the harness says; Coflight commits nothing in a run either. The wrapper runs setup
   commands outside the sandbox before starting the agent.

## Consequences

- Interpreters, lints, package installs and network work run without the repository's allow list.
- The sandbox guards against the agent's mistakes and against it acting directly with the owner's identities. It is no
  boundary against malicious instructions: the network is open, and setup commands the wrapper runs outside the
  sandbox, like Claude Code's hooks, can run code an earlier run wrote on the branch. So Multica's agent run
  permissions decide who may assign issues to which agent.
- The agent pushes with forge credentials. The forge's branch protection and review decide what enters the base
  branch.
- Only agents whose runtime profile is a Coflight wrapper run inside this boundary. Agents on the same daemon's default
  runtime run with the daemon user's full rights, as Multica intends.
- The repository's Claude Code deny rules do not apply to Codex.
- The reviewer reads user messages as the user's approval, and a run's user message is built from the issue's text, so
  that approval is weaker than in a local session. The riskiest actions are refused regardless.
- Codex reruns stay inside its permission profile, so hidden identities stay blocked. Claude Code reruns run outside
  the sandbox, so deny rules and the classifier block hidden identities, and a program that reads its own sign-in is
  left to the classifier.

## Alternatives

| Alternative | Why not |
|---|---|
| Use Multica's default runtime as it is | Nothing to build, but unattended runs get all of the daemon owner's rights |
| The sandbox blocks git writes, and a tool outside it commits | The git directory is easy to guard, but Coflight would own a commit tool again, beside the harness's own commit procedure |
| Allow commits only through the reviewer's reruns | The git directory stays closed, but every commit waits for a judgment, runs stall often, and a refusal leaves the work unfinished |
| Run only what the repository allows | Interpreters run only with an allow list and a trusted checkout, and Codex has no network, so runs fail again and again for the same cause |
| Bypass mode everywhere | Same as a developer's local habit, with no setup. But while nobody watches, an agent that read others' issues and outside material could change the home directory and other repositories with all the owner's credentials |
| Open reruns for Codex only | Both sandboxes guard hidden identities, and the same issue would be blocked differently per runtime |
| The repository turns reruns on in its contract | A sensitive repository could stay strict, but the public contract grows a key, both strict and loose modes need testing per agent CLI, and repositories that leave it off stay blocked on undeclared paths and tools |
| Keep reruns closed | The simplest boundary, but undeclared paths and tools stay blocked until a contract change reaches the base branch |
| Run Claude Code in `auto` mode without a sandbox | The classifier blocks only risky actions, but what it blocks is not known in advance, blocked actions are skipped without asking, and the classifier costs per call. Tried, it did not block writes to the home directory |

## What would reopen it

- A rerun the reviewer allowed acts on an outside system with a hidden identity.
- Claude Code locks project settings with reruns open, or offers a way to hide identities from reruns.
- An agent reads credentials and sends them out, or a path to do so is found.
- The daemon must run in a container where the agent's sandbox cannot start. Then the container as the boundary is
  weighed.
