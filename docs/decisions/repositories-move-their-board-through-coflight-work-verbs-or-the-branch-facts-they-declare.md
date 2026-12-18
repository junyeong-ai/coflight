---
id: coflight-decision-repositories-move-their-board-through-coflight-work-verbs-or-the-branch-facts-they-declare
title: Repositories move their board through Coflight's work verbs or the branch facts they declare
status: accepted
created: 2026-12-05
---

# Repositories move their board through Coflight's work verbs or the branch facts they declare

## Context

The maintainer decided this on 2026-12-05, 2026-12-06 and 2026-12-18. A repository that commits and lands with its
own git procedures publishes from its own tooling, which raised what that tooling needs.

**2026-12-05: reports, waiting and pull requests.**

- Tooling that calls `coflight publish --all` needs a result a machine reads: what was published, skipped or failed in
  each worktree, why, and what was done with notices. Whether to add that and a `--dry-run`. Chosen: "publish에 JSON
  결과만 둔다 (권장)"
- A branch may wait for hours on a person's decision that only the repository's own judge knows. Whether a snapshot
  carries a one-line waiting reason. Chosen: "Multica로 하도록 안내한다 (권장)"
- `multica issue pull-requests link` works only in a workspace connected to Multica's GitHub App, and connecting is an
  organization's decision. Whether publishing takes a pull request's URL for repositories without it. Chosen: "안내에
  전제만 적는다 (권장)"

Reading Multica-linked pull requests in the work in flight was deferred until the maintainer connects a workspace: it
adds a Multica call per issue, and shows nothing in a workspace without the GitHub App.

**2026-12-06: one design for the board.** The maintainer asked:

> 다른 신규 저장소에서도 효과적으로 연동 활용할수 있도록 잘 검토한거야?
> 너무 각 저장소의 책임으로만 전가해도 될까?
> 유연하고 확장성은 높지만 각 저장소별로 해야할 책임이나 작업들이 많아지진 않을까?
>
> 중복제거로 장기적 관점으로 가장 효과적이고 가치있는 경험을 제공하는 것도 필요하지 않을까?

Every repository that keeps a board scripts the same work: creating an issue per unit of work and binding its branch,
moving its status as the work moves, leaving pull request, waiting and landing comments for people, and closing it on
landing. Only what a unit of work is, and when it moves on, differs. Asked how to take that up beside the roadmap, the
maintainer chose "작업 동사와 로드맵을 한 설계로 (권장)".

A repository may also recompute each branch's stage from git. One that then sets the status directly overwrites what a
person chose on the board, such as a backlog. Three questions followed:

- Where the board's rules live: a command the repository declares that prints each branch's facts, or verbs that take
  a branch by name.
  - Options: "(가) 선언한 명령 (권장)", "(나) 이름으로 부르는 동사"
  - Chosen: "(가) 선언한 명령 (권장)"
- Whether the pass that applies those facts creates issues for branches that have none. Chosen: "v1은 만들지 않는다 (권장)"
- Whether the board says so when git's facts move back a status a person moved. Chosen: "되돌릴 때마다 한 줄 남긴다 (권장)"

Withdrawing scope notices and the read position are in
[checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md](checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md);
roadmap items are in
[roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts.md](roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts.md).

**2026-12-18: status comments.** Work that moves back and forth between statuses, as a review round does, leaves a
comment for each move. Asked whether to cut those comments while no one but their writer followed the issues, the
maintainer chose "둘 다 보류하고 이유 기록 (권장)".

## Decision

1. **Coflight's work verbs move a repository's board.** Creating an issue and binding its branch, moving its status as
   the work moves, leaving comments people read on pull requests, waiting and landing, and closing on landing are the
   same in every repository, so Coflight does them. What a unit of work is, and when it moves on, only the repository
   knows. The repository tells Coflight one of two ways: its tooling calls the verbs at the time, or its repository
   contract declares a command that prints where each branch's work stands, and `coflight branches` brings the board
   there by the verbs' rules.
   - On the second path Coflight guesses no stage from git or pull requests, creates no issue, and writes nothing for
     a branch the repository says it cannot tell.
   - Neither path moves an issue in backlog, an issue of a project with its own workflow, or a finished issue; this is
     the status rule of
     [people-work-in-local-sessions-and-the-multica-issue-is-what-the-team-shares.md](people-work-in-local-sessions-and-the-multica-issue-is-what-the-team-shares.md).
     Any other status a person moved on the board is moved back to the repository's facts, with one line saying so
     each time. The board projects git, but why a status moved back must be readable on the board.
   - Waiting reasons and pull request addresses go only in Multica's statuses, blockers and comments, never in the
     snapshot. The same fact in two places drifts, and what a snapshot holds shows neither on the board's cards nor in
     inboxes.
2. **The publish report and the work report repository tooling reads are public contracts.** Publishing has no mode
   that shows without writing; the publish report tells what went out.

## Consequences

- The board's progress is the statuses and comments work verbs or branch facts moved. Commits and reviews are recorded
  in the repository and the forge.
- Without Multica's GitHub App in the workspace, pull requests are not linked to issues. Until then the work verbs'
  comments carry the addresses.

## Alternatives

| Alternative | Why not |
|---|---|
| Call verbs only by branch name, without a working tree | A small public contract with one argument, but every repository rewrites looping, failure handling and previews, and a way to skip the board's rules opens again |
| Coflight reads stages from git and pull requests itself | The signals differ per repository, so Coflight would guess |
| Treat a branch the repository gave no answer for as dropped | One defect in the command closes the board's work at once |
| The pass that applies facts also creates issues | The facts grow titles, descriptions, items and assignees, and the pass needs its own duplicate rules |
| Put a waiting reason in the snapshot | The contract and snapshot formats grow and nobody is notified; it writes Multica's assignment and status a second time |
| Coflight takes and shows pull request addresses | One more record running beside Multica's pull request links, overlapping them once a link exists |
| The work in flight reads Multica-linked pull requests | One more call per issue, and nothing to show before a workspace links pull requests |
| Add `--dry-run` to publishing | Scope notices posted on other issues would have to split into a plan and a write, a large change to publishing's structure |
| Edit one status comment in place, or leave none when work moves back to a status it left | A status comment does not open with `/note`, so an edited one is routed again and wakes the assigned agent; an edit notifies no one, so a reader misses a new round; and the commit each round was at leaves the issue. Multica notifies only others than a comment's writer ([premises.md](../premises.md#inbox-and-notifications)), so the comments cost little until others follow the issues |

## What would reopen it

- A repository in a workspace with the GitHub App connected adopts Coflight, and people need pull requests in the
  workspace view.
- The JSON report alone does not let a repository check what would go out.
- People other than the one whose sessions write the status comments follow the issues, or runs read an issue's
  comments as their context, and the comments of work moving back and forth bury what people wrote. Then cutting
  them is weighed again.
