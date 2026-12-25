//! `coflight branches`: brings the issue each branch records to where the work on the branch stands,
//! as the command the repository's contract declares reads it from git, by the work verbs' rules,
//! without a checkout of the branch. The repository says what is true; the run keeps the board to
//! it, writes only what changed, and says so on the issue when it moves back a status someone moved
//! by hand. A branch the repository cannot tell about is left as it is, unless it told about it
//! before and neither the checkout nor the remote holds it now: then its issue records so, for a
//! person to decide whether the work goes on elsewhere or is over, and the record goes once the
//! branch is held or told about again. A
//! branch it says landed is taken as landed, as the roadmap's done is: asking whether the base
//! branch holds it would refuse a repository that lands through another branch.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::fs::{File, OpenOptions};
use std::io;
use std::process::Command;
use std::time::Duration;

use coflight_contract::{
    BranchFact, BranchFacts, BranchFactsError, BranchesCommand, ContractError, RepoContract,
};
use coflight_multica::{Issue, IssueKey, MetadataValue, Multica, MulticaError, Project, StatusKey};
use coflight_process::{Captured, output_within};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::agent_cli::RanIn;
use crate::base_branch::{self, BaseBranch, BaseBranchError, ProjectError};
use crate::git::{Git, GitError};
use crate::gone_branch::{GoneBranchError, GoneBranches};
use crate::issue_branch;
use crate::issue_comment;
use crate::output;
use crate::publish::{PublishError, Reads};
use crate::sha256;
use crate::timeout::Failed;
use crate::work::{self, Call, Change, Start, Told, Verb, WorkError};
use coflight_contract::CommitSha;

/// The metadata key an issue records under what a run last brought it to.
const BROUGHT_KEY: &str = "coflight.branch_state";

/// The metadata key an issue records under that its branch was found absent ([`Absent`]).
const ABSENT_KEY: &str = "coflight.branch_absent";

/// That a run found the branch an issue records held neither by the checkout it ran in, as a local
/// or fetched branch, nor by the remote, while the repository could not tell where its work stands.
/// Only a person can tell whether the work goes on elsewhere or is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Absent {
    pub(crate) branch: String,
    /// When a run first found so.
    pub(crate) since: Timestamp,
}

impl Absent {
    /// What `issue` records of its branch being absent, while it records that branch still.
    pub(crate) fn of(issue: &Issue) -> Option<Self> {
        let Some(MetadataValue::String(json)) = issue.metadata.get(ABSENT_KEY) else {
            return None;
        };
        let absent: Self = serde_json::from_str(json).ok()?;
        (issue_branch::recorded(issue).ok().flatten() == Some(absent.branch.as_str()))
            .then_some(absent)
    }
}

/// What a run is asked.
#[derive(Debug, Clone, Default)]
pub(crate) struct Asked {
    /// The project whose base branch the contract is read at, by title or id; else the one project
    /// that lists the repository.
    pub(crate) project: Option<String>,
    /// Read the branches and the board, say what would be written, and write nothing.
    pub(crate) dry_run: bool,
}

/// Why a run wrote nothing.
#[derive(Debug, thiserror::Error)]
pub(crate) enum BranchesError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error(transparent)]
    BaseBranch(#[from] BaseBranchError),
    #[error(transparent)]
    Project(#[from] ProjectError),
    #[error(transparent)]
    Publish(#[from] PublishError),
    #[error(transparent)]
    GoneBranch(#[from] GoneBranchError),
    #[error("cannot hold {}: {cause}", path.display())]
    Hold {
        path: std::path::PathBuf,
        cause: io::Error,
    },
    #[error("the base branch `{branch}` has no `{file}` at {head}, so it declares no branches command", file = RepoContract::FILE)]
    NoContract { branch: String, head: CommitSha },
    #[error("`{file}` on the base branch `{branch}` at {head} cannot be read: {cause}", file = RepoContract::FILE)]
    Contract {
        branch: String,
        head: CommitSha,
        cause: ContractError,
    },
    #[error(
        "`{file}` on the base branch `{branch}` at {head} declares no `[branches]` command",
        file = RepoContract::FILE
    )]
    NoCommand { branch: String, head: CommitSha },
    #[error("the branches command could not be started: {0}")]
    Spawn(io::Error),
    #[error("the branches command {failed}; nothing was written. Its output:\n{output}")]
    Failed { failed: Failed, output: String },
    #[error(
        "the branches command printed what is not `{file}`; nothing was written:\n{cause}",
        file = BranchFacts::schema_file()
    )]
    Unreadable { cause: BranchFactsError },
    #[error("the branches command left branches it was given unanswered; nothing was written:\n{}", .0.join("\n"))]
    Unanswered(Vec<String>),
}

/// What a run did, or would do, to each branch's issue.
#[derive(Debug)]
pub(crate) enum Kept {
    /// What a dry run would write.
    Planned(Vec<(String, Step)>),
    /// What a run wrote.
    Written(Vec<(String, Did)>),
}

