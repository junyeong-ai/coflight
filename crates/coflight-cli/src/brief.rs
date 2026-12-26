//! How a brief reads on an issue: each field under its heading in the order the brief gives them,
//! entries as a list, the acceptance criteria numbered so that a review or a comment can point at
//! one, and a field left empty left out.

use std::fmt::Write as _;

use coflight_contract::{Brief, BriefField};

use crate::board_text::Text;

/// `brief` as the Markdown of an issue's description, its headings in the words of `text`. Each entry is drawn as written: escaping `~`
/// would need code spans told apart and change the text where it misjudged, and linking issue keys
/// would link text shaped like one, such as `UTF-8` or `SHA-256`.
pub(crate) fn markdown(brief: &Brief, text: &Text) -> String {
    let mut sections = Vec::new();
    for field in BriefField::ALL {
        let entries = brief.entries(field);
        if entries.is_empty() {
            continue;
        }
        sections.push(match field {
            BriefField::Background => section(&text.heading_background(), entries),
            BriefField::Goal => section(&text.heading_goal(), entries),
            BriefField::NonGoals => section(&text.heading_non_goals(), entries),
            BriefField::Impact => section(&text.heading_impact(), entries),
            BriefField::AcceptanceCriteria => {
                drawn(&text.heading_acceptance_criteria(), entries, |number| {
                    format!("{number}.")
                })
            }
        });
    }
    sections.join("\n\n")
}

/// `entries` as a list under `heading`, as a brief's field is drawn.
pub(crate) fn section(heading: &str, entries: &[String]) -> String {
    drawn(heading, entries, |_| "-".to_owned())
}

/// `entries` under `heading`, each after the bullet `bullet` gives for its number, from 1.
fn drawn(heading: &str, entries: &[String], bullet: impl Fn(usize) -> String) -> String {
    let mut section = format!("### {heading}");
    for (number, entry) in (1..).zip(entries) {
        let _ = write!(section, "\n{} {}", bullet(number), entry.trim());
    }
    section
}

#[cfg(test)]
mod tests {
    use coflight_contract::Language;

    use super::*;

    fn lines(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_owned()).collect()
    }

    #[test]
    fn each_field_reads_under_its_heading_with_numbered_criteria_and_no_empty_non_goals() {
        let text = Text::of(Language::English);
        let mut brief = Brief {
            background: lines(&["Only passwords sign people in."]),
            goal: lines(&["A link by email signs people in.", " It works on phones. "]),
            non_goals: Vec::new(),
            impact: lines(&["App users"]),
            acceptance_criteria: lines(&["A link signs in.", "A used link does not."]),
        };
        assert_eq!(
            markdown(&brief, text),
            "### Background\n- Only passwords sign people in.\n\n\
             ### Goal\n- A link by email signs people in.\n- It works on phones.\n\n\
             ### Impact\n- App users\n\n\
             ### Acceptance criteria\n1. A link signs in.\n2. A used link does not."
        );
        brief.non_goals = lines(&["Passwords stay."]);
        assert!(
            markdown(&brief, text).contains("\n\n### Non-goals\n- Passwords stay.\n\n### Impact\n"),
            "{}",
            markdown(&brief, text)
        );
    }
}
