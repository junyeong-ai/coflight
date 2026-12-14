//! A snapshot: the scopes an issue's branch changes, as a checkout of it last published them, kept
//! in the issue's metadata so that work nobody pushed yet is seen beside other issues. `coflight
//! publish` writes it when the branch changes; the work in flight reads it. It holds while its
//! issue is unfinished. Anyone can write an issue's metadata, so a snapshot is shown and told of,
//! and nothing approves or refuses by it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use coflight_contract::{ScopePrefix, ScopesCommand};
use coflight_multica::{Issue, MetadataValue};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::agent_cli::{RanIn, Sessions};
use coflight_contract::CommitSha;

/// The metadata key an issue keeps its snapshot under.
pub(crate) const KEY: &str = "coflight.snapshot";
/// How long a snapshot's JSON may be. Multica holds an issue's metadata to 8KB in all, and the rest
/// is left to the issue's branch and repository and to other tools' keys.
const LIMIT: usize = 4096;

/// One scope the repository's scopes command printed: text without whitespace.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Scope(String);

impl Scope {
    /// The scope a line printed by the scopes command names, or `None` for a line naming none.
    pub(crate) fn of_line(line: &str) -> Result<Option<Self>, String> {
        let scope = line.trim();
        if scope.is_empty() {
            return Ok(None);
        }
        if scope.contains(char::is_whitespace) {
            return Err(format!("`{scope}` holds whitespace, which a scope may not"));
        }
        Ok(Some(Self(scope.to_owned())))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// Of `scopes`, those that begin with none of the prefixes `command`, the scopes command of the
/// contract at the base commit, declares, with those prefixes; `None` when it accepts them all, as
/// it does when it declares none or there is no command.
pub(crate) fn unaccepted(
    scopes: &BTreeSet<Scope>,
    command: Option<&ScopesCommand>,
) -> Option<(Vec<Scope>, Vec<ScopePrefix>)> {
    let command = command?;
    let prefixes = command.prefixes.as_ref()?;
    let outside: Vec<Scope> = scopes
        .iter()
        .filter(|scope| !command.accepts(scope.as_str()))
        .cloned()
        .collect();
    (!outside.is_empty()).then(|| (outside, prefixes.clone()))
}

/// Scopes as a sentence names them: each in backticks, joined by commas.
pub(crate) fn quoted<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    names
        .into_iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a checkout published of its issue's work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    /// When it was last written.
    pub(crate) published_at: Timestamp,
    /// The base commit the work is counted from.
    pub(crate) base: CommitSha,
    /// Each scope, with when this issue's snapshot first named it.
    pub(crate) scopes: BTreeMap<Scope, Timestamp>,
    /// What named the scopes. A snapshot of a checkout whose base commit's contract declares no
    /// scopes command names none, whatever its work holds.
    #[serde(default, skip_serializing_if = "ScopesFrom::is_command")]
    pub(crate) scopes_from: ScopesFrom,
    /// The agent sessions that last published it, as [`sessions_after`] carries them from one
    /// publish to the next.
    #[serde(default, skip_serializing_if = "Sessions::is_empty")]
    pub(crate) sessions: Sessions,
    /// The scope notices this issue's publishes put on other issues and have not withdrawn, by
    /// the other issue's id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) told: BTreeMap<String, Notice>,
    /// The scope notices this issue's publishes withdrew, by the other issue's id: a pair keeps one
    /// notice, which is brought back when the two share scopes again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) withdrawn: BTreeMap<String, Notice>,
    /// The other issues that may hold a live notice of this issue's that `told` does not record, by
    /// id, with their keys: a publish writes one here before it posts a new notice there, and a
    /// clear that could not read whether one is live there leaves it. The next publish or clear
    /// reads that issue's thread for it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) telling: BTreeMap<String, String>,
}

/// The agent sessions a snapshot published from where `ran_in` says records after `earlier`. A
/// publish in agent sessions records them, in place of any others. One outside any session, such
/// as a scheduler's or a commit's made outside a session, keeps what `earlier` recorded, so it never
/// erases the session that holds the work. One in a Multica run records none: Multica records the
/// run's agent as the actor of what it writes.
pub(crate) fn sessions_after(ran_in: &RanIn, earlier: Option<&Snapshot>) -> Sessions {
    match ran_in {
        RanIn::Sessions(sessions) if !sessions.is_empty() => sessions.clone(),
        RanIn::Sessions(_) => earlier.map_or_default(|earlier| earlier.sessions.clone()),
        RanIn::Run => Sessions::default(),
    }
}

/// What named a snapshot's scopes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScopesFrom {
    /// The scopes command of the contract at the base commit.
    #[default]
    Command,
    /// Nothing: the contract at the base commit declares no scopes command, or there is none.
    NoCommand,
}