/// What a branch's issue asks for, as read before anything is written.
#[derive(Debug)]
pub(crate) enum Step {
    Bring(Box<Bringing>),
    /// The repository cannot tell: nothing is written, but what the issue records of its branch
    /// being absent.
    Unknown(Box<Unknowing>),
    /// No unfinished issue of the repository records the branch: a run creates none.
    Untracked,
    Failed(String),
}

/// An issue a run brings to what `call` asks, `state` as the repository named it, which moves its
/// status as `change` says. `before` is what the run last brought it to; when that was the same state
/// and the status moves, someone moved it by hand and the run says it moves it back.
#[derive(Debug)]
pub(crate) struct Bringing {
    issue: Issue,
    call: Call,
    state: &'static str,
    change: Change,
    before: Option<Brought>,
}

/// An issue whose branch the repository cannot tell about, with what holds the branch.
#[derive(Debug)]
pub(crate) struct Unknowing {
    issue: Issue,
    holding: Holding,
}

/// What holds a branch the repository cannot tell about.
#[derive(Debug)]
enum Holding {
    /// The checkout or the remote: the work may go on there, and nothing is for a person yet.
    Held,
    /// Not known: the repository never told where the work on it stood, so it may be in a checkout
    /// that does not answer for the repository, before its first push.
    NeverTold,
    /// Neither; `since` is when a run first found so, if the issue records it.
    Neither { since: Option<Timestamp> },
    /// Not the checkout, and the remote could not be asked, for the reason given.
    Unasked(String),
}

/// What a run did to a branch's issue.
#[derive(Debug)]
pub(crate) enum Did {
    Brought {
        worked: Box<work::Worked>,
        /// The status someone had moved the issue to by hand, which the run moved it back from.
        moved_back: Option<StatusKey>,
        /// Whether the run withdrew the record that the branch was absent.
        found: bool,
    },
    Unknown(Box<Unknowing>),
    Untracked,
    Failed(String),
}

impl Did {
    /// The issue the run recorded as having lost its branch, when no run had before.
    fn newly_absent(&self) -> Option<&Issue> {
        match self {
            Self::Unknown(unknowing)
                if matches!(unknowing.holding, Holding::Neither { since: None }) =>
            {
                Some(&unknowing.issue)
            }
            _ => None,
        }
    }
}

/// What a run last brought an issue to, kept on it so the next run tells its own moves from
/// someone else's and leaves a comment it left once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Brought {
    state: String,
    /// The idempotency key of the comment it left, if it left one.
    comment: Option<String>,
    at: Timestamp,
}

impl Bringing {
    /// Whether the run moves back a status someone moved by hand.
    fn moves_back(&self) -> bool {
        matches!(self.change, Change::Moved { .. })
            && self
                .before
                .as_ref()
                .is_some_and(|before| before.state == self.state)
    }
}

/// Brings the issue each branch of the checkout `git`'s repository records to where its work stands,
/// as the repository's branches command says, as `asked`, at `now`, from where `ran_in` says.
pub(crate) fn run(
    git: &Git,
    multica: &Multica,
    asked: &Asked,
    ran_in: RanIn,
    now: Timestamp,
) -> Result<Kept, BranchesError> {
    let _held = hold(git)?;
    let mut reads = Reads::new(multica, git, ran_in)?;
    let project = match &asked.project {
        Some(name) => Project::named(&multica.projects()?, name)?,
        None => base_branch::sole_project(multica, reads.repository())?,
    };
    let base_branch = BaseBranch::of_project(multica, git, Some(&project.id))?;
    let branch = base_branch.name();
    git.fetch_branches(&[branch])?;
    let head = git.fetched_head(branch)?;
    let contract = match git.file_at(&head, RepoContract::FILE)? {
        None => {
            return Err(BranchesError::NoContract {
                branch: branch.to_owned(),
                head,
            });
        }
        Some(text) => RepoContract::parse(&text).map_err(|cause| BranchesError::Contract {
            branch: branch.to_owned(),
            head: head.clone(),
            cause,
        })?,
    };
    let Some(command) = &contract.branches else {
        return Err(BranchesError::NoCommand {
            branch: branch.to_owned(),
            head,
        });
    };
    let tracked = tracked(reads.recording());
    let facts = listed(git, command, branch, &head, tracked.keys())?;
    let answered: Vec<&str> = facts.branches.iter().map(BranchFact::branch).collect();
    let unanswered: Vec<String> = tracked
        .keys()
        .filter(|tracked| !answered.contains(&tracked.as_str()))
        .map(|tracked| format!("`{tracked}` was given but is not answered"))
        .collect();
    if !unanswered.is_empty() {
        return Err(BranchesError::Unanswered(unanswered));
    }
    let remote = RemoteBranches::new(git);
    let steps: Vec<(String, Step)> = facts
        .branches
        .into_iter()
        .map(|fact| {
            let branch = fact.branch().to_owned();
            let step = step(
                git,
                &remote,
                multica,
                &reads,
                fact,
                tracked.get(&branch).map(Vec::as_slice),
            )
            .unwrap_or_else(|error| Step::Failed(error.to_string()));
            (branch, step)
        })
        .collect();
    if asked.dry_run {
        return Ok(Kept::Planned(steps));
    }
    let gone = GoneBranches::of(git)?;
    gone.retain(|id| {
        let mut unfinished = tracked.values().flatten();
        unfinished.any(|issue| issue.id == *id && Absent::of(issue).is_some())
    })?;
    Ok(Kept::Written(
        steps
            .into_iter()
            .map(|(branch, step)| {
                let did = apply(multica, &mut reads, &branch, step, now)
                    .map_err(|error| error.to_string())
                    .and_then(|did| match did.newly_absent() {
                        Some(issue) => gone.keep(issue).map(|()| did).map_err(|e| e.to_string()),
                        None => Ok(did),
                    })
                    .unwrap_or_else(Did::Failed);
                (branch, did)
            })
            .collect(),
    ))
}

