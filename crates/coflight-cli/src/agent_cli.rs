//! The agent sessions a command ran in, which what Coflight posts names. It says where something
//! ran, never who did it: a person's own command in an agent session, such as one typed after `!`
//! in Claude Code, runs in that session too.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Where Claude Code gives its shell commands the id of its session, the `session_id` its
/// telemetry carries.
const CLAUDE_CODE_SESSION: &str = "CLAUDE_CODE_SESSION_ID";
/// What Claude Code sets to `1` for its shell commands.
const CLAUDE_CODE_SHELL: &str = "CLAUDECODE";
/// Where Codex gives its shell commands the id of its session, which `CODEX_THREAD_ID` holds too.
const CODEX_SESSION: &str = "CODEX_SESSION_ID";
/// The other variables Codex gives its shell commands.
const CODEX_SHELL: [&str; 3] = ["CODEX_THREAD_ID", "CODEX_TOOL_CALL_ID", "CODEX_VERSION"];
/// What the daemon gives the processes of a Multica run, as `RunContext` reads it.
const RUN: &str = "MULTICA_TASK_ID";

/// Where a command that writes to Multica ran, as what it writes says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RanIn {
    /// A Multica run. Multica records the run's agent as the actor of what it writes, and a session
    /// its processes inherited through the daemon is not one the run is in, so nothing is said.
    Run,
    /// Outside a run: the agent sessions it ran in, none for a command outside any.
    Sessions(Sessions),
}

impl RanIn {
    /// Where this process runs, as its environment says.
    pub(crate) fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Where a command ran, as its process environment says, which `lookup` reads by name. A Codex
    /// started from a Claude Code shell inherits Claude Code's variables, so both sessions are named
    /// and which runs inside the other is not told.
    fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let set = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        if set(RUN).is_some() {
            return Self::Run;
        }
        let session = |marks: &[&str], id: &str| {
            let id = set(id);
            (id.is_some() || marks.iter().any(|mark| set(mark).is_some()))
                .then(|| Session::of(id.as_deref()))
        };
        Self::Sessions(Sessions {
            claude_code: session(&[CLAUDE_CODE_SHELL], CLAUDE_CODE_SESSION),
            codex: session(&CODEX_SHELL, CODEX_SESSION),
        })
    }

    /// The sessions a comment names, or `None` where there are none to name: in a run, and outside
    /// any agent session.
    pub(crate) fn sessions(&self) -> Option<&Sessions> {
        match self {
            Self::Sessions(sessions) if !sessions.is_empty() => Some(sessions),
            Self::Run | Self::Sessions(_) => None,
        }
    }

    /// The marker fields naming the ids of its sessions, each after a space.
    pub(crate) fn marker_fields(&self) -> String {
        match self {
            Self::Sessions(sessions) => sessions.marker_fields(),
            Self::Run => String::new(),
        }
    }
}

/// The agent sessions a command ran in, one for each agent CLI, Claude Code's first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sessions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) claude_code: Option<Session>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) codex: Option<Session>,
}

impl Sessions {
    pub(crate) fn is_empty(&self) -> bool {
        self.claude_code.is_none() && self.codex.is_none()
    }

    /// Whether one of them is the session the agent CLI calls `id`.
    pub(crate) fn names(&self, id: &str) -> bool {
        self.each()
            .any(|(_, _, session)| matches!(session, Session::Id(named) if named.0 == id))
    }

    /// Each session, as people call its agent CLI and as its marker field is keyed.
    fn each(&self) -> impl Iterator<Item = (&'static str, &'static str, &Session)> {
        [
            ("Claude Code", "claude_code", &self.claude_code),
            ("Codex", "codex", &self.codex),
        ]
        .into_iter()
        .filter_map(|(shown, field, session)| {
            session.as_ref().map(|session| (shown, field, session))
        })
    }

    /// The marker fields naming the ids of the sessions that gave one, each after a space.
    pub(crate) fn marker_fields(&self) -> String {
        self.each()
            .filter_map(|(_, field, session)| match session {
                Session::Id(id) => Some(format!(" {field}={}", id.0)),
                Session::Unnamed => None,
            })
            .collect()
    }
}

/// Each agent CLI with the end of its session's id, such as ``Claude Code `1a5b3c47`, Codex``.
impl fmt::Display for Sessions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (n, (shown, _, session)) in self.each().enumerate() {
            if n > 0 {
                f.write_str(", ")?;
            }
            f.write_str(shown)?;
            if let Session::Id(id) = session {
                write!(f, " `{}`", id.short())?;
            }
        }
        Ok(())
    }
}

