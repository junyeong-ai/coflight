//! A snapshot: what a checkout last published of its issue's work, kept in the issue's metadata so
//! that work nobody pushed yet is seen beside other issues. `coflight publish` writes it; the work
//! in flight reads it. Anyone can write an issue's metadata, so a snapshot is shown and told of, and
//! nothing approves or refuses by it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use coflight_contract::{ScopePrefix, ScopesCommand};
use coflight_multica::{Issue, MetadataValue};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::agent_cli::{RanIn, Sessions};
use crate::git::CommitSha;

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

/// The clone a snapshot was published from: a random id the clone keeps in its git configuration.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct CheckoutId(String);

impl CheckoutId {
    /// The git configuration key a clone keeps its id under.
    pub(crate) const CONFIG: &str = "coflight.checkout";

    /// A new id, from 16 random bytes.
    pub(crate) fn new() -> Result<Self, getrandom::Error> {
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes)?;
        Ok(Self(bytes.iter().fold(String::new(), |mut id, byte| {
            let _ = write!(id, "{byte:02x}");
            id
        })))
    }

    /// The id a clone's configuration holds.
    pub(crate) fn kept(id: String) -> Self {
        Self(id)
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a checkout published of its issue's work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    /// The clone that published it, the only one that publishes the issue until it is handed over
    /// or it expires.
    pub(crate) checkout: CheckoutId,
    pub(crate) published_at: Timestamp,
    /// Until when it holds. After it, the checkout is not known to hold this work any more.
    pub(crate) valid_until: Timestamp,
    /// The base commit the work is counted from.
    pub(crate) base: CommitSha,
    /// Each scope, with when this issue's snapshot first named it.
    pub(crate) scopes: BTreeMap<Scope, Timestamp>,
    /// What named the scopes. A snapshot of a checkout whose base commit's contract declares no
    /// scopes command names none, whatever its work holds.
    #[serde(default, skip_serializing_if = "ScopesFrom::is_command")]
    pub(crate) scopes_from: ScopesFrom,
    /// The clones the issue was taken over from, which publish it no more until they take it back.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) handed_over: BTreeSet<CheckoutId>,
    /// The scope notices this issue's publishes put on other issues and have not withdrawn, by
    /// the other issue's id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) told: BTreeMap<String, Notice>,
    /// The other issues that may hold a live notice of this issue's that `told` does not record, by
    /// id, with their keys: a publish writes one here before it posts a new notice there, and a
    /// clear that could not read whether one is live there leaves it. The next publish or clear
    /// reads that issue's thread for it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) telling: BTreeMap<String, String>,
    /// The agent sessions that last published it from its clone, with until when that publish
    /// holds, as [`PublishedIn::after`] carries them from one publish to the next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) published_in: Option<PublishedIn>,
}

/// The agent sessions a publish ran in, and until when that publish holds: who holds the checkout's
/// work, which a later publish outside any session, such as a periodic one, keeps without
/// extending.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PublishedIn {
    pub(crate) sessions: Sessions,
    /// The `valid_until` of the publish that ran in them, which no publish outside them extends.
    pub(crate) valid_until: Timestamp,
}

