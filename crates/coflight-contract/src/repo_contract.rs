use schemars::JsonSchema;
use serde::Deserialize;

use crate::problem::{self, Pointer, Problem, Repeats, Rule};
use crate::values::{Run, ScopePrefix, Timeout, WritablePath};

/// What a repository declares for Coflight to follow, in `coflight.toml` at its root.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "coflight.toml")]
pub struct RepoContract {
    /// The contract version. This version of Coflight reads `0`.
    #[schemars(extend("const" = RepoContract::VERSION))]
    pub version: i64,
    /// The language Coflight writes in on the issues of the repository's work: its comments, and the
    /// headings and notes of the descriptions it draws. What the repository and its sessions give
    /// is shown as given. It is read from the contract the base branch holds as last fetched, so a
    /// change of it holds for the work on every branch at once.
    #[serde(default)]
    pub language: Language,
    /// Commands that prepare a fresh checkout, such as installing dependencies. In a Multica run the
    /// wrapper runs them in order at the checkout's root, outside the sandbox, before the agent CLI
    /// starts.
    #[serde(default)]
    pub setup: Vec<SetupCommand>,
    /// Where the agent CLI's commands in a run may write outside the workdir and the temporary
    /// folder, such as the caches of the tools they run. Each path is listed once.
    #[serde(default)]
    pub writable: Vec<Writable>,
    /// Names the scopes a checkout's work touches, which `coflight publish` puts in the issue's
    /// snapshot so that issues sharing a scope are told of each other. Without it, a snapshot names
    /// no scopes and says that no command names them.
    pub scopes: Option<ScopesCommand>,
    /// Prints the items of the repository's roadmap, which `coflight roadmap` keeps as Multica
    /// issues so that the work not started yet is on the board. Without it, a repository's roadmap
    /// is the issues people create in Multica.
    pub roadmap: Option<RoadmapCommand>,
    /// Prints where the work on each branch stands, as the repository reads it from git, which
    /// `coflight branches` brings each branch's issue to. Without it, the work verbs move the issues
    /// as the repository's tooling calls them.
    pub branches: Option<BranchesCommand>,
    /// Who links a branch that holds work to its issue. Declare `tooling` only when the
    /// repository's own tooling links every such branch, wherever it is checked out, so that no
    /// branch is left for a session to link.
    #[serde(default)]
    pub branch_linking: BranchLinking,
}

/// A language Coflight writes in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
pub enum Language {
    /// English.
    #[default]
    #[serde(rename = "en")]
    English,
    /// Korean.
    #[serde(rename = "ko")]
    Korean,
}

impl Language {
    /// Every language.
    pub const ALL: [Self; 2] = [Self::English, Self::Korean];

    /// Its name in the contract, a BCP 47 language tag.
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Korean => "ko",
        }
    }

    /// The language `tag` names.
    #[must_use]
    pub fn tagged(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.tag() == tag)
    }
}

/// Who links a branch that holds work to its issue, with `coflight work start`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BranchLinking {
    /// A local session: the agent CLI hook tells it once when no issue records its branch.
    #[default]
    Session,
    /// The repository's own tooling, such as a job that starts the issue of each branch it finds:
    /// the hook says nothing of a branch no issue records yet.
    Tooling,
}

/// A command that prepares a fresh checkout.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetupCommand {
    /// The command line.
    pub run: Run,
    /// How long it may run before it is stopped and counted as failed.
    #[serde(default)]
    pub timeout: Timeout,
}

/// A path outside the workdir that the agent CLI's commands in a run may write.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Writable {
    /// The path. Where a tool writes somewhere else on another system, list each, such as
    /// `~/Library/pnpm/store` on macOS and `~/.local/share/pnpm/store` on Linux. A path a machine
    /// does not have keeps no agent CLI from starting there.
    pub path: WritablePath,
}