/// One agent CLI's session a command ran in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Session {
    /// The id the agent CLI gave.
    Id(SessionId),
    /// The agent CLI gave no id a marker can hold.
    Unnamed,
}

impl Session {
    /// The session `id` names, unnamed when it names none a marker can hold.
    fn of(id: Option<&str>) -> Self {
        id.and_then(|id| SessionId::try_from(id.to_owned()).ok())
            .map_or(Self::Unnamed, Self::Id)
    }
}

/// The id an agent CLI gave for its session, as a marker field can hold it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct SessionId(String);

impl SessionId {
    /// How many of its last characters a line shows.
    const SHOWN: usize = 8;

    /// Its last characters, as a line shows it; the marker keeps it whole. An id that begins with
    /// its creation time, as the version 7 UUIDs Codex gives do, shares its first characters with
    /// every session started within a minute of it, so the start would not tell parallel sessions
    /// apart.
    fn short(&self) -> &str {
        self.0
            .get(self.0.len().saturating_sub(Self::SHOWN)..)
            .unwrap_or(&self.0)
    }
}

impl TryFrom<String> for SessionId {
    type Error = String;

    /// Refuses an id a marker cannot hold, without repeating it: an issue's metadata, where a
    /// snapshot keeps it, is anyone's to write.
    fn try_from(id: String) -> Result<Self, Self::Error> {
        if is_token(&id) {
            Ok(Self(id))
        } else {
            Err(
                "a session id holds 1 to 64 ASCII letters, digits, `.`, `-`, `_` and `+`"
                    .to_owned(),
            )
        }
    }
}

impl From<SessionId> for String {
    fn from(id: SessionId) -> Self {
        id.0
    }
}