impl ScopesFrom {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes the field by reference"
    )]
    fn is_command(&self) -> bool {
        *self == Self::Command
    }
}

/// A scope notice on another issue: its comment, and every scope it and its replies told that
/// issue the two share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Notice {
    /// The other issue's key, as what a publish says names it.
    pub(crate) key: String,
    pub(crate) comment: String,
    pub(crate) scopes: BTreeSet<Scope>,
}

/// A snapshot too large for an issue's metadata.
#[derive(Debug, thiserror::Error)]
#[error(
    "the snapshot's scopes and the issues it told or is telling of shared scopes take {size} bytes, more than the {LIMIT} a snapshot may; print fewer scopes"
)]
pub(crate) struct Oversized {
    size: usize,
}

impl Snapshot {
    /// The snapshot as Multica keeps it: its JSON, when it fits.
    pub(crate) fn written(&self) -> Result<String, Oversized> {
        let json = serde_json::to_string(self).expect("a snapshot is plain data");
        if json.len() > LIMIT {
            return Err(Oversized { size: json.len() });
        }
        Ok(json)
    }

    /// Whether `other` says all this one says but when it was written: the same base commit,
    /// scopes and what named them, agent sessions, and notices told and being told. A publish
    /// writes nothing when it would.
    pub(crate) fn says_the_same(&self, other: &Self) -> bool {
        let Self {
            published_at: _,
            base,
            scopes,
            scopes_from,
            sessions,
            told,
            withdrawn,
            telling,
        } = self;
        *base == other.base
            && *scopes == other.scopes
            && *scopes_from == other.scopes_from
            && *sessions == other.sessions
            && *told == other.told
            && *withdrawn == other.withdrawn
            && *telling == other.telling
    }
}

/// What an issue's metadata says of its snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Published {
    /// It has none.
    None,
    /// What it keeps under the key is not a snapshot.
    Unreadable(String),
    /// It has this one.
    Snapshot(Snapshot),
}

impl Published {
    /// `issue`'s snapshot.
    pub(crate) fn of(issue: &Issue) -> Self {
        match issue.metadata.get(KEY) {
            None => Self::None,
            Some(MetadataValue::String(json)) => match serde_json::from_str::<Snapshot>(json) {
                Ok(snapshot) => Self::Snapshot(snapshot),
                Err(error) => Self::Unreadable(error.to_string()),
            },
            Some(_) => Self::Unreadable("it is not text".to_owned()),
        }
    }

