---
id: coflight-decision-coflight-ships-apache-2-0-binaries-that-ci-builds-from-version-tags
title: Coflight ships Apache-2.0 binaries that CI builds from version tags
status: accepted
created: 2026-12-05
---

# Coflight ships Apache-2.0 binaries that CI builds from version tags

## Context

The maintainer decided this on 2026-12-05, after this repository went public, asking:

> 그리고 ci 기반으로 릴리즈 빌드도 필요하진 않을까?

Using Coflight then meant cloning this repository and building it with a Rust toolchain, the biggest hurdle for teams
not on Rust. With no license, nobody had the right to use the public code.

- Question: "Coflight는 공개 저장소인데 라이선스가 UNLICENSED(LICENSE 파일 없음)다. 이대로면 남은 코드를 보기만 하고 쓰거나
  바이너리를 받아 쓸 권리가 없다. 릴리스 바이너리를 공개로 내기 전에 라이선스를 정할까?"
- Options: "Apache-2.0 (권장)", "MIT", "UNLICENSED로 둔다"
- Chosen: "Apache-2.0 (권장)"
- Question: "CI와 릴리스를 어디까지 둘까? 검사 워크플로는 push와 PR마다 Linux와 macOS에서 mise run check를 돌린다. 릴리스
  워크플로는 v* 태그에서 macOS·Linux 바이너리 넷과 체크섬, 출처 증명을 GitHub Release로 낸다."
- Options: "검사와 릴리스, 첫 릴리스까지 (권장)", "워크플로만 두고 릴리스는 나중에", "검사 워크플로만"
- Chosen: "검사와 릴리스, 첫 릴리스까지 (권장)"

On 2026-12-11 the maintainer asked about installing through mise:

> 그런데 설치를 mise로 하게하는게 적절해? 설치나 실행에 오버헤드가 있지 않아?
> 오버헤드나 불필요한 mise 의존성이 있을것 같은데 그냥 직접 설치해도 되지 않아?

- Question: "mise를 거치면 coflight를 부를 때마다 약 36ms가 더 든다(shim 50.1ms 대 직접 14.0ms, 40회 평균). hook은 도구 호출마다
  도는데 매번 이 비용을 낸다. mise 안내는 빼고 직접 설치로 가는데, 방식을 골라 달라. 지금의 결정 기록은 '설치 스크립트를 두지
  않는다'이다."
- Options: "설치 스크립트 하나 (권장)", "스크립트 없이 직접 내려받기"
- Chosen: "설치 스크립트 하나 (권장)"

## Decision

1. **Coflight is licensed Apache-2.0.**
2. **A release is a version tag.** The tag goes on the commit that raised the version, once main's check has passed it,
   and CI builds the binaries from it. `AGENTS.md` § Verification gives the procedure.
3. **One install script, no code signing.** `install.sh` installs the latest release's binaries after checking their
   SHA-256; running it again upgrades, and `--uninstall` removes them. Each release also attests where its archives were built, which
   `gh attestation verify` checks. The macOS binaries are not signed or notarized. Building from source remains
   possible.

## Consequences

- Other repositories' instructions point to Coflight by version, not by commit.
- Contracts change in place in a release, and repositories update their tooling with it
  ([contracts-change-in-place-while-only-repositories-the-maintainer-controls-use-them.md](contracts-change-in-place-while-only-repositories-the-maintainer-controls-use-them.md)),
  so a release bundles changes. Several releases a day make adopting repositories redo work.
- The macOS binaries are unsigned, so Gatekeeper may block one downloaded in a browser. Downloads from a terminal
  (the install script, `gh`, `curl`) are not blocked.
- The script names the release targets, so a new target changes the release workflow and the script together.

## Alternatives

| Alternative | Why not |
|---|---|
| Generate workflows and install scripts with cargo-dist | A common path, but for one package of four executables it generates large workflows and config that must be regenerated and reconciled |
| Install through mise's `github` backend | A shim stands before every call: 50.1 ms against 14.0 ms for the binary itself (40-call mean), paid on every hook call; and every user needs mise |
| Download by hand only | Every checkout runs the one latest release, so every machine would repeat download, check and unpack on every release |
| Sign and notarize the macOS binaries | Needs an Apple developer account, and changes nothing for people who download from a terminal |
| Run the checks again in the release workflow | Checks the same commit twice; confirming the check result guards the same thing |

## What would reopen it

- People download in a browser, and Gatekeeper becomes a problem.
- Running on Linux gives results that differ from CI's tests.
- Someone wants Coflight on Windows. Process handling today assumes unix.
