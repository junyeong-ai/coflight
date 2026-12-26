//! Notes between issues: `coflight note` leaves on another issue what its work must know, such as
//! an agreement that changes it, where that issue's sessions read it as a new comment. A note opens
//! with `/note`, so it starts no agent, whoever the issue is assigned to; what the assignee must act
//! on is asked as a question, which starts it. When the checkout's branch records an issue, the note
//! names it and is recorded there, so the team sees on that issue what its work agreed with whom;
//! the record opens with `/note` too, and new comments pass over it.

use std::fmt::Write as _;

use coflight_multica::{
    COMMENT_MAX_CHARS, Comment, CommentId, Issue, IssueKey, Multica, MulticaError,
};

use crate::board_text::Voice;
use crate::issue_comment;
use crate::marker;
use crate::sha256;

/// The marker kind that ends a note.
const NOTE_KIND: &str = "note";
/// The marker kind that ends the record of a note on the issue that left it.
const NOTED_KIND: &str = "noted";
/// The version of both markers' fields.
const VERSION: u32 = 0;

/// Why a note was not left, or not recorded.
#[derive(Debug, thiserror::Error)]
pub(crate) enum NoteError {
    #[error(
        "{0} is the issue this checkout's branch records; leave a note on it with `coflight work note`"
    )]
    Itself(IssueKey),
    #[error("the note says nothing")]
    Empty,
    #[error(
        "the note would take a comment {chars} characters long, more than the {COMMENT_MAX_CHARS} Multica takes; shorten the note"
    )]
    Long { chars: usize },
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error(
        "left the note on {key} in comment {comment}, but could not record it on {noting}; leave it again with the same words, which records it without leaving it twice: {error}"
    )]
    Unrecorded {
        key: IssueKey,
        comment: CommentId,
        noting: IssueKey,
        error: Box<MulticaError>,
    },
}

/// Leaves `content` on `noted` as a note, naming `noting`, the issue of the checkout that leaves
/// it, when there is one, and recording it there, both in `voice`. A first word `/note` of `content`
/// is the one the note opens with, not a second. Left again with the same
/// words from the same issue, or from none, neither is posted twice for 7 days. Returns the note's
/// comment.
pub(crate) fn leave(
    multica: &Multica,
    noting: Option<&Issue>,
    noted: &Issue,
    content: &str,
    voice: &Voice,
) -> Result<CommentId, NoteError> {
    if let Some(noting) = noting.filter(|noting| noting.id == noted.id) {
        return Err(NoteError::Itself(noting.key.clone()));
    }
    let content = issue_comment::without_note(content).trim_end();
    if content.is_empty() {
        return Err(NoteError::Empty);
    }
    let left = note(noting, content, voice);
    let recorded = noting.map(|_| record(noted, content, voice));
    let chars = recorded
        .iter()
        .chain([&left])
        .map(|comment| comment.chars().count())
        .max()
        .unwrap_or_default();
    if chars > COMMENT_MAX_CHARS {
        return Err(NoteError::Long { chars });
    }
    let posted = multica.comment_once(
        &noted.id,
        None,
        &left,
        &key(&[
            NOTE_KIND,
            noting.map_or("", |noting| noting.id.as_ref()),
            noted.id.as_ref(),
            content,
        ]),
    )?;
    if let (Some(noting), Some(recorded)) = (noting, recorded) {
        multica
            .comment_once(
                &noting.id,
                None,
                &recorded,
                &key(&[NOTED_KIND, posted.id.as_ref()]),
            )
            .map_err(|error| NoteError::Unrecorded {
                key: noted.key.clone(),
                comment: posted.id.clone(),
                noting: noting.key.clone(),
                error: Box::new(error),
            })?;
    }
    Ok(posted.id)
}

/// Whether `comment` records a note its issue left elsewhere.
pub(crate) fn records_note(comment: &Comment) -> bool {
    marker::last(&comment.content, NOTED_KIND).is_some()
}

/// The idempotency key of the comment `parts` name.
fn key(parts: &[&str]) -> String {
    sha256::hex(parts.join("\n").as_bytes())
}