    /// The snapshot, when there is one to read.
    pub(crate) fn snapshot(&self) -> Option<&Snapshot> {
        match self {
            Self::Snapshot(snapshot) => Some(snapshot),
            Self::None | Self::Unreadable(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use coflight_multica::{IssueId, IssueKey, StatusKey};

    use super::*;
    use crate::agent_cli::tests::{
        CLAUDE_ID, claude_code_session, codex_session, in_codex, outside,
    };

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            published_at: at("2026-12-04T10:00:00Z"),
            base: CommitSha::parse(&"a".repeat(40)).expect("a full hash"),
            scopes: [(Scope("api:orders".to_owned()), at("2026-12-04T09:00:00Z"))].into(),
            scopes_from: ScopesFrom::Command,
            sessions: Sessions::default(),
            told: BTreeMap::new(),
            withdrawn: BTreeMap::new(),
            telling: BTreeMap::new(),
        }
    }

    #[test]
    fn a_snapshot_is_kept_while_it_fits_and_refused_once_its_scopes_do_not() {
        assert!(snapshot().written().unwrap().len() <= LIMIT);
        let crowded = Snapshot {
            scopes: (0..300)
                .map(|n| (Scope(format!("scope-{n:04}")), at("2026-12-04T09:00:00Z")))
                .collect(),
            ..snapshot()
        };
        assert!(crowded.written().is_err());
    }

    #[test]
    fn a_snapshot_is_read_from_its_issue_however_old_and_unreadable_when_it_is_not_one() {
        let issue = |value: Option<MetadataValue>| Issue {
            id: IssueId::from("issue-9"),
            key: IssueKey::from("APP-12"),
            number: coflight_multica::IssueNumber::from(12),
            title: "Sign-in".to_owned(),
            description: String::new(),
            status: StatusKey::from("todo"),
            project: None,
            priority: coflight_multica::Priority::None,
            assignee: None,
            parent: None,
            stage: None,
            blockers: Vec::new(),
            dependents: None,
            last_activity_at: None,
            revision: None,
            labels: Vec::new(),
            metadata: value
                .map(|value| (KEY.to_owned(), value))
                .into_iter()
                .collect(),
        };
        let written = snapshot();
        let stored = issue(Some(MetadataValue::String(written.written().unwrap())));
        assert_eq!(Published::of(&stored), Published::Snapshot(written.clone()));
        assert_eq!(Published::of(&issue(None)), Published::None);
        assert!(matches!(
            Published::of(&issue(Some(MetadataValue::String("{}".to_owned())))),
            Published::Unreadable(_)
        ));

        // A key it does not know, such as a time until which it was said to hold, is passed over:
        // the snapshot holds while its issue is unfinished.
        let mut json: serde_json::Value =
            serde_json::from_str(&written.written().unwrap()).unwrap();
        json["valid_until"] = "2026-01-01T00:00:00Z".into();
        let annotated = issue(Some(MetadataValue::String(json.to_string())));
        assert_eq!(Published::of(&annotated), Published::Snapshot(written));
    }

    #[test]
    fn a_snapshot_keeps_the_agent_sessions_that_last_published_it() {
        let without = snapshot();
        let json = without.written().unwrap();
        assert!(!json.contains("sessions"), "{json}");
        assert_eq!(serde_json::from_str::<Snapshot>(&json).unwrap(), without);

        let with = Snapshot {
            sessions: claude_code_session(),
            ..without.clone()
        };
        let json = with.written().unwrap();
        assert!(
            json.contains(&format!(
                r#""sessions":{{"claude_code":{{"id":"{CLAUDE_ID}"}}}}"#
            )),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Snapshot>(&json).unwrap(), with);

        assert!(!with.says_the_same(&without));
        assert!(!with.says_the_same(&Snapshot {
            sessions: codex_session(),
            ..with.clone()
        }));
        assert!(with.says_the_same(&Snapshot {
            published_at: at("2026-12-04T11:00:00Z"),
            ..with.clone()
        }));
    }

    #[test]
    fn a_publish_outside_any_session_keeps_the_sessions_another_session_replaces_them_and_a_run_names_none()
     {
        let earlier = Snapshot {
            sessions: claude_code_session(),
            ..snapshot()
        };
        assert_eq!(
            sessions_after(&outside(), Some(&earlier)),
            claude_code_session()
        );
        assert_eq!(sessions_after(&outside(), None), Sessions::default());
        assert_eq!(sessions_after(&in_codex(), Some(&earlier)), codex_session());
        assert_eq!(
            sessions_after(&RanIn::Run, Some(&earlier)),
            Sessions::default()
        );
    }

    #[test]
    fn a_scope_is_a_line_without_whitespace() {
        assert_eq!(
            Scope::of_line("  api:orders \n").unwrap(),
            Some(Scope("api:orders".to_owned()))
        );
        assert_eq!(Scope::of_line("   ").unwrap(), None);
        assert!(Scope::of_line("api orders").is_err());
    }
}
