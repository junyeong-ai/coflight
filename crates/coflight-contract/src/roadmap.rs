use schemars::JsonSchema;
use serde::Deserialize;

use crate::problem::{
    self, Entry, JsonError, Keyed, Pointer, Problem, Repeats, Rule, is_http_url, is_line, is_word,
};

/// What a repository's roadmap command prints: every item its roadmap plans, and what became of
/// each item Coflight named to it that the roadmap no longer plans.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "coflight roadmap items")]
pub struct RoadmapItems {
    /// The format version. This version of Coflight reads `1`.
    #[schemars(extend("const" = RoadmapItems::VERSION))]
    pub version: i64,
    /// Whether, within an area, the planned items are listed in the order work takes them, so the
    /// first not started is the next. Absent or `false`, their order says nothing.
    #[serde(default)]
    pub ordered: bool,
    /// One entry per key.
    pub items: Vec<RoadmapItem>,
}

/// One roadmap item, by its key.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum RoadmapItem {
    /// The roadmap plans it: its issue is created, or brought to it, in its title, description,
    /// refs and planned scopes while the issue records no branch, and in its area, its place there,
    /// what is left to decide and what it awaits whether or not.
    Planned(PlannedItem),
    /// The roadmap finished it: its issue is moved to `done` with a note saying so, where it stays
    /// if the key comes back.
    Done {
        /// The key it was given.
        #[schemars(regex(pattern = r"^\S+$"))]
        key: String,
        /// Why the roadmap says it was done, in one line of inline Markdown, such as a link to the
        /// pull request that landed it, which the note on its issue gives.
        #[schemars(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$"))]
        reason: Option<String>,
    },
    /// The roadmap gave it up: its issue is moved to `cancelled` with a note saying so, and reopened
    /// if the key comes back while it records no branch.
    Dropped {
        /// The key it was given.
        #[schemars(regex(pattern = r"^\S+$"))]
        key: String,
        /// Why the roadmap gave it up, in one line of inline Markdown, such as the item that took
        /// its place, which the note on its issue gives.
        #[schemars(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$"))]
        reason: Option<String>,
    },
    /// The roadmap no longer plans it, and the repository cannot tell whether it was done or
    /// dropped, as when it took the item off until it is scheduled again: its issue is closed with a
    /// note saying so once every sub-issue the work was broken into is finished, and is otherwise
    /// left as it is, with a note on it asking people to close it, once. If the key comes back, the
    /// issue is reopened however it was closed, while it records no branch.
    Unknown {
        /// The key it was given.
        #[schemars(regex(pattern = r"^\S+$"))]
        key: String,
    },
}

