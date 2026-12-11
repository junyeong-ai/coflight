---
id: coflight-decision-coflight-is-a-standalone-project-that-harness-tools-integrate-with-one-way
title: Coflight is a standalone project that harness tools integrate with one way
status: accepted
created: 2026-11-29
---

# Coflight is a standalone project that harness tools integrate with one way

## Context

The maintainer decided this on 2026-11-29, after choosing to build a tool that runs on Multica
([coflight-runs-on-multica-through-the-surfaces-it-promises.md](coflight-runs-on-multica-through-the-surfaces-it-promises.md)),
and added `coflight validate` on 2026-12-10.

**Standalone.** A harness tool generates a repository's Claude Code harness (rules, hooks, settings, skills) and checks
it offline and deterministically. It needs no network, coordinates no workflow, and is pinned per repository. Coflight
talks to Multica and runs where work is pushed. Of three options (a standalone project that harness tools integrate
with one way, recommended; a feature of a harness tool; a separate binary in a harness tool's repository), the
maintainer chose the first. The maintainer also had this repository depend on and bind to no repository other than
Multica, and carry no organization's domain.

**Network.** Asked whether to guide the network path to forges through an organization's proxy or a fixed egress IP,
the maintainer said:

> 프록시까지 우리가 다뤄야돼? 그건 조직의 상황으로 알아서 설계하면 되는거 아니야?
> 이것까지 의존성이 있는거야?

**Validation.** On 2026-12-10 both pilot repositories had each built a validator for roadmap items against Coflight's
schema. Neither caught rules the schema cannot hold.

- Question: "저장소의 도구가 만든 roadmap 항목을, Coflight가 게시할 때와 똑같은 판정으로 반영 전에 검사하는 명령을 둘까? 지금
  [한 repository]는 ajv로, [다른 repository]는 jsonschema로 각자 검증기를 만들었다. 두 검증기는 schema에 담기지 않는 규칙(key
  중복, scope 접두)을 못 본다. 앞서 [한 repository]에는 '더하지 않는다'고 했지만, 범용 도구 관점에서는 판단이 달라진다."
- Chosen: "둔다 (권장)"

## Decision

1. **Coflight is a standalone project.** Its code, comments, documents and commits name no other repository, its paths
   or identifiers, and no organization's domain or address. They name only what Coflight runs on: Multica and the
   agent CLIs.
2. **Harness tools integrate with Coflight one way.**
   - Coflight publishes the repository contract, and the formats repository tooling exchanges with it, as public
     contracts.
   - Harness tools generate and check `coflight.toml`, and the documents repository commands print, against those
     contracts. `coflight validate` judges such a document as Coflight does when it reads it, before landing and
     without Multica.
   - Coflight knows no harness tool.
3. **The network is the organization's.** Coflight makes no network calls of its own. The git, agent CLIs and
   `multica` CLI it runs follow the standard proxy variables, which the daemon owner sets in the daemon's environment
   and a person in their own shell. No organization's proxy, egress address or allow list appears in this repository.

## Consequences

- A team on Multica installs only Coflight. Where a repository also uses a harness tool, the two meet only at the
  public contracts.
- Coflight's releases for Multica changes move neither a harness tool's releases nor its per-repository pins. The two
  release separately; the code they could share is little more than config reading and JSON output.
- The repository contract is read from git history, so Coflight keeps reading its earlier versions
  ([contracts-change-in-place-while-only-repositories-the-maintainer-controls-use-them.md](contracts-change-in-place-while-only-repositories-the-maintainer-controls-use-them.md)).
- Adopting repositories need no validator of their own.

## Alternatives

| Alternative | Why not |
|---|---|
| Make Coflight a feature of a harness tool | Brings network, Multica and the Codex sandbox into an offline tool; its users who do not use Coflight carry those dependencies and that attack surface; every Multica change moves every repository's pin |
| A separate binary in a harness tool's repository | Shares the repository and CI, but ties the release cycles together and blurs the boundary between the products |
| Each repository checks against the installed schema | Misses the rules a schema cannot hold, and every repository keeps a validator and its dependencies |
| Guide the network around an organization's proxy or fixed egress IP | Coflight would fix one network for organizations whose networks differ |

## What would reopen it

- A harness tool takes on runtime supervision or Multica integration.
- Repositories that use both tools keep needing integration the public contracts cannot carry.
