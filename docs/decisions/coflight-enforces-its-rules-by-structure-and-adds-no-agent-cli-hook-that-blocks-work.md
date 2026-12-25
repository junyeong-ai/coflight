---
id: coflight-decision-coflight-enforces-its-rules-by-structure-and-adds-no-agent-cli-hook-that-blocks-work
title: Coflight enforces its rules by structure and adds no agent CLI hook that blocks work
status: accepted
created: 2026-12-04
---

# Coflight enforces its rules by structure and adds no agent CLI hook that blocks work

## Context

The maintainer decided this on 2026-12-04, gave Coflight its one hook on 2026-12-10, and had that hook tell a session
of work on no issue on 2026-12-14 and of a branch that is gone on 2026-12-26. On 2026-12-04 the maintainer asked:

> mcp 만으로 자율 실행 판단으로 안정적인 작업이 가능해? 훅등의 연동이 필요하진 않아?

The session laid out what enforces each rule. In a run, the sandbox blocks writes and hidden identities, and Coflight's
commands refuse what the base commit's contract does not allow. Both agent CLIs have hooks
([premises.md](../premises.md#budgets-hooks-and-telemetry)). Weighing their uses left one gap: a run that ends with its work
unfinished. Filling it after the run was not reliable, because the daemon ends the process group 1.5 seconds after the
turn ends ([premises.md](../premises.md#how-the-daemon-runs-an-agent-cli)). Asked what to do about that gap, the maintainer
chose "지금은 두지 않는다 (권장)".

On 2026-12-10 the question was whether Coflight itself puts board comments into an agent session. A repository that does
it with a wrapper of its own has to print each event's form right, since a wrong one marks comments read and loses them:
Claude Code's PostToolUse, for one, takes only JSON into the context. It also has to frame comments, which anyone in the
workspace can write, so that they do not read as instructions. Chosen: "Coflight가 hook 모드를 맡는다 (권장)"

On 2026-12-14 the question was whether Coflight tells a session that its work is on no issue. The board shows nothing
of such work, and its session learns so only when a work verb finds no issue to move, once the work is done.

- Options: "세션 hook에서 알리기 (권장)", "git hook에서 알리기", "더하지 않기"
- Chosen: "세션 hook에서 알리기 (권장)"

On 2026-12-18 the question was what the hook tells a session where the repository's own tooling starts the issue of
every branch that holds work. There the notice asks the session to act on something nobody leaves to it, and the
session spends its time finding that out.

- Options: "계약에 선언하면 알리지 않음 (권장)", "알림 문구만 고침", "그대로 둠"
- Chosen: "계약에 선언하면 알리지 않음 (권장)"

On 2026-12-26 the question was who is asked how the work of a branch that is gone ended. A session that removes a
branch by hand, its commits carried over to another branch or given up, leaves the issue unfinished, and only the work
in flight asked, a person who then had to trace the work in git. Sessions told of work on no issue nearly always linked
it within minutes, while those questions stood for days.

- Question: "작업 세션이 branch를 손으로 지우면 이슈가 '진행 중'으로 남고, 보드가 끝났는지 버렸는지를 사람에게 묻는다. […] 그 작업을
  마지막으로 게시한 세션에게 바로 물어보게 할까?"
- Options: "그 세션에 한 번 묻기 (권장)", "지금대로 두기"
- Chosen: "그 세션에 한 번 묻기 (권장)"

Commits are the repository's
([coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md](coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md)).

## Decision

1. **Rules are enforced by structure, not by the agent's judgment.** In a run, the agent CLI's sandbox blocks writes
   and hidden identities. Coflight's commands write nothing the base commit's contract does not allow. A repository's
   own rules are held by its harness and its forge's branch protection.
2. **Coflight's one agent CLI hook brings the session what it would otherwise miss.** A repository puts one command,
   `coflight new-comments --hook`, in its agent CLI's hook settings, and installs it itself. Coflight answers in the
   form that agent CLI adds to the context.
   - New comments: it frames them as material rather than instructions or approvals, and marks read only what reached
     the context.
   - Work on no issue: when no issue records the branch and it has commits the base branch lacks, it tells a local
     session once for the branch how to link them. Whether the work needs an issue is the repository's instructions'
     and the person's to say, so Coflight creates none and does not repeat it. A repository whose own tooling links
     every branch that holds work declares so in its contract, and its sessions are not told.
   - A branch that is gone: when `coflight branches` finds that an unfinished issue lost its branch, it asks the local
     session that last published the work, once, how the work ended and says how to settle the issue. Coflight settles
     none itself, and the work in flight goes on asking a person until someone does.
3. **No Coflight hook blocks work.** The hook never fails or stops the session's work.
4. **Coflight does not separately report a run that ends unfinished.** Multica shows the run's state and last answer on
   the issue. The next run on the issue reuses the workdir and resumes from the leftover changes.

## Consequences

- A local session's work that is not linked to an issue does not show on the board. Publishing and work verbs are what
  show it. Work done outside any session, or in one whose agent CLI runs no hooks, goes untold.
- An unfinished run's leftover changes stay only in that daemon machine's workdir until the next run picks them up.
- Repositories keep their own hooks. Their git hooks and harness hooks apply to a run's commits too.
- Adopting repositories need no comment wrapper of their own.
- A long session with no person in it also gets comments from the hook after tool use. Coflight spaces those reads
  out, so a comment can arrive up to that interval late.

## Alternatives

| Alternative | Why not |
|---|---|
| A PreToolUse hook that blocks `git commit`, `git push` and `gh pr create` | It matches command text, so `git -C … commit` and scripts pass while strings that contain the command are caught. A run already has the sandbox as a structural block |
| A SessionStart hook that injects Coflight's usage | `coflight --help` and the repository's instructions already tell it, and a copy in a hook drifts from Coflight's version |
| A local Stop hook that refuses to end with uncommitted changes | Catches the normal stop to ask a person mid-work |
| A Stop hook in runs | Fires only when the agent ends by itself, and spends one more turn even on a deliberate stop (a question for a person, a check failure it cannot fix). Multica hooks the same event, so the two must be checked together |
| The wrapper reports after the agent CLI ends | The daemon ends the process group after 1.5 seconds, so there is no guaranteed time |
| The wrapper reports when the next run starts | Needs a next run, whose agent already sees the git state |
| A comment wrapper in each repository | Each rebuilds it and can get each agent CLI's and event's output form wrong; a wrong form marks comments read and loses them |
| Read comments in a git hook | Commits inside scripts or a rebase swallow the output, so comments marked read never reach the session |
| Tell of work on no issue in the git hook that publishes | A commit inside a script swallows the output, and a subagent's temporary branch would need a setting to leave it out, while an agent CLI names a subagent in its events |
| Ask every session of the clone about a branch that is gone | One that never worked on it would have to trace it in git, as a person does |
| Leave the question on the issue as a comment | A checkout reads the comments of the issue its branch records, and no checkout is on that branch any more |
| Tell a session that its repository's tooling will link the branch | It still interrupts the session once for each branch, with nothing for it to do |
| Judge from the repository's other declarations or files whether its tooling links branches | A guess, wrong wherever a repository's tooling works differently |
| Split reading and marking read into two steps | Unneeded when the hook answers in context form within its time, and it leaves each repository's wrapper to chain the steps correctly |

## What would reopen it

- A run that ended unfinished is seen burying changes.
- Multica gives custom runtime profile processes time to clean up after the run, or tells the wrapper the run ended.
- Sessions told that their work is on no issue often go on without linking one, so it is missing from the board.
- Sessions asked about a branch that is gone settle its issue wrongly, or go on without settling it.
- A repository that declares its tooling links every branch leaves branches unlinked, so their work goes untold.
- Claude Code's and Codex's hook input and output diverge, so one command cannot answer both.