/// An item the roadmap plans.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlannedItem {
    /// Its key, text without whitespace that names the item for good: the item's issue is found by
    /// it, and a key that comes back to the roadmap names the item that left it.
    #[schemars(regex(pattern = r"^\S+$"))]
    pub key: String,
    /// The title of its issue, one line, for the people following the board: what the item
    /// changes, in words that need no code to follow.
    #[schemars(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$"))]
    pub title: String,
    /// The area of the roadmap it belongs to, such as a product or a program, in one line with no
    /// whitespace at either end, by the name the people following the board know it by. Its issue
    /// and the sub-issues under it carry a workspace label of that name; names that differ only in
    /// case are one label. Absent, it belongs to none.
    #[schemars(regex(pattern = r"^\S([^\r\n]*\S)?$"))]
    pub area: Option<String>,
    /// The `http` or `https` URL of where the roadmap keeps it, which its issue links to as the
    /// place to change it.
    #[schemars(regex(pattern = r"^https?://\S+$"))]
    pub source: String,
    /// What people have to decide before work on it starts or goes on, and can decide now: one
    /// decision an entry, one line of inline Markdown naming who decides, in words the people
    /// following the board follow without the code. The work in flight asks for each among what
    /// waits on a person, and its issue's description lists them first. Leave out a decision once it
    /// is made, and name one that something else has to come before in `awaits` until it can be made.
    /// Absent or empty, the roadmap leaves none.
    #[serde(default)]
    #[schemars(inner(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$")))]
    pub decisions: Vec<String>,
    /// What it waits for before work on it starts or goes on, and who brings it, such as a release
    /// or another team's step: one wait an entry, one line of inline Markdown, in words
    /// the people following the board follow without the code. Its issue's description lists them
    /// before the brief, and the work in flight counts the item as waiting while no work under it moves. Leave
    /// out a wait once it is over, and one that an issue finishing ends, which is a blocker of the
    /// item's issue. Absent or empty, the roadmap names none.
    #[serde(default)]
    #[schemars(inner(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$")))]
    pub awaits: Vec<String>,
    /// What it is for, which its issue's description draws below a link to `source`, where the
    /// specification the work follows stays.
    pub brief: Option<Box<Brief>>,
    /// The scopes its work plans to touch, kept as its issue's planned scopes: text without
    /// whitespace, each beginning with one of the prefixes `[scopes]` declares, if it declares any.
    #[serde(default)]
    #[schemars(inner(regex(pattern = r"^\S+$")))]
    pub scopes: Vec<String>,
    /// Other names the repository's tools know it by, such as the slug of the plan it belongs to,
    /// text without whitespace: `coflight work start --parent` finds the item by its key or by one
    /// of these.
    #[serde(default)]
    #[schemars(inner(regex(pattern = r"^\S+$")))]
    pub refs: Vec<String>,
}

impl RoadmapItem {
    /// Its key.
    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::Planned(item) => &item.key,
            Self::Done { key, .. } | Self::Dropped { key, .. } | Self::Unknown { key } => key,
        }
    }
}

/// Why a roadmap command's output cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum RoadmapItemsError {
    /// Not JSON, or not this shape. The message carries the location.
    #[error(transparent)]
    Json(#[from] JsonError),
    /// `version` is absent or not an integer.
    #[error("`version` must be an integer; this Coflight reads version {reads}")]
    MissingVersion {
        /// The version this crate reads.
        reads: i64,
    },
    /// The output is in a version this crate does not read.
    #[error(
        "version {found} is not one this Coflight reads ({reads}); install the Coflight that reads it"
    )]
    UnsupportedVersion {
        /// The version printed.
        found: i64,
        /// The version this crate reads.
        reads: i64,
    },
    /// The items break the format's rules. Every problem is listed.
    #[error("{}", problem::lines(.0))]
    Invalid(Vec<Problem>),
}

impl RoadmapItemsError {
    /// Every rule the output breaks.
    #[must_use]
    pub fn problems(&self) -> Vec<Problem> {
        match self {
            Self::Json(error) => vec![error.problem()],
            Self::MissingVersion { .. } => {
                vec![Problem::of_version(Rule::MissingVersion, self.to_string())]
            }
            Self::UnsupportedVersion { .. } => {
                vec![Problem::of_version(
                    Rule::UnsupportedVersion,
                    self.to_string(),
                )]
            }
            Self::Invalid(problems) => problems.clone(),
        }
    }
}

impl RoadmapItems {
    /// The format version this crate reads, which names the rendered schema.
    pub const VERSION: i64 = 1;