/// A command that names the scopes a checkout's work touches. `coflight publish` runs it at the
/// checkout's root with the paths the checkout changed since its base commit on its standard input,
/// one per line, and the issue key, the issue branch, the base branch and the base commit in
/// `COFLIGHT_ISSUE_KEY`, `COFLIGHT_ISSUE_BRANCH`, `COFLIGHT_BASE_BRANCH` and
/// `COFLIGHT_BASE_COMMIT`. It prints one scope per
/// line: text without whitespace, whose meaning the repository decides, such as an API, a migration
/// chain or a path it must never change silently. Scopes are compared between the issues of one
/// Multica project whatever repository each records, and between those of other projects that
/// record the same repository, so repositories that serve and use one API name it alike.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScopesCommand {
    /// The command line.
    pub run: Run,
    /// How long it may run before it is stopped and counted as failed.
    #[serde(default)]
    pub timeout: Timeout,
    /// The beginnings a scope may have, each listed once. A publish whose command prints a scope
    /// that begins with none of them writes nothing. They are read at the base commit with the rest
    /// of the contract, so a branch's own change widens them only once it lands. Without them, any
    /// scope is accepted.
    pub prefixes: Option<Vec<ScopePrefix>>,
}

impl ScopesCommand {
    /// Whether a publish may write `scope`: it begins with one of the prefixes, or none are declared.
    #[must_use]
    pub fn accepts(&self, scope: &str) -> bool {
        self.prefixes
            .as_ref()
            .is_none_or(|prefixes| prefixes.iter().any(|prefix| prefix.begins(scope)))
    }
}

/// The command that prints the repository's roadmap items. `coflight roadmap` runs it at the
/// checkout's root after fetching the base branch, and reads this command
/// from the contract the base branch holds at that commit, which it names in
/// `COFLIGHT_BASE_BRANCH_HEAD` beside the base branch's name in `COFLIGHT_BASE_BRANCH`: the command
/// reads the roadmap there too. Its standard input lists the keys of the items whose issues are
/// unfinished, one to a line. It prints `coflight-roadmap-items.v1`: every item the roadmap plans,
/// and for each key it was given that the roadmap no longer plans, whether that item was done,
/// dropped or is unknown. When it fails, prints what does not fit, or leaves a key it was given
/// unanswered, nothing is written.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoadmapCommand {
    /// The command line.
    pub run: Run,
    /// How long it may run before it is stopped and counted as failed.
    #[serde(default)]
    pub timeout: Timeout,
}

/// The command that prints where the work on each branch stands. `coflight branches` runs it at the
/// checkout's root after fetching the base branch, and reads this command
/// from the contract the base branch holds at that commit, which it names in
/// `COFLIGHT_BASE_BRANCH_HEAD` beside the base branch's name in `COFLIGHT_BASE_BRANCH`. Its standard
/// input lists the branches the repository's unfinished issues record, one to a line. It prints
/// `coflight-branches.v1`, answering each branch it was given once, with `unknown` for one it
/// cannot tell. When it fails, prints what does not fit, or leaves a branch it was given
/// unanswered, nothing is written.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchesCommand {
    /// The command line.
    pub run: Run,
    /// How long it may run before it is stopped and counted as failed.
    #[serde(default)]
    pub timeout: Timeout,
}

/// Why a `coflight.toml` cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ContractError {
    /// The file is not TOML. The message carries the location.
    #[error("{0}")]
    Syntax(Box<toml::de::Error>),
    /// A key is unknown or missing, or a value does not fit its field. The message carries the
    /// location.
    #[error("{cause}")]
    Shape {
        /// What was found.
        cause: Box<toml::de::Error>,
        /// The innermost value it was found in.
        pointer: Pointer,
    },
    /// `version` is absent or not an integer.
    #[error("`version` must be an integer; this Coflight reads version {reads}")]
    MissingVersion {
        /// The version this crate reads.
        reads: i64,
    },
    /// The file declares a version this crate does not read.
    #[error(
        "version {found} is not one this Coflight reads ({reads}); install the Coflight that reads it"
    )]
    UnsupportedVersion {
        /// The declared version.
        found: i64,
        /// The version this crate reads.
        reads: i64,
    },
    /// The values parse but break rules that span fields. Every problem is listed.
    #[error("{}", problem::lines(.0))]
    Invalid(Vec<Problem>),
}

