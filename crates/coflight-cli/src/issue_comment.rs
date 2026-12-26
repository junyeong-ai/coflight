//! The layout every comment Coflight posts on an issue follows, so people can read it where they
//! first meet it: Multica's inbox and OS notifications show a comment's raw text cut to one line.
//! The first line says what happened in plain words, with no Markdown; what someone must do follows
//! it as a quote with a bold label; the body comes after.

use std::fmt::{Display, Write as _};

/// What someone must do about a comment: a label and one sentence per thing.
pub(crate) struct Ask<'a> {
    pub(crate) label: &'a str,
    pub(crate) items: Vec<String>,
}

/// The opening of a comment: its plain `headline`, then each of `asks` that holds anything as a
/// quote of its own, ending with a blank line for the body to follow.
pub(crate) fn opening(headline: &str, asks: &[Ask<'_>]) -> String {
    let mut text = format!("{headline}\n\n");
    for Ask { label, items } in asks {
        match items.as_slice() {
            [] => {}
            [item] => {
                let _ = write!(text, "> **{label}:** {item}\n\n");
            }
            items => {
                let _ = writeln!(text, "> **{label}**");
                for item in items {
                    let _ = writeln!(text, "> - {item}");
                }
                text.push('\n');
            }
        }
    }
    text
}

/// The link to the issue `id` that says `text`, such as its key, which Multica shows as a chip that
/// opens the issue.
pub(crate) fn mention(text: impl Display, id: impl Display) -> String {
    format!("[{text}](mention://issue/{id})")
}

/// The headline of a comment Coflight puts on another issue only to tell it something. Multica
/// starts no agent for a comment whose first word is `/note`, nor when such a comment is edited,
/// whoever the issue is assigned to; it still notifies the issue's subscribers. Without it, a
/// member's comment that mentions no one starts the agent or squad the issue is assigned to.
pub(crate) fn note(headline: &str) -> String {
    format!("/note {headline}")
}

/// Whether Multica takes `content` for a note, which starts no agent and is put in no running turn:
/// its first word is `/note`, in any case.
pub(crate) fn opens_with_note(content: &str) -> bool {
    content
        .split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("/note"))
}

/// The line a comment opens with, as Multica's inbox shows it: its first line that holds anything,
/// without a first word `/note`, which only tells Multica to start no agent.
pub(crate) fn first_line(content: &str) -> &str {
    let line = content
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    without_note(line)
}

/// `text` from its first word on, without a first word `/note`, which only tells Multica to start
/// no agent.
pub(crate) fn without_note(text: &str) -> &str {
    let text = text.trim_start();
    match text.split_once(char::is_whitespace) {
        Some(("/note", rest)) => rest.trim_start(),
        _ if text == "/note" => "",
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_a_comment_whose_first_word_is_slash_note_in_any_case() {
        for note in ["/note check expiry", "  /NOTE", "/note", "\n/Note\tx"] {
            assert!(opens_with_note(note), "{note:?}");
        }
        for other in ["/notes", "/ note", "see foo/note", ""] {
            assert!(!opens_with_note(other), "{other:?}");
        }
    }

    #[test]
    fn a_comment_opens_with_its_first_line_holding_anything_less_a_first_word_note() {
        assert_eq!(first_line(&note("Shares `api:a`.")), "Shares `api:a`.");
        assert_eq!(
            first_line("\n  Landed: the form.\n\nBody"),
            "Landed: the form."
        );
        assert_eq!(first_line("/notebook is open"), "/notebook is open");
        assert_eq!(first_line("/note"), "");
        assert_eq!(first_line(""), "");
        assert_eq!(without_note(" /note\nAgreed.\n\nBody"), "Agreed.\n\nBody");
        assert_eq!(without_note("/notebook is open"), "/notebook is open");
    }

    #[test]
    fn the_headline_comes_first_and_what_to_do_follows_it_as_a_quote() {
        assert_eq!(opening("Did it.", &[]), "Did it.\n\n");
        let one = Ask {
            label: "To answer",
            items: vec!["Move it.".to_owned()],
        };
        assert_eq!(
            opening("Did it.", std::slice::from_ref(&one)),
            "Did it.\n\n> **To answer:** Move it.\n\n"
        );
        let two = Ask {
            label: "To check",
            items: vec!["One.".to_owned(), "Two.".to_owned()],
        };
        let none = Ask {
            label: "None",
            items: Vec::new(),
        };
        assert_eq!(
            opening("Did it.", &[two, none, one]),
            "Did it.\n\n> **To check**\n> - One.\n> - Two.\n\n> **To answer:** Move it.\n\n"
        );
    }
}