/// Whether `value` can stand as a marker field's value: ASCII letters, digits, `.`, `-`, `_` and
/// `+`, at most 64 of them.
fn is_token(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_+".contains(&byte))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A Claude Code session's id, as the tests of what Coflight posts give it.
    pub(crate) const CLAUDE_ID: &str = "7d0c5a3e-4b1f-4e2a-9c6d-2f8e1a5b3c47";
    /// A Codex session's id, a `UUIDv7` as Codex makes them.
    pub(crate) const CODEX_ID: &str = "0193b2c4-5e6f-7a8b-9c0d-1e2f3a4b5c6d";

    /// The Claude Code session [`CLAUDE_ID`] alone.
    pub(crate) fn claude_code_session() -> Sessions {
        Sessions {
            claude_code: Some(id(CLAUDE_ID)),
            codex: None,
        }
    }

    /// The Codex session [`CODEX_ID`] alone.
    pub(crate) fn codex_session() -> Sessions {
        Sessions {
            claude_code: None,
            codex: Some(id(CODEX_ID)),
        }
    }

    /// A command run in the Claude Code session [`CLAUDE_ID`].
    pub(crate) fn in_claude_code() -> RanIn {
        RanIn::Sessions(claude_code_session())
    }

    /// A command run in the Codex session [`CODEX_ID`].
    pub(crate) fn in_codex() -> RanIn {
        RanIn::Sessions(codex_session())
    }

    /// A command run in both sessions, as a Codex started from a Claude Code shell runs.
    pub(crate) fn in_both() -> RanIn {
        RanIn::Sessions(Sessions {
            claude_code: Some(id(CLAUDE_ID)),
            codex: Some(id(CODEX_ID)),
        })
    }

    /// A command run outside any agent session, as from a person's own terminal.
    pub(crate) fn outside() -> RanIn {
        RanIn::Sessions(Sessions::default())
    }

    fn environment(variables: &[(&str, &str)]) -> RanIn {
        RanIn::from_lookup(|name| {
            variables
                .iter()
                .find(|(set, _)| *set == name)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    fn id(id: &str) -> Session {
        Session::Id(SessionId(id.to_owned()))
    }

    #[test]
    fn the_environment_names_every_agent_session_present_and_none_in_a_run() {
        let claude_code = [("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", CLAUDE_ID)];
        let codex = [
            ("CODEX_SESSION_ID", CODEX_ID),
            ("CODEX_THREAD_ID", CODEX_ID),
            ("CODEX_TOOL_CALL_ID", "call_1"),
            ("CODEX_VERSION", "0.174.0"),
        ];
        let both = [&claude_code[..], &codex[..]].concat();
        for (variables, sessions) in [
            (
                &claude_code[..],
                Sessions {
                    claude_code: Some(id(CLAUDE_ID)),
                    codex: None,
                },
            ),
            (
                &codex[..],
                Sessions {
                    claude_code: None,
                    codex: Some(id(CODEX_ID)),
                },
            ),
            (
                &both[..],
                Sessions {
                    claude_code: Some(id(CLAUDE_ID)),
                    codex: Some(id(CODEX_ID)),
                },
            ),
            (&[][..], Sessions::default()),
        ] {
            assert_eq!(environment(variables), RanIn::Sessions(sessions));
        }
        let in_run = [&both[..], &[("MULTICA_TASK_ID", "run-1")]].concat();
        assert_eq!(environment(&in_run), RanIn::Run);
    }

    #[test]
    fn an_agent_cli_present_without_an_id_a_marker_can_hold_is_named_without_one() {
        assert_eq!(
            environment(&[
                ("CLAUDECODE", "1"),
                ("CLAUDE_CODE_SESSION_ID", "id with spaces")
            ]),
            RanIn::Sessions(Sessions {
                claude_code: Some(Session::Unnamed),
                codex: None,
            })
        );
        assert_eq!(
            environment(&[
                ("CODEX_VERSION", "0.174.0"),
                ("CLAUDE_CODE_SESSION_ID", " ")
            ]),
            RanIn::Sessions(Sessions {
                claude_code: None,
                codex: Some(Session::Unnamed),
            })
        );
    }

    #[test]
    fn a_comment_says_where_it_ran_with_the_end_of_each_id_and_its_marker_the_whole_ids() {
        let said = |ran_in: RanIn| {
            (
                ran_in.sessions().map(ToString::to_string),
                ran_in.marker_fields(),
            )
        };
        let sessions = |claude_code, codex| RanIn::Sessions(Sessions { claude_code, codex });
        assert_eq!(
            said(sessions(Some(id(CLAUDE_ID)), None)),
            (
                Some("Claude Code `1a5b3c47`".to_owned()),
                format!(" claude_code={CLAUDE_ID}")
            )
        );
        assert_eq!(
            said(sessions(None, Some(id(CODEX_ID)))),
            (
                Some("Codex `3a4b5c6d`".to_owned()),
                format!(" codex={CODEX_ID}")
            )
        );
        let started_with_it = "0193b2c4-5e6f-7a8b-9c0d-0123456789ab";
        assert_ne!(
            said(sessions(None, Some(id(CODEX_ID)))).0,
            said(sessions(None, Some(id(started_with_it)))).0,
            "Codex sessions started within a minute share their ids' first characters"
        );
        assert_eq!(
            said(sessions(Some(id(CLAUDE_ID)), Some(id(CODEX_ID)))),
            (
                Some("Claude Code `1a5b3c47`, Codex `3a4b5c6d`".to_owned()),
                format!(" claude_code={CLAUDE_ID} codex={CODEX_ID}")
            )
        );
        assert_eq!(
            said(sessions(Some(id(CLAUDE_ID)), Some(Session::Unnamed))),
            (
                Some("Claude Code `1a5b3c47`, Codex".to_owned()),
                format!(" claude_code={CLAUDE_ID}")
            )
        );
        assert_eq!(said(sessions(None, None)), (None, String::new()));
        assert_eq!(said(RanIn::Run), (None, String::new()));
    }

    #[test]
    fn sessions_are_kept_as_json_and_an_id_a_marker_cannot_hold_is_refused() {
        let sessions = Sessions {
            claude_code: Some(id(CLAUDE_ID)),
            codex: Some(Session::Unnamed),
        };
        let json = serde_json::to_string(&sessions).unwrap();
        assert_eq!(
            json,
            format!(r#"{{"claude_code":{{"id":"{CLAUDE_ID}"}},"codex":"unnamed"}}"#)
        );
        assert_eq!(serde_json::from_str::<Sessions>(&json).unwrap(), sessions);
        assert_eq!(serde_json::to_string(&Sessions::default()).unwrap(), "{}");
        assert!(serde_json::from_str::<Sessions>(r#"{"codex":{"id":"a b"}}"#).is_err());
    }
}