impl ContractError {
    /// Every rule the file breaks.
    #[must_use]
    pub fn problems(&self) -> Vec<Problem> {
        match self {
            Self::Syntax(cause) => vec![Problem::of(Rule::Syntax, Vec::new(), cause.to_string())],
            Self::Shape { cause, pointer } => vec![Problem::of(
                Rule::Shape,
                vec![pointer.clone()],
                cause.to_string(),
            )],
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

impl RepoContract {
    /// The file name, at the repository's root.
    pub const FILE: &str = "coflight.toml";

    /// The contract version this crate reads.
    pub const VERSION: i64 = 0;

    /// The variable that holds the issue key, such as `APP-12`, for the scopes command.
    pub const ISSUE_KEY_VARIABLE: &str = "COFLIGHT_ISSUE_KEY";
    /// The variable that holds the issue branch, for the scopes command.
    pub const ISSUE_BRANCH_VARIABLE: &str = "COFLIGHT_ISSUE_BRANCH";
    /// The variable that holds the base branch: the branch the issue's project pins its repository
    /// to, or else the remote's default branch.
    pub const BASE_BRANCH_VARIABLE: &str = "COFLIGHT_BASE_BRANCH";
    /// The variable that holds the commit the remote's base branch is at, fetched just before the
    /// roadmap or branches command runs.
    pub const BASE_BRANCH_HEAD_VARIABLE: &str = "COFLIGHT_BASE_BRANCH_HEAD";
    /// The variable that holds the base commit a publish counts the work from, the one its snapshot
    /// records, so that what the scopes command reads relative to it is read from the same commit.
    pub const BASE_COMMIT_VARIABLE: &str = "COFLIGHT_BASE_COMMIT";

    /// Parses and checks a `coflight.toml`. The version is read before anything else, so a newer
    /// contract is reported as newer rather than as unknown keys.
    ///
    /// # Errors
    ///
    /// Returns the first syntax or shape error with its location, or every rule the values break.
    pub fn parse(text: &str) -> Result<Self, ContractError> {
        let table: toml::Table = text
            .parse()
            .map_err(|error| ContractError::Syntax(Box::new(error)))?;
        match table.get("version").and_then(toml::Value::as_integer) {
            None => {
                return Err(ContractError::MissingVersion {
                    reads: Self::VERSION,
                });
            }
            Some(found) if found != Self::VERSION => {
                return Err(ContractError::UnsupportedVersion {
                    found,
                    reads: Self::VERSION,
                });
            }
            Some(_) => {}
        }
        let document = toml::Deserializer::parse(text)
            .map_err(|error| ContractError::Syntax(Box::new(error)))?;
        let contract: Self =
            serde_path_to_error::deserialize(document).map_err(|error| ContractError::Shape {
                pointer: Pointer::of_path(error.path()),
                cause: Box::new(error.into_inner()),
            })?;
        let problems = contract.problems();
        if problems.is_empty() {
            Ok(contract)
        } else {
            Err(ContractError::Invalid(problems))
        }
    }

    /// The JSON Schema of `coflight.toml`, for editors and for tools that write it.
    #[must_use]
    pub fn schema() -> schemars::Schema {
        schemars::schema_for!(Self)
    }

    /// The file name its schema is published under, in `contracts/`.
    #[must_use]
    pub fn schema_file() -> String {
        format!("coflight-toml.v{}.schema.json", Self::VERSION)
    }

    fn problems(&self) -> Vec<Problem> {
        let writable = Pointer::root().field("writable");
        let mut problems = repeated(
            "writable",
            self.writable.iter().map(|writable| writable.path.as_ref()),
            |index| writable.index(index).field("path"),
        );
        if let Some(prefixes) = self
            .scopes
            .as_ref()
            .and_then(|scopes| scopes.prefixes.as_ref())
        {
            let at = Pointer::root().field("scopes").field("prefixes");
            if prefixes.is_empty() {
                problems.push(Problem::of(
                    Rule::EmptyList,
                    vec![at.clone()],
                    "`scopes.prefixes` lists no prefix, so no scope could be published; list the prefixes scopes may have, or leave it out to accept any".to_owned(),
                ));
            }
            problems.extend(repeated(
                "scopes.prefixes",
                prefixes.iter().map(AsRef::as_ref),
                |index| at.index(index),
            ));
        }
        problems
    }
}

/// The values of the list `field` names that it lists more than once, each told once, where it is
/// listed the second time, with every place it is listed, which `at` points at.
fn repeated<'a>(
    field: &str,
    values: impl Iterator<Item = &'a str> + Clone,
    at: impl Fn(usize) -> Pointer,
) -> Vec<Problem> {
    let repeats = Repeats::of(values.clone());
    values
        .enumerate()
        .filter_map(|(index, value)| {
            repeats.at_second(value, index).map(|places| {
                Problem::of(
                    Rule::Repeated,
                    places.iter().map(|&place| at(place)).collect(),
                    format!("`{field}` lists `{value}` more than once"),
                )
            })
        })
        .collect()
}