    /// Parses and checks what a roadmap command printed. The version is read before anything else,
    /// so output in a newer version is reported as newer rather than as unknown fields. Whether it
    /// answers every key it was given and whether its scopes have the contract's prefixes is for the
    /// caller, which knows both.
    ///
    /// # Errors
    ///
    /// Returns the JSON error with its location, a version this crate does not read, or every rule
    /// the items break.
    pub fn parse(text: &str) -> Result<Self, RoadmapItemsError> {
        let versioned: Versioned = problem::from_json(text, &Self::KEYED)?;
        match versioned
            .version
            .as_ref()
            .and_then(serde_json::Value::as_i64)
        {
            None => {
                return Err(RoadmapItemsError::MissingVersion {
                    reads: Self::VERSION,
                });
            }
            Some(found) if found != Self::VERSION => {
                return Err(RoadmapItemsError::UnsupportedVersion {
                    found,
                    reads: Self::VERSION,
                });
            }
            Some(_) => {}
        }
        let items: Self = problem::from_json(text, &Self::KEYED)?;
        let list = Pointer::root().field(Self::KEYED.list);
        let repeats = Repeats::of(items.items.iter().map(RoadmapItem::key));
        let mut problems = Vec::new();
        for (index, item) in items.items.iter().enumerate() {
            let key = item.key();
            let (entry, at) = (Self::entry(index, key), list.index(index));
            if !is_word(key) {
                problems.push(entry.problem(
                    Rule::EmptyOrWhitespace,
                    vec![at.field("key")],
                    format!("the key {key:?} is empty or holds whitespace"),
                ));
            }
            if let Some(places) = repeats.at_second(key, index) {
                problems.push(Problem {
                    rule: Rule::Repeated,
                    entries: places.iter().map(|&at| Self::entry(at, key)).collect(),
                    pointers: places
                        .iter()
                        .map(|&at| list.index(at).field("key"))
                        .collect(),
                    message: format!("`{key}` is listed more than once"),
                });
            }
            match item {
                RoadmapItem::Planned(item) => problems.extend(item.problems(&entry, &at)),
                RoadmapItem::Done {
                    reason: Some(reason),
                    ..
                }
                | RoadmapItem::Dropped {
                    reason: Some(reason),
                    ..
                } if !is_line(reason) => {
                    problems.push(entry.problem(
                        Rule::BlankOrMultiline,
                        vec![at.field("reason")],
                        format!("`{key}` has a reason that is blank or more than one line"),
                    ));
                }
                RoadmapItem::Done { .. }
                | RoadmapItem::Dropped { .. }
                | RoadmapItem::Unknown { .. } => {}
            }
        }
        if problems.is_empty() {
            Ok(items)
        } else {
            Err(RoadmapItemsError::Invalid(problems))
        }
    }

    /// Where the items are and what keys each.
    const KEYED: Keyed = Keyed {
        list: "items",
        key: "key",
    };

    /// The item at `index`, whose key is `key`.
    fn entry(index: usize, key: &str) -> Entry {
        Entry {
            index,
            key: Some(key.to_owned()),
        }
    }

    /// The JSON Schema of what a roadmap command prints, for the commands that print it.
    #[must_use]
    pub fn schema() -> schemars::Schema {
        schemars::schema_for!(Self)
    }

    /// The file name its schema is published under, in `contracts/`.
    #[must_use]
    pub fn schema_file() -> String {
        format!("coflight-roadmap-items.v{}.schema.json", Self::VERSION)
    }
}

/// Only the version of what a roadmap command printed, read before the rest.
#[derive(Deserialize)]
struct Versioned {
    version: Option<serde_json::Value>,
}