/// Holds the checkout `git` for one run, waiting while another run holds it, as a publish or work
/// call waits for its worktree: the other run may have read the branches before the change this
/// one was called for.
fn hold(git: &Git) -> Result<File, BranchesError> {
    let dir = git.common_dir()?.join("coflight");
    let path = dir.join("branches.lock");
    let held = |cause| BranchesError::Hold {
        path: path.clone(),
        cause,
    };
    std::fs::create_dir_all(&dir).map_err(held)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(held)?;
    file.lock().map_err(held)?;
    Ok(file)
}

/// The unfinished issues among `recording` by the branches they record.
fn tracked(recording: &[Issue]) -> BTreeMap<String, Vec<Issue>> {
    let mut tracked: BTreeMap<String, Vec<Issue>> = BTreeMap::new();
    for issue in recording {
        if let Ok(Some(branch)) = issue_branch::recorded(issue) {
            tracked
                .entry(branch.to_owned())
                .or_default()
                .push(issue.clone());
        }
    }
    tracked
}

/// What `command` prints, given the `tracked` branches, for the base branch `branch` at `head`.
fn listed<'a>(
    git: &Git,
    command: &BranchesCommand,
    branch: &str,
    head: &CommitSha,
    tracked: impl Iterator<Item = &'a String>,
) -> Result<BranchFacts, BranchesError> {
    let mut run = Command::new("sh");
    run.arg("-c")
        .arg(command.run.as_ref())
        .current_dir(git.root())
        .env(RepoContract::BASE_BRANCH_VARIABLE, branch)
        .env(RepoContract::BASE_BRANCH_HEAD_VARIABLE, head.to_string());
    let input = tracked.fold(String::new(), |mut input, branch| {
        input.push_str(branch);
        input.push('\n');
        input
    });
    let limit =
        Duration::try_from(command.timeout.duration()).expect("a timeout is a positive duration");
    match output_within(&mut run, Some(input.as_bytes()), limit).map_err(BranchesError::Spawn)? {
        Captured::TimedOut => Err(BranchesError::Failed {
            failed: Failed::TimedOut(command.timeout),
            output: String::new(),
        }),
        Captured::Exited(printed) if printed.status.success() => {
            BranchFacts::parse(&String::from_utf8_lossy(&printed.stdout))
                .map_err(|cause| BranchesError::Unreadable { cause })
        }
        Captured::Exited(printed) => {
            let mut written = printed.stdout;
            written.extend(printed.stderr);
            Err(BranchesError::Failed {
                failed: Failed::Exited(printed.status),
                output: output::tail(&written),
            })
        }
    }
}

/// What `fact` asks of `issues`, the unfinished issues that record its branch, which the checkout
/// `git` or its `remote` may hold.
fn step(
    git: &Git,
    remote: &RemoteBranches<'_>,
    multica: &Multica,
    reads: &Reads<'_>,
    fact: BranchFact,
    issues: Option<&[Issue]>,
) -> Result<Step, WorkError> {
    let issue = match issues {
        None | Some([]) => return Ok(Step::Untracked),
        Some([issue]) => issue,
        Some(several) => {
            let keys: Vec<&str> = several.iter().map(|issue| issue.key.as_ref()).collect();
            return Ok(Step::Failed(format!(
                "several unfinished issues record it ({}); cancel all but one",
                keys.join(", ")
            )));
        }
    };
    let branch = fact.branch().to_owned();
    let Some((call, state)) = called(fact) else {
        return Ok(Step::Unknown(Box::new(Unknowing {
            holding: holding(git, remote, issue, &branch)?,
            issue: issue.clone(),
        })));
    };
    let change = work::planned_change(multica, reads.catalog(), issue, &call.verb)?;
    Ok(Step::Bring(Box::new(Bringing {
        issue: issue.clone(),
        call,
        state,
        change,
        before: brought_before(issue),
    })))
}

/// The call of the work verb `fact` stands for, with the state's name, or `None` for `unknown`.
fn called(fact: BranchFact) -> Option<(Call, &'static str)> {
    let call = |verb, message, commit| Call {
        verb,
        expected_branch: None,
        message,
        commit,
    };
    Some(match fact {
        BranchFact::Working {
            message, commit, ..
        } => (
            call(Verb::Start(Start::default()), message, commit),
            "working",
        ),
        BranchFact::Review {
            round,
            pull_request,
            message,
            commit,
            ..
        } => (
            call(
                Verb::Review {
                    round,
                    pull_request,
                },
                message,
                commit,
            ),
            "review",
        ),
        BranchFact::Waiting {
            message,
            on,
            commit,
            ..
        } => (
            call(
                Verb::Wait {
                    on: on.iter().map(|key| IssueKey::from(key.as_str())).collect(),
                },
                Some(message),
                commit,
            ),
            "waiting",
        ),
        BranchFact::Landed {
            pull_request,
            message,
            commit,
            ..
        } => (call(Verb::Land { pull_request }, message, commit), "landed"),
        BranchFact::Dropped {
            message, commit, ..
        } => (call(Verb::Drop, message, commit), "dropped"),
        BranchFact::Unknown { .. } => return None,
    })
}

