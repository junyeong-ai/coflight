---
id: coflight-decision-contracts-change-in-place-while-only-repositories-the-maintainer-controls-use-them
title: Contracts change in place while only repositories the maintainer controls use them
status: accepted
created: 2026-12-08
---

# Contracts change in place while only repositories the maintainer controls use them

## Context

The maintainer decided this on 2026-12-08 and confirmed it on 2026-12-09. On 2026-12-08, answering a proposal to keep
old fields as deprecated and pin Coflight's version per repository, the maintainer said:

> repository의 mise.toml에 Coflight 버전 고정 << 이건 제외해 각 저장소별이 아니라 전역으로만 관리할거야 오히려 저장소별로 ㅂ버젼이
> 달라지면 문제야
> 스키마에 deprecated로 표시한다 << 이건 뭐야? 하위호환성 고려없이 바로 최신버젼으로 도입하고 최적으로 최신화 해서 활용하도록 하자
>
> 지금은 우리가 제어가능한 저장소에서만 사용하니까 처음부터 이렇게 설계된것처럼 클린하게 불필요한 하위호환성 코드나 주석을 남기지 않고
> 최적으로 작업해

On 2026-12-09, when a repository's tooling was about to refuse Coflight versions below a floor, the maintainer said:

> [그 repository의 Coflight 버전 하한 상수] 이건 남길 필요없어 지금 사용하는 곳은 내 로컬이 전부야 그러니까 지난 버전을 사용하는 곳도
> 없으니까 불필요하고 무가치한거 하지말고
>
> […]
>
> 최소버젼도 장치도 없이 그냥 전역을 최신으로 최적화해서 사용하도록 해

## Decision

1. **There is one global Coflight version, always the latest.** No per-repository pin, no version floor, no version
   check. Every checkout uses the same Coflight, and repository tooling judges only by the installed Coflight's
   schemas.
2. **A contract changes in place, in the release that needs the change.** No field, value or file stays for old
   readers or writers, and the version number stays. The release notes say what changed, and repositories update their
   tooling with that release.
3. **Formats read from git history are the exception.** The repository contract is read from commits already made (the
   base commit, the tip of the base branch), which cannot be edited, so Coflight keeps reading its earlier versions.

## Consequences

- In a release that changes a contract, the global Coflight is upgraded first, then repository tooling. An older
  Coflight refuses output with a field it does not know, whole.
- `.claude/rules/contracts.md` and the guides' account of what repository tooling can rely on state this policy.

## What would reopen it

- A repository the maintainer does not control uses Coflight. Then the formats it relies on are kept by version.
- Checkouts come to need different Coflight versions.
