//! `coflight publish`: writes what this checkout holds of its issue's work to the issue as a
//! snapshot, outside any agent CLI. The repository's git hooks call it whenever the branch
//! changes; it writes only what changed.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::{self, Write as _};
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use coflight_contract::{
    Language, PublishReport, PublishedScopes, RepoContract, ScopePrefix, ScopesCommand, Skip,
    WorktreeOutcome, WorktreeReport,
};
use coflight_multica::{
    Issue, IssueKey, IssueScope, Multica, MulticaError, ProjectId, RepositoryIdentity,
    StatusCatalog,
};
use coflight_process::{Captured, output_within};
use jiff::Timestamp;

use crate::agent_cli::{RanIn, Sessions};
use crate::base_branch::{BaseBranch, BaseBranchError};
use crate::base_branch_head::{BaseBranchHead, BaseBranchHeadError};
use crate::base_commit::{Base, BaseError};
use crate::board_text::Voice;
use crate::git::{Git, GitError};
use crate::in_zone::InZone;
use crate::issue_branch::{self, BranchError, OnBranch};
use crate::output;
use crate::planned_scopes::{self, DeclareError, Declared, Planned};
use crate::scope_notice::{self, NoticeError, Notices};
use crate::snapshot::{self, Oversized, Published, Scope, ScopesFrom, Snapshot};
use crate::timeout::Failed;
use coflight_contract::CommitSha;

pub(crate) mod hook;

/// What a publish is asked to do.
#[derive(Debug, Clone)]
pub(crate) enum Publishing {
    /// Write the checkout's work when it changed. `issue` names the issue to record the current
    /// branch for when neither records anything yet.
    Work { issue: Option<String> },
    /// Remove the issue's snapshot, whichever checkout wrote it, and withdraw the scope notices it
    /// put on other issues, finished or not: `issue`'s, from any checkout of its repository, or
    /// else the one the current branch records.
    Clear { issue: Option<String> },
    /// Declare `scopes` as the planned scopes of the issue, in place of those it declared before,
    /// writing no snapshot: `issue`'s, from any checkout of its repository, or else the one the
    /// current branch records.
    Planned {
        issue: Option<String>,
        scopes: Vec<String>,
    },
}

/// What a publish did.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// There is nothing to publish here.
    Nothing(Nothing),
    /// The snapshot was removed, and the scope notices it recorded withdrawn.
    Cleared { key: IssueKey, notices: Notices },
    /// The issue's planned scopes were declared.
    Planned { key: IssueKey, declared: Declared },
    /// The snapshot already says the same, so nothing was written.
    Unchanged {
        key: IssueKey,
        notices: Notices,
        /// How many changed paths the scopes command was not given, their names holding a line
        /// break.
        unlisted: usize,
    },
    Published {
        key: IssueKey,
        snapshot: Box<Snapshot>,
        notices: Notices,
        /// As for [`Outcome::Unchanged`].
        unlisted: usize,
    },
}

impl Outcome {
    /// As the publish report tells it.
    fn reported(&self) -> WorktreeOutcome {
        match self {
            Self::Nothing(nothing) => WorktreeOutcome::Skipped(match nothing {
                Nothing::Detached => Skip::Detached,
                Nothing::OtherBranch { expected, current } => Skip::OtherBranch {
                    expected: expected.clone(),
                    current: current.clone(),
                },
                Nothing::NoIssue { branch } => Skip::NoIssue {
                    branch: branch.clone(),
                },
                Nothing::SeveralFinished { branch, keys } => Skip::SeveralFinished {
                    branch: branch.clone(),
                    issues: keys.iter().map(ToString::to_string).collect(),
                },
                Nothing::BaseBranch { branch } => Skip::BaseBranch {
                    branch: branch.clone(),
                },
                Nothing::Finished { key } => Skip::Finished {
                    issue: key.to_string(),
                },
                Nothing::Gone => Skip::Gone,
            }),
            Self::Cleared { key, notices } => WorktreeOutcome::Cleared {
                issue: key.to_string(),
                notices: notices.reported(),
            },
            Self::Planned { key, declared } => WorktreeOutcome::Planned {
                issue: key.to_string(),
                scopes: declared.scopes.keys().map(ToString::to_string).collect(),
                changed: declared.changed,
            },
            Self::Unchanged {
                key,
                notices,
                unlisted,
            } => WorktreeOutcome::Unchanged {
                issue: key.to_string(),
                paths_with_line_breaks: *unlisted,
                notices: notices.reported(),
            },
            Self::Published {
                key,
                snapshot,
                notices,
                unlisted,
            } => WorktreeOutcome::Published {
                issue: key.to_string(),
                scopes: match snapshot.scopes_from {
                    ScopesFrom::Command => PublishedScopes::Command {
                        names: snapshot.scopes.keys().map(ToString::to_string).collect(),
                    },
                    ScopesFrom::NoCommand => PublishedScopes::NoCommand,
                },
                paths_with_line_breaks: *unlisted,
                notices: notices.reported(),
            },
        }
    }

    /// The scope notices it could not bring up to date, which the next publish tries again, with
    /// why.
    pub(crate) fn failed_notices(&self) -> &[(IssueKey, NoticeError)] {
        match self {
            Self::Cleared { notices, .. }
            | Self::Unchanged { notices, .. }
            | Self::Published { notices, .. } => &notices.failed,
            Self::Nothing(_) | Self::Planned { .. } => &[],
        }
    }
}

/// Why there is nothing to publish, which a git hook's publish meets on a branch no issue records.
#[derive(Debug)]
pub(crate) enum Nothing {
    Detached,
    /// HEAD is on another branch than the publish expects.
    OtherBranch {
        expected: String,
        current: String,
    },
    NoIssue {
        branch: String,
    },
    SeveralFinished {
        branch: String,
        keys: Vec<IssueKey>,
    },
    BaseBranch {
        branch: String,
    },
    Finished {
        key: IssueKey,
    },
    /// The worktree's directory was removed without telling git, which still lists it.
    Gone,
}