impl PlannedItem {
    /// Every rule it breaks as `entry`, at `at`.
    fn problems(&self, entry: &Entry, at: &Pointer) -> Vec<Problem> {
        let key = &self.key;
        let mut problems = Vec::new();
        if !is_line(&self.title) {
            problems.push(entry.problem(
                Rule::BlankOrMultiline,
                vec![at.field("title")],
                format!("`{key}` has a title that is blank or more than one line"),
            ));
        }
        match self.area.as_deref() {
            Some(area) if !is_line(area) => problems.push(entry.problem(
                Rule::BlankOrMultiline,
                vec![at.field("area")],
                format!("`{key}` has an area that is blank or more than one line"),
            )),
            Some(area) if area.trim() != area => problems.push(entry.problem(
                Rule::SurroundingWhitespace,
                vec![at.field("area")],
                format!("`{key}` has an area that begins or ends with whitespace"),
            )),
            _ => {}
        }
        if !is_http_url(&self.source) {
            problems.push(entry.problem(
                Rule::NotHttpUrl,
                vec![at.field("source")],
                format!(
                    "`{key}` has the source {:?}, which is not an http or https URL",
                    self.source
                ),
            ));
        }
        for (field, lines, says) in [
            ("decisions", &self.decisions, "leaves a decision"),
            ("awaits", &self.awaits, "awaits something"),
        ] {
            let broken: Vec<Pointer> = (lines.iter().enumerate())
                .filter(|(_, line)| !is_line(line))
                .map(|(index, _)| at.field(field).index(index))
                .collect();
            if !broken.is_empty() {
                problems.push(entry.problem(
                    Rule::BlankOrMultiline,
                    broken,
                    format!("`{key}` {says} given as blank or more than one line"),
                ));
            }
        }
        for (field, name, words) in [
            ("scopes", "scope", &self.scopes),
            ("refs", "ref", &self.refs),
        ] {
            for (index, word) in words.iter().enumerate().filter(|(_, word)| !is_word(word)) {
                problems.push(entry.problem(
                    Rule::EmptyOrWhitespace,
                    vec![at.field(field).index(index)],
                    format!("`{key}` has the {name} {word:?}, which is empty or holds whitespace"),
                ));
            }
        }
        if let Some(brief) = &self.brief {
            let at = at.field("brief");
            for field in BriefField::ALL {
                let (name, entries) = (field.name(), brief.entries(field));
                if entries.is_empty() && !field.may_be_empty() {
                    problems.push(entry.problem(
                        Rule::EmptyList,
                        vec![at.field(name)],
                        format!("`{key}` has a brief whose {name} has no entry"),
                    ));
                }
                let broken: Vec<Pointer> = (entries.iter().enumerate())
                    .filter(|(_, line)| !is_line(line))
                    .map(|(index, _)| at.field(name).index(index))
                    .collect();
                if !broken.is_empty() {
                    problems.push(entry.problem(
                        Rule::BlankOrMultiline,
                        broken,
                        format!(
                            "`{key}` has a brief whose {name} has an entry that is blank or more than one line"
                        ),
                    ));
                }
            }
        }
        problems
    }
}

/// What a piece of work is for, for the people following the board, which Coflight draws as its
/// issue's description: each field under the heading its `title` names, in this order. An entry is
/// one line holding one fact, in words a person follows without the code, and there is no limit on
/// how many. It is inline Markdown: code and links read as they do on Multica, a link to another
/// issue (`[APP-12](mention://issue/APP-12)`) included.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    /// What is missing or in the way now, so that the work is needed.
    #[schemars(
        extend("title" = BriefField::Background.heading()),
        length(min = 1),
        inner(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$"))
    )]
    pub background: Vec<String>,
    /// What can be observed once the work is done. What holds now is the background's to say.
    #[schemars(
        extend("title" = BriefField::Goal.heading()),
        length(min = 1),
        inner(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$"))
    )]
    pub goal: Vec<String>,
    /// What would read as a goal but is left out on purpose, when something is.
    #[serde(default)]
    #[schemars(
        extend("title" = BriefField::NonGoals.heading()),
        inner(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$"))
    )]
    pub non_goals: Vec<String>,
    /// The people and systems the change reaches.
    #[schemars(
        extend("title" = BriefField::Impact.heading()),
        length(min = 1),
        inner(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$"))
    )]
    pub impact: Vec<String>,
    /// The results particular to this work that a person checks to call it done, not the steps
    /// every change takes.
    #[schemars(
        extend("title" = BriefField::AcceptanceCriteria.heading()),
        length(min = 1),
        inner(regex(pattern = r"^[^\r\n]*\S[^\r\n]*$"))
    )]
    pub acceptance_criteria: Vec<String>,
}

/// One field of a [`Brief`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BriefField {
    /// [`Brief::background`].
    Background,
    /// [`Brief::goal`].
    Goal,
    /// [`Brief::non_goals`].
    NonGoals,
    /// [`Brief::impact`].
    Impact,
    /// [`Brief::acceptance_criteria`].
    AcceptanceCriteria,
}

impl BriefField {
    /// Every field, in the order a brief is drawn.
    pub const ALL: [Self; 5] = [
        Self::Background,
        Self::Goal,
        Self::NonGoals,
        Self::Impact,
        Self::AcceptanceCriteria,
    ];

