//! `coflight validate`: judges a document a repository gives Coflight to read as Coflight judges it
//! when it reads that format, so that a repository's gate refuses before it lands what Coflight
//! would refuse, the rules a JSON Schema cannot hold included. It writes nothing and reaches no
//! Multica, so a rule that needs the board, such as a roadmap command answering every key it was
//! given, is not judged.

use std::collections::BTreeSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use coflight_contract::{
    BranchFacts, ContractError, Entry, Pointer, Problem, RepoContract, RoadmapItem, RoadmapItems,
    Rule,
};

use crate::git::{Git, GitError};
use crate::snapshot;

/// A format Coflight reads from a repository, named by its schema's file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    /// `coflight.toml`.
    Contract,
    /// What a roadmap command prints.
    RoadmapItems,
    /// What a branches command prints.
    BranchFacts,
}

impl Format {
    const ALL: [Self; 3] = [Self::Contract, Self::RoadmapItems, Self::BranchFacts];

    /// The file name of its schema, as `coflight schema` lists it.
    fn file(self) -> String {
        match self {
            Self::Contract => RepoContract::schema_file(),
            Self::RoadmapItems => RoadmapItems::schema_file(),
            Self::BranchFacts => BranchFacts::schema_file(),
        }
    }

    /// `document` as text, decoded as Coflight decodes what it reads in this format: the contract,
    /// read from git, is refused when it is not UTF-8; what the roadmap and branches commands print is read with each invalid byte replaced.
    fn decoded(self, document: &[u8]) -> Result<std::borrow::Cow<'_, str>, Problem> {
        match self {
            Self::Contract => std::str::from_utf8(document)
                .map(std::borrow::Cow::Borrowed)
                .map_err(|_| Problem::of(Rule::NotUtf8, Vec::new(), "it is not UTF-8".to_owned())),
            Self::RoadmapItems | Self::BranchFacts => Ok(String::from_utf8_lossy(document)),
        }
    }

    /// The format whose schema's file name is `file`.
    pub(crate) fn named(file: &str) -> Result<Self, ValidateError> {
        Self::ALL
            .into_iter()
            .find(|format| format.file() == file)
            .ok_or_else(|| ValidateError::Unjudged {
                file: file.to_owned(),
            })
    }
}

/// Why a document was refused, or could not be judged.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ValidateError {
    #[error(
        "`{file}` is not a format `coflight validate` judges; it judges what a repository gives Coflight to read, by its schema's file name: {}",
        Format::ALL.map(Format::file).join(", ")
    )]
    Unjudged { file: String },
    #[error("cannot read standard input: {cause}")]
    Input { cause: io::Error },
    #[error("cannot read the current directory: {cause}")]
    Directory { cause: io::Error },
    #[error(
        "standard input is not `{file}` as Coflight reads it:\n{}",
        problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    )]
    Refused {
        file: String,
        problems: Vec<Problem>,
    },
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(
        "cannot read `{}`, whose `[scopes]` prefixes the planned scopes are judged by: {cause}",
        path.display()
    )]
    Unreadable { path: PathBuf, cause: io::Error },
    #[error(
        "`{}`, whose `[scopes]` prefixes the planned scopes are judged by, cannot be read:\n{cause}",
        path.display()
    )]
    Contract { path: PathBuf, cause: ContractError },
}

/// Judges what `input` holds as Coflight judges `format` when it reads it, in the checkout the
/// current directory is in, as [`judge`] does.
pub(crate) fn judge_input(format: Format, input: &mut dyn Read) -> Result<(), ValidateError> {
    let mut document = Vec::new();
    input
        .read_to_end(&mut document)
        .map_err(|cause| ValidateError::Input { cause })?;
    let dir = std::env::current_dir().map_err(|cause| ValidateError::Directory { cause })?;
    judge(format, &document, &dir)
}

/// Judges `text` as Coflight judges `format` when it reads it. The planned scopes of roadmap items
/// are judged as a run judges them, by the prefixes `[scopes]` declares, in the `coflight.toml` of
/// the working tree of the checkout `dir` is in rather than at the base commit, since a gate judges
/// what the branch will land. Where git names no checkout for `dir`, or the checkout has no
/// `coflight.toml` or it declares no prefixes, any scope is taken, as a run takes it.
pub(crate) fn judge(
    format: Format,
    document: &(impl AsRef<[u8]> + ?Sized),
    dir: &Path,
) -> Result<(), ValidateError> {
    let text = match format.decoded(document.as_ref()) {
        Ok(text) => text,
        Err(problem) => {
            return Err(ValidateError::Refused {
                file: format.file(),
                problems: vec![problem],
            });
        }
    };
    let text = text.as_ref();
    let problems = match format {
        Format::Contract => RepoContract::parse(text)
            .err()
            .map_or_default(|error| error.problems()),
        Format::BranchFacts => BranchFacts::parse(text)
            .err()
            .map_or_default(|error| error.problems()),
        Format::RoadmapItems => match RoadmapItems::parse(text) {
            Err(error) => error.problems(),
            Ok(items) => outside_prefixes(&items, dir)?,
        },
    };
    if problems.is_empty() {
        Ok(())
    } else {
        Err(ValidateError::Refused {
            file: format.file(),
            problems,
        })
    }
}