/// Why a publish wrote nothing it was asked to.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PublishError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error(transparent)]
    Branch(#[from] BranchError),
    #[error(transparent)]
    BaseBranch(#[from] BaseBranchError),
    #[error(transparent)]
    BaseBranchHead(#[from] BaseBranchHeadError),
    #[error(transparent)]
    Base(#[from] BaseError),
    #[error("cannot hold this worktree to publish: {0}")]
    Hold(io::Error),
    #[error("another publish or work call in this worktree was still under way at the deadline")]
    Busy,
    #[error(transparent)]
    Scopes(#[from] ScopesUnread),
    #[error(transparent)]
    Planned(#[from] DeclareError),
    #[error(
        "{key} keeps something other than planned scopes under the metadata key `{}` ({reason}), so what it shares with other issues is not known; declare its planned scopes again with --planned",
        planned_scopes::KEY
    )]
    PlannedUnreadable { key: IssueKey, reason: String },
    #[error(transparent)]
    Oversized(#[from] Oversized),
    #[error(
        "{key} records `{recorded}` as its branch: publish it from there, or, if its work moved to `{branch}`, move the record here with `coflight work start --issue {key} --rebind`"
    )]
    IssueRecordsAnother {
        key: IssueKey,
        recorded: String,
        branch: String,
    },
    #[error("{}", withdrawing(key, *kept, failed))]
    Withdrawing {
        key: IssueKey,
        /// Whether its snapshot stays, naming the issues in `failed`.
        kept: bool,
        failed: Vec<(IssueKey, NoticeError)>,
    },
}

/// Why `key`'s scope notices were not all withdrawn: those on the issues in `failed` could not be,
/// and its snapshot, when `kept`, stays naming them.
fn withdrawing(key: &IssueKey, kept: bool, failed: &[(IssueKey, NoticeError)]) -> String {
    let stays = if kept {
        ", and its snapshot stays, naming them"
    } else {
        ""
    };
    let mut text = format!(
        "the scope notices of {key} on these issues could not be withdrawn{stays}; clear it again to try them:"
    );
    for (other, error) in failed {
        let _ = write!(text, "\n- the notice on {other}: {error}");
    }
    text
}

/// Why the scopes command named no scopes a publish may write.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ScopesUnread {
    #[error("the scopes command could not be started: {0}")]
    Spawn(io::Error),
    #[error("the scopes command {failed}. Its output:\n{output}")]
    Failed { failed: Failed, output: String },
    #[error("the scopes command printed {0}")]
    Invalid(String),
    #[error("the scopes command was still running at the deadline its caller set and was stopped")]
    PastDeadline,
    /// It printed scopes that begin with none of the prefixes the contract at the base commit
    /// declares.
    #[error("{}", outside(scopes, prefixes))]
    Outside {
        scopes: Vec<Scope>,
        prefixes: Vec<ScopePrefix>,
    },
}

/// Why `scopes` were refused: they begin with none of `prefixes`.
fn outside(scopes: &[Scope], prefixes: &[ScopePrefix]) -> String {
    format!(
        "the scopes command printed {}, which the contract at the base commit does not accept: a scope must begin with one of {}",
        snapshot::quoted(scopes.iter().map(Scope::as_str)),
        snapshot::quoted(prefixes.iter().map(AsRef::as_ref)),
    )
}

/// Publishes the work of the checkout `git` as `publishing` asks, at `now`, from where `ran_in`
/// says, and only while it is on `expected_branch` when that names one. Work on a detached HEAD has
/// no issue to go to, so it is told before Multica is read or the scopes command runs: a rebase's
/// hooks publish each commit it replays on a detached HEAD, and cost nothing there.
pub(crate) fn publish(
    git: &Git,
    multica: &Multica,
    publishing: &Publishing,
    expected_branch: Option<&str>,
    ran_in: RanIn,
    now: Timestamp,
) -> Result<Outcome, PublishError> {
    if matches!(publishing, Publishing::Work { .. }) && git.current_branch()?.is_none() {
        return Ok(Outcome::Nothing(Nothing::Detached));
    }
    publish_worktree(
        git,
        &mut Reads::new(multica, git, ran_in)?,
        publishing,
        expected_branch,
        now,
    )
}

/// What publishing every worktree of a clone did in each, in the order git lists them.
#[derive(Debug)]
pub(crate) struct WorktreeOutcomes(Vec<(PathBuf, Result<Outcome, PublishError>)>);

impl WorktreeOutcomes {
    /// What publishing the worktree at `root` alone did.
    pub(crate) fn one(root: PathBuf, outcome: Result<Outcome, PublishError>) -> Self {
        Self(vec![(root, outcome)])
    }

    /// As `coflight publish --format json` prints it.
    pub(crate) fn report(&self) -> PublishReport {
        PublishReport::new(
            self.0
                .iter()
                .map(|(root, outcome)| WorktreeReport {
                    root: root.display().to_string(),
                    outcome: match outcome {
                        Ok(outcome) => outcome.reported(),
                        Err(error) => WorktreeOutcome::Failed {
                            error: error.to_string(),
                        },
                    },
                })
                .collect(),
        )
    }

    /// How many worktrees could not be published, or published leaving a scope notice out of date.
    pub(crate) fn failed(&self) -> usize {
        self.0
            .iter()
            .filter(|(_, outcome)| {
                outcome
                    .as_ref()
                    .map_or(true, |outcome| !outcome.failed_notices().is_empty())
            })
            .count()
    }
}

/// Publishes the work of every worktree of the clone `git` is in whose branch an issue records, at
/// `now`, from where `ran_in` says. What the worktrees share is read of Multica once: the status
/// catalog, the unfinished issues that record the repository, and each project's repositories and
/// unfinished issues. A worktree that cannot be published does not keep the others from it.
/// Worktrees are published one after another: most of a publish is the repository's scopes command,
/// so publishing several at once takes no less of a loaded host, contends with the agents on it and
/// runs the repository's command concurrently; a slow publish is made lighter in that command.
pub(crate) fn publish_all(
    git: &Git,
    multica: &Multica,
    ran_in: RanIn,
    now: Timestamp,
) -> Result<WorktreeOutcomes, PublishError> {
    let mut reads = Reads::new(multica, git, ran_in)?;
    let publishing = Publishing::Work { issue: None };
    Ok(WorktreeOutcomes(
        git.worktrees()?
            .into_iter()
            .map(|root| {
                let outcome = if root.is_dir() {
                    Git::discover(&root)
                        .map_err(PublishError::from)
                        .and_then(|worktree| {
                            publish_worktree(&worktree, &mut reads, &publishing, None, now)
                        })
                } else {
                    Ok(Outcome::Nothing(Nothing::Gone))
                };
                (root, outcome)
            })
            .collect(),
    ))
}

/// What a publish reads of Multica once, however many worktrees of the clone it publishes, and where
/// it runs, which what it writes says.
pub(crate) struct Reads<'a> {
    multica: &'a Multica,
    /// A checkout of the clone, whose worktrees share what was fetched of the remote.
    git: &'a Git,
    ran_in: RanIn,
    repository: RepositoryIdentity,
    catalog: StatusCatalog,
    /// The unfinished issues that record the repository: a branch one of them records is found
    /// without asking Multica for it, and each is compared with the issue published.
    recording: Vec<Issue>,
    /// The base branch of the work of each project's issues, and of those in none, as first told.
    base_branches: HashMap<Option<ProjectId>, BaseBranch>,
    /// The unfinished issues of each project, as first listed.
    project_issues: HashMap<ProjectId, Vec<Issue>>,
}

impl<'a> Reads<'a> {
    pub(crate) fn new(
        multica: &'a Multica,
        git: &'a Git,
        ran_in: RanIn,
    ) -> Result<Self, PublishError> {
        let repository = git.repository()?;
        let catalog = multica.status_catalog()?;
        let recording = issue_branch::recording(multica, &repository, &catalog.unfinished())?;
        Ok(Self {
            multica,
            git,
            ran_in,
            repository,
            catalog,
            recording,
            base_branches: HashMap::new(),
            project_issues: HashMap::new(),
        })
    }

    /// Where the command runs.
    pub(crate) fn ran_in(&self) -> &RanIn {
        &self.ran_in
    }

    /// The repository of the checkout the reads were made for.
    pub(crate) fn repository(&self) -> &RepositoryIdentity {
        &self.repository
    }

    /// The workspace's statuses.
    pub(crate) fn catalog(&self) -> &StatusCatalog {
        &self.catalog
    }

    /// The unfinished issues that record the repository.
    pub(crate) fn recording(&self) -> &[Issue] {
        &self.recording
    }

    /// The unfinished issues that `issue`'s scopes are compared with ([`scope_notice::compared`]):
    /// those of its project, and those of any project that record the repository.
    fn beside(&mut self, issue: &Issue) -> Result<Vec<Issue>, MulticaError> {
        let mut others = match &issue.project {
            None => Vec::new(),
            Some(project) => match self.project_issues.entry(project.clone()) {
                Entry::Occupied(listed) => listed.get().clone(),
                Entry::Vacant(unlisted) => unlisted
                    .insert(
                        self.multica
                            .issues(IssueScope::Project(project), &self.catalog.unfinished())?,
                    )
                    .clone(),
            },
        };
        for recording in &self.recording {
            if !others.iter().any(|other| other.id == recording.id) {
                others.push(recording.clone());
            }
        }
        others.retain(|other| scope_notice::compared(issue, other));
        Ok(others)
    }

    /// The issues that record `branch` in the repository.
    pub(crate) fn issue_on(&self, branch: &str) -> Result<OnBranch, BranchError> {
        issue_branch::issue_on_listed(
            self.multica,
            &self.catalog,
            &self.recording,
            branch,
            &self.repository,
        )
    }

    /// The language Coflight writes in on the issues of `project`, or on those in none: the one the
    /// contract on their base branch declares.
    pub(crate) fn language(
        &mut self,
        project: Option<&ProjectId>,
    ) -> Result<Language, PublishError> {
        let base_branch = self.base_branch(project)?;
        Ok(BaseBranchHead::read(self.git, &base_branch)?.language())
    }

    /// How what the command writes about `issue`'s work reads.
    pub(crate) fn voice(&mut self, issue: &Issue) -> Result<Voice, PublishError> {
        let language = self.language(issue.project.as_ref())?;
        Ok(Voice::new(language, self.ran_in.clone()))
    }

    /// The base branch of the work of an issue in `project`, or in none.
    pub(crate) fn base_branch(
        &mut self,
        project: Option<&ProjectId>,
    ) -> Result<BaseBranch, BaseBranchError> {
        Ok(match self.base_branches.entry(project.cloned()) {
            Entry::Occupied(told) => told.get().clone(),
            Entry::Vacant(untold) => untold
                .insert(BaseBranch::of_project(self.multica, self.git, project)?)
                .clone(),
        })
    }
}

/// Publishes the work of the worktree `git` as `publishing` asks, at `now`, with what `reads`
/// holds of Multica, and only while it is on `expected_branch` when that names one. The branch is
/// read once, so what is published is of the branch compared.
fn publish_worktree(
    git: &Git,
    reads: &mut Reads<'_>,
    publishing: &Publishing,
    expected_branch: Option<&str>,
    now: Timestamp,
) -> Result<Outcome, PublishError> {
    let _held = hold(git)?;
    let branch = git.current_branch()?;
    if let Some(expected) = expected_branch {
        match &branch {
            None => return Ok(Outcome::Nothing(Nothing::Detached)),
            Some(current) if current != expected => {
                return Ok(Outcome::Nothing(Nothing::OtherBranch {
                    expected: expected.to_owned(),
                    current: current.clone(),
                }));
            }
            Some(_) => {}
        }
    }
    match publishing {
        Publishing::Work { issue } => work(git, reads, branch, issue.as_deref(), now),
        Publishing::Clear { issue } => match about(reads, issue.as_deref(), branch)? {
            Ok(issue) => clear(reads, &issue),
            Err(nothing) => Ok(Outcome::Nothing(nothing)),
        },
        Publishing::Planned { issue, scopes } => match about(reads, issue.as_deref(), branch)? {
            Ok(issue) => plan(git, reads, &issue, scopes, now),
            Err(nothing) => Ok(Outcome::Nothing(nothing)),
        },
    }
}

/// The issue a clear or a declaration is about: `key`'s, from any checkout of the repository it
/// records, or else the one of the work on `branch`, the worktree's, or why there is none.
fn about(
    reads: &Reads<'_>,
    key: Option<&str>,
    branch: Option<String>,
) -> Result<Result<Issue, Nothing>, PublishError> {
    if let Some(key) = key {
        let issue = reads.multica.issue(key)?;
        issue_branch::in_repository(&issue, &reads.repository)?;
        return Ok(Ok(issue));
    }
    let Some(branch) = branch else {
        return Ok(Err(Nothing::Detached));
    };
    on_branch(reads, branch)
}

/// The issue of the work on `branch`, unfinished or finished, or why there is none: no issue
/// records the branch, or several finished issues alone do.
fn on_branch(reads: &Reads<'_>, branch: String) -> Result<Result<Issue, Nothing>, PublishError> {
    Ok(match reads.issue_on(&branch)? {
        OnBranch::Unfinished(issue) | OnBranch::Finished(issue) => Ok(issue),
        OnBranch::SeveralFinished(issues) => Err(Nothing::SeveralFinished {
            branch,
            keys: issues.into_iter().map(|issue| issue.key).collect(),
        }),
        OnBranch::Nothing => Err(Nothing::NoIssue { branch }),
    })
}

