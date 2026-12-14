---
paths:
  - "docs/decisions/**"
---

# Decision records

A decision record says why something is built or decided this way, for a person who later asks why.

- File name: the decision as a kebab-case sentence
  (`coflight-runs-on-multica-through-the-surfaces-it-promises.md`).
- Frontmatter: `id: coflight-decision-<file name>`, `title`, `status` (`open` while being decided,
  `accepted` once it holds), `created`.
- Sections: `## Context` (who decided, when, and the question and answer that decided it),
  `## Decision`, `## Consequences`; `## Alternatives` and `## What would reopen it` when there are any.
- A person's words and the answer labels they chose from are quoted verbatim, and a question when it can
  be. What they say of another repository or organization is cut with `[…]`, and a question that turns on
  one is told as the need behind it: a bracketed description still records that repository.
- A record says what holds now. One that a later decision changes is rewritten to what holds now and
  points to the record that changed it, without saying what changed; git keeps the old text.
- A record states the decision, not its mechanism: a change in how a decision is carried out that leaves
  the decision as it was changes the code and the guide, not the record.
