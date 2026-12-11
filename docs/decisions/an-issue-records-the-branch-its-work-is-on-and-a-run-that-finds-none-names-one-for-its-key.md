---
id: coflight-decision-an-issue-records-the-branch-its-work-is-on-and-a-run-that-finds-none-names-one-for-its-key
title: An issue records the branch its work is on, and a run that finds none names one for its key
status: accepted
created: 2026-12-04
---

# An issue records the branch its work is on, and a run that finds none names one for its key

## Context

The maintainer decided this on 2026-12-04, asking:

> coflight/<키> 브랜치 로만 강제되어야돼? 이게 적절해? 각 저장소별로 브랜치 전략에 맞게 설정기반으로 한다던지
>
> 아니면 모든 브랜치에 적용하게 한다던지는 어떨지 검토해줘

A branch name did three jobs. A local session linked to its issue by branch name; local sessions, other PCs and runs
met on the same branch; and Multica linked a pull request to an issue by the issue key in the branch name or the pull
request title ([premises.md](../premises.md#repositories-and-pull-requests)). A pilot repository's session reported that its
own tools (session start, queue) read its work branch names. A checkout moved to `coflight/<issue key>` would hide the
work from them, so Coflight could not run beside the repository's own flow. Multica filters issue lists by metadata on
the server, so finding the issue for a branch is one query ([premises.md](../premises.md#issue-metadata)).

- Question: "[들이려는 저장소의 세션]가 요구한 P1-c: 저장소가 자기 브랜치 이름(예: [그 저장소의 작업 브랜치 이름])을 쓰고,
  Coflight가 그 브랜치를 이슈에 기록하게 해 달라는 것이다. 오늘 '이슈 브랜치는 언제나 coflight/<키>'로 정했다. 그런데 새 사실
  둘이 나왔다. 하나는 그 저장소의 고유 도구(세션 시작, 홈별 대기열)가 자기 브랜치 이름을 읽는다는 것이다. 다른 하나는
  Multica가 메타데이터로 이슈를 서버에서 걸러, 브랜치에서 이슈를 질의 한 번으로 찾을 수 있다는 것이다. 어떻게 할까?"
- Options: "이슈가 브랜치를 기록 (권장)", "coflight/<키> 고정 유지"
- Chosen: "이슈가 브랜치를 기록 (권장)"

How repositories are told apart, and who wins when two clones record one branch at once, were decided by the questions
and answers in
[checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md](checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md).

## Decision

1. **An issue records its branch in the Multica issue metadata `coflight.branch`, and the branch's repository in
   `coflight.repository`.** The record is set on first link and changes only when the work is explicitly moved to
   another branch. Everything that looks for the branch reads that record.
2. **A local session records the branch its checkout is on when the work starts.** The repository's tools or a person
   name the branch. In a local session Coflight creates no branch and moves no checkout.
3. **An unattended run follows the branch the issue records, and names `coflight/<issue key>` when it records none.**
   No person or tool is there to name one. The wrapper moves the run's checkout to that branch and records it on the
   issue, so the next run and local sessions continue on the same branch.
4. **One branch of a repository holds one unfinished issue.** When two issues record a branch at once, the lower
   number wins. Multica's metadata has no conditional write, so checking before recording cannot stop a race; an
   issue's number is fixed at creation and reads the same from either side. Whoever created the losing issue closes
   it. The base branch cannot be an issue branch.
5. **Finding the issue for a branch involves no guessing.** If several unfinished issues record the current branch and
   repository, Coflight refuses, and a person removes a record.

## Consequences

- A repository keeps its own branch names and the tools that read them while using Coflight. Removing Coflight leaves
  the branches in the repository's own flow.
- When the branch name holds no issue key, Multica links the pull request to the issue only by the key in its title.
- A local session that cannot reach Multica cannot tell which issue it is on.
- A branch a run names holds the issue key, so Multica links its pull request to the issue. A person continues that
  work in a local session by checking the branch out.

## Alternatives

| Alternative | Why not |
|---|---|
| Always use `coflight/<issue key>` | Makes the repository drop the branch names its own tools read, so Coflight can neither run beside the repository's flow nor be removed cleanly |
| A run stays on the branch the daemon created (`agent/<agent>/<run>`) | Every run gets a different branch, so the next run and local sessions cannot continue the same work, and the issue has no single branch to record |
| A name template with `{issue_key}` in the repository contract | Cannot express names without an issue key, and changing the template detaches every in-flight branch from its issue |
| Link through the session process's memory or git config | Lost when the session reopens, and does not carry to other PCs or runs |
| Link through a commit trailer | Nothing to link before the first commit, and the repository's tools make the commits |
| Several issues on one branch | The work verbs and new comments that find an issue from a branch get no single answer, and review mixes in other issues' commits |
| The first to record wins a race | Metadata keeps no write time per key, and machines' clocks differ |
| Coflight closes the losing issue | A status is a move people and the board read, and only the issue's creator knows whether it holds something else |

## What would reopen it

- Multica records an issue's branch itself and tells runs. Then Coflight reads that record.
- Refusals because several issues record the same branch become frequent.