/// Declares the scopes `names` names as `issue`'s planned scopes at `now`, held to the prefixes of
/// the contract at the base commit of the worktree `git`. A finished issue declares none.
fn plan(
    git: &Git,
    reads: &mut Reads<'_>,
    issue: &Issue,
    names: &[String],
    now: Timestamp,
) -> Result<Outcome, PublishError> {
    let key = issue.key.clone();
    if !reads.catalog.unfinished().contains(&issue.status) {
        return Ok(Outcome::Nothing(Nothing::Finished { key }));
    }
    let base = Base::read(git, reads.base_branch(issue.project.as_ref())?)?;
    let command = base
        .contract
        .as_ref()
        .and_then(|contract| contract.scopes.as_ref());
    let scopes = planned_scopes::scopes_of(names, command)?;
    let declared = planned_scopes::declare(reads.multica, issue, scopes, now)?;
    Ok(Outcome::Planned { key, declared })
}

/// Publishes the work of the worktree `git`, on `branch`, on the issue `asked` names, recording
/// the branch for it, or else on the one the branch records, at `now`.
fn work(
    git: &Git,
    reads: &mut Reads<'_>,
    branch: Option<String>,
    asked: Option<&str>,
    now: Timestamp,
) -> Result<Outcome, PublishError> {
    let Some(branch) = branch else {
        return Ok(Outcome::Nothing(Nothing::Detached));
    };
    let issue = match asked {
        Some(key) => asked_issue(reads, key, &branch)?,
        None => match on_branch(reads, branch.clone())? {
            Ok(issue) => issue,
            Err(nothing) => return Ok(Outcome::Nothing(nothing)),
        },
    };
    let key = issue.key.clone();
    if !reads.catalog.unfinished().contains(&issue.status) {
        return Ok(Outcome::Nothing(Nothing::Finished { key }));
    }
    let base_branch = reads.base_branch(issue.project.as_ref())?;
    if branch == base_branch.name() {
        return Ok(Outcome::Nothing(Nothing::BaseBranch { branch }));
    }
    if let Planned::Unreadable(reason) = Planned::of(&issue) {
        return Err(PublishError::PlannedUnreadable { key, reason });
    }
    let base = Base::read(git, base_branch)?;
    let observed = observe(git, &base, &key, &branch)?;
    issue_branch::record(reads.multica, &issue, &branch, &reads.repository)?;
    let unlisted = observed.unlisted;
    let earlier = Published::of(&issue);
    let earlier = earlier.snapshot();
    let sessions = snapshot::sessions_after(&reads.ran_in, earlier);
    let snapshot = observed.snapshot(earlier, &base.commit, now, sessions);
    let (written, notices) = write(reads, &issue, snapshot, earlier)?;
    Ok(match written {
        Written::Now(snapshot) => Outcome::Published {
            key,
            snapshot,
            notices,
            unlisted,
        },
        Written::Before => Outcome::Unchanged {
            key,
            notices,
            unlisted,
        },
    })
}

/// Whether a publish wrote its snapshot.
enum Written {
    /// It wrote this one.
    Now(Box<Snapshot>),
    /// The issue's snapshot already said the same, so it wrote nothing.
    Before,
}

/// Writes `snapshot` for `issue`, whose metadata holds `earlier`, unless that says the same
/// ([`Snapshot::says_the_same`]), bringing up to date the scope notices on the issues it is
/// compared with. When it is about to post a new notice, it writes the snapshot naming that issue
/// first, so that a notice posted and then not recorded is looked for.
fn write(
    reads: &mut Reads<'_>,
    issue: &Issue,
    mut snapshot: Snapshot,
    earlier: Option<&Snapshot>,
) -> Result<(Written, Notices), PublishError> {
    let others = reads.beside(issue)?;
    let voice = reads.voice(issue)?;
    let mut stored = earlier.cloned();
    let mut forgotten = Notices::default();
    let intended = scope_notice::intend(issue, &mut snapshot, &others);
    if intended {
        let json = scope_notice::fitted(&mut snapshot, &mut forgotten)?;
        reads
            .multica
            .set_metadata(&issue.id, snapshot::KEY, &json)?;
        stored = Some(snapshot.clone());
    }
    let mut notices = scope_notice::compare(reads.multica, issue, &mut snapshot, &others, &voice);
    let json = scope_notice::fitted(&mut snapshot, &mut notices)?;
    notices.done.splice(0..0, forgotten.done);
    if let Some(stored) = stored
        && snapshot.says_the_same(&stored)
    {
        let written = if intended {
            Written::Now(Box::new(stored))
        } else {
            Written::Before
        };
        return Ok((written, notices));
    }
    reads
        .multica
        .set_metadata(&issue.id, snapshot::KEY, &json)?;
    Ok((Written::Now(Box::new(snapshot)), notices))
}

/// Withdraws the scope notices `issue` keeps live on the issues it is compared with, recorded or
/// not, and then removes its snapshot. While a notice could not be withdrawn, the snapshot stays,
/// naming the issues it is on.
pub(crate) fn clear(reads: &mut Reads<'_>, issue: &Issue) -> Result<Outcome, PublishError> {
    let key = issue.key.clone();
    let published = Published::of(issue);
    let mut kept = published.snapshot().cloned();
    let (mut told, mut telling) = kept
        .as_ref()
        .map_or_default(|kept| (kept.told.clone(), kept.telling.clone()));
    let others = reads.beside(issue)?;
    let voice = reads.voice(issue)?;
    let notices = scope_notice::withdraw_all(
        reads.multica,
        issue,
        &mut told,
        &mut telling,
        &others,
        &voice,
    );
    if !notices.failed.is_empty() {
        if let Some(kept) = &mut kept {
            kept.told = told;
            kept.telling = telling;
            let json = kept.written()?;
            reads
                .multica
                .set_metadata(&issue.id, snapshot::KEY, &json)?;
        }
        return Err(PublishError::Withdrawing {
            key,
            kept: kept.is_some(),
            failed: notices.failed,
        });
    }
    if published != Published::None {
        reads.multica.delete_metadata(&issue.id, snapshot::KEY)?;
    }
    Ok(Outcome::Cleared { key, notices })
}

/// What a checkout's work shows of itself: the scopes its contract's command names for the paths
/// it changed since its base commit, if it declares one, and how many paths that command was not
/// given, since their names hold a line break, which would make them read as two paths.
struct Observed {
    scopes: BTreeSet<Scope>,
    scopes_from: ScopesFrom,
    unlisted: usize,
}

impl Observed {
    /// The snapshot of this work on `base` published at `now`, after `earlier`, recording
    /// `sessions`: each scope keeps when an earlier snapshot first named it.
    fn snapshot(
        self,
        earlier: Option<&Snapshot>,
        base: &CommitSha,
        now: Timestamp,
        sessions: Sessions,
    ) -> Snapshot {
        Snapshot {
            published_at: now,
            base: base.clone(),
            scopes: self
                .scopes
                .into_iter()
                .map(|scope| {
                    let since = earlier
                        .and_then(|earlier| earlier.scopes.get(&scope))
                        .copied()
                        .unwrap_or(now);
                    (scope, since)
                })
                .collect(),
            scopes_from: self.scopes_from,
            sessions,
            told: earlier.map_or_else(BTreeMap::new, |earlier| earlier.told.clone()),
            withdrawn: earlier.map_or_else(BTreeMap::new, |earlier| earlier.withdrawn.clone()),
            telling: earlier.map_or_else(BTreeMap::new, |earlier| earlier.telling.clone()),
        }
    }
}

/// What the checkout `git` shows of its work on `key` since `base`'s commit.
fn observe(git: &Git, base: &Base, key: &IssueKey, branch: &str) -> Result<Observed, PublishError> {
    let paths = git.changed_since(&base.commit)?;
    let listed: Vec<&str> = paths
        .iter()
        .map(String::as_str)
        .filter(|path| !path.contains(['\n', '\r']))
        .collect();
    let (scopes, scopes_from) = match base
        .contract
        .as_ref()
        .and_then(|contract| contract.scopes.as_ref())
    {
        Some(command) => (
            scopes_of(
                git,
                command,
                &ScopedWork {
                    issue_key: key.as_ref(),
                    issue_branch: branch,
                    base_branch: base.branch.name(),
                },
                &base.commit,
                &listed,
            )?,
            ScopesFrom::Command,
        ),
        None => (BTreeSet::new(), ScopesFrom::NoCommand),
    };
    Ok(Observed {
        unlisted: paths.len() - listed.len(),
        scopes,
        scopes_from,
    })
}

/// Holds this worktree for one publish or work call, waiting while another holds it rather than
/// writing nothing: a caller such as a landing script takes a call that ends for its request, and
/// the other call may be a git hook's publish that does not do what this one was asked. The wait
/// ends with that call, which the time limits of the commands it runs bound, or at the checkout's
/// deadline ([`Git::deadline`]) when it has one. The lock goes with the process, so a call that
/// dies holds nothing.
pub(crate) fn hold(git: &Git) -> Result<File, PublishError> {
    let path = git.git_dir()?.join("coflight-publish.lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(PublishError::Hold)?;
    match git.deadline() {
        None => file.lock().map_err(PublishError::Hold)?,
        Some(deadline) => loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(LOCK_POLL);
                }
                Err(TryLockError::WouldBlock) => return Err(PublishError::Busy),
                Err(TryLockError::Error(cause)) => return Err(PublishError::Hold(cause)),
            }
        },
    }
    Ok(file)
}