/// What holds `branch`, which `issue` records: the checkout `git`, as a local or fetched branch, or
/// else its remote, whose branches `remote` asks for once a run. A branch the repository never told
/// about is not judged: its work may be in another checkout before its first push.
fn holding(
    git: &Git,
    remote: &RemoteBranches<'_>,
    issue: &Issue,
    branch: &str,
) -> Result<Holding, GitError> {
    if git.has_local_branch(branch)? || git.has_fetched_branch(branch)? {
        return Ok(Holding::Held);
    }
    if brought_before(issue).is_none() {
        return Ok(Holding::NeverTold);
    }
    Ok(match remote.get() {
        Ok(branches) if branches.contains(branch) => Holding::Held,
        Ok(_) => Holding::Neither {
            since: Absent::of(issue).map(|absent| absent.since),
        },
        Err(error) => Holding::Unasked(error.clone()),
    })
}

/// The branches the remote of the checkout has, asked once a run, when a branch needs them, or why
/// they could not be.
struct RemoteBranches<'a> {
    git: &'a Git,
    asked: OnceCell<Result<BTreeSet<String>, String>>,
}

impl<'a> RemoteBranches<'a> {
    fn new(git: &'a Git) -> Self {
        Self {
            git,
            asked: OnceCell::new(),
        }
    }

    fn get(&self) -> &Result<BTreeSet<String>, String> {
        self.asked.get_or_init(|| {
            self.git
                .remote_branches()
                .map_err(|error| error.to_string())
        })
    }
}

/// What a run last brought `issue` to, if it records it in a form this run reads.
fn brought_before(issue: &Issue) -> Option<Brought> {
    match issue.metadata.get(BROUGHT_KEY) {
        Some(MetadataValue::String(json)) => serde_json::from_str(json).ok(),
        _ => None,
    }
}

/// Writes what `step` asks of the issue of `branch`, at `now`.
fn apply(
    multica: &Multica,
    reads: &mut Reads<'_>,
    branch: &str,
    step: Step,
    now: Timestamp,
) -> Result<Did, WorkError> {
    let bringing = match step {
        Step::Bring(bringing) => bringing,
        Step::Unknown(unknowing) => return record_absence(multica, branch, unknowing, now),
        Step::Untracked => return Ok(Did::Untracked),
        Step::Failed(error) => return Ok(Did::Failed(error)),
    };
    let moving_back = bringing.moves_back();
    let Bringing {
        issue,
        call,
        state,
        change,
        before,
    } = *bringing;
    let moved_back = if moving_back
        && let Some(before) = &before
        && let Some(wanted) = call.verb.wanted()
    {
        multica.comment_once(
            &issue.id,
            None,
            &moved_back_note(&issue.status, &wanted, state, reads.ran_in()),
            &moved_back_key(&issue, before),
        )?;
        Some(issue.status.clone())
    } else {
        None
    };
    let id = issue.id.clone();
    let found = issue.metadata.contains_key(ABSENT_KEY);
    let told = match (
        &moved_back,
        before.as_ref().and_then(|before| before.comment.as_deref()),
    ) {
        (Some(_), _) => Told::TheMove,
        (None, Some(key)) => Told::LastBrought(key),
        (None, None) => Told::Nothing,
    };
    let worked = work::on_issue(multica, reads, &call, issue, branch, &told)?;
    // A call with nothing to say leaves no comment, and the one left for this state before stays the
    // last one left.
    let comment = worked.comment.clone().or_else(|| {
        before
            .as_ref()
            .filter(|before| before.state == state)
            .and_then(|before| before.comment.clone())
    });
    let now_brought = Brought {
        state: state.to_owned(),
        comment,
        at: now,
    };
    let moved = matches!(change, Change::Moved { .. });
    let same = before.as_ref().is_some_and(|before| {
        before.state == now_brought.state && before.comment == now_brought.comment
    });
    if !matches!(worked.change, Change::Left { .. }) && (moved || !same) {
        let json = serde_json::to_string(&now_brought).expect("what a run brought is plain data");
        multica.set_metadata(&id, BROUGHT_KEY, &json)?;
    }
    if found {
        multica.delete_metadata(&id, ABSENT_KEY)?;
    }
    Ok(Did::Brought {
        worked: Box::new(worked),
        moved_back,
        found,
    })
}