/// The planned items of `items` with scopes that begin with none of the prefixes the contract of
/// the working tree `dir` is in declares, each with those scopes, as a run judges them by
/// `ScopesCommand::accepts`.
fn outside_prefixes(items: &RoadmapItems, dir: &Path) -> Result<Vec<Problem>, ValidateError> {
    let Some(contract) = working_contract(dir)? else {
        return Ok(Vec::new());
    };
    let Some((command, prefixes)) = contract
        .scopes
        .as_ref()
        .and_then(|command| Some((command, command.prefixes.as_ref()?)))
    else {
        return Ok(Vec::new());
    };
    let list = Pointer::root().field("items");
    Ok(items
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let RoadmapItem::Planned(item) = item else {
                return None;
            };
            let outside: Vec<(usize, &str)> = (item.scopes.iter().enumerate())
                .filter(|(_, scope)| !command.accepts(scope))
                .map(|(at, scope)| (at, scope.as_str()))
                .collect();
            if outside.is_empty() {
                return None;
            }
            let named: BTreeSet<&str> = outside.iter().map(|(_, scope)| *scope).collect();
            let entry = Entry {
                index,
                key: Some(item.key.clone()),
            };
            Some(entry.problem(
                Rule::OutsidePrefixes,
                outside
                    .iter()
                    .map(|(at, _)| list.index(index).field("scopes").index(*at))
                    .collect(),
                format!(
                    "`{}`: the contract in this working tree does not accept the planned scopes {}: a scope must begin with one of {}",
                    item.key,
                    snapshot::quoted(named),
                    snapshot::quoted(prefixes.iter().map(AsRef::as_ref))
                ),
            ))
        })
        .collect())
}