/// How often a publish with a deadline looks again for the worktree's other publish or work call
/// to end.
const LOCK_POLL: Duration = Duration::from_millis(50);

/// The issue `key` names, which records `branch` in the repository, or no branch yet and may record
/// `branch`, which a publish that writes records for it. The checkout stays where it is.
fn asked_issue(reads: &mut Reads<'_>, key: &str, branch: &str) -> Result<Issue, PublishError> {
    let issue = reads.multica.issue(key)?;
    issue_branch::in_repository(&issue, &reads.repository)?;
    match issue_branch::recorded(&issue)? {
        Some(recorded) if recorded == branch => {
            issue_branch::sole(&issue, branch, &reads.recording)?;
            Ok(issue)
        }
        Some(recorded) => Err(PublishError::IssueRecordsAnother {
            key: issue.key.clone(),
            recorded: recorded.to_owned(),
            branch: branch.to_owned(),
        }),
        None => {
            let base_branch = reads.base_branch(issue.project.as_ref())?;
            issue_branch::claim(
                reads.multica,
                &reads.catalog,
                Some(&issue.id),
                branch,
                base_branch.name(),
                &reads.repository,
            )?;
            Ok(issue)
        }
    }
}

/// The work a scopes command names the scopes of, as it is told in its environment.
struct ScopedWork<'a> {
    issue_key: &'a str,
    issue_branch: &'a str,
    base_branch: &'a str,
}

/// The scopes `command` names for the work `work` describes since `base`, given the changed
/// `paths`, one to a line, stopping the command at its timeout or at the checkout's deadline
/// ([`Git::deadline`]) when that comes first.
fn scopes_of(
    git: &Git,
    command: &ScopesCommand,
    work: &ScopedWork<'_>,
    base: &CommitSha,
    paths: &[&str],
) -> Result<BTreeSet<Scope>, ScopesUnread> {
    let mut run = Command::new("sh");
    run.arg("-c")
        .arg(command.run.as_ref())
        .current_dir(git.root())
        .env(RepoContract::ISSUE_KEY_VARIABLE, work.issue_key)
        .env(RepoContract::ISSUE_BRANCH_VARIABLE, work.issue_branch)
        .env(RepoContract::BASE_BRANCH_VARIABLE, work.base_branch)
        .env(RepoContract::BASE_COMMIT_VARIABLE, base.to_string());
    let input = paths.iter().fold(String::new(), |mut input, path| {
        input.push_str(path);
        input.push('\n');
        input
    });
    let limit =
        Duration::try_from(command.timeout.duration()).expect("a timeout is a positive duration");
    let left = git
        .deadline()
        .map(|deadline| deadline.saturating_duration_since(Instant::now()))
        .filter(|left| *left < limit);
    if left.is_some_and(|left| left.is_zero()) {
        return Err(ScopesUnread::PastDeadline);
    }
    let bound = left.unwrap_or(limit);
    match output_within(&mut run, Some(input.as_bytes()), bound).map_err(ScopesUnread::Spawn)? {
        Captured::TimedOut if left.is_some() => Err(ScopesUnread::PastDeadline),
        Captured::TimedOut => Err(ScopesUnread::Failed {
            failed: Failed::TimedOut(command.timeout),
            output: String::new(),
        }),
        Captured::Exited(printed) if printed.status.success() => {
            let printed = String::from_utf8(printed.stdout)
                .map_err(|_| ScopesUnread::Invalid("what is not UTF-8".to_owned()))?;
            let mut scopes = BTreeSet::new();
            for line in printed.lines() {
                if let Some(scope) = Scope::of_line(line).map_err(ScopesUnread::Invalid)? {
                    scopes.insert(scope);
                }
            }
            match snapshot::unaccepted(&scopes, Some(command)) {
                Some((outside, prefixes)) => Err(ScopesUnread::Outside {
                    scopes: outside,
                    prefixes,
                }),
                None => Ok(scopes),
            }
        }
        Captured::Exited(printed) => {
            let mut written = printed.stdout;
            written.extend(printed.stderr);
            Err(ScopesUnread::Failed {
                failed: Failed::Exited(printed.status),
                output: output::tail(&written),
            })
        }
    }
}

/// How many changed paths the scopes command was not given, as a sentence after a publish's, or
/// nothing when it was given every one.
struct Unlisted(usize);

impl fmt::Display for Unlisted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            0 => Ok(()),
            unlisted => write!(
                f,
                " {unlisted} changed paths have a line break in their names, so the scopes command, which reads one path to a line, was not given them."
            ),
        }
    }
}

/// Why there is nothing to publish, as a sentence after "Nothing to publish: ".
impl fmt::Display for Nothing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Detached => f.write_str("HEAD is on no branch."),
            Self::OtherBranch { expected, current } => {
                write!(f, "HEAD is on `{current}`, not on `{expected}`.")
            }
            Self::NoIssue { branch } => write!(
                f,
                "no issue records the branch `{branch}` in this repository. Publish with --issue <key> to record it for one."
            ),
            Self::SeveralFinished { branch, keys } => write!(
                f,
                "{} all record the branch `{branch}` and all are finished, so none of them is its issue. Publish with --issue <key> to name one.",
                keys.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::BaseBranch { branch } => write!(f, "`{branch}` is the base branch."),
            Self::Finished { key } => write!(f, "{key} is finished."),
            Self::Gone => {
                f.write_str("the worktree's directory is gone; `git worktree prune` forgets it.")
            }
        }
    }
}

/// As the person or the hook that called the publish reads it.
impl fmt::Display for InZone<'_, Outcome> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let notices = |notices| InZone {
            what: notices,
            zone: self.zone,
        };
        match self.what {
            Outcome::Nothing(nothing) => write!(f, "Nothing to publish: {nothing}"),
            Outcome::Cleared { key, notices: told } => {
                write!(f, "Removed the snapshot of {key}.{}", notices(told))
            }
            Outcome::Planned { key, declared } => {
                let scopes = snapshot::quoted(declared.scopes.keys().map(Scope::as_str));
                match (declared.changed, declared.scopes.is_empty()) {
                    (true, false) => write!(f, "Declared the planned scopes of {key}: {scopes}."),
                    (true, true) => write!(f, "Removed the planned scopes of {key}."),
                    (false, false) => write!(
                        f,
                        "The planned scopes of {key} are unchanged: {scopes}; nothing was written."
                    ),
                    (false, true) => {
                        write!(f, "{key} declares no planned scopes; nothing was written.")
                    }
                }
            }
            Outcome::Unchanged {
                key,
                notices: told,
                unlisted,
            } => write!(
                f,
                "The snapshot of {key} is unchanged; nothing was written.{}{}",
                Unlisted(*unlisted),
                notices(told)
            ),
            Outcome::Published {
                key,
                snapshot,
                notices: told,
                unlisted,
            } => {
                let scopes: Vec<String> = snapshot
                    .scopes
                    .keys()
                    .map(|scope| format!("`{scope}`"))
                    .collect();
                write!(
                    f,
                    "Published the snapshot of {key}: {}.{}{}",
                    match snapshot.scopes_from {
                        ScopesFrom::NoCommand => "no scopes, since the contract at its base commit declares no scopes command".to_owned(),
                        ScopesFrom::Command if scopes.is_empty() => "no scopes".to_owned(),
                        ScopesFrom::Command => format!("scopes {}", scopes.join(", ")),
                    },
                    Unlisted(*unlisted),
                    notices(told)
                )
            }
        }
    }
}

/// One line for each worktree: its root, and what was done there or why it could not be.
impl fmt::Display for InZone<'_, WorktreeOutcomes> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (root, outcome) in &self.what.0 {
            match outcome {
                Ok(outcome) => writeln!(
                    f,
                    "{}: {}",
                    root.display(),
                    InZone {
                        what: outcome,
                        zone: self.zone
                    }
                )?,
                Err(error) => writeln!(f, "{}: {error}", root.display())?,
            }
        }
        Ok(())
    }
}

/// The checkout and the fake `multica` the tests of publishing share.
#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::agent_cli::tests::{
        claude_code_session, codex_session, in_claude_code, in_codex, outside,
    };

    /// A `multica` holding one issue, APP-12, with no project, whose metadata is the files
    /// `meta-<key>` beside it and whose status is `status` when that file is there. A listing
    /// filtered by a branch or a repository lists APP-12 when it records that one in a status the
    /// listing names, and adds what `branch-others` or `others` holds after a comma; a listing by
    /// the repository that names `done` adds what `done-others` holds too. A timeline is
    /// `timeline-<id>.json`, or none; a comment posted is saved in `posted-<n>` unless `refuse-post`
    /// is there, one edited in `edited-<id>`, one resolved leaves `resolved-<id>` unless
    /// `refuse-resolve` is there, and one reopened removes it. The CLI is signed in as the member
    /// `u1`. Each call is appended to `calls`, and each metadata write to `writes` as its verb and
    /// key.
    const FAKE_MULTICA: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
