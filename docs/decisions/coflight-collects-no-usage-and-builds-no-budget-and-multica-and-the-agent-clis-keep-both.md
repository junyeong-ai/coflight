---
id: coflight-decision-coflight-collects-no-usage-and-builds-no-budget-and-multica-and-the-agent-clis-keep-both
title: Coflight collects no usage and builds no budget; Multica and the agent CLIs keep both
status: accepted
created: 2026-11-29
---

# Coflight collects no usage and builds no budget; Multica and the agent CLIs keep both

## Context

The maintainer decided the budget on 2026-11-29 and usage on 2026-12-04.

**2026-11-29: budget.** The session checked runs' usage and limits in Multica's source and in both agent CLIs
([premises.md](../premises.md#usage-and-limits), [premises.md](../premises.md#budgets-hooks-and-telemetry)).

- Question: "Coflight의 9번 마일스톤인 예산을 어떻게 할까? 확인한 사실은 다음과 같다. ① Multica는 실행마다 사용량을 기록하지만
  한도는 강제하지 않는다. Claude와 Codex 실행은 토큰 수만 남고 비용(달러)은 비어 있다. ② Claude Code의 실행별 한도
  `--max-budget-usd`는 Multica 에이전트 설정의 인자로 줄 수 있고, Coflight의 Claude 래퍼가 이미 그대로 넘긴다. ③ Codex
  0.172.0의 예산 기능(`rollout_budget`, `token_budget`)은 아직 개발 중이라 기본으로 꺼져 있다. 비용은 실행이 도는 기계의 데몬
  소유자가 쓰는 구독에서 나간다."
- Options: "지금은 만들지 않는다 (권장)", "이슈별 누적 토큰 한도", "저장소 계약에 예산", "데몬 소유자가 환경 변수로"
- Chosen: "지금은 만들지 않는다 (권장)"

**2026-12-04: usage.** The maintainer asked:

> 그리고 텔레메트리 정보도 수집하는건 어때?
>
> 각 작업에 쓰인 모델이나 토큰, 비용, 시간 등을 기록하면 어때?

Multica records each run's model and tokens and shows them on issue and workspace screens. Coflight runs outside the
agent CLI, so it cannot see the tokens or cost an agent spends. Both agent CLIs export usage over OpenTelemetry.

- Question: "모델, 토큰, 비용, 시간 같은 텔레메트리는 맡긴 실행이면 Multica가 이미 기록하고 이슈 화면에 보인다. 로컬 세션은
  두 CLI가 OpenTelemetry로 내보낼 수 있다. Coflight는 어디까지 맡을까?"
- Options: "모으지 않는다 (권장)", "이슈별 연결을 조사한다"
- Chosen: "모으지 않는다 (권장)"

The maintainer then asked whether subagents and an orchestrator's parallel sessions are tracked:

> 토큰 사용기록을 수집한다고 하는데, 서브 에이전트를 활용하는것도 수집이돼?
>
> 그리고 오케스트레이터 에이전트를 하나 두고 병렬 세션 에이전트들로 작업을 하는 상황들도 추적이돼?

That led to naming the agent sessions on what Coflight writes
([coflight-names-the-agent-sessions-its-writes-ran-in-and-assigns-started-work-to-its-caller.md](coflight-names-the-agent-sessions-its-writes-ran-in-and-assigns-started-work-to-its-caller.md)).

## Decision

1. **Coflight collects no model, tokens, cost or time.**
2. **Coflight builds no budget,** neither in the repository contract nor in the wrappers.
3. **Multica keeps a run's usage, and the agent CLI its limits.** Multica records and shows each run's usage. A run's
   limits are arguments in the Multica agent's settings, which the wrapper passes to the agent CLI.
4. **A local session's usage is exported by the agent CLI over OpenTelemetry,** to the team's observability system.
5. **What Coflight writes on an issue names the agent session it ran in.** That id is the key that joins usage to the
   issue.

## Consequences

- Per-issue cost is on Multica's screens for runs, and in the team's observability system for local sessions, found
  by the session ids that comments and snapshots name.
- Whoever configures the agent in Multica sets its per-run limits, and the team sees them there. A run of an agent CLI
  that takes no limit has none.
- The cumulative cost of repeated runs on one issue is not capped. Multica's usage screen shows it.
- The subagent share of a Codex run may be missing from Multica's totals. That is Multica's to fix.
- A session that moves between issues cannot split its usage by issue.

## Alternatives

| Alternative | Why not |
|---|---|
| Read the agent CLI's log files | Bound to an internal format the agent CLI does not promise |
| Join telemetry to issues by time | Guesses which session worked on which issue, and is wrong with parallel sessions |
| Measure how long the work took | In a local session, the person's breaks count as work |
| A per-issue cumulative token limit in the wrapper | Stops repeated runs, but tokens cost differently per model, so it is no cost limit |
| `[budget]` in the repository contract | The public contract grows, and the repository's maintainer sets it instead of the daemon owner who pays the subscription |
| A daemon owner's environment variable | The payer sets it, but the team cannot see it on Multica, and every machine is set separately |

## What would reopen it

- Multica opens a way to take in local sessions' usage.
- Per-issue cost must be seen on Multica's screens alone.
- Codex's budget feature becomes stable. Then whether the wrapper takes it as an argument is weighed.
- Multica records the cost of Claude or Codex runs, or enforces limits itself.
- Repeated runs on one issue are seen costing too much.