/// The `coflight.toml` of the working tree of the checkout `dir` is in, or `None` when there is no
/// such file, or no directory from `dir` up holds a `.git`, as outside any checkout. Inside one,
/// git failing to name it, as when it refuses the repository's owner, is an error rather than a
/// reason to take every scope.
fn working_contract(dir: &Path) -> Result<Option<RepoContract>, ValidateError> {
    if !dir
        .ancestors()
        .any(|ancestor| ancestor.join(".git").exists())
    {
        return Ok(None);
    }
    let git = Git::discover(dir)?;
    let path = git.root().join(RepoContract::FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(cause) if cause.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(cause) => return Err(ValidateError::Unreadable { path, cause }),
    };
    RepoContract::parse(&text)
        .map(Some)
        .map_err(|cause| ValidateError::Contract { path, cause })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;

    fn refused(format: Format, text: &(impl AsRef<[u8]> + ?Sized), dir: &Path) -> String {
        match judge(format, text, dir) {
            Err(error @ ValidateError::Refused { .. }) => error.to_string(),
            judged => panic!("{judged:?}"),
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
    }

    #[test]
    fn each_format_is_taken_as_coflight_reads_it_and_refused_with_every_rule_it_breaks() {
        let outside = tempfile::tempdir().unwrap();
        let dir = outside.path();
        for (format, taken, broken, problems) in [
            (
                Format::Contract,
                "version = 0\n\n[scopes]\nrun = \"scripts/scopes\"\nprefixes = [\"api:\"]\n",
                "version = 0\n\n[scopes]\nrun = \"scripts/scopes\"\nprefixes = [\"api:\", \"api:\"]\n",
                "standard input is not `coflight-toml.v0.schema.json` as Coflight reads it:\n\
                 `scopes.prefixes` lists `api:` more than once",
            ),
            (
                Format::RoadmapItems,
                r#"{"version": 1, "items": [{"state": "done", "key": "export", "reason": "Landed."}]}"#,
                r#"{"version": 1, "items": [{"state": "done", "key": "export"}, {"state": "dropped", "key": "export", "reason": " "}]}"#,
                "standard input is not `coflight-roadmap-items.v1.schema.json` as Coflight reads it:\n\
                 `export` is listed more than once\n\
                 `export` has a reason that is blank or more than one line",
            ),
            (
                Format::BranchFacts,
                r#"{"version": 1, "branches": [{"state": "landed", "branch": "feature/audit"}]}"#,
                r#"{"version": 1, "branches": [{"state": "landed", "branch": "feature/audit"}, {"state": "unknown", "branch": "feature/audit"}]}"#,
                "standard input is not `coflight-branches.v1.schema.json` as Coflight reads it:\n\
                 `feature/audit` is answered more than once",
            ),
        ] {
            assert!(judge(format, taken, dir).is_ok(), "{format:?}");
            assert_eq!(refused(format, broken, dir), problems);
        }
        // A newer version is told apart from unknown keys, as a run tells it.
        assert!(
            refused(
                Format::BranchFacts,
                r#"{"version": 2, "branches": [], "order": []}"#,
                dir
            )
            .ends_with(
                "version 2 is not one this Coflight reads (1); install the Coflight that reads it"
            )
        );
    }

    #[test]
    fn planned_scopes_are_judged_by_the_prefixes_of_the_working_tree_s_contract_when_it_declares_any()
     {
        let items = r#"{"version": 1, "items": [
            {"state": "planned", "key": "sign-in", "title": "Sign-in", "source": "https://example.com/roadmap.md#sign-in", "scopes": ["api:auth", "unit:auth"]},
            {"state": "planned", "key": "reset", "title": "Reset", "source": "https://example.com/roadmap.md#reset", "scopes": ["unit:reset"]}
        ]}"#;
        let outside = tempfile::tempdir().unwrap();
        assert!(judge(Format::RoadmapItems, items, outside.path()).is_ok());

        let checkout = tempfile::tempdir().unwrap();
        let root = checkout.path();
        git(root, &["init", "--quiet"]);
        let nested = root.join("docs/roadmap");
        fs::create_dir_all(&nested).unwrap();
        assert!(judge(Format::RoadmapItems, items, &nested).is_ok());
        let contract = root.join(RepoContract::FILE);
        fs::write(&contract, "version = 0\n\n[scopes]\nrun = \"true\"\n").unwrap();
        assert!(judge(Format::RoadmapItems, items, &nested).is_ok());

        // The prefixes are read from the working tree, not from a commit.
        fs::write(
            &contract,
            "version = 0\n\n[scopes]\nrun = \"true\"\nprefixes = [\"unit:\"]\n",
        )
        .unwrap();
        assert_eq!(
            refused(Format::RoadmapItems, items, &nested),
            "standard input is not `coflight-roadmap-items.v1.schema.json` as Coflight reads it:\n\
             `sign-in`: the contract in this working tree does not accept the planned scopes `api:auth`: a scope must begin with one of `unit:`"
        );

        fs::write(&contract, "version = 9\n").unwrap();
        assert!(matches!(
            judge(Format::RoadmapItems, items, &nested),
            Err(ValidateError::Contract { .. })
        ));

        // A checkout git cannot name is not taken for no checkout.
        let broken = tempfile::tempdir().unwrap();
        fs::write(broken.path().join(".git"), "gitdir: /nonexistent\n").unwrap();
        assert!(matches!(
            judge(Format::RoadmapItems, items, broken.path()),
            Err(ValidateError::Git(_))
        ));
    }

    #[test]
    fn a_document_is_decoded_as_coflight_decodes_its_format() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            refused(Format::Contract, &b"version = 0\n# \xe9\n"[..], dir.path()),
            format!(
                "standard input is not `{}` as Coflight reads it:\nit is not UTF-8",
                Format::Contract.file()
            )
        );
        let items =
            b"{\"version\": 1, \"items\": [{\"state\": \"done\", \"key\": \"export\xe9\"}]}";
        assert!(judge(Format::RoadmapItems, &items[..], dir.path()).is_ok());
    }

    #[test]
    fn a_format_coflight_does_not_read_from_a_repository_is_refused_by_name() {
        for file in [
            "coflight-publish.v1.schema.json",
            "coflight-work.v1.schema.json",
            "coflight-toml.v9.schema.json",
        ] {
            assert_eq!(
                Format::named(file).unwrap_err().to_string(),
                format!(
                    "`{file}` is not a format `coflight validate` judges; it judges what a repository gives Coflight to read, by its schema's file name: coflight-toml.v0.schema.json, coflight-roadmap-items.v1.schema.json, coflight-branches.v1.schema.json"
                )
            );
        }
        for format in Format::ALL {
            assert_eq!(Format::named(&format.file()).unwrap(), format);
        }
    }
}