    /// Its name in the format.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Goal => "goal",
            Self::NonGoals => "non_goals",
            Self::Impact => "impact",
            Self::AcceptanceCriteria => "acceptance_criteria",
        }
    }

    /// The heading it is drawn under on an issue, which is its `title` in the format's schema.
    #[must_use]
    pub fn heading(self) -> &'static str {
        match self {
            Self::Background => "Background",
            Self::Goal => "Goal",
            Self::NonGoals => "Non-goals",
            Self::Impact => "Impact",
            Self::AcceptanceCriteria => "Acceptance criteria",
        }
    }

    /// Whether a brief may leave it empty.
    #[must_use]
    pub fn may_be_empty(self) -> bool {
        self == Self::NonGoals
    }
}

impl Brief {
    /// The entries of `field`.
    #[must_use]
    pub fn entries(&self, field: BriefField) -> &[String] {
        match field {
            BriefField::Background => &self.background,
            BriefField::Goal => &self.goal,
            BriefField::NonGoals => &self.non_goals,
            BriefField::Impact => &self.impact,
            BriefField::AcceptanceCriteria => &self.acceptance_criteria,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(problems: &[Problem]) -> Vec<&str> {
        problems
            .iter()
            .map(|problem| problem.message.as_str())
            .collect()
    }

    #[test]
    fn items_are_told_apart_by_their_state_and_planned_ones_keep_what_their_issues_show() {
        let items = RoadmapItems::parse(
            r#"{"version": 1, "ordered": true, "items": [
                {"state": "planned", "key": "sign-in", "title": "Sign-in", "source": "https://example.com/roadmap.md#sign-in",
                 "area": "Accounts", "decisions": ["The product owner picks how long a link lives."],
                 "awaits": ["The mail team opens the sending domain."], "scopes": ["api:auth"], "refs": ["plan-auth"]},
                {"state": "planned", "key": "reset", "title": "Reset", "source": "https://example.com/roadmap.md#reset"},
                {"state": "done", "key": "export", "reason": "[#12](https://example.com/pr/12) landed it."},
                {"state": "dropped", "key": "import"},
                {"state": "unknown", "key": "audit"}
            ]}"#,
        )
        .unwrap();
        let keys: Vec<&str> = items.items.iter().map(RoadmapItem::key).collect();
        assert_eq!(keys, ["sign-in", "reset", "export", "import", "audit"]);
        assert_eq!(
            items.items[2..4],
            [
                RoadmapItem::Done {
                    key: "export".to_owned(),
                    reason: Some("[#12](https://example.com/pr/12) landed it.".to_owned())
                },
                RoadmapItem::Dropped {
                    key: "import".to_owned(),
                    reason: None
                }
            ]
        );
        let (RoadmapItem::Planned(sign_in), RoadmapItem::Planned(reset)) =
            (&items.items[0], &items.items[1])
        else {
            panic!("{:?}", &items.items[..2]);
        };
        assert!(items.ordered);
        assert_eq!(
            (sign_in.area.as_deref(), reset.area.as_deref()),
            (Some("Accounts"), None)
        );
        assert_eq!(
            sign_in.decisions,
            ["The product owner picks how long a link lives."]
        );
        assert_eq!(sign_in.awaits, ["The mail team opens the sending domain."]);
        assert_eq!(
            (
                reset.brief.as_ref(),
                reset.decisions.len(),
                reset.awaits.len(),
                reset.scopes.len(),
                reset.refs.len()
            ),
            (None, 0, 0, 0, 0)
        );
        assert!(matches!(items.items[4], RoadmapItem::Unknown { .. }));
    }

