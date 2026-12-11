---
id: coflight-decision-repositories-move-their-board-through-coflight-work-verbs-or-the-branch-facts-they-declare
title: Repositories move their board through Coflight's work verbs or the branch facts they declare
status: accepted
created: 2026-12-05
---

# Repositories move their board through Coflight's work verbs or the branch facts they declare

## Context

The maintainer decided this on 2026-12-05 and 2026-12-06. Both pilot repositories commit and land with their own git
procedures. Once they started publishing, their control sessions sent requests.

**2026-12-05: reports, waiting and pull requests.**

- Question: "[도입을 시험하는 다른 저장소]는 저장소 도구가 coflight publish --all을 부르므로, 문장 대신 기계가 읽는 결과(작업
  트리별 게시함, 건너뜀과 사유, 실패와 사유, 알림에 한 일)와, 쓰지 않고 나갈 내용만 보이는 --dry-run을 요청했다. 무엇을 둘까?"
- Chosen: "publish에 JSON 결과만 둔다 (권장)"
- Question: "[도입을 시험하는 다른 저장소]는 브랜치 넷이 '운영자의 결정 기록 수락 대기'로 몇 시간 서 있었는데, 그 사실은
  저장소의 판정기만 알았다. 그래서 저장소가 스냅숏에 한 줄짜리 대기 사유를 싣고, work-in-flight의 '사람이 정해야 할 일' 절에
  보이게 해 달라고 했다(그쪽이 꼽은 가장 큰 가치). 어떻게 할까?"
- Chosen: "Multica로 하도록 안내한다 (권장)"
- Question: "[도입을 시험하는 다른 저장소]가 실제로 재 보니, multica issue pull-requests link는 그 저장소가 Multica의 GitHub
  연결에 들어 PR이 동기화된 뒤에만 된다. [도입을 시험하는 다른 저장소]는 연결이 없고, 연결은 조직의 결정이다. 이런 저장소는
  앞서 정한 'Multica가 연결한 PR을 work-in-flight가 읽는다'로도 PR이 빈다. [도입을 시험하는 다른 저장소]는 publish가 PR URL을
  받아 보이는 길을 다시 요청했다. 어떻게 할까?"
- Chosen: "안내에 전제만 적는다 (권장)"

Reading Multica-linked pull requests in the work in flight was deferred until the maintainer connects a workspace: it
adds a Multica call per issue, and shows nothing in a workspace without the GitHub App.

**2026-12-06: one design for the board.** The maintainer asked:

> 다른 신규 저장소에서도 효과적으로 연동 활용할수 있도록 잘 검토한거야?
> 너무 각 저장소의 책임으로만 전가해도 될까?
> 유연하고 확장성은 높지만 각 저장소별로 해야할 책임이나 작업들이 많아지진 않을까?
>
> 중복제거로 장기적 관점으로 가장 효과적이고 가치있는 경험을 제공하는 것도 필요하지 않을까?

Both repositories had scripted the same work: creating an issue per unit of work and binding its branch, moving its
status as the work moved, leaving pull request, waiting and landing comments for people, and closing it on landing.
Only what a unit of work is, and when it moves on, differed.

- Question: "두 도입 저장소는 같은 일(이슈를 만들고 브랜치 묶기, 단계마다 status 옮기기, PR·대기·착지 댓글, 착지 때 닫기)을 각자
  짰다(한 저장소는 어댑터 875줄, 다른 저장소는 손으로). 새 저장소도 같은 일을 또 짜야 한다. 로드맵 동기화(29번)와 함께 어떻게
  할까?"
- Chosen: "작업 동사와 로드맵을 한 설계로 (권장)"

The same day both repositories moved toward recomputing each branch's stage from git, and one repository's publisher
overwrote a member's backlog by setting the status directly. The session coordinating them asked Coflight to take that
computation as a contract.

- Question: "상태 조정(33번) 설계의 큰 줄이다. 두 저장소는 일의 단계를 git에서 매번 다시 계산하려 한다. 한 저장소는 이미 status를
  직접 바꿔 구성원이 고른 backlog도 덮어쓴다. 보드 쪽 규칙을 Coflight 한 곳에 두는 길은 둘이다. 어느 쪽으로 갈까? […]"
- Options: "(가) 선언한 명령 (권장)", "(나) 이름으로 부르는 동사"
- Chosen: "(가) 선언한 명령 (권장)"
- Question: "이슈가 없는 브랜치를 조정 패스가 만들어야 하나? 만들려면 저장소가 내는 사실에 제목, 설명, 로드맵 항목, 담당이
  들어가야 한다."
- Chosen: "v1은 만들지 않는다 (권장)"
- Question: "사람이 보드에서 옮긴 status를 git의 사실이 되돌릴 때(backlog, workflow, 끝난 이슈는 언제나 지킨다), 보드에 알릴까?
  지금 동사는 같은 값의 댓글을 다시 달지 않아서, 아무것도 바꾸지 않으면 되돌림이 말없이 일어난다."
- Chosen: "되돌릴 때마다 한 줄 남긴다 (권장)"

Withdrawing scope notices and the read position are in
[checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md](checkouts-publish-their-work-to-their-issues-and-issues-tell-each-other-of-shared-scopes-and-questions.md);
roadmap items are in
[roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts.md](roadmaps-stay-in-git-and-coflight-shows-them-on-the-board-as-issues-before-the-work-starts.md).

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

## What would reopen it

- A repository in a workspace with the GitHub App connected adopts Coflight, and people need pull requests in the
  workspace view.
- The JSON report alone does not let a repository check what would go out.