impl PublishedIn {
    /// What the snapshot `me` publishes at `now`, holding until `valid_until`, from where `ran_in`
    /// says, records after `earlier`. A publish in agent sessions records them, holding as long as
    /// it does, in place of any others, as a publish from another clone replaces the whole
    /// snapshot. One outside any session keeps what `earlier` recorded while that holds, but only
    /// when `earlier` was published from this clone too: another clone's sessions hold another
    /// checkout's work. One in a Multica run, or from a client that is neither agent CLI, records
    /// none.
    pub(crate) fn after(
        ran_in: &RanIn,
        earlier: Option<&Snapshot>,
        me: &CheckoutId,
        now: Timestamp,
        valid_until: Timestamp,
    ) -> Option<Self> {
        match ran_in {
            RanIn::Sessions(sessions) if !sessions.is_empty() => Some(Self {
                sessions: sessions.clone(),
                valid_until,
            }),
            RanIn::Sessions(_) => earlier
                .filter(|earlier| earlier.checkout == *me)
                .and_then(|earlier| earlier.published_in.clone())
                .filter(|kept| kept.valid_until > now),
            RanIn::Run => None,
        }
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

/// A snapshot whose scopes and handed-over clones alone do not fit.
#[derive(Debug, thiserror::Error)]
#[error(
    "the snapshot's scopes, the clones it was handed over from and the issues it told or is telling of shared scopes take {size} bytes, more than the {LIMIT} a snapshot may; print fewer scopes"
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

    /// Whether `other` says the same of the work, and was published from the same clone and
    /// sessions: all but when each was published and until when it and its sessions' publish hold.
    pub(crate) fn same_work(&self, other: &Self) -> bool {
        self.checkout == other.checkout
            && self.sessions() == other.sessions()
            && self.base == other.base
            && self.scopes == other.scopes
            && self.scopes_from == other.scopes_from
            && self.handed_over == other.handed_over
            && self.told == other.told
            && self.telling == other.telling
    }

    /// Whether a publish of `written`, which says the same of the work, at `now`, valid for
    /// `valid_for`, renews this stored snapshot: it holds for less than half of `valid_for` after
    /// `now`, or its sessions' publish does and `written` holds them longer, as only a publish in
    /// those sessions can.
    pub(crate) fn wants_renewal(
        &self,
        written: &Self,
        now: Timestamp,
        valid_for: SignedDuration,
    ) -> bool {
        let short = |until: Timestamp| until.duration_since(now) < valid_for / 2;
        short(self.valid_until)
            || matches!(
                (&self.published_in, &written.published_in),
                (Some(stored), Some(written))
                    if written.valid_until > stored.valid_until && short(stored.valid_until)
            )
    }

    /// The agent sessions it records, whether their publish holds or not.
    fn sessions(&self) -> Option<&Sessions> {
        self.published_in
            .as_ref()
            .map(|published_in| &published_in.sessions)
    }

    /// The agent sessions that published it, while their publish holds at `now`.
    pub(crate) fn sessions_at(&self, now: Timestamp) -> Option<&Sessions> {
        self.published_in
            .as_ref()
            .filter(|published_in| {
                published_in.valid_until > now && !published_in.sessions.is_empty()
            })
            .map(|published_in| &published_in.sessions)
    }
}

/// What an issue's metadata says of its snapshot at a moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Published {
    /// It has none.
    None,
    /// What it keeps under the key is not a snapshot.
    Unreadable(String),
    /// It holds at that moment.
    Current(Snapshot),
    /// It expired before that moment.
    Stale(Snapshot),
}

impl Published {
    /// `issue`'s snapshot as it stands at `now`.
    pub(crate) fn of(issue: &Issue, now: Timestamp) -> Self {
        match issue.metadata.get(KEY) {
            None => Self::None,
            Some(MetadataValue::String(json)) => match serde_json::from_str::<Snapshot>(json) {
                Ok(snapshot) if snapshot.valid_until > now => Self::Current(snapshot),
                Ok(snapshot) => Self::Stale(snapshot),
                Err(error) => Self::Unreadable(error.to_string()),
            },
            Some(_) => Self::Unreadable("it is not text".to_owned()),
        }
    }