/// The note `content` on another issue: its first line after `/note`, the rest of it, then the
/// issue `noting` that left it, when there is one, and where it was left from.
fn note(noting: Option<&Issue>, content: &str, voice: &Voice) -> String {
    let (headline, body) = content.split_once('\n').unwrap_or((content, ""));
    let mut text = issue_comment::opening(&issue_comment::note(headline.trim_end()), &[]);
    let body: Vec<&str> = body
        .lines()
        .skip_while(|line| line.trim().is_empty())
        .collect();
    if !body.is_empty() {
        let _ = write!(text, "{}\n\n", body.join("\n"));
    }
    let facts: Vec<String> = noting
        .map(|noting| {
            voice
                .text
                .note_from(issue_comment::mention(&noting.key, &noting.id))
        })
        .into_iter()
        .chain(voice.fact())
        .collect();
    for fact in &facts {
        let _ = writeln!(text, "- {fact}");
    }
    if !facts.is_empty() {
        text.push('\n');
    }
    text.push_str(&marker::block(
        NOTE_KIND,
        &format!("version={VERSION}{}", voice.marker_fields()),
    ));
    text
}

/// The record of the note `content` on `noted`, on the issue that left it.
fn record(noted: &Issue, content: &str, voice: &Voice) -> String {
    let quoted = content.lines().fold(String::new(), |mut quoted, line| {
        let _ = writeln!(quoted, "> {line}");
        quoted
    });
    let fact = voice
        .fact()
        .map_or_else(String::new, |fact| format!("- {fact}\n\n"));
    format!(
        "{}{quoted}\n{}\n\n{fact}{}",
        issue_comment::opening(
            &issue_comment::note(&voice.text.note_left(noted.key.as_ref())),
            &[]
        ),
        voice
            .text
            .note_read(issue_comment::mention(&noted.key, &noted.id)),
        marker::block(
            NOTED_KIND,
            &format!("version={VERSION}{}", voice.marker_fields())
        ),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use coflight_multica::{IssueId, Priority, StatusKey};

    use super::*;
    use crate::agent_cli::RanIn;
    use crate::board_text::tests::english;

    fn issue(id: &str, key: &str) -> Issue {
        Issue {
            id: IssueId::from(id),
            key: IssueKey::from(key),
            number: coflight_multica::IssueNumber::from(
                key.rsplit_once('-').unwrap().1.parse::<u32>().unwrap(),
            ),
            title: String::new(),
            description: String::new(),
            status: StatusKey::todo(),
            project: None,
            priority: Priority::None,
            assignee: None,
            parent: None,
            stage: None,
            blockers: Vec::new(),
            dependents: None,
            last_activity_at: None,
            revision: None,
            labels: Vec::new(),
            metadata: BTreeMap::new(),
        }
    }

    #[test]
    fn a_note_that_says_nothing_or_that_multica_would_refuse_is_not_left() {
        // A `multica` that cannot start: anything sent fails as not started.
        let multica = Multica::new("/nonexistent/multica");
        let left = |noting: Option<&Issue>, content: &str| {
            leave(
                &multica,
                noting,
                &issue("issue-2", "APP-2"),
                content,
                &english(RanIn::Run),
            )
        };
        let app_1 = issue("issue-1", "APP-1");
        for empty in ["", " \n\t", "/note", "  /note \n\n"] {
            assert!(
                matches!(left(Some(&app_1), empty), Err(NoteError::Empty)),
                "{empty:?}"
            );
        }
        assert!(matches!(
            left(Some(&issue("issue-2", "APP-2")), "Agreed."),
            Err(NoteError::Itself(key)) if key.as_ref() == "APP-2"
        ));

        let lines = "a\n".repeat(30_000);
        assert!(lines.chars().count() <= COMMENT_MAX_CHARS);
        assert!(
            matches!(left(Some(&app_1), &lines), Err(NoteError::Long { chars }) if chars > COMMENT_MAX_CHARS)
        );
        let long = "a".repeat(COMMENT_MAX_CHARS);
        assert!(
            matches!(left(None, &long), Err(NoteError::Long { chars }) if chars > COMMENT_MAX_CHARS)
        );
        for noting in [Some(&app_1), None] {
            assert!(matches!(
                left(noting, "Agreed."),
                Err(NoteError::Multica(MulticaError::Spawn { .. }))
            ));
        }
    }
}