echo "$*" >> "$dir/calls"
meta() {
  sep=''
  printf '{'
  for file in "$dir"/meta-*; do
    [ -f "$file" ] || continue
    printf '%s"%s": "%s"' "$sep" "${file##*/meta-}" "$(sed 's/\\/\\\\/g; s/"/\\"/g' "$file")"
    sep=', '
  done
  printf '}'
}
issue() {
  printf '{"id": "issue-9", "identifier": "APP-12", "number": 12, "title": "Sign-in", "description": null, "status": "%s", "project_id": null, "metadata": %s}' "$(cat "$dir/status" 2>/dev/null || echo todo)" "$(meta)"
}
case "$1 $2" in
  "issue list")
    branch="\"coflight.branch=\"\"$(cat "$dir/meta-coflight.branch" 2>/dev/null)\"\"\""
    repository="\"coflight.repository=\"\"$(cat "$dir/meta-coflight.repository" 2>/dev/null)\"\"\""
    statuses=''
    previous=''
    for arg in "$@"; do [ "$previous" = --status ] && statuses=",$arg,"; previous="$arg"; done
    case "$statuses" in
      *",$(cat "$dir/status" 2>/dev/null || echo todo),"*) listed="$(issue)" ;;
      *) listed='' ;;
    esac
    listing() { rest=''; for file in "$@"; do rest="$rest$(cat "$dir/$file" 2>/dev/null)"; done; [ -n "$listed" ] || rest="${rest#, }"; printf '{"issues": [%s%s], "has_more": false}' "$listed" "$rest"; }
    case "$*" in
      *"$branch"*) listing branch-others ;;
      *"$repository"*) case "$statuses" in *,done,*) listing others done-others ;; *) listing others ;; esac ;;
      *) printf '{"issues": [], "has_more": false}' ;;
    esac ;;
  "issue timeline") cat "$dir/timeline-$3.json" 2>/dev/null || echo '[]' ;;
  "issue comment")
    case "$3" in
      add)
        [ -f "$dir/refuse-post" ] && { echo "refused" >&2; exit 1; }
        n=$(( $(ls "$dir" | grep -c '^posted-') + 1 ))
        cat > "$dir/posted-$n"
        printf '{"id": "c-%s", "revision": 1}' "$n" ;;
      update)
        cat > "$dir/edited-$4"
        printf '{"id": "%s", "revision": 2}' "$4" ;;
      resolve)
        [ -f "$dir/refuse-resolve" ] && { echo "refused" >&2; exit 1; }
        : > "$dir/resolved-$4"
        printf '{"id": "%s"}' "$4" ;;
      unresolve)
        rm -f "$dir/resolved-$4"
        printf '{"id": "%s"}' "$4" ;;
      *) echo "unexpected: $*" >&2; exit 1 ;;
    esac ;;
  "user profile") printf '{"id": "u1", "name": "Kim"}' ;;
  "issue get") issue ;;
  "issue-status list") printf '%s' '[{"key": "todo", "category": "todo"}, {"key": "done", "category": "done"}]' ;;
  "issue metadata")
    echo "$3 $6" >> "$dir/writes"
    case "$3" in
      set) printf '%s' "$8" > "$dir/meta-$6" ;;
      delete) rm -f "$dir/meta-$6" ;;
    esac ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    /// The scopes command of the contract: `area:<directory>` for each path under `src/`.
    pub(crate) const CONTRACT: &str = "version = 0\n[scopes]\nrun = \"sed -n 's|^src/\\\\([a-z]*\\\\)/.*|area:\\\\1|p' | sort -u\"\n";

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
    }

    /// A checkout on `coflight/APP-12`, which APP-12 records in its repository, cloned from a
    /// remote whose `main` holds `contract`, and the fake `multica` beside it.
    pub(crate) fn checkout(root: &Path, contract: &str) -> (PathBuf, Git, Multica) {
        git(
            root,
            &[
                "init",
                "--quiet",
                "--bare",
                "--initial-branch=main",
                "remote.git",
            ],
        );
        git(root, &["clone", "--quiet", "remote.git", "work"]);
        let work = root.join("work");
        fs::write(work.join("coflight.toml"), contract).unwrap();
        git(&work, &["add", "--all"]);
        git(
            &work,
            &[
                "-c",
                "user.name=Someone",
                "-c",
                "user.email=someone@example.com",
                "commit",
                "--quiet",
                "--message",
                "start",
            ],
        );
        git(&work, &["push", "--quiet", "origin", "main"]);
        git(&work, &["remote", "set-head", "origin", "--auto"]);
        git(&work, &["switch", "--quiet", "--create", "coflight/APP-12"]);
        let checkout = Git::discover(&work).unwrap();
        fs::write(root.join("meta-coflight.branch"), "coflight/APP-12").unwrap();
        fs::write(
            root.join("meta-coflight.repository"),
            checkout.repository().unwrap().as_str(),
        )
        .unwrap();
        let multica = root.join("multica");
        fs::write(&multica, FAKE_MULTICA).unwrap();
        fs::set_permissions(&multica, fs::Permissions::from_mode(0o755)).unwrap();
        (work, checkout, Multica::new(multica))
    }

    pub(crate) fn at(minutes: i64) -> Timestamp {
        "2026-12-04T10:00:00Z".parse::<Timestamp>().unwrap()
            + jiff::SignedDuration::from_mins(minutes)
    }

    fn work() -> Publishing {
        Publishing::Work { issue: None }
    }

    fn clearing(issue: Option<&str>) -> Publishing {
        Publishing::Clear {
            issue: issue.map(str::to_owned),
        }
    }

    pub(crate) fn published(root: &Path) -> Snapshot {
        serde_json::from_str(&fs::read_to_string(root.join("meta-coflight.snapshot")).unwrap())
            .unwrap()
    }

    pub(crate) fn writes(root: &Path) -> String {
        fs::read_to_string(root.join("writes")).unwrap_or_default()
    }

    #[test]
    fn a_publish_writes_only_what_changed_and_keeps_when_a_scope_was_first_named() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();

        let outcome = publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        assert!(matches!(outcome, Outcome::Published { .. }), "{outcome:?}");
        let first = published(root.path());
        let orders = Scope::of_line("area:orders").unwrap().unwrap();
        assert_eq!(
            (first.published_at, first.scopes.get(&orders)),
            (at(0), Some(&at(0)))
        );
        assert_eq!(writes(root.path()), "set coflight.snapshot\n");

        // However long after, a publish of the same work writes nothing.
        for later in [1, 60 * 24 * 30] {
            let outcome =
                publish(&checkout, &multica, &work(), None, RanIn::Run, at(later)).unwrap();
            assert!(matches!(outcome, Outcome::Unchanged { .. }), "{outcome:?}");
            assert_eq!(
                said(&outcome),
                "The snapshot of APP-12 is unchanged; nothing was written."
            );
        }
        assert_eq!(writes(root.path()), "set coflight.snapshot\n");

        fs::create_dir_all(work_tree.join("src/billing")).unwrap();
        fs::write(work_tree.join("src/billing/charge.rs"), "fn charge() {}").unwrap();
        let outcome = publish(&checkout, &multica, &work(), None, RanIn::Run, at(2)).unwrap();
        assert_eq!(
            said(&outcome),
            "Published the snapshot of APP-12: scopes `area:billing`, `area:orders`."
        );
        let second = published(root.path());
        let billing = Scope::of_line("area:billing").unwrap().unwrap();
        assert_eq!(
            (
                second.published_at,
                second.scopes.get(&orders),
                second.scopes.get(&billing)
            ),
            (at(2), Some(&at(0)), Some(&at(2)))
        );

        fs::remove_dir_all(work_tree.join("src/orders")).unwrap();
        publish(&checkout, &multica, &work(), None, RanIn::Run, at(14)).unwrap();
        assert_eq!(published(root.path()).scopes.get(&orders), None);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        publish(&checkout, &multica, &work(), None, RanIn::Run, at(15)).unwrap();
        assert_eq!(published(root.path()).scopes.get(&orders), Some(&at(15)));
        assert_eq!(writes(root.path()), "set coflight.snapshot\n".repeat(4));

        // A Multica run's sandbox denies writes to the git configuration, so a publish makes none.
        let config = Command::new("git")
            .args(["config", "--local", "--list"])
            .current_dir(&work_tree)
            .output()
            .unwrap();
        let config = String::from_utf8(config.stdout).unwrap();
        assert!(!config.contains("coflight"), "{config}");
    }

    #[test]
    fn a_snapshot_keeps_the_sessions_that_last_published_it_across_publishes_outside_any_session() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        let publishing = |ran_in, minute| {
            publish(&checkout, &multica, &work(), None, ran_in, at(minute)).unwrap()
        };
        let sessions = || published(root.path()).sessions;

        publishing(in_claude_code(), 0);
        assert_eq!(sessions(), claude_code_session());

        // A scheduler's publish, or a commit's made outside a session, of the same work.
        assert!(matches!(
            publishing(outside(), 1),
            Outcome::Unchanged { .. }
        ));
        assert_eq!(writes(root.path()), "set coflight.snapshot\n");
        assert_eq!(sessions(), claude_code_session());

        fs::create_dir_all(work_tree.join("src/billing")).unwrap();
        fs::write(work_tree.join("src/billing/charge.rs"), "fn charge() {}").unwrap();
        assert!(matches!(
            publishing(outside(), 2),
            Outcome::Published { .. }
        ));
        assert_eq!(writes(root.path()), "set coflight.snapshot\n".repeat(2));
        assert_eq!(sessions(), claude_code_session());

        assert!(matches!(
            publishing(in_codex(), 3),
            Outcome::Published { .. }
        ));
        assert_eq!(sessions(), codex_session());

        assert!(matches!(
            publishing(RanIn::Run, 4),
            Outcome::Published { .. }
        ));
        let json = fs::read_to_string(root.path().join("meta-coflight.snapshot")).unwrap();
        assert!(!json.contains("sessions"), "{json}");
        assert_eq!(writes(root.path()), "set coflight.snapshot\n".repeat(4));
    }

    #[test]
    fn a_snapshot_tells_scopes_no_command_could_name_from_scopes_a_command_did_not_name() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, undeclared, multica) = checkout(root.path(), "version = 0\n");
        fs::write(work_tree.join("form.txt"), "form").unwrap();

        let outcome = publish(&undeclared, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        assert!(
            said(&outcome).contains(
                "no scopes, since the contract at its base commit declares no scopes command"
            ),
            "{outcome:?}"
        );
        assert_eq!(published(root.path()).scopes_from, ScopesFrom::NoCommand);
        assert!(
            fs::read_to_string(root.path().join("meta-coflight.snapshot"))
                .unwrap()
                .contains(r#""scopes_from":"no_command""#)
        );

        let root = tempfile::tempdir().unwrap();
        let (work_tree, declared, multica) =
            checkout(root.path(), "version = 0\n[scopes]\nrun = \"true\"\n");
        fs::write(work_tree.join("form.txt"), "form").unwrap();
        publish(&declared, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        let snapshot = published(root.path());
        assert_eq!(
            (snapshot.scopes.len(), snapshot.scopes_from),
            (0, ScopesFrom::Command)
        );
        assert!(
            !fs::read_to_string(root.path().join("meta-coflight.snapshot"))
                .unwrap()
                .contains("scopes_from"),
            "the common case adds nothing to the metadata"
        );
    }

    #[test]
    fn a_path_whose_name_holds_a_line_break_is_not_given_to_the_scopes_command() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        // A folder whose name ends in a line break and `src`: read one path to a line, the path
        // inside it would be taken for `src/payments/refund.rs`.
        let broken = "draft-note\nsrc/payments/refund.rs";
        fs::create_dir_all(work_tree.join("draft-note\nsrc/payments")).unwrap();
        fs::write(work_tree.join(broken), "notes").unwrap();

        let outcome = publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        assert!(
            said(&outcome).contains(
                "1 changed paths have a line break in their names, so the scopes command, which reads one path to a line, was not given them."
            ),
            "{outcome:?}"
        );
        let snapshot = published(root.path());
        let scopes: Vec<String> = snapshot.scopes.keys().map(ToString::to_string).collect();
        assert_eq!(scopes, ["area:orders"]);
    }

    #[test]
    fn a_checkout_with_nothing_to_publish_says_why_and_a_failing_scopes_command_writes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(
            root.path(),
            "version = 0\n[scopes]\nrun = \"echo broken >&2; exit 3\"\n",
        );
        let Err(PublishError::Scopes(ScopesUnread::Failed { output, .. })) =
            publish(&checkout, &multica, &work(), None, RanIn::Run, at(0))
        else {
            panic!("a failing scopes command published");
        };
        assert_eq!(output, "broken\n");
        assert_eq!(writes(root.path()), "");

        fs::write(root.path().join("status"), "done").unwrap();
        assert!(matches!(
            publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap(),
            Outcome::Nothing(Nothing::Finished { .. })
        ));
        git(
            &work_tree,
            &["switch", "--quiet", "--create", "worktree-other"],
        );
        assert!(matches!(
            publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap(),
            Outcome::Nothing(Nothing::NoIssue { .. })
        ));
        git(&work_tree, &["switch", "--quiet", "--detach"]);
        assert!(matches!(
            publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap(),
            Outcome::Nothing(Nothing::Detached)
        ));
        assert_eq!(writes(root.path()), "");
    }

    #[test]
    fn scopes_outside_the_prefixes_of_the_base_commit_write_nothing_however_the_branch_widens_them()
    {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(
            root.path(),
            &format!("{CONTRACT}prefixes = [\"area:orders\"]\n"),
        );
        fs::remove_file(root.path().join("meta-coflight.branch")).unwrap();
        fs::remove_file(root.path().join("meta-coflight.repository")).unwrap();
        git(
            &work_tree,
            &["switch", "--quiet", "--create", "plan/sign-in"],
        );
        fs::create_dir_all(work_tree.join("src/billing")).unwrap();
        fs::write(work_tree.join("src/billing/charge.rs"), "fn charge() {}").unwrap();
        fs::write(
            work_tree.join("coflight.toml"),
            format!("{CONTRACT}prefixes = [\"area:\"]\n"),
        )
        .unwrap();
        let binding = Publishing::Work {
            issue: Some("APP-12".to_owned()),
        };
        let Err(refused @ PublishError::Scopes(ScopesUnread::Outside { .. })) =
            publish(&checkout, &multica, &binding, None, RanIn::Run, at(0))
        else {
            panic!("a scope outside the prefixes was published");
        };
        assert_eq!(
            refused.to_string(),
            "the scopes command printed `area:billing`, which the contract at the base commit does not accept: a scope must begin with one of `area:orders`"
        );
        assert_eq!(writes(root.path()), "");

        fs::remove_file(work_tree.join("src/billing/charge.rs")).unwrap();
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        publish(&checkout, &multica, &binding, None, RanIn::Run, at(1)).unwrap();
        assert_eq!(
            writes(root.path()),
            "set coflight.repository\nset coflight.branch\nset coflight.snapshot\n"
        );
        assert_eq!(
            published(root.path())
                .scopes
                .keys()
                .map(Scope::as_str)
                .collect::<Vec<_>>(),
            ["area:orders"]
        );
    }

    #[test]
    fn clear_takes_its_issue_from_any_checkout_of_its_repository_and_once_it_is_finished_too() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        let snapshot = root.path().join("meta-coflight.snapshot");

        publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        fs::write(root.path().join("status"), "done").unwrap();
        assert!(matches!(
            publish(
                &checkout,
                &multica,
                &clearing(None),
                None,
                RanIn::Run,
                at(1)
            )
            .unwrap(),
            Outcome::Cleared { .. }
        ));
        assert!(!snapshot.exists());

        fs::write(root.path().join("status"), "todo").unwrap();
        publish(&checkout, &multica, &work(), None, RanIn::Run, at(2)).unwrap();
        fs::write(root.path().join("status"), "done").unwrap();
        git(&work_tree, &["switch", "--quiet", "--detach", "main"]);
        let Outcome::Cleared { key, .. } = publish(
            &checkout,
            &multica,
            &clearing(Some("APP-12")),
            None,
            RanIn::Run,
            at(3),
        )
        .unwrap() else {
            panic!("the snapshot of a finished issue named from another branch stayed");
        };
        assert_eq!(key.as_ref(), "APP-12");
        assert!(!snapshot.exists());

        fs::write(
            root.path().join("meta-coflight.repository"),
            "example.com/other",
        )
        .unwrap();
        assert!(matches!(
            publish(
                &checkout,
                &multica,
                &clearing(Some("APP-12")),
                None,
                RanIn::Run,
                at(4)
            ),
            Err(PublishError::Branch(BranchError::OtherRepository { .. }))
        ));
    }

    #[test]
    fn planned_scopes_are_declared_by_key_from_any_checkout_and_write_no_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) =
            checkout(root.path(), &format!("{CONTRACT}prefixes = [\"area:\"]\n"));
        let planning = |issue: Option<&str>, scopes: &[&str]| Publishing::Planned {
            issue: issue.map(str::to_owned),
            scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
        };
        git(&work_tree, &["switch", "--quiet", "--detach", "main"]);

        let declared = publish(
            &checkout,
            &multica,
            &planning(Some("APP-12"), &["area:orders", "area:billing"]),
            None,
            RanIn::Run,
            at(0),
        )
        .unwrap();
        assert_eq!(
            said(&declared),
            "Declared the planned scopes of APP-12: `area:billing`, `area:orders`."
        );
        let report =
            serde_json::to_value(WorktreeOutcomes::one(work_tree.clone(), Ok(declared)).report())
                .unwrap();
        assert_eq!(
            report["worktrees"][0],
            serde_json::json!({"root": work_tree.display().to_string(), "outcome": "planned",
                "issue": "APP-12", "scopes": ["area:billing", "area:orders"], "changed": true})
        );
        assert_eq!(writes(root.path()), "set coflight.planned_scopes\n");

        let again = publish(
            &checkout,
            &multica,
            &planning(Some("APP-12"), &["area:billing", "area:orders"]),
            None,
            RanIn::Run,
            at(1),
        )
        .unwrap();
        assert!(matches!(again, Outcome::Planned { ref declared, .. } if !declared.changed));
        assert!(matches!(
            publish(
                &checkout,
                &multica,
                &planning(Some("APP-12"), &["api:orders"]),
                None,
                RanIn::Run,
                at(2)
            ),
            Err(PublishError::Planned(DeclareError::Outside { .. }))
        ));
        assert_eq!(writes(root.path()), "set coflight.planned_scopes\n");

        git(&work_tree, &["switch", "--quiet", "coflight/APP-12"]);
        let removed = publish(
            &checkout,
            &multica,
            &planning(None, &[]),
            None,
            RanIn::Run,
            at(3),
        )
        .unwrap();
        assert_eq!(said(&removed), "Removed the planned scopes of APP-12.");
        assert_eq!(
            writes(root.path()),
            "set coflight.planned_scopes\ndelete coflight.planned_scopes\n"
        );
        assert!(!root.path().join("meta-coflight.snapshot").exists());

        fs::write(root.path().join("status"), "done").unwrap();
        assert!(matches!(
            publish(
                &checkout,
                &multica,
                &planning(Some("APP-12"), &["area:x"]),
                None,
                RanIn::Run,
                at(4)
            )
            .unwrap(),
            Outcome::Nothing(Nothing::Finished { .. })
        ));
    }

    #[test]
    fn a_publish_whose_own_planned_scopes_cannot_be_read_writes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let (_work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        fs::write(root.path().join("meta-coflight.planned_scopes"), "[1]").unwrap();
        assert!(matches!(
            publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)),
            Err(PublishError::PlannedUnreadable { .. })
        ));
        assert_eq!(writes(root.path()), "");
    }

    #[test]
    fn the_scopes_command_is_given_the_base_commit_the_snapshot_records() {
        let root = tempfile::tempdir().unwrap();
        let (_work_tree, checkout, multica) = checkout(
            root.path(),
            "version = 0\n[scopes]\nrun = \"echo base:$COFLIGHT_BASE_COMMIT\"\n",
        );
        publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        let snapshot = published(root.path());
        let scopes: Vec<&str> = snapshot.scopes.keys().map(Scope::as_str).collect();
        assert_eq!(scopes, [format!("base:{}", snapshot.base)]);
    }

    #[test]
    fn a_branch_used_again_after_its_issues_ended_is_published_on_none_of_them_but_by_key() {
        let root = tempfile::tempdir().unwrap();
        let (_work_tree, checkout, multica) = checkout(root.path(), "version = 0\n");
        fs::write(root.path().join("status"), "done").unwrap();
        let later = serde_json::json!({"id": "issue-15", "identifier": "APP-15", "number": 15,
        "title": "Sign-in again", "description": null, "status": "cancelled", "project_id": null,
        "metadata": {
            "coflight.branch": fs::read_to_string(root.path().join("meta-coflight.branch")).unwrap(),
            "coflight.repository": fs::read_to_string(root.path().join("meta-coflight.repository")).unwrap(),
        }});
        fs::write(root.path().join("branch-others"), format!(", {later}")).unwrap();

        let several = |publishing: &Publishing| {
            let Outcome::Nothing(Nothing::SeveralFinished { keys, .. }) =
                publish(&checkout, &multica, publishing, None, RanIn::Run, at(0)).unwrap()
            else {
                panic!("a publish chose one of the finished issues the branch records");
            };
            keys
        };
        let planning = Publishing::Planned {
            issue: None,
            scopes: vec!["api:orders".to_owned()],
        };
        for publishing in [work(), planning, clearing(None)] {
            assert_eq!(
                several(&publishing),
                [IssueKey::from("APP-12"), IssueKey::from("APP-15")]
            );
        }
        assert_eq!(writes(root.path()), "");
        assert!(matches!(
            publish(
                &checkout,
                &multica,
                &clearing(Some("APP-12")),
                None,
                RanIn::Run,
                at(0)
            )
            .unwrap(),
            Outcome::Cleared { .. }
        ));
    }

    #[test]
    fn a_publish_naming_an_issue_whose_branch_another_unfinished_issue_records_writes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let (_work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        let repository = fs::read_to_string(root.path().join("meta-coflight.repository")).unwrap();
        let other = serde_json::json!({"id": "issue-20", "identifier": "APP-20", "number": 20, "title": "Other",
            "description": null, "status": "todo", "project_id": null,
            "metadata": {"coflight.branch": "coflight/APP-12", "coflight.repository": repository}});
        fs::write(root.path().join("others"), format!(", {other}")).unwrap();
        let naming = Publishing::Work {
            issue: Some("APP-12".to_owned()),
        };
        assert!(matches!(
            publish(&checkout, &multica, &naming, None, RanIn::Run, at(0)),
            Err(PublishError::Branch(BranchError::Shared { .. }))
        ));
        assert_eq!(writes(root.path()), "");
    }

    #[test]
    fn a_publish_records_the_branch_it_is_on_for_the_issue_it_names_without_moving() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), "version = 0\n");
        fs::remove_file(root.path().join("meta-coflight.branch")).unwrap();
        fs::remove_file(root.path().join("meta-coflight.repository")).unwrap();
        git(
            &work_tree,
            &["switch", "--quiet", "--create", "plan/sign-in"],
        );
        let binding = Publishing::Work {
            issue: Some("APP-12".to_owned()),
        };
        publish(&checkout, &multica, &binding, None, RanIn::Run, at(0)).unwrap();
        assert_eq!(
            writes(root.path()),
            "set coflight.repository\nset coflight.branch\nset coflight.snapshot\n"
        );
        assert_eq!(
            fs::read_to_string(root.path().join("meta-coflight.branch")).unwrap(),
            "plan/sign-in"
        );
        assert_eq!(
            checkout.current_branch().unwrap().as_deref(),
            Some("plan/sign-in")
        );
        assert!(matches!(
            publish(&checkout, &multica, &work(), None, RanIn::Run, at(1)).unwrap(),
            Outcome::Unchanged { .. }
        ));

        git(&work_tree, &["switch", "--quiet", "--create", "plan/other"]);
        assert!(matches!(
            publish(&checkout, &multica, &binding, None, RanIn::Run, at(2)),
            Err(PublishError::IssueRecordsAnother { .. })
        ));
    }

    #[test]
    fn a_publish_expecting_a_branch_writes_nothing_while_the_checkout_is_on_another_or_none() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        let expected = Some("coflight/APP-12");
        assert!(matches!(
            publish(&checkout, &multica, &work(), expected, RanIn::Run, at(0)).unwrap(),
            Outcome::Published { .. }
        ));
        let written = writes(root.path());

        git(&work_tree, &["switch", "--quiet", "--create", "plan/other"]);
        let naming = Publishing::Work {
            issue: Some("APP-12".to_owned()),
        };
        let planning = Publishing::Planned {
            issue: Some("APP-12".to_owned()),
            scopes: vec!["area:orders".to_owned()],
        };
        for publishing in [
            work(),
            naming,
            planning,
            clearing(None),
            clearing(Some("APP-12")),
        ] {
            let outcome = publish(
                &checkout,
                &multica,
                &publishing,
                expected,
                RanIn::Run,
                at(1),
            )
            .unwrap();
            assert_eq!(
                said(&outcome),
                "Nothing to publish: HEAD is on `plan/other`, not on `coflight/APP-12`.",
                "{publishing:?}"
            );
        }
        let outcomes = WorktreeOutcomes::one(
            work_tree.clone(),
            publish(&checkout, &multica, &work(), expected, RanIn::Run, at(1)),
        );
        assert_eq!(
            reported(&outcomes, "work"),
            serde_json::json!({"outcome": "skipped", "reason": "other_branch",
                "expected": "coflight/APP-12", "current": "plan/other"})
        );

        git(&work_tree, &["switch", "--quiet", "--detach"]);
        assert!(matches!(
            publish(
                &checkout,
                &multica,
                &clearing(Some("APP-12")),
                expected,
                RanIn::Run,
                at(2)
            )
            .unwrap(),
            Outcome::Nothing(Nothing::Detached)
        ));
        assert_eq!(writes(root.path()), written);
    }

    /// What `outcome` says, its times in UTC.
    fn said(outcome: &Outcome) -> String {
        InZone {
            what: outcome,
            zone: &jiff::tz::TimeZone::UTC,
        }
        .to_string()
    }

    /// What publishing the worktree named `name` among `outcomes` did, as its sentence or, when it
    /// could not be published, why.
    fn in_worktree(outcomes: &WorktreeOutcomes, name: &str) -> String {
        let (_, outcome) = outcomes
            .0
            .iter()
            .find(|(root, _)| root.file_name() == Some(name.as_ref()))
            .unwrap();
        match outcome {
            Ok(outcome) => said(outcome),
            Err(error) => format!("refused: {error}"),
        }
    }

    /// What the publish report of `outcomes` says of the worktree named `name`, without its root.
    fn reported(outcomes: &WorktreeOutcomes, name: &str) -> serde_json::Value {
        let report = serde_json::to_value(outcomes.report()).unwrap();
        assert_eq!(report["version"], 1);
        let mut found = report["worktrees"]
            .as_array()
            .unwrap()
            .iter()
            .find(|worktree| {
                worktree["root"]
                    .as_str()
                    .unwrap()
                    .ends_with(&format!("/{name}"))
            })
            .unwrap()
            .clone();
        found.as_object_mut().unwrap().remove("root");
        found
    }

    #[test]
    fn publishing_every_worktree_reads_what_they_share_once_and_passes_over_what_it_cannot_publish()
    {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), "version = 0\n");
        let add = |name: &str, how: &[&str]| {
            let path = root.path().join(name);
            let mut args = vec!["worktree", "add", "--quiet"];
            args.extend(how);
            args.push(path.to_str().unwrap());
            git(&work_tree, &args);
            path
        };
        add("other", &["-b", "plan/other"]);
        add("detached", &["--detach"]);
        fs::remove_dir_all(add("gone", &["-b", "plan/gone"])).unwrap();
        fs::remove_file(add("broken", &["-b", "plan/broken"]).join(".git")).unwrap();
        fs::write(work_tree.join("form.txt"), "my form").unwrap();
        let calls = || fs::read_to_string(root.path().join("calls")).unwrap();
        let all = |minute| publish_all(&checkout, &multica, RanIn::Run, at(minute)).unwrap();

        let first = all(0);
        assert_eq!(first.failed(), 1, "{first:?}");
        let no_notices = serde_json::json!({"sharing": [], "done": [], "failed": []});
        assert_eq!(
            reported(&first, "work"),
            serde_json::json!({"outcome": "published", "issue": "APP-12",
                "scopes": {"from": "no_command"}, "paths_with_line_breaks": 0,
                "notices": no_notices})
        );
        assert_eq!(
            ["other", "detached", "gone"].map(|name| reported(&first, name)),
            [
                serde_json::json!({"outcome": "skipped", "reason": "no_issue", "branch": "plan/other"}),
                serde_json::json!({"outcome": "skipped", "reason": "detached"}),
                serde_json::json!({"outcome": "skipped", "reason": "gone"}),
            ]
        );
        assert_eq!(reported(&first, "broken")["outcome"], "failed");
        assert!(reported(&first, "broken")["error"].is_string());
        assert!(
            in_worktree(&first, "work").starts_with("Published the snapshot of APP-12"),
            "{first:?}"
        );
        assert!(
            in_worktree(&first, "other").contains("no issue records the branch `plan/other`"),
            "{first:?}"
        );
        assert!(
            in_worktree(&first, "detached").contains("HEAD is on no branch"),
            "{first:?}"
        );
        assert!(
            in_worktree(&first, "gone").contains("directory is gone"),
            "{first:?}"
        );
        assert!(
            in_worktree(&first, "broken").starts_with("refused: "),
            "{first:?}"
        );
        let asked = calls();
        assert!(
            asked.lines().count() == 4
                && asked.matches("issue-status list").count() == 1
                && asked.matches("coflight.repository=").count() == 1
                && asked.matches("coflight.branch=").count() == 1
                && asked.contains("plan/other"),
            "{asked}"
        );

        let second = all(1);
        assert!(
            in_worktree(&second, "work").starts_with("The snapshot of APP-12 is unchanged"),
            "{second:?}"
        );
        assert_eq!(
            reported(&second, "work"),
            serde_json::json!({"outcome": "unchanged", "issue": "APP-12",
                "paths_with_line_breaks": 0, "notices": no_notices})
        );
        let asked = calls();
        let again: Vec<&str> = asked.lines().skip(4).collect();
        assert!(
            again.len() == 3
                && again
                    .iter()
                    .filter(|call| call.contains("plan/other"))
                    .count()
                    == 1,
            "{asked}"
        );
    }

    /// Lists APP-20 among the unfinished issues recording the repository, with a snapshot that
    /// holds and names `scopes` when there are any.
    fn other_issue(root: &Path, scopes: Option<&str>) {
        other_issue_under(root, scopes, None);
    }

    /// Lists APP-20 as [`other_issue`] does, as a sub-issue of `parent` when one is given.
    fn other_issue_under(root: &Path, scopes: Option<&str>, parent: Option<&str>) {
        let metadata = scopes.map_or_else(
            || serde_json::json!({}),
            |scopes| {
                let snapshot = serde_json::json!({
                    "published_at": "2026-12-04T09:00:00Z", "base": "b".repeat(40),
                    "scopes": {scopes: "2026-12-04T09:00:00Z"},
                });
                serde_json::json!({"coflight.snapshot": snapshot.to_string()})
            },
        );
        let issue = serde_json::json!({"id": "issue-20", "identifier": "APP-20", "number": 20, "title": "Orders",
            "description": null, "status": "todo", "project_id": null, "parent_issue_id": parent, "metadata": metadata});
        fs::write(root.join("others"), format!(", {issue}")).unwrap();
    }

    #[test]
    fn a_publish_writes_whom_it_sets_out_to_tell_before_it_posts_so_a_lost_notice_is_looked_for() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        other_issue(root.path(), Some("area:orders"));
        fs::write(root.path().join("refuse-post"), "").unwrap();

        let failed = publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        assert!(matches!(failed, Outcome::Published { .. }));
        assert_eq!(failed.failed_notices().len(), 1);
        assert_eq!(writes(root.path()), "set coflight.snapshot\n");
        let intent = published(root.path());
        assert_eq!(
            (
                intent.telling.get("issue-20").map(String::as_str),
                intent.told.len()
            ),
            (Some("APP-20"), 0)
        );

        fs::remove_file(root.path().join("refuse-post")).unwrap();
        let told = publish(&checkout, &multica, &work(), None, RanIn::Run, at(1)).unwrap();
        assert!(
            said(&told).contains("\nTold APP-20 on its issue"),
            "{told:?}"
        );
        let recorded = published(root.path());
        assert!(recorded.telling.is_empty());
        assert_eq!(recorded.told["issue-20"].comment, "c-1");
        let calls = fs::read_to_string(root.path().join("calls")).unwrap();
        let first_write = calls
            .find("issue metadata set issue-9 --key coflight.snapshot")
            .unwrap();
        let first_post = calls.find("issue comment add issue-20 ").unwrap();
        assert!(first_write < first_post, "{calls}");
    }

    #[test]
    fn a_finished_issue_s_snapshot_however_old_is_compared_with_nothing() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        // APP-20 finished without clearing the snapshot it published long before.
        let snapshot = serde_json::json!({"published_at": "2026-01-01T09:00:00Z",
            "base": "b".repeat(40), "scopes": {"area:orders": "2026-01-01T09:00:00Z"}});
        let finished = serde_json::json!({"id": "issue-20", "identifier": "APP-20", "number": 20,
            "title": "Orders", "description": null, "status": "done", "project_id": null,
            "metadata": {"coflight.snapshot": snapshot.to_string()}});
        fs::write(root.path().join("done-others"), format!(", {finished}")).unwrap();

        let outcome = publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        assert_eq!(
            said(&outcome),
            "Published the snapshot of APP-12: scopes `area:orders`."
        );
        assert!(published(root.path()).told.is_empty());
        assert!(!root.path().join("posted-1").exists());
    }

    #[test]
    fn a_sub_issue_sharing_its_parent_s_scopes_is_not_told_of_them() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        other_issue_under(root.path(), Some("area:orders"), Some("issue-9"));

        let outcome = publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        assert!(!said(&outcome).contains("APP-20"), "{outcome:?}");
        assert!(published(root.path()).told.is_empty());
    }

    #[test]
    fn a_worktree_that_failed_is_reported_with_its_error() {
        let work_tree = PathBuf::from("/work/app");
        let failed = WorktreeOutcomes::one(
            work_tree.clone(),
            Err(PublishError::Scopes(ScopesUnread::Invalid(
                "what is not UTF-8".to_owned(),
            ))),
        );
        assert_eq!(
            serde_json::to_value(failed.report()).unwrap()["worktrees"][0],
            serde_json::json!({"root": work_tree.display().to_string(), "outcome": "failed",
                "error": "the scopes command printed what is not UTF-8"})
        );
    }

    #[test]
    fn a_publish_tells_the_issues_sharing_its_scopes_and_clear_withdraws_what_it_told_first() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, multica) = checkout(root.path(), CONTRACT);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        let other = |scopes| other_issue(root.path(), scopes);
        let told = || published(root.path()).told;

        other(Some("area:orders"));
        let outcome = publish(&checkout, &multica, &work(), None, RanIn::Run, at(0)).unwrap();
        assert!(
            said(&outcome)
                .contains("\nTold APP-20 on its issue of the scopes it shares with this one."),
            "{outcome:?}"
        );
        let report =
            serde_json::to_value(WorktreeOutcomes::one(work_tree.clone(), Ok(outcome)).report())
                .unwrap();
        assert_eq!(
            report["worktrees"][0]["notices"],
            serde_json::json!({
                "sharing": [{"issue": "APP-20", "scopes": [{"scope": "area:orders",
                    "here": "2026-12-04T10:00:00Z", "here_kind": "changed",
                    "there": "2026-12-04T09:00:00Z", "there_kind": "changed"}]}],
                "done": [{"issue": "APP-20", "act": "told"}],
                "failed": []
            })
        );
        assert!(
            fs::read_to_string(root.path().join("calls"))
                .unwrap()
                .contains("issue comment add issue-20 ")
        );
        assert_eq!(told()["issue-20"].comment, "c-1");
        let notice = fs::read_to_string(root.path().join("posted-1")).unwrap();
        let shows = |content: &str, resolved: bool| {
            fs::write(
                root.path().join("timeline-issue-20.json"),
                serde_json::json!([{"type": "comment", "id": "c-1", "actor_type": "member", "actor_id": "u1",
                    "created_at": "2026-12-04T10:00:00Z", "updated_at": "2026-12-04T10:00:00Z",
                    "content": content, "revision": 1,
                    "resolved_at": resolved.then_some("2026-12-04T10:30:00Z")}])
                .to_string(),
            )
            .unwrap();
        };
        shows(&notice, false);
        assert!(matches!(
            publish(&checkout, &multica, &work(), None, RanIn::Run, at(1)).unwrap(),
            Outcome::Unchanged { .. }
        ));

        other(None);
        assert!(matches!(
            publish(&checkout, &multica, &work(), None, RanIn::Run, at(2)).unwrap(),
            Outcome::Published { .. }
        ));
        assert!(root.path().join("resolved-c-1").exists());
        assert!(
            told().is_empty(),
            "the snapshot kept a withdrawn notice as live"
        );
        let withdrawn = fs::read_to_string(root.path().join("edited-c-1")).unwrap();
        assert!(withdrawn.contains("state=withdrawn"), "{withdrawn}");
        shows(&withdrawn, true);

        other(Some("area:orders"));
        publish(&checkout, &multica, &work(), None, RanIn::Run, at(3)).unwrap();
        assert_eq!(told()["issue-20"].comment, "c-1");
        let reopened = !root.path().join("resolved-c-1").exists();
        assert!(reopened && !root.path().join("posted-2").exists());
        let renewed = fs::read_to_string(root.path().join("edited-c-1")).unwrap();
        assert!(renewed.contains("state=live"), "{renewed}");
        shows(&renewed, false);
        fs::write(root.path().join("refuse-resolve"), "").unwrap();
        assert!(matches!(
            publish(
                &checkout,
                &multica,
                &clearing(None),
                None,
                RanIn::Run,
                at(4)
            ),
            Err(PublishError::Withdrawing { .. })
        ));
        assert_eq!(told()["issue-20"].comment, "c-1");

        fs::remove_file(root.path().join("refuse-resolve")).unwrap();
        assert!(matches!(
            publish(
                &checkout,
                &multica,
                &clearing(None),
                None,
                RanIn::Run,
                at(5)
            )
            .unwrap(),
            Outcome::Cleared { .. }
        ));
        assert!(root.path().join("resolved-c-1").exists());
        assert!(!root.path().join("meta-coflight.snapshot").exists());
    }
}
