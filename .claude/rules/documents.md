---
paths:
  - "docs/**"
  - "README.md"
  - "AGENTS.md"
---

# Documents

Write for a reader in a hurry: the point first, short sentences, lists and tables over paragraphs, and a
Mermaid diagram where a flow, a sequence or who-talks-to-whom is easier seen than read. Cut what the
reader would not miss.

`AGENTS.md` § Map names the one home of each kind of fact. A document says what the code, the tree,
`--help`, the schemas, the tests and the config cannot: why, the constraints, what upstream does, the
words, the map and what a person does. It does not restate how a part behaves.

- A document states what holds now, as though it had always been so; git keeps what changed and when.
  Outside a verbatim quote, a document names neither a milestone's number nor the Coflight version
  something arrived in, which point nowhere once the milestone leaves the plan.
- A milestone with something to weigh gets its design record when it starts, and its item in the plan
  links to it. When the milestone lands, the item leaves the plan and the record is deleted in the same
  change: the maintainer's decisions in it move into `docs/decisions/`; a rejected alternative that
  still holds moves into the Alternatives of the decision it concerns, or, when it concerns a
  mechanism, into a short doc comment at the code someone would change to propose it again; and what
  it left unchecked that the code relies on moves to `docs/premises.md`. Git keeps the record.
  `cargo xtask check` refuses a design record the plan does not link.
- `docs/premises.md` holds, by topic, the facts current code or a decision relies on, each as a row
  naming the version it was checked on and how, and those relied on but still unchecked. A row checked
  again is rewritten and a fact nothing relies on any more is deleted; how a measurement was run, a
  superseded result and what a Coflight flow did when run stay in git.
- A meaning in `docs/glossary.md`, which every session loads, says what the thing is, not how it behaves,
  in at most 200 characters, and a table cell of `docs/architecture.md` takes at most 300.
  `cargo xtask check` refuses a longer one.
- A relative link names a file that exists and, after `#`, one of its headings, so renaming a heading
  means updating what links to it. `cargo xtask check` refuses a broken one.