    /// The snapshot, current or stale.
    pub(crate) fn snapshot(&self) -> Option<&Snapshot> {
        match self {
            Self::Current(snapshot) | Self::Stale(snapshot) => Some(snapshot),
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
            checkout: CheckoutId::kept("c1".to_owned()),
            published_at: at("2026-12-04T10:00:00Z"),
            valid_until: at("2026-12-04T10:20:00Z"),
            base: CommitSha::from_hex(&"a".repeat(40)),
            scopes: [(Scope("api:orders".to_owned()), at("2026-12-04T09:00:00Z"))].into(),
            scopes_from: ScopesFrom::Command,
            handed_over: BTreeSet::new(),
            told: BTreeMap::new(),
            telling: BTreeMap::new(),
            published_in: None,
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
    fn a_snapshot_is_current_until_it_expires_and_unreadable_when_it_is_not_one() {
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
            metadata: value
                .map(|value| (KEY.to_owned(), value))
                .into_iter()
                .collect(),
        };
        let written = snapshot();
        let json = written.written().unwrap();
        let stored = issue(Some(MetadataValue::String(json)));
        assert_eq!(
            Published::of(&stored, at("2026-12-04T10:19:59Z")),
            Published::Current(written.clone())
        );
        assert_eq!(
            Published::of(&stored, at("2026-12-04T10:20:00Z")),
            Published::Stale(written)
        );
        assert_eq!(
            Published::of(&issue(None), at("2026-12-04T10:00:00Z")),
            Published::None
        );
        assert!(matches!(
            Published::of(
                &issue(Some(MetadataValue::String("{}".to_owned()))),
                at("2026-12-04T10:00:00Z")
            ),
            Published::Unreadable(_)
        ));
    }

    #[test]
    fn a_snapshot_keeps_the_agent_sessions_that_published_it_until_their_publish_expires() {
        let without = snapshot();
        let json = without.written().unwrap();
        assert!(!json.contains("published_in"), "{json}");
        assert_eq!(serde_json::from_str::<Snapshot>(&json).unwrap(), without);
        assert_eq!(without.sessions_at(at("2026-12-04T10:00:00Z")), None);

        let in_session = |until: &str| PublishedIn {
            sessions: claude_code_session(),
            valid_until: at(until),
        };
        let with = Snapshot {
            valid_until: at("2026-12-04T10:40:00Z"),
            published_in: Some(in_session("2026-12-04T10:20:00Z")),
            ..without.clone()
        };
        let json = with.written().unwrap();
        assert!(
            json.contains(&format!(
                r#""published_in":{{"sessions":{{"claude_code":{{"id":"{CLAUDE_ID}"}}}},"valid_until":"2026-12-04T10:20:00Z"}}"#
            )),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Snapshot>(&json).unwrap(), with);
        assert_eq!(
            with.sessions_at(at("2026-12-04T10:19:59Z")),
            Some(&claude_code_session())
        );
        assert_eq!(with.sessions_at(at("2026-12-04T10:20:00Z")), None);
        assert!(!with.same_work(&without));
        let renewed = Snapshot {
            published_in: Some(in_session("2026-12-04T10:30:00Z")),
            ..with.clone()
        };
        assert!(renewed.same_work(&with));
    }

    #[test]
    fn a_publish_outside_any_session_keeps_the_sessions_its_clone_published_in_while_they_hold() {
        let me = CheckoutId::kept("c1".to_owned());
        let earlier = Snapshot {
            published_in: Some(PublishedIn {
                sessions: claude_code_session(),
                valid_until: at("2026-12-04T10:20:00Z"),
            }),
            ..snapshot()
        };
        let after = |ran_in: &RanIn, earlier: &Snapshot, now: &str| {
            PublishedIn::after(
                ran_in,
                Some(earlier),
                &me,
                at(now),
                at("2026-12-04T10:50:00Z"),
            )
        };

        assert_eq!(
            after(&outside(), &earlier, "2026-12-04T10:19:59Z"),
            earlier.published_in
        );
        assert_eq!(after(&outside(), &earlier, "2026-12-04T10:20:00Z"), None);
        let another_clone = Snapshot {
            checkout: CheckoutId::kept("c2".to_owned()),
            ..earlier.clone()
        };
        assert_eq!(
            after(&outside(), &another_clone, "2026-12-04T10:01:00Z"),
            None
        );
        assert_eq!(after(&RanIn::Run, &earlier, "2026-12-04T10:01:00Z"), None);
        assert_eq!(
            after(&in_codex(), &another_clone, "2026-12-04T10:01:00Z"),
            Some(PublishedIn {
                sessions: codex_session(),
                valid_until: at("2026-12-04T10:50:00Z"),
            })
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
