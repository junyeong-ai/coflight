---
id: coflight-decision-coflight-gathers-the-work-in-flight-on-demand-and-judges-overlap-by-scopes-blocking-nothing
title: Coflight gathers the work in flight on demand, judges overlap by scopes, and blocks nothing
status: accepted
created: 2026-11-29
---

# Coflight gathers the work in flight on demand, judges overlap by scopes, and blocks nothing

## Context

The maintainer decided this on 2026-11-29, widened it to the workspace on 2026-12-03 and narrowed overlap to scopes on
2026-12-10. On 2026-11-29 the maintainer asked:

> 로드맵은 모두 멀티카에 있고 작업 시작할때 로드맵기반으로 작업을 진행하는거야? 진행중인 플랜들에 대한 충돌ㅇ 상황이나 의견 조율도 가능한구조야?
>
> 처음 요구사항을 받았을때의 전체 로드맵 기반으로 계획을 수립하고 이슈화 한다던지
>
> 작업을 진행하면서 충돌이나 모순 상충 되는 작업은 검수하고 , 로드맵의 우선순위에 따른 작업을 진행하면서
>
> 작업간의 의존성 소통이 필요한 경우에는 소통이 필요한 이런 시나리오등에 대해서 제대로 검토해

Multica already had parent and sub-issues, ordered stages, `--blocked-by`, priorities and schedules, mentions and an
inbox, and it starts no run of an issue whose stages or blockers are unfinished
([premises.md](../premises.md#issue-structure-and-lists)).

- Question: "로드맵 기반 계획, 진행 중인 플랜끼리의 충돌 검수, 의존성 소통을 Coflight가 어디까지 맡을까? Multica 코드를 읽어
  보니 로드맵의 구조는 Multica에 이미 있다(상위·하위 이슈, 순서가 있는 단계, --blocked-by 의존, 우선순위, 지식 문서, 멘션과
  인박스). 차단 관계가 끝나지 않은 이슈는 실행을 시작하지 않는다. 하지만 지금의 Coflight 세션은 상위 이슈와 다른 이슈를 읽지
  않고, 진행 중인 다른 플랜과 무엇이 충돌하는지 볼 재료도 없다. 로컬 세션에는 Multica가 에이전트에게 이슈 나누기를 가르치는
  내장 스킬도 실리지 않는다."
- Options: "재료는 Coflight, 판단은 에이전트와 승인 (권장)", "이슈 나누기까지 Coflight가", "Multica에 맡기고 겹침만"
- Chosen: "재료는 Coflight, 판단은 에이전트와 승인 (권장)"

The maintainer then asked for the plan to rest on how agents working in parallel really detect conflicts. What such work
shows:

- **Records of who holds what cost more than they give.** File locks, session claim files and event ledgers need upkeep
  at every step. A claim column written by hand in a shared file becomes a conflict point itself, and a conflict
  matrix is maintained without being used to pick work. A keyword search for related decisions finds the same as a
  search by changed path. Scanning all other work at every session start times out as the work grows.
- **Declarations miss.** The paths a plan declares are a fraction of the paths it changes. Shared files such as lock
  files and changelogs make file-level overlap appear in almost every pair, mostly without touching the same function.
- **What holds up:** computing the work in flight on request; showing what could not be read as unknown, not none;
  using overlap as material for judgment, never as a gate; catching conflicts over a shared resource, such as
  migration numbers, by checks on the merged tree; leaving contradictions in content to people in review.

On 2026-12-03 the maintainer widened the work in flight to the workspace:

> multica 기반으로 작업하면서도 전체 작업 계획이나 진행상황을 효과적으로 충돌, 중복 관리하면서
> 시인성 가독성 좋게 인간 관리자, 운영자가 이해하기 좋게 multica에 이슈나 작업 진행 상황이 관리가 되어야돼

On 2026-12-10 the maintainer chose to judge overlap by scopes only and drop changed paths. That question and answer are
in the Context of
[coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md](coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md).

## Decision

1. **The work in flight is the unfinished issues, gathered only when `coflight work-in-flight` is called.** It reads
   every project, or the ones named, with assignees, statuses, blockers, snapshots and what each last recorded. What
   waits on a person comes first, each kind with what the person can do about it. What it could not read shows as
   unknown.
2. **What work touches together is judged by the scopes the repository defines.** Issues naming the same scope tell
   each other through scope notices, and the work-in-flight doc shows them apart from what waits on a person, since
   nobody is asked to decide anything about them
   ([coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md](coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md)).
   Changed paths are not compared.
3. **Agents and people judge conflicts and contradictions; Coflight blocks nothing.** Scope notices and the work in
   flight are facts beside that judgment. A person decides a duplicate and closes it with Multica's duplicate marking.
   Real conflicts surface when git merges; conflicts over a shared resource are caught by the repository's checks.

Who holds what, and in which order, is Multica's
([coflight-runs-on-multica-through-the-surfaces-it-promises.md](coflight-runs-on-multica-through-the-surfaces-it-promises.md)).

## Consequences

- What a piece of work touches shows only once its checkout publishes. An unpublished issue shows by status, assignee
  and blockers.
- Issues of a repository without a scopes command show nothing of what they touch together. Git reports same-file
  changes at merge.
- Agents need not gather the work in flight. Scope notices bring the issues that share their scopes into the session as
  new comments.

## Alternatives

| Alternative | Why not |
|---|---|
| Locks or claims, so two people cannot change the same path | They cost upkeep at every step, and Multica's assignment is already the claim |
| Predict overlap from declared paths | Declared paths are a fraction of the paths changed |
| Store a conflict matrix or an order | Only upkeep cost; never used to pick work |
| Block work on overlap | File-level overlap is mostly not a conflict, so this blocks correct work |
| Find related decisions, plans or duplicates by keyword or similarity | No better than a search by path, and guessed duplicates are false positives. Whether two things relate is judged by reading |
| Show issues that changed the same paths as overlapping | Branches in flight together often share a file and seldom conflict. A snapshot carrying changed paths exposes file names to the whole workspace and rewrites issue metadata on every file change |
| Gather only what is linked to one issue, for its agent | Scope notices already tell issues that share scopes, and Multica shows each issue's blockers, parent and sub-issues. The same facts would be kept two ways |
| Gather the work in flight at every session start | Times out as the work in flight grows |
| Coflight splits issues | Rewraps the `multica` CLI's issue features and must follow every Multica change |
| Keep workspace state in issue metadata and read it back | Anyone, agents included, can write metadata. Reading it back as a source trusts values that drift from the timeline |
| Tell waiting work by reading questions in comments | A heuristic over people's writing |

## What would reopen it

- Multica shows conflicts or overlap between work in flight itself.
- Conflicts that scopes miss keep costing at landing. Then previewing real conflicts between in-flight branches with
  `git merge-tree` is weighed.