/// Writes what the issue of `branch`, which the repository cannot tell about, records of the branch
/// being absent, at `now`: that it is, the first time neither the checkout nor the remote holds it,
/// and no more once one does.
fn record_absence(
    multica: &Multica,
    branch: &str,
    unknowing: Box<Unknowing>,
    now: Timestamp,
) -> Result<Did, WorkError> {
    let Unknowing { issue, holding } = unknowing.as_ref();
    match holding {
        Holding::Held | Holding::NeverTold if issue.metadata.contains_key(ABSENT_KEY) => {
            multica.delete_metadata(&issue.id, ABSENT_KEY)?;
        }
        Holding::Neither { since: None } => {
            let absent = Absent {
                branch: branch.to_owned(),
                since: now,
            };
            let json = serde_json::to_string(&absent).expect("an absence is plain data");
            multica.set_metadata(&issue.id, ABSENT_KEY, &json)?;
        }
        Holding::Held
        | Holding::NeverTold
        | Holding::Neither { since: Some(_) }
        | Holding::Unasked(_) => {}
    }
    Ok(Did::Unknown(unknowing))
}

/// The comment on an issue someone moved to `from` by hand, which a run moves back to `to` because
/// the repository answered `state` for its branch, from where `ran_in` says. It reports work, so
/// sessions reading new comments pass over it.
fn moved_back_note(from: &StatusKey, to: &StatusKey, state: &str, ran_in: &RanIn) -> String {
    let mut note = issue_comment::opening("git의 사실대로 status를 되돌렸습니다.", &[]);
    let _ = write!(
        note,
        "보드에서 `{from}`로 옮긴 이슈를, repository가 이 branch를 `{state}`로 답해 `{to}`로 다시 옮깁니다. 다르게 두려면 git의 사실을 바꿔 주세요.\n\n"
    );
    if let Some(fact) = ran_in.fact() {
        let _ = write!(note, "- {fact}\n\n");
    }
    note.push_str(&work::marker(Some(to), ran_in));
    note
}

/// The idempotency key of the note on `issue` that moves it back from where someone moved it after
/// the run brought it to `before`: one note for each such move.
fn moved_back_key(issue: &Issue, before: &Brought) -> String {
    let material = format!(
        "{}\n{}\n{}\n{}",
        issue.id.as_ref(),
        before.state,
        issue.status,
        before.at
    );
    format!("coflight-branches-{}", sha256::hex(material.as_bytes()))
}

impl Kept {
    /// How many branches' issues could not be brought, or would not be.
    pub(crate) fn failed(&self) -> usize {
        match self {
            Self::Planned(steps) => steps
                .iter()
                .filter(|(_, step)| matches!(step, Step::Failed(_)))
                .count(),
            Self::Written(did) => did
                .iter()
                .filter(|(_, did)| matches!(did, Did::Failed(_)))
                .count(),
        }
    }
}

/// As `coflight branches` prints it: one line for each branch it was answered about.
impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            _ if self.is_empty() => {
                writeln!(
                    f,
                    "No unfinished issue of this repository records a branch."
                )
            }
            Self::Planned(steps) => {
                writeln!(f, "Nothing was written (--dry-run):")?;
                steps
                    .iter()
                    .try_for_each(|(branch, step)| writeln!(f, "`{branch}`: {}", Planning(step)))
            }
            Self::Written(did) => did
                .iter()
                .try_for_each(|(branch, did)| writeln!(f, "`{branch}`: {did}")),
        }
    }
}

impl Kept {
    fn is_empty(&self) -> bool {
        match self {
            Self::Planned(steps) => steps.is_empty(),
            Self::Written(did) => did.is_empty(),
        }
    }
}

/// A step as a dry run says it.
struct Planning<'a>(&'a Step);

impl fmt::Display for Planning<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let step = self.0;
        match step {
            Step::Bring(bringing) => {
                let Bringing { issue, change, .. } = bringing.as_ref();
                let key = &issue.key;
                match change {
                    Change::Moved { from } => write!(
                        f,
                        "would move {key} from `{from}` to `{}`",
                        step_wanted(step).map_or_else(String::new, |wanted| wanted.to_string())
                    )?,
                    Change::Created | Change::Unchanged => {
                        write!(f, "{key} stays in `{}`", issue.status)?;
                    }
                    Change::Left { left, .. } => f.write_str(left.told(key).trim_start())?,
                }
                if bringing.moves_back() {
                    f.write_str(", back from where someone moved it, saying so on the issue")?;
                }
                if !matches!(change, Change::Left { .. }) {
                    f.write_str(".")?;
                }
                if issue.metadata.contains_key(ABSENT_KEY) {
                    f.write_str(" Would withdraw its record that its branch was absent.")?;
                }
                Ok(())
            }
            Step::Unknown(unknowing) => unknowing.tell(f, false),
            Step::Untracked => f.write_str(
                "no unfinished issue of this repository records it; nothing would be written.",
            ),
            Step::Failed(error) => write!(f, "failed: {error}"),
        }
    }
}

