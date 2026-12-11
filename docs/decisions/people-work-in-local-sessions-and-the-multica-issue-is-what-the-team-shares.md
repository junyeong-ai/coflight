---
id: coflight-decision-people-work-in-local-sessions-and-the-multica-issue-is-what-the-team-shares
title: People work in local Claude Code or Codex sessions with the repository's harness, and the Multica issue is what the team shares
status: accepted
created: 2026-11-29
---

# People work in local Claude Code or Codex sessions with the repository's harness, and the Multica issue is what the team shares

## Context

The maintainer decided this on 2026-11-29, and set the status rule on 2026-12-05. Until then, work started on a
Multica issue and ran as a Multica run
([coflight-runs-on-multica-through-the-surfaces-it-promises.md](coflight-runs-on-multica-through-the-surfaces-it-promises.md)).
While the wrapper was being built, the maintainer asked:

> 시나리오 하나만 생각해보자
>
> 로컬에서 개발자 또는 기획자가 프로젝트에서 클로드코드 세션을 열어서 작업을 요청하고
> 수행하면 어떤식으로작업이돼?
>
> 그리고 다른 pc에서 다른 개발자 기획자는 이 작업을 어떻게 지켜볼수있어?

and right after:

> 잠깐 생각을 제대로 깊게 해보자
>
> 사용자가 요구사항을 정리할때 저장소의 지침과 스킬등의 하네스가 매우 중요하게 작용해
>
> 그런데 멀티카는 그런 하네스를 활용할수 없잖아
>
> 그런 상황에서 멀티카에서 이슈를 다루는게 적절해?
>
> 로컬에서 다루고 그걸 멀티카 이슈로 연동하는게 더 가치있고효과적이지 않아?

The session checked the premise by running it ([premises.md](../premises.md#loading-the-harness-of-a-repository)). An
agent CLI started in the repository's parent folder loaded none of the repository's skills and hooks, and its
instructions and rules attached only after it opened a repository file. Started at the root, it loaded everything.
Codex started at the root loads the repository's `AGENTS.md` too.

- Question: "Coflight에서 일을 어디서 다룰까? 실행으로 확인해 보니, Multica의 기본 실행은 저장소의 상위 폴더에서 에이전트를
  띄워 저장소의 스킬과 훅이 실리지 않았다. 지침과 규칙도 파일을 연 뒤에야 붙었다. 저장소 루트에서 띄우면 모두 실렸다. 하나를
  고르면 첫 결정 기록(사람이 보고 움직이는 모든 것은 Multica가 맡는다)과 마일스톤 순서를 그에 맞게 다시 쓴다."
- Options: "로컬 중심 + 이슈 연동 (권장)", "Multica 중심 유지", "로컬만"
- Chosen: "로컬 중심 + 이슈 연동 (권장)"

The same day the maintainer chose not to have Coflight sandbox local sessions. A person is beside them, the maintainer
had said "로컬에서는 바이패스모드로 사용하는게 친숙하고"
([agents-run-without-permission-prompts-inside-their-sandbox.md](agents-run-without-permission-prompts-inside-their-sandbox.md)),
and a repository can turn the sandbox on in its own `.claude/settings.json`.

On 2026-12-05, issues worked in local sessions stayed in `todo` after their pull request opened. Multica guides a run's
agent to move the status, but that guidance never reaches a local session.

- Question: "로컬 세션에서 일한 이슈는 풀 리퀘스트를 연 뒤에도 todo에 머문다. Multica 실행의 에이전트는 Multica 안내에 따라
  시작하면 in_progress, 넘기면 in_review로 옮기지만 로컬 세션에는 그 안내가 없다. Coflight는 지금 status를 옮기지 않기로 정해
  두었다(실행을 전제로 한 결정). 로컬 세션의 status를 어떻게 할까?"
- The maintainer chose the recommended answer: Coflight moves it by the same rule as a run.

What Coflight centers on, and that unattended runs are in scope, is in
[coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md](coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md).

## Decision

1. **People work in Claude Code or Codex sessions opened at the root of their own checkout.** Refining requirements
   and plans happens here, as does implementation in conversation. The repository's instructions, rules, skills and
   hooks apply as they are.
2. **The Multica issue is what the team shares.** `coflight work start` links a local session's branch to one issue.
   A session can create the issue or take over one someone else wrote. The session's work shows through the issue's
   status, published snapshot and comments; others follow it on Multica and answer in comments.
3. **Coflight puts no sandbox on local sessions.** A person is beside them, and the repository's settings decide
   whether to sandbox. So a local session's agent may commit directly.
4. **The statuses Coflight moves for a local session follow the rule Multica gives a run's agent.** `in_progress`
   while working, `in_review` once the work is handed over. Issues in backlog, issues of a project with its own
   workflow, and finished issues are not moved: backlog is where a person parked the work, and Multica tells a
   workflow's meaning only to runs, on the server.
5. **A Multica run is the unattended path: a session with no person in it.** It uses the same `coflight` commands,
   hooks, repository contract and issue format as a local session, plus starting the agent CLI at the checkout's root
   and the sandbox's protection
   ([agents-run-without-permission-prompts-inside-their-sandbox.md](agents-run-without-permission-prompts-inside-their-sandbox.md)).
6. **Coflight in a local session writes to Multica as the person who opened the session.**

## Consequences

- The local session's conversation itself does not reach Multica. Other PCs see the issue's status, snapshot and
  comments.
- What a local session leaves on an issue appears under the person's name, not an agent's.
- A planner who wants to refine work needs a checkout and Claude Code or Codex. Others write issues on Multica, and
  someone takes them over in a local session.

## Alternatives

| Alternative | Why not |
|---|---|
| Keep Multica at the center, with local sessions as a side path | Refining requirements stays a web form without the harness and asynchronous round trips in comments |
| Local only, with Multica as board and record | The simplest setup, but no way to hand work off unattended or run many pieces in parallel |
| Coflight sandboxes local sessions too | Confines a session a person sits beside as if it were unattended, and overrides the person's familiar bypass mode and the repository's settings |
| Teach the flow and adoption with a skill | `coflight --help` and `coflight schema` give the flow and formats from the installed binary. A skill is a copy that drifts from the binary, installed differently per agent CLI |
| Start local sessions through a Coflight launch command | Sessions in an IDE or desktop app never pass through it, and Coflight would override the settings of the agent CLI the person chose |
| Coflight starts and manages many sessions (a terminal multiplexer, an orchestrator tool) | Binds Coflight to one tool and copies the `multica` CLI. With a worktree and an agent CLI process per session, Coflight works as it is |
| Leave status to the agent | Agents judge differently, and in Codex's default sandbox the status command cannot reach the server |
| Leave status to people | The board shows local work differently from a run's |
| Coflight reads the workflow's meaning to pick a status | Rebuilds the guidance Multica generates on the server, and a wrong pick can hand off to another agent and start its run |

## What would reopen it

- Multica starts runs at the repository's root, or loads the repository's harness itself. Then Coflight has no reason
  to start runs at the root.
- Multica offers people interactive sessions together with run history.
- Linking local sessions to issues often goes wrong: one piece of work splits into two issues, or stays without one.