    #[test]
    fn a_brief_is_read_without_non_goals_and_refused_with_an_empty_field_or_a_broken_entry() {
        let items = RoadmapItems::parse(
            r#"{"version": 1, "items": [
                {"state": "planned", "key": "sign-in", "title": "Sign-in", "source": "https://example.com/roadmap.md#sign-in",
                 "brief": {"background": ["Only passwords sign people in."], "goal": ["A link by email signs people in."],
                           "impact": ["App users", "The auth API"], "acceptance_criteria": ["A link signs in once."]}}
            ]}"#,
        )
        .unwrap();
        let RoadmapItem::Planned(sign_in) = &items.items[0] else {
            panic!("{:?}", items.items[0]);
        };
        let brief = sign_in.brief.as_ref().unwrap();
        assert_eq!(
            (
                brief.entries(BriefField::Impact).len(),
                brief.non_goals.len()
            ),
            (2, 0)
        );

        let Err(RoadmapItemsError::Invalid(problems)) = RoadmapItems::parse(
            r#"{"version": 1, "items": [
                {"state": "planned", "key": "reset", "title": "Reset", "source": "https://example.com/roadmap.md#reset",
                 "brief": {"background": ["Resets take a call."], "goal": [], "non_goals": [" "],
                           "impact": ["Support"], "acceptance_criteria": ["A link resets it\nfrom the email."]}}
            ]}"#,
        ) else {
            panic!("accepted");
        };
        assert_eq!(
            messages(&problems),
            [
                "`reset` has a brief whose goal has no entry",
                "`reset` has a brief whose non_goals has an entry that is blank or more than one line",
                "`reset` has a brief whose acceptance_criteria has an entry that is blank or more than one line",
            ]
        );
        assert!(matches!(
            RoadmapItems::parse(
                r#"{"version": 1, "items": [{"state": "planned", "key": "x", "title": "X", "source": "https://example.com",
                    "brief": {"background": ["b"], "goal": ["g"], "impact": ["i"]}}]}"#
            ),
            Err(RoadmapItemsError::Json(_))
        ));
    }

    #[test]
    fn items_that_break_the_format_are_refused_together_and_an_unknown_field_alone() {
        let Err(RoadmapItemsError::Invalid(problems)) = RoadmapItems::parse(
            r#"{"version": 1, "items": [
                {"state": "planned", "key": "sign in", "title": " ", "area": "Two\nlines", "source": "ftp://example.com", "decisions": ["\n"], "awaits": ["A release.", " ", "a\nb"], "scopes": ["api: auth"], "refs": [""]},
                {"state": "done", "key": "export"},
                {"state": "dropped", "key": "export"},
                {"state": "done", "key": "audit", "reason": " "},
                {"state": "planned", "key": "reset", "title": "Reset", "area": " Accounts", "source": "https://example.com"},
                {"state": "dropped", "key": "import", "reason": "Replaced by\nthe new import."}
            ]}"#,
        ) else {
            panic!("accepted");
        };
        assert_eq!(
            messages(&problems),
            [
                "the key \"sign in\" is empty or holds whitespace",
                "`sign in` has a title that is blank or more than one line",
                "`sign in` has an area that is blank or more than one line",
                "`sign in` has the source \"ftp://example.com\", which is not an http or https URL",
                "`sign in` leaves a decision given as blank or more than one line",
                "`sign in` awaits something given as blank or more than one line",
                "`sign in` has the scope \"api: auth\", which is empty or holds whitespace",
                "`sign in` has the ref \"\", which is empty or holds whitespace",
                "`export` is listed more than once",
                "`audit` has a reason that is blank or more than one line",
                "`reset` has an area that begins or ends with whitespace",
                "`import` has a reason that is blank or more than one line",
            ]
        );
        for unknown in [
            r#"{"version": 1, "items": [{"state": "done", "key": "export", "title": "Export"}]}"#,
            r#"{"version": 1, "items": [{"state": "planned", "key": "x", "title": "X", "source": "https://example.com", "owner": "kim"}]}"#,
            r#"{"version": 1, "items": [{"state": "started", "key": "x"}]}"#,
        ] {
            assert!(
                matches!(
                    RoadmapItems::parse(unknown),
                    Err(RoadmapItemsError::Json(_))
                ),
                "{unknown}"
            );
        }
    }

    #[test]
    fn each_problem_names_its_rule_the_items_it_is_in_and_where_it_is() {
        let Err(RoadmapItemsError::Invalid(problems)) = RoadmapItems::parse(
            r#"{"version": 1, "items": [
                {"state": "done", "key": "export"},
                {"state": "planned", "key": "reset", "title": "Reset", "source": "https://example.com/roadmap.md#reset",
                 "brief": {"background": ["Resets take a call."], "goal": ["A link resets it.", " ", "x\ny"],
                           "impact": ["Support"], "acceptance_criteria": ["A link resets it once."]}},
                {"state": "dropped", "key": "export"},
                {"state": "unknown", "key": "export"}
            ]}"#,
        ) else {
            panic!("accepted");
        };
        let found: Vec<(Rule, Vec<usize>, Vec<&str>)> = problems
            .iter()
            .map(|problem| {
                (
                    problem.rule,
                    problem.entries.iter().map(|entry| entry.index).collect(),
                    problem.pointers.iter().map(Pointer::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (
                    Rule::BlankOrMultiline,
                    vec![1],
                    vec!["/items/1/brief/goal/1", "/items/1/brief/goal/2"]
                ),
                (
                    Rule::Repeated,
                    vec![0, 2, 3],
                    vec!["/items/0/key", "/items/2/key", "/items/3/key"]
                ),
            ]
        );

        // A wrong shape is placed in the item that holds it, whose key is read where it is text.
        for (printed, entry, pointer) in [
            (
                r#"{"version": 1, "items": [{"state": "done", "key": "export"}, {"state": "done", "key": "audit", "title": "Audit"}]}"#,
                Some(Entry {
                    index: 1,
                    key: Some("audit".to_owned()),
                }),
                "/items/1",
            ),
            (
                r#"{"version": 1, "items": [{"state": "started", "key": 7}]}"#,
                Some(Entry {
                    index: 0,
                    key: None,
                }),
                "/items/0/state",
            ),
            (r#"{"version": 1, "items": {}}"#, None, "/items"),
            (
                r#"{"version": 1, "items": [], "order": []}"#,
                None,
                "/order",
            ),
        ] {
            let Err(RoadmapItemsError::Json(error)) = RoadmapItems::parse(printed) else {
                panic!("{printed}");
            };
            let problem = error.problem();
            assert_eq!(
                (
                    problem.rule,
                    problem.entries,
                    problem.pointers.iter().map(Pointer::as_str).collect()
                ),
                (Rule::Shape, entry.into_iter().collect(), vec![pointer]),
                "{printed}"
            );
        }
        for printed in [
            r#"{"version": 1, "items": []"#,
            r#"{"version": 1, "items": []} []"#,
        ] {
            let Err(error) = RoadmapItems::parse(printed) else {
                panic!("{printed}");
            };
            let problems = error.problems();
            assert_eq!(
                (problems[0].rule, problems[0].pointers.len()),
                (Rule::Syntax, 0),
                "{printed}"
            );
        }
        let Err(error) = RoadmapItems::parse(r#"{"items": []}"#) else {
            panic!("accepted");
        };
        assert_eq!(
            error.problems()[0].pointers,
            [Pointer::root().field("version")]
        );
    }

    #[test]
    fn the_version_is_read_first_so_output_without_it_or_newer_is_told_apart_from_a_wrong_shape() {
        for (printed, refused) in [
            (
                r#"{"items": []}"#,
                "`version` must be an integer; this Coflight reads version 1",
            ),
            (
                r#"{"version": "1", "items": []}"#,
                "`version` must be an integer; this Coflight reads version 1",
            ),
            (
                r#"{"version": 2, "items": [{"state": "deferred", "key": "x"}], "order": []}"#,
                "version 2 is not one this Coflight reads (1); install the Coflight that reads it",
            ),
        ] {
            assert_eq!(
                RoadmapItems::parse(printed).unwrap_err().to_string(),
                refused,
                "{printed}"
            );
        }
    }
}