impl Unknowing {
    /// What a run does about the issue, as it says once `done`, or as a dry run says it would.
    fn tell(&self, f: &mut fmt::Formatter<'_>, done: bool) -> fmt::Result {
        let key = &self.issue.key;
        let nothing = if done {
            "nothing was written"
        } else {
            "nothing would be written"
        };
        match &self.holding {
            Holding::Held | Holding::NeverTold if self.issue.metadata.contains_key(ABSENT_KEY) => {
                write!(
                    f,
                    "the repository cannot tell, and the branch is held again: {} {key}'s record that it was absent.",
                    if done { "withdrew" } else { "would withdraw" }
                )
            }
            Holding::Held | Holding::NeverTold => {
                write!(f, "the repository cannot tell; {nothing}.")
            }
            Holding::Neither { since: Some(since) } => write!(
                f,
                "the repository cannot tell, and {key} records that neither this checkout nor the remote has held the branch since {since}; {nothing}."
            ),
            Holding::Neither { since: None } => write!(
                f,
                "the repository cannot tell, and neither this checkout nor the remote holds the branch: {} so on {key} for a person to decide.",
                if done { "recorded" } else { "would record" }
            ),
            Holding::Unasked(reason) => write!(
                f,
                "the repository cannot tell, and this checkout holds no such branch, but the remote could not be asked ({reason}); {nothing}."
            ),
        }
    }
}

/// The status `step` would bring its issue to.
fn step_wanted(step: &Step) -> Option<StatusKey> {
    match step {
        Step::Bring(bringing) => bringing.call.verb.wanted(),
        Step::Unknown(_) | Step::Untracked | Step::Failed(_) => None,
    }
}

impl fmt::Display for Did {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Brought {
                worked,
                moved_back,
                found,
            } => {
                if let Some(from) = moved_back {
                    write!(f, "{} had been moved to `{from}` by hand; ", worked.key)?;
                }
                write!(f, "{worked}")?;
                if *found {
                    f.write_str(" Withdrew its record that its branch was absent.")?;
                }
                Ok(())
            }
            Self::Unknown(unknowing) => unknowing.tell(f, true),
            Self::Untracked => f.write_str(
                "no unfinished issue of this repository records it; nothing was written.",
            ),
            Self::Failed(error) => write!(f, "failed: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use jiff::SignedDuration;
    use serde_json::json;

    use super::*;
    use crate::agent_cli::tests::CLAUDE_ID;
    use crate::new_comments::hook::tests::{context_of, prompted_in};
    use crate::work::tests::{BRANCH, Board, git, now};

    /// Declares on the remote's `main` a branches command that keeps the branches it is given in
    /// `given` and prints `facts`, which each test writes.
    fn declared(board: &Board) {
        let root = board.root.path().display();
        let contract = format!(
            "version = 0\n\n[branches]\nrun = \"cat > '{root}/given'; cat '{root}/facts'\"\n"
        );
        git(&board.work, &["switch", "--quiet", "main"]);
        fs::write(board.work.join(RepoContract::FILE), contract).unwrap();
        git(&board.work, &["add", "--all"]);
        git(
            &board.work,
            &[
                "-c",
                "user.name=Someone",
                "-c",
                "user.email=someone@example.com",
                "commit",
                "--quiet",
                "--message",
                "branches",
            ],
        );
        git(&board.work, &["push", "--quiet", "origin", "main"]);
        git(&board.work, &["switch", "--quiet", BRANCH]);
    }

    /// Has the branches command print `facts`, in the format's version.
    fn facts(board: &Board, facts: &serde_json::Value) {
        let printed = json!({"version": BranchFacts::VERSION, "branches": facts});
        fs::write(board.root.path().join("facts"), printed.to_string()).unwrap();
    }

    /// A run, `minutes` after the tests' time.
    fn kept(board: &Board, dry_run: bool, minutes: i64) -> Result<Kept, BranchesError> {
        let asked = Asked {
            project: None,
            dry_run,
        };
        let at = now()
            .checked_add(SignedDuration::from_mins(minutes))
            .unwrap();
        run(&board.git, &board.multica, &asked, RanIn::Run, at)
    }

    fn comments(board: &Board, number: u32) -> Vec<String> {
        (1..)
            .map_while(|n| board.read(number, &format!("comment-{n}")))
            .collect()
    }

    #[test]
    fn a_run_brings_each_branch_s_issue_where_the_repository_says_its_work_stands_once() {
        let board = Board::new();
        declared(&board);
        board.issue(7, "in_progress", Some(BRANCH));
        board.issue(8, "todo", Some("feature/reset"));
        board.issue(9, "blocked", Some("feature/spike"));
        board.issue(10, "in_review", Some("feature/audit"));
        git(&board.work, &["branch", "feature/spike"]);
        facts(
            &board,
            &json!([
                {"state": "review", "branch": BRANCH, "round": 1, "pull_request": "https://example.com/pr/12"},
                {"state": "working", "branch": "feature/reset"},
                {"state": "unknown", "branch": "feature/spike"},
                {"state": "landed", "branch": "feature/audit", "commit": "4b1c2e9d0a6f3e8b7c5d4a3f2e1b0c9d8e7f6a5b"},
                {"state": "dropped", "branch": "feature/gone"}
            ]),
        );

        assert_eq!(
            kept(&board, true, 0).unwrap().to_string(),
            "Nothing was written (--dry-run):\n\
             `feature/sign-in`: would move APP-7 from `in_progress` to `in_review`.\n\
             `feature/reset`: would move APP-8 from `todo` to `in_progress`.\n\
             `feature/spike`: the repository cannot tell; nothing would be written.\n\
             `feature/audit`: would move APP-10 from `in_review` to `done`.\n\
             `feature/gone`: no unfinished issue of this repository records it; nothing would be written.\n"
        );
        assert_eq!(board.writes(), "");
        assert_eq!(
            fs::read_to_string(board.root.path().join("given")).unwrap(),
            "feature/audit\nfeature/reset\nfeature/sign-in\nfeature/spike\n"
        );

        kept(&board, false, 0).unwrap();
        assert_eq!(
            [7, 8, 9, 10].map(|number| board.read(number, "status").unwrap()),
            ["in_review", "in_progress", "blocked", "done"]
        );
        assert!(
            comments(&board, 7)
                .concat()
                .contains("pull request: https://example.com/pr/12"),
            "{:?}",
            comments(&board, 7)
        );

        let (written, asked) = (
            board.writes(),
            board.calls().matches("issue comment").count(),
        );
        kept(&board, false, 5).unwrap();
        assert_eq!(
            (
                board.writes(),
                board.calls().matches("issue comment").count()
            ),
            (written, asked)
        );
    }

    #[test]
    fn a_status_moved_by_hand_is_moved_back_with_a_note_and_one_the_repository_cannot_tell_stays() {
        let board = Board::new();
        declared(&board);
        board.issue(7, "in_progress", Some(BRANCH));
        board.issue(9, "in_progress", Some("feature/spike"));
        git(&board.work, &["branch", "feature/spike"]);
        facts(
            &board,
            &json!([
                {"state": "review", "branch": BRANCH, "round": 2},
                {"state": "unknown", "branch": "feature/spike"}
            ]),
        );
        kept(&board, false, 0).unwrap();
        assert_eq!(comments(&board, 7).len(), 1);

        fs::write(
            board.root.path().join("issues/issue-7/status"),
            "in_progress",
        )
        .unwrap();
        fs::write(board.root.path().join("issues/issue-9/status"), "blocked").unwrap();
        let said = kept(&board, false, 5).unwrap().to_string();
        assert!(
            said.contains("`feature/sign-in`: APP-7 had been moved to `in_progress` by hand; Moved APP-7 from `in_progress` to `in_review`."),
            "{said}"
        );
        assert_eq!(
            [7, 9].map(|number| board.read(number, "status").unwrap()),
            ["in_review", "blocked"]
        );
        let notes = comments(&board, 7);
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes[1].starts_with("git의 사실대로 status를 되돌렸습니다."),
            "{notes:?}"
        );
        assert_eq!(
            work::left_in(&notes[1]).map(|status| status.to_string()),
            Some("in_review".to_owned())
        );

        let written = board.writes();
        kept(&board, false, 10).unwrap();
        assert_eq!(board.writes(), written);

        fs::write(
            board.root.path().join("issues/issue-7/status"),
            "in_progress",
        )
        .unwrap();
        kept(&board, false, 15).unwrap();
        assert_eq!(comments(&board, 7).len(), 3);
    }

