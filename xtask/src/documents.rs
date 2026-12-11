//! Holds the documents whose role is short to that role (`.claude/rules/documents.md`): a word's
//! meaning in `docs/glossary.md`, which every session loads, is a definition, a cell of
//! `docs/architecture.md` is a line of what a part does, whose code says how it behaves, and a design
//! record lives only while the plan links it, so it leaves with its milestone's item.

use std::path::Path;

/// The most characters a meaning in `docs/glossary.md` holds: two sentences of definition.
const MEANING_MAX_CHARS: usize = 300;

/// The most characters a table cell of `docs/architecture.md` holds: a line of what a part is.
const CELL_MAX_CHARS: usize = 300;

/// The folder of design records.
const DESIGN: &str = "docs/design";

/// The plan in `DESIGN` whose items link the design records of milestones not yet landed.
const PLAN: &str = "implementation-plan.md";

pub fn check(root: &Path) -> Vec<String> {
    let mut findings = match std::fs::read_to_string(root.join("docs/glossary.md")) {
        Ok(glossary) => long_meanings(&glossary),
        Err(error) => vec![format!("documents: cannot read docs/glossary.md: {error}")],
    };
    match std::fs::read_to_string(root.join("docs/architecture.md")) {
        Ok(architecture) => findings.extend(long_cells(&architecture)),
        Err(error) => findings.push(format!(
            "documents: cannot read docs/architecture.md: {error}"
        )),
    }
    match (
        std::fs::read_to_string(root.join(DESIGN).join(PLAN)),
        std::fs::read_dir(root.join(DESIGN)),
    ) {
        (Ok(plan), Ok(entries)) => {
            let mut records: Vec<String> = entries
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .path()
                        .extension()
                        .is_some_and(|extension| extension == "md")
                })
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name != PLAN)
                .collect();
            records.sort();
            findings.extend(unplanned_records(&plan, &records));
        }
        (Err(error), _) | (_, Err(error)) => {
            findings.push(format!("documents: cannot read {DESIGN}: {error}"));
        }
    }
    findings
}

/// A finding for every design record in `records` that `plan` does not link: once its milestone's
/// item leaves the plan, what lasts in it has moved and the record goes too.
fn unplanned_records(plan: &str, records: &[String]) -> Vec<String> {
    records
        .iter()
        .filter(|record| !plan.contains(&format!("]({record}")))
        .map(|record| {
            format!(
                "documents: {DESIGN}/{record} is not linked from {DESIGN}/{PLAN}; a design record lives only while its milestone's item links it, so once the milestone lands move what lasts in it and delete it"
            )
        })
        .collect()
}

/// A finding for every table cell of `architecture` longer than a line of what a part is.
fn long_cells(architecture: &str) -> Vec<String> {
    let mut findings = Vec::new();
    for (index, line) in architecture.lines().enumerate() {
        let line = line.trim();
        if !line.starts_with('|') || line.starts_with("|---") {
            continue;
        }
        for cell in line.trim_matches('|').split('|').map(str::trim) {
            let chars = cell.chars().count();
            if chars > CELL_MAX_CHARS {
                findings.push(format!(
                    "documents: docs/architecture.md:{}: a cell of {chars} characters is past the {CELL_MAX_CHARS} a line of the map holds; say how the part behaves in its module's doc comments",
                    index + 1
                ));
            }
        }
    }
    findings
}

/// A finding for every row whose `Meaning` cell is longer than a definition, naming the row by its
/// first English word as the `English` column holds it, or by its line when the table has none.
fn long_meanings(glossary: &str) -> Vec<String> {
    let mut findings = Vec::new();
    let mut columns: Option<(usize, Option<usize>)> = None;
    for (index, line) in glossary.lines().enumerate() {
        let line = line.trim();
        if !line.starts_with('|') {
            columns = None;
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        let Some((meaning, english)) = columns else {
            columns = cells
                .iter()
                .position(|cell| *cell == "Meaning")
                .map(|meaning| (meaning, cells.iter().position(|cell| *cell == "English")));
            continue;
        };
        if cells.first().is_some_and(|cell| cell.starts_with("---")) {
            continue;
        }
        let Some(cell) = cells.get(meaning) else {
            continue;
        };
        let chars = cell.chars().count();
        if chars > MEANING_MAX_CHARS {
            let named = english
                .and_then(|english| cells.get(english))
                .map_or_else(|| format!("line {}", index + 1), |word| format!("`{word}`"));
            findings.push(format!(
                "documents: docs/glossary.md:{}: the meaning of {named} is {chars} characters, past the {MEANING_MAX_CHARS} a definition holds; move how it behaves to the code or the guide",
                index + 1
            ));
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meaning_longer_than_a_definition_is_refused_by_its_word() {
        let long = "x".repeat(MEANING_MAX_CHARS + 1);
        let glossary = format!(
            "| 한국어 | English | Meaning |\n|---|---|---|\n| 가 | short | Fine. |\n| 나 | long | {long} |\n\n| Other | Meaning |\n|---|---|\n| {long} | ok |\n"
        );
        assert_eq!(
            long_meanings(&glossary),
            [format!(
                "documents: docs/glossary.md:4: the meaning of `long` is {} characters, past the {MEANING_MAX_CHARS} a definition holds; move how it behaves to the code or the guide",
                MEANING_MAX_CHARS + 1
            )]
        );
    }

    #[test]
    fn a_map_cell_past_a_line_is_refused() {
        let architecture = format!(
            "| Part | Its job |\n|---|---|\n| Processes | Running a command |\n| x | {} |\n",
            "y".repeat(CELL_MAX_CHARS + 1)
        );
        assert_eq!(
            long_cells(&architecture),
            [format!(
                "documents: docs/architecture.md:4: a cell of {} characters is past the {CELL_MAX_CHARS} a line of the map holds; say how the part behaves in its module's doc comments",
                CELL_MAX_CHARS + 1
            )]
        );
    }

    #[test]
    fn a_design_record_the_plan_does_not_link_is_refused() {
        let plan = "## Scopes\n\nWeighed in [its record](scopes.md#choices).\n";
        assert_eq!(
            unplanned_records(plan, &["landed.md".to_owned(), "scopes.md".to_owned()]),
            [format!(
                "documents: {DESIGN}/landed.md is not linked from {DESIGN}/{PLAN}; a design record lives only while its milestone's item links it, so once the milestone lands move what lasts in it and delete it"
            )]
        );
    }

    #[test]
    fn a_meaning_is_measured_in_characters_not_bytes() {
        let korean = "가".repeat(MEANING_MAX_CHARS);
        let glossary = format!("| English | Meaning |\n|---|---|\n| word | {korean} |\n");
        assert_eq!(long_meanings(&glossary), Vec::<String>::new());
    }
}
