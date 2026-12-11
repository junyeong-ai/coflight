---
id: coflight-decision-coflight-runs-on-multica-through-the-surfaces-it-promises
title: Coflight runs on Multica, through the surfaces Multica promises
status: accepted
created: 2026-11-29
---

# Coflight runs on Multica, through the surfaces Multica promises

## Context

The maintainer decided this on 2026-11-29 and accepted one exception on 2026-12-11.

**2026-11-29: build on Multica.** Coflight was then designed with its own coordination server, web console and
processes that ran agents. While the console layout was being fixed, the maintainer said:

> 잠깐, 지금 우리가 ui에 투자하는 작업이 너무 클거 같은데
> multica랑 연동해서 우리가 우리 고유의 가치를 살리면서 화면 콘솔은 멀티카를 활용하는 방안으로 전면 재설계 ㄱ머토해보자

> […] 이미 이렇게 제공되고 있는 https://github.com/multica-ai/multica << 를 활용하면서 그쪽에서 제공하지 못하는 한계를 우리 바이너리
> 도구로 상호 보완하는 방안으로 진행 가능할까?

The session read Multica's source:

| | |
|---|---|
| Multica does | Issue board and projects; assigning agents like people; a daemon that runs agent CLIs on people's machines; run history; chat with a running agent; inbox; roles and per-agent run permissions; self-hosting; web, desktop and mobile screens |
| Multica does not | Sandbox agents (running with the daemon user's full rights is intended); run setup commands a repository declares; show overlap between work in flight; budgets |
| Integration points | Custom runtime profiles; the `multica` CLI with a per-run token; a versioned plugin manifest. Multica's docs mark only some runtime environment variables as "integration contract" and say the rest may change. The daemon protocol and the App API promise no version |
| License | Multica License, Apache 2.0 with conditions. Free inside an organization; the Multica logo and name on screens stay; selling a product that embeds Multica needs a commercial license |

Of three options (rebuild as a tool that runs on Multica, recommended; keep an own server and use Multica as the
screen; keep fixing the own console), the maintainer chose the first. When the session listed organization OIDC sign-in
and Slack notifications as gaps in Multica, the maintainer said:

> 이건 우리가 다룰 영역은 아니고 멀티카에서 해야할 영역인거 같은데, 우리는 우리 도구에 집중하는 방향으로 검토해줘

The session ran Multica on this machine and saw an assigned issue start a run and leave comments
([premises.md](../premises.md)).

**2026-11-29: no plugin.** Coflight's plan then had a third part, a Multica issue panel. Asked whether to build it, the
maintainer chose "지금은 두지 않는다 (권장)". What holds now:

- A plugin needs feature flags and secrets on the Multica server, and an owner or admin who uploads it in the settings
  screen ([premises.md](../premises.md#plugins)).
- The bridge a panel calls serves the issue, its comments and storage, not the timeline or attachments. It records
  what it is asked as a member, even when asked with a run token.
- Everything Coflight shows fits in issue metadata, statuses, comments and one Multica doc. Every Multica screen
  already shows those, with nothing to install.

How the work in flight came to be shown across the workspace is in
[coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing.md](coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing.md).

**2026-12-11: the checkout exception.** When the wrapper for unattended runs landed, the session reported that its
checkout relies on a behaviour Multica does not promise.

- Question: "무인 실행의 checkout 방식이 결정 기록 'Coflight는 Multica에 약속된 표면으로만 잇는다'(약속되지 않은 것에는 기대지
  않는다)와 부딪힌다. 래퍼는 `multica repo checkout`에 `MULTICA_REPO_CHECKOUT_MODE=isolated`를 주어, `.git`을 checkout 안에 둔
  독립 clone을 받는다. Multica 문서는 이 변수를 Linux와 Windows의 Codex 실행에 주는 값으로 적었지만 'Informational'로 분류해,
  약속된 표면이 아니다. Multica가 이 변수를 없애면 래퍼는 git 디렉터리가 checkout 밖에 있는 실행을 시작하지 않고 이슈에
  알린다. 보호가 느슨해지지는 않고, 실행이 멈춘다. 어떻게 할까?"
- Options: "예외로 받아들이고 기록에 적는다 (권장)", "래퍼가 직접 clone한다", "데몬 캐시의 worktree로 돌아간다"
- Chosen: "예외로 받아들이고 기록에 적는다 (권장)"

The maintainer then asked for the root cause, and for one more look at a better way before accepting an exception. The
root cause: Multica picks a checkout's shape by provider and operating system, not by runtime. A runtime whose sandbox
is confined to the workdir cannot write a git directory in the shared cache, and Multica has no promised way to ask for
git metadata of its own. Multica's environment variable docs say the variable "cannot be configured by hand". On
[multica-ai/multica#12124](https://github.com/multica-ai/multica/issues/12124), which another wrapper's author opened
for the same need, Multica answered that the variable is not a supported contract and may change without notice. A pull
request adding `multica repo checkout --isolated` was opened
([multica-ai/multica#12126](https://github.com/multica-ai/multica/pull/12126)). The ways open to Coflight, in
Alternatives, rebuild Multica's checkout or open the shared cache to the sandbox.

## Decision

1. **Multica owns what the team sees and acts on together.** That is the board, issues, assignment, daemons and runs,
   run history, inbox, and people's sign-in and notifications. Coflight rebuilds none of them.
2. **Assignment is the claim on work.** An issue's assignee and status say who holds what; blockers and stages give the
   order. Coflight keeps no locks, leases, claims, ledgers or conflict matrices of its own
   ([coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing.md](coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing.md)
   says why). Issues are split with the `multica` CLI, by Multica's rules.
3. **Coflight does what Multica does not.** The `coflight` command links a checkout's work to its issue and shows and
   coordinates the work in flight. In an unattended run, Coflight prepares and protects the agent CLI: it starts at the
   checkout's root, inside its sandbox.
4. **Coflight builds no plugin.** The work shows in comments, issue metadata and statuses. The work in flight across
   issues shows in a Multica doc that a person writes with `coflight work-in-flight`. A doc notifies nobody and keeps
   its revisions. It is a copy of what was gathered, so Coflight judges nothing by it, and it shows only what every
   member of the workspace may see.
5. **Coflight reaches Multica only through promised surfaces.** Those are custom runtime profiles, the environment
   variables Multica's docs mark as integration contract, and the `multica` CLI. Nothing unpromised is relied on: not
   the daemon protocol, the App API or the workdir's `.multica/` files. An unpromised environment variable is used only
   when the same work gets done without it.
   - One exception: the wrapper passes `MULTICA_REPO_CHECKOUT_MODE=isolated` to `multica repo checkout` to get a clone
     with `.git` inside the checkout. When Multica promises that choice, the wrapper moves to it and the exception
     ends. If the behaviour disappears first, the wrapper starts no run and says why on the issue: runs stop rather
     than run with weaker protection.

## Consequences

- When Multica changes, Coflight fixes the places it calls the `multica` CLI. Multica moves fast, so each Multica
  upgrade rechecks what Coflight relies on, the checkout exception included.
- People's sign-in and notifications follow Multica. Organization SSO or another notification channel is Multica's to
  solve.
- Information outside the promised surfaces is first sought through the `multica` CLI.
- No feature flag, plugin upload, panel build or machine format for a panel. What Coflight leaves on an issue is
  written for people, and the timeline shows who moved what.
- Operators see the workspace's work in flight in one doc. It is rewritten only when called and only when the facts
  changed, so revisions do not pile up.

## Alternatives

| Alternative | Why not |
|---|---|
| Own server, with Multica as the screen | Two sources of truth synced both ways, bound to the unversioned App API |
| Own console | Keeps rebuilding the board, run history, inbox and mobile screens Multica already has |
| A bridge that imitates the daemon protocol | Bound to an unversioned protocol |
| A Multica issue panel | Feature flags and an owner or admin install on every Multica, plus a panel build and a versioned machine format to keep, for what comments already show |
| Work in flight in a parent issue's comment or the project description | A comment goes to subscribers' inboxes; a project description enters every agent run's brief |
| Rewrite the doc with Multica's Autopilot or a model-free scheduled run | A runtime command must speak an agent CLI's protocol, and Autopilot runs a model on every rewrite. Periodic rewrites run a command on a person's machine |
| The wrapper clones the repository itself | Rebuilds what Multica's checkout does (clone from the daemon cache, per-agent git identity, the workspace's Co-authored-by setting, reuse that keeps earlier runs' work), and refetches the repository for every issue |
| Use the daemon cache's worktree | Multica's default, but its git directory sits in the shared cache. Opened to the sandbox, a run can change other issues' branches and objects; closed, the run cannot commit |

## What would reopen it

- Multica sandboxes agents itself.
- Multica's license comes to restrict use inside an organization.
- Promised surfaces break often.
- Coflight must show something that issue metadata, comments and a doc cannot hold.