    #[test]
    fn work_that_waited_and_goes_on_says_so_again_so_its_issue_s_last_word_is_where_it_is() {
        let board = Board::new();
        declared(&board);
        board.issue(7, "todo", Some(BRANCH));
        let working = json!([{"state": "working", "branch": BRANCH}]);
        facts(&board, &working);
        kept(&board, false, 0).unwrap();
        facts(
            &board,
            &json!([{"state": "waiting", "branch": BRANCH, "message": "운영자의 결정을"}]),
        );
        kept(&board, false, 5).unwrap();
        kept(&board, false, 10).unwrap();
        facts(&board, &working);
        kept(&board, false, 15).unwrap();
        kept(&board, false, 20).unwrap();

        assert_eq!(board.read(7, "status").as_deref(), Some("in_progress"));
        let said = comments(&board, 7);
        assert_eq!(
            said.iter()
                .map(|comment| comment.lines().next().unwrap())
                .collect::<Vec<_>>(),
            [
                "`feature/sign-in`에서 작업을 진행합니다.",
                "기다립니다: 운영자의 결정을",
                "`feature/sign-in`에서 작업을 진행합니다."
            ],
            "{said:#?}"
        );
    }

    /// Puts `branch` on the remote of `board`'s checkout, at its `main`, without fetching it there.
    fn pushed_only(board: &Board, branch: &str) {
        let to = format!("main:refs/heads/{branch}");
        git(&board.work, &["push", "--quiet", "origin", to.as_str()]);
        let fetched = format!("refs/remotes/origin/{branch}");
        git(&board.work, &["update-ref", "-d", fetched.as_str()]);
    }

    #[test]
    fn a_branch_told_about_that_neither_the_checkout_nor_the_remote_holds_is_recorded_until_one_does()
     {
        let board = Board::new();
        declared(&board);
        board.issue(9, "in_progress", Some("feature/pushed"));
        board.issue(11, "in_progress", Some("feature/lost"));
        board.issue(12, "in_progress", Some("feature/fresh"));
        let told = r#"{"state": "working", "comment": null, "at": "2026-12-06T09:00:00Z"}"#;
        for number in [9, 11] {
            let path = format!("issues/issue-{number}/meta-coflight.branch_state");
            fs::write(board.root.path().join(path), told).unwrap();
        }
        pushed_only(&board, "feature/pushed");
        let unknown = |branch: &str| json!({"state": "unknown", "branch": branch});
        let all_unknown = json!([
            unknown("feature/pushed"),
            unknown("feature/lost"),
            unknown("feature/fresh")
        ]);
        facts(&board, &all_unknown);
        let absent = || {
            board
                .read(11, "meta-coflight.branch_absent")
                .map(|json| serde_json::from_str::<Absent>(&json).unwrap())
        };
        let at = |minutes| {
            now()
                .checked_add(SignedDuration::from_mins(minutes))
                .unwrap()
        };

        assert_eq!(
            kept(&board, true, 0).unwrap().to_string(),
            "Nothing was written (--dry-run):\n\
             `feature/pushed`: the repository cannot tell; nothing would be written.\n\
             `feature/lost`: the repository cannot tell, and neither this checkout nor the remote holds the branch: would record so on APP-11 for a person to decide.\n\
             `feature/fresh`: the repository cannot tell; nothing would be written.\n"
        );
        assert_eq!(board.writes(), "");
        kept(&board, false, 0).unwrap();
        let since = at(0);
        let lost = Absent {
            branch: "feature/lost".to_owned(),
            since,
        };
        assert_eq!(absent(), Some(lost));
        for number in [9, 12] {
            assert_eq!(board.read(number, "meta-coflight.branch_absent"), None);
        }

        let written = board.writes();
        let said = kept(&board, false, 5).unwrap().to_string();
        assert!(
            said.contains(&format!("`feature/lost`: the repository cannot tell, and APP-11 records that neither this checkout nor the remote has held the branch since {since}; nothing was written.")),
            "{said}"
        );
        assert_eq!(board.writes(), written);

        pushed_only(&board, "feature/lost");
        let said = kept(&board, false, 10).unwrap().to_string();
        assert!(
            said.contains("`feature/lost`: the repository cannot tell, and the branch is held again: withdrew APP-11's record that it was absent."),
            "{said}"
        );
        assert_eq!(absent(), None);

        git(
            &board.work,
            &["push", "--quiet", "origin", "--delete", "feature/lost"],
        );
        kept(&board, false, 15).unwrap();
        assert_eq!(absent().map(|absent| absent.since), Some(at(15)));
        facts(
            &board,
            &json!([unknown("feature/pushed"), {"state": "working", "branch": "feature/lost"}, unknown("feature/fresh")]),
        );
        let said = kept(&board, false, 20).unwrap().to_string();
        assert!(
            said.contains("Withdrew its record that its branch was absent."),
            "{said}"
        );
        assert_eq!(absent(), None);
    }

    #[test]
    fn the_session_that_published_a_branch_a_run_finds_gone_is_asked_unless_its_issue_ends_first() {
        let board = Board::new();
        declared(&board);
        let lost = |number: u32| {
            let branch = format!("feature/lost-{number}");
            board.issue(number, "in_progress", Some(&branch));
            let issue = board.root.path().join(format!("issues/issue-{number}"));
            let told = json!({"state": "working", "comment": null, "at": now()});
            fs::write(issue.join("meta-coflight.branch_state"), told.to_string()).unwrap();
            let snapshot = json!({
                "published_at": now(), "base": "a".repeat(40), "scopes": {},
                "sessions": {"claude_code": {"id": CLAUDE_ID}}
            });
            fs::write(issue.join("meta-coflight.snapshot"), snapshot.to_string()).unwrap();
            json!({"state": "unknown", "branch": branch})
        };
        let first = lost(11);
        facts(&board, &json!([first]));
        kept(&board, false, 0).unwrap();
        let (out, _) = prompted_in(&board, CLAUDE_ID);
        let context = context_of(&out, "UserPromptSubmit");
        assert!(context.starts_with("APP-11 "), "{context}");
        kept(&board, false, 5).unwrap();
        assert_eq!(prompted_in(&board, CLAUDE_ID).0, "", "it was asked");

        let second = lost(12);
        facts(&board, &json!([first, second]));
        kept(&board, false, 10).unwrap();
        let waiting = || fs::read_dir(board.work.join(".git/coflight/gone-branches"));
        assert_eq!(waiting().unwrap().count(), 1);
        fs::write(board.root.path().join("issues/issue-12/status"), "done").unwrap();
        facts(&board, &json!([first]));
        kept(&board, false, 15).unwrap();
        assert_eq!(waiting().unwrap().count(), 0);
    }

    #[test]
    fn a_run_writes_nothing_when_the_command_leaves_a_branch_it_was_given_unanswered() {
        let board = Board::new();
        declared(&board);
        board.issue(7, "in_progress", Some(BRANCH));
        board.issue(8, "todo", Some("feature/reset"));
        facts(&board, &json!([{"state": "review", "branch": BRANCH}]));

        let error = kept(&board, false, 0).unwrap_err().to_string();
        assert!(
            error.ends_with("`feature/reset` was given but is not answered"),
            "{error}"
        );
        assert_eq!(board.writes(), "");
    }
}
