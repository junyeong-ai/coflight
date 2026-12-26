//! `coflight work`: the verbs a repository's tooling calls as the work on a branch starts, goes to
//! review, waits on other issues, is noted, lands or is dropped. Each finds the issue the branch
//! records, keeps it in the status the verb asks for ([`issue_status::keep`]), and leaves at most one comment for the people following it, so a
//! repository that commits with its own tooling keeps its board without code of its own. A call
//! writes only what is not there yet: called again with the same values while the issue stays where
//! an earlier call left it, it writes nothing; after the issue has been in another status, it says
//! where the work stands again.

use std::fmt::{self, Write as _};
use std::fs;
use std::io;
use std::path::PathBuf;

use coflight_contract::{Brief, CommitSha, LeftReason, WorkOutcome, WorkSkip, WorkedIssue};
use coflight_multica::{
    ActivityId, Issue, IssueId, IssueKey, IssueUpdate, Multica, MulticaError, Named, NewAssignee,
    NewIssue, OnMerge, Project, ProjectId, RunStart, StatusCatalog, StatusCategory, StatusChange,
    StatusKey, TimelineEntry, UserId,
};

use crate::agent_cli::RanIn;
use crate::area_label::{self, AreaLabels};
use crate::base_branch::{self, BaseBranchError, ProjectError};
use crate::board_text::{Text, Voice};
use crate::brief;
use crate::git::{Git, GitError};
use crate::issue_branch::{self, BranchError, OnBranch};
use crate::issue_comment;
use crate::issue_status::{self, Keep, Left};
use crate::marker;
use crate::new_comments::{self, ReadError};
use crate::publish::{self, PublishError, Reads};
use crate::roadmap::{self, ItemError};
use crate::sha256;

/// The marker kind of the comments the verbs leave, by which reading new comments passes over them.
pub(crate) const KIND: &str = "work";
/// The marker field that names the status a report leaves its issue in.
const LEFT_IN: &str = "status";

/// The marker that ends a report of work written in `voice`, which leaves its issue in
/// `status`, or says nothing of one.
pub(crate) fn marker(status: Option<&StatusKey>, voice: &Voice) -> String {
    let left_in = status.map_or_else(String::new, |status| format!(" {LEFT_IN}={status}"));
    marker::block(
        KIND,
        &format!("version=0{left_in}{}", voice.marker_fields()),
    )
}

/// The status the report of work `comment` left its issue in: what it says holds only while the
/// issue is there, since a move made outside the verbs leaves no report after it. `None` for a
/// report that says nothing of one, and for a comment that is no report.
pub(crate) fn left_in(comment: &str) -> Option<StatusKey> {
    marker::field(marker::last(comment, KIND)?.fields, LEFT_IN).map(StatusKey::from)
}

/// One call of a verb on the branch the checkout is on.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub(crate) verb: Verb,
    /// The branch the checkout must be on for the call to write anything.
    pub(crate) expected_branch: Option<String>,
    /// One line for the people following the issue, which its comment's first line carries.
    pub(crate) message: Option<String>,
    /// The commit the work is at.
    pub(crate) commit: Option<CommitSha>,
}

/// What a call asks of the issue.
#[derive(Debug, Clone)]
pub(crate) enum Verb {
    /// The work is under way: `in_progress`.
    Start(Start),
    /// The work is handed over for review: `in_review`.
    Review {
        round: Option<u32>,
        pull_request: Option<String>,
    },
    /// The work waits on the issues `on`, or on what the message says: `blocked`.
    Wait { on: Vec<IssueKey> },
    /// Something to record that moves no status, such as a pause or a hand-over.
    Note,
    /// The work landed, by the pull request `pull_request` if one landed it: `done`, once its
    /// snapshot and scope notices are withdrawn.
    Land { pull_request: Option<String> },
    /// The work was dropped: `cancelled`, once its snapshot and scope notices are withdrawn.
    Drop,
}

/// How `start` chooses the issue when no unfinished issue records the branch.
#[derive(Debug, Clone, Default)]
pub(crate) struct Start {
    /// The issue to link, by key or id.
    pub(crate) issue: Option<String>,
    /// Move the named issue's record from the branch it records to this one.
    pub(crate) rebind: bool,
    /// The title of the issue to create, which an issue linked already is brought to.
    pub(crate) title: Option<String>,
    /// The description of the issue to create, which an issue linked already is brought to.
    pub(crate) description: Option<Description>,
    /// The project the issue must be in, and a new one is created in.
    pub(crate) project: Option<String>,
    /// The member, by name or user id, a new issue or one with no assignee is assigned to; without
    /// one, outside a run, the member `multica` is signed in as. An assignee the issue has stays.
    pub(crate) assignee: Option<String>,
    /// Where the work goes on the roadmap: an issue `start` creates goes there, and the item it
    /// names is where an issue it links is brought.
    pub(crate) placement: Placement,
}

/// What `start` is given for an issue's description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Description {
    /// Markdown, which it is as given.
    Markdown(String),
    /// A brief, which Coflight draws under its own headings.
    Brief(Box<Brief>),
}

impl Description {
    /// The Markdown of the description, with Coflight's headings in the words of `text`.
    fn drawn(&self, text: &Text) -> String {
        match self {
            Self::Markdown(markdown) => markdown.clone(),
            Self::Brief(brief) => brief::markdown(brief, text),
        }
    }
}

/// Where the work goes on the roadmap, as `start` is told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Placement {
    /// Not said, which only a call that creates no issue may leave.
    #[default]
    Unsaid,
    /// Under the issue of the roadmap item named by its key or one of its refs, in its project.
    UnderItem(String),
    /// Under no roadmap item the board shows: the issue is created with no parent.
    UnderNoItem,
}

impl Placement {
    /// Where an issue an earlier `start` created must be for this one to finish it, with `item`
    /// the issue of the item it names.
    fn expected<'a>(&self, item: Option<&'a Issue>) -> Expected<'a> {
        match (self, item) {
            (_, Some(item)) => Expected::UnderItem(item),
            (Self::UnderNoItem, None) => Expected::UnderNoIssue,
            _ => Expected::Anywhere,
        }
    }
}

/// Where an issue an earlier `start` created on the branch must be for this one to finish it.
#[derive(Debug, Clone, Copy)]
enum Expected<'a> {
    /// A sub-issue of this item's issue.
    UnderItem(&'a Issue),
    /// A sub-issue of no issue.
    UnderNoIssue,
    /// Anywhere, as when the call does not say.
    Anywhere,
}

impl Verb {
    fn name(&self) -> &'static str {
        match self {
            Self::Start(_) => "start",
            Self::Review { .. } => "review",
            Self::Wait { .. } => "wait",
            Self::Note => "note",
            Self::Land { .. } => "land",
            Self::Drop => "drop",
        }
    }

    /// The status the verb keeps the issue in, or `None` for one that moves none.
    pub(crate) fn wanted(&self) -> Option<StatusKey> {
        match self {
            Self::Start(_) => Some(StatusKey::in_progress()),
            Self::Review { .. } => Some(StatusKey::in_review()),
            Self::Wait { .. } => Some(StatusKey::blocked()),
            Self::Note => None,
            Self::Land { .. } => Some(StatusKey::done()),
            Self::Drop => Some(StatusKey::cancelled()),
        }
    }
}

impl Start {
    /// The title of the issue to create on `branch`, where there is none to link: refused when the
    /// call gives no title, or does not say whether the work goes under a roadmap item.
    fn title_to_create(&self, branch: &str) -> Result<&str, WorkError> {
        match &self.title {
            None => Err(WorkError::NothingToStart(branch.to_owned())),
            Some(_) if self.placement == Placement::Unsaid => {
                Err(WorkError::PlacementNotSaid(branch.to_owned()))
            }
            Some(title) => Ok(title),
        }
    }

    /// The description it brings `issue` to, in the words the issue is written in.
    fn description_of(
        &self,
        reads: &mut Reads<'_>,
        issue: &Issue,
    ) -> Result<Option<String>, PublishError> {
        self.description
            .as_ref()
            .map(|given| Ok(given.drawn(reads.voice(issue)?.text)))
            .transpose()
    }
}

/// What a call did.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// It wrote nothing.
    Skipped(Skip),
    /// It worked on an issue.
    Worked(Box<Worked>),
}

/// Why a call wrote nothing.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Skip {
    Detached,
    OtherBranch { expected: String, current: String },
    NoIssue { branch: String },
    SeveralFinished { branch: String, keys: Vec<IssueKey> },
}

/// The issue a call worked on, as it left it.
#[derive(Debug)]
pub(crate) struct Worked {
    pub(crate) key: IssueKey,
    pub(crate) project: Option<ProjectId>,
    pub(crate) status: StatusKey,
    pub(crate) change: Change,
    /// The branch record it moved, from and to.
    pub(crate) rebound: Option<(String, String)>,
    /// The member the call assigned the issue to, by name.
    pub(crate) assigned: Option<String>,
    /// The issue of the roadmap item the call made the issue a sub-issue of.
    pub(crate) placed_under: Option<IssueKey>,
    /// The area of the roadmap item the work goes under, whose label the call put on the issue.
    pub(crate) labelled: Option<String>,
    /// The issue of the roadmap item the work goes under, which the call moved to `in_progress`.
    pub(crate) moved_item: Option<IssueKey>,
    /// The issue of the roadmap item the work went under, which the call closed in the status, as
    /// the roadmap no longer plans the item and the call ended the last of its sub-issues.
    pub(crate) closed_item: Option<(IssueKey, StatusKey)>,
    /// The idempotency key of the call's comment, which the issue holds, left by the call or by an
    /// earlier one with the same values, since Multica keeps one comment for one key, or that the
    /// caller's own comment stands for ([`Told::TheMove`]); `None` when the call had nothing to say.
    pub(crate) comment: Option<String>,
}

/// What became of the issue's status.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// The issue was created in it.
    Created,
    Moved {
        from: StatusKey,
    },
    /// It was there already, or the verb moves none.
    Unchanged,
    /// It stays where it is, which the verb does not move it out of.
    Left {
        wanted: StatusKey,
        left: Left,
    },
}

/// Why a call could not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub(crate) enum WorkError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error(transparent)]
    Branch(#[from] BranchError),
    #[error(transparent)]
    BaseBranch(#[from] BaseBranchError),
    #[error(transparent)]
    Publish(#[from] PublishError),
    #[error(transparent)]
    NewComments(#[from] ReadError),
    #[error(
        "no unfinished issue records the branch `{0}`: name one with --issue <key>, or create one with --title <title> and either --parent <item> or --no-parent"
    )]
    NothingToStart(String),
    #[error(
        "no unfinished issue records the branch `{0}`, and the issue to create must say where it goes on the roadmap: give --parent <item> for the roadmap item it goes under, so that its progress shows under the item, or --no-parent for work under no item the board shows"
    )]
    PlacementNotSaid(String),
    #[error("{key} is a sub-issue of another issue, and --no-parent says the work goes under none")]
    UnderAnIssue { key: IssueKey },
    #[error(
        "--commit `{0}` names no commit in this checkout: give a revision it has, such as `HEAD` or a commit's hash"
    )]
    UnknownCommit(String),
    #[error("the branch `{branch}` is recorded by {recorded}, not by the issue --issue names")]
    BranchRecordedByAnother { branch: String, recorded: IssueKey },
    #[error(
        "{key} records `{recorded}` as its branch: if its work moved to `{branch}`, call start again with --rebind to move the record here; otherwise work on it on `{recorded}`"
    )]
    IssueRecordsAnother {
        key: IssueKey,
        recorded: String,
        branch: String,
    },
    #[error("{key} is in {}, not in the project --project names", in_project.as_ref().map_or("no project", AsRef::as_ref))]
    OtherProject {
        key: IssueKey,
        in_project: Option<ProjectId>,
    },
    #[error(transparent)]
    Project(#[from] ProjectError),
    #[error(transparent)]
    Item(#[from] ItemError),
    #[error("{key} is not a sub-issue of {item}, the issue of the roadmap item --parent names")]
    NotUnderItem { key: IssueKey, item: IssueKey },
    #[error(
        "{key} cannot go under {item}, the issue of the roadmap item --parent names: it is a sub-issue of another issue or in another project, which a person changes"
    )]
    UnderAnother { key: IssueKey, item: IssueKey },
    #[error(
        "an earlier `coflight work start` on `{branch}` created {key} and was stopped before recording the branch, and {cause}: call start with the --project and --parent that one was given to finish it, or cancel {key} and call start again to create another"
    )]
    NotAdoptable {
        branch: String,
        key: IssueKey,
        cause: Box<WorkError>,
    },
    #[error("cannot keep {}: {cause}", path.display())]
    Receipt { path: PathBuf, cause: io::Error },
    #[error(
        "Multica gave no issue titled \"{title}\": {cause}\nWhile an unfinished issue of the project under the same parent has that title, Multica creates no other and names that one. If an earlier start created it and was stopped, link it with `coflight work start --issue <key>`; if its work moved to this branch, move it here with `coflight work start --issue <key> --rebind`; if this is other work, give another --title"
    )]
    NotCreated {
        title: String,
        cause: Box<MulticaError>,
    },
    #[error(
        "cannot read the issue an earlier `coflight work start` on `{branch}` created: {cause}; if it is gone, remove {} and call start again",
        path.display()
    )]
    Adopting {
        branch: String,
        path: PathBuf,
        cause: Box<MulticaError>,
    },
    #[error(
        "{holder} recorded the branch `{branch}` as a start recorded it for {key}, which it created for the same work, and keeps it;{} Cancel {key} if it duplicates {holder}, and call start again to work on {holder}",
        left.told(key)
    )]
    DuplicateStays {
        key: IssueKey,
        holder: IssueKey,
        branch: String,
        left: Left,
    },
    #[error(
        "created {key} for `{branch}`, but it does not record the branch yet: {cause}; `coflight work start --issue {key}` on the branch records it"
    )]
    Unrecorded {
        key: IssueKey,
        branch: String,
        cause: Box<BranchError>,
    },
}

/// Does what `call` asks of the issue the checkout `git` is on the branch of, from where `ran_in`
/// says.
pub(crate) fn run(
    git: &Git,
    multica: &Multica,
    call: &Call,
    ran_in: RanIn,
) -> Result<Outcome, WorkError> {
    let _held = publish::hold(git)?;
    let Some(branch) = git.current_branch()? else {
        return Ok(Outcome::Skipped(Skip::Detached));
    };
    if let Some(expected) = &call.expected_branch
        && *expected != branch
    {
        return Ok(Outcome::Skipped(Skip::OtherBranch {
            expected: expected.clone(),
            current: branch,
        }));
    }
    let mut reads = Reads::new(multica, git, ran_in)?;
    let on_branch = reads.issue_on(&branch)?;
    let started = match &call.verb {
        Verb::Start(start) => {
            let recording = match on_branch {
                OnBranch::Unfinished(issue) => Some(issue),
                OnBranch::Finished(_) | OnBranch::SeveralFinished(_) | OnBranch::Nothing => None,
            };
            started(git, multica, &mut reads, start, &branch, recording)?
        }
        _ => match on_branch {
            OnBranch::Unfinished(issue) | OnBranch::Finished(issue) => Started::recording(issue),
            OnBranch::SeveralFinished(issues) => {
                return Ok(Outcome::Skipped(Skip::SeveralFinished {
                    branch,
                    keys: issues.into_iter().map(|issue| issue.key).collect(),
                }));
            }
            OnBranch::Nothing => return Ok(Outcome::Skipped(Skip::NoIssue { branch })),
        },
    };
    new_comments::begin(git, multica, &started.issue.id)?;
    brought(multica, &mut reads, call, started, &branch, &Told::Nothing)
        .map(|worked| Outcome::Worked(Box::new(worked)))
}

/// What the caller of [`on_issue`] has told the people following the issue already.
pub(crate) enum Told<'a> {
    /// Nothing.
    Nothing,
    /// The comment the issue was last brought with, by its key: while nothing moves, it is not
    /// asked for again.
    LastBrought(&'a str),
    /// The move the call makes, in a comment of the caller's own that stands for the call's: the
    /// call leaves none, and gives the key its own would have had.
    TheMove,
}

/// Brings `issue`, which records `branch`, to what `call` asks, as the verb on a checkout of the
/// branch would, without one, saying no more than the caller has not `told`.
pub(crate) fn on_issue(
    multica: &Multica,
    reads: &mut Reads<'_>,
    call: &Call,
    issue: Issue,
    branch: &str,
    told: &Told<'_>,
) -> Result<Worked, WorkError> {
    brought(
        multica,
        reads,
        call,
        Started::recording(issue),
        branch,
        told,
    )
}

/// What the status of `issue` would become, were `verb` asked of it.
pub(crate) fn planned_change(
    multica: &Multica,
    catalog: &StatusCatalog,
    issue: &Issue,
    verb: &Verb,
) -> Result<Change, WorkError> {
    match verb.wanted() {
        Some(wanted) => status_change(multica, catalog, issue, wanted),
        None => Ok(Change::Unchanged),
    }
}

/// Brings the issue `start` came to on `branch` to what `call` asks, leaving the call's comment
/// unless the caller has `told` it.
fn brought(
    multica: &Multica,
    reads: &mut Reads<'_>,
    call: &Call,
    started: Started,
    branch: &str,
    told: &Told<'_>,
) -> Result<Worked, WorkError> {
    let Started {
        issue,
        linked,
        assigned,
        placed_under,
        labelled,
        moved_item,
    } = started;
    if matches!(call.verb, Verb::Land { .. } | Verb::Drop) {
        publish::clear(reads, &issue)?;
    }
    if let Verb::Wait { on } = &call.verb {
        for blocker in on {
            if !issue.blockers.iter().any(|known| known.key == *blocker) {
                multica.add_blocker(&issue.id, blocker)?;
            }
        }
    }
    let (change, status) = match (&linked, call.verb.wanted()) {
        (Linked::Created | Linked::Adopted, _) => (Change::Created, issue.status.clone()),
        (_, None) => (Change::Unchanged, issue.status.clone()),
        (_, Some(wanted)) => {
            let change = status_change(multica, reads.catalog(), &issue, wanted.clone())?;
            let status = match change {
                Change::Moved { .. } => wanted,
                Change::Created | Change::Unchanged | Change::Left { .. } => issue.status.clone(),
            };
            (change, status)
        }
    };
    let rebound = match linked {
        Linked::Rebound { from } => Some((from, branch.to_owned())),
        Linked::Created | Linked::Adopted | Linked::Already | Linked::Bound => None,
    };
    let said = Said {
        call,
        branch,
        rebound: rebound.as_ref(),
        status: &status,
    };
    // The comment goes before the move, so a call retried after either failed finds the status
    // where it was and leaves the comment once, under the same key.
    let comment = if matches!(change, Change::Created | Change::Moved { .. }) || said.has_values() {
        let after = match &change {
            Change::Created => None,
            Change::Moved { .. } => preceding_change(&multica.timeline(&issue.id)?, None),
            Change::Unchanged | Change::Left { .. } => {
                preceding_change(&multica.timeline(&issue.id)?, Some(&issue.status))
            }
        };
        let key = said.key(&issue, after.as_ref());
        let told_already = match told {
            Told::Nothing => false,
            Told::LastBrought(before) => change == Change::Unchanged && *before == key,
            Told::TheMove => true,
        };
        if !told_already {
            let comment = said.in_voice(&reads.voice(&issue)?);
            multica.comment_once(&issue.id, None, &comment, &key)?;
        }
        Some(key)
    } else {
        None
    };
    if matches!(change, Change::Moved { .. }) {
        multica.set_status(&issue.id, &status, RunStart::Suppressed)?;
    }
    let closed_item = match (&call.verb, &issue.parent) {
        (Verb::Land { .. } | Verb::Drop, Some(item)) => close_left_item(multica, reads, item)?,
        _ => None,
    };
    Ok(Worked {
        key: issue.key,
        project: issue.project,
        status,
        change,
        rebound,
        assigned,
        placed_under,
        labelled,
        moved_item,
        closed_item,
        comment,
    })
}

/// Closes `item`, the issue a landed or dropped issue goes under, when it keeps a roadmap item the
/// roadmap no longer plans and every sub-issue of it is finished now, in the status and as far as
/// its status lets it, saying so on it as `coflight roadmap` would: whichever of the two comes
/// later closes it.
fn close_left_item(
    multica: &Multica,
    reads: &mut Reads<'_>,
    item: &IssueId,
) -> Result<Option<(IssueKey, StatusKey)>, WorkError> {
    let item = multica.issue(item.as_ref())?;
    let Some(to) = roadmap::closing_left_item(multica, reads.catalog(), &item)? else {
        return Ok(None);
    };
    Ok(
        match status_change(multica, reads.catalog(), &item, to.clone())? {
            Change::Moved { .. } => {
                roadmap::close_item(
                    multica,
                    &item,
                    &to,
                    &roadmap::Closing::SubIssuesFinished,
                    &reads.voice(&item)?,
                )?;
                Some((item.key, to))
            }
            Change::Created | Change::Unchanged | Change::Left { .. } => None,
        },
    )
}

/// The issue a call works on, as `start` came to it.
struct Started {
    issue: Issue,
    linked: Linked,
    /// The member `start` assigned it to, by name.
    assigned: Option<String>,
    /// The issue of the roadmap item `start` made it a sub-issue of.
    placed_under: Option<IssueKey>,
    /// The area of the roadmap item the work goes under, whose label `start` put on it.
    labelled: Option<String>,
    /// The issue of the roadmap item the work goes under, which `start` moved to `in_progress`.
    moved_item: Option<IssueKey>,
}

impl Started {
    /// `issue`, which records the branch already.
    fn recording(issue: Issue) -> Self {
        Self {
            issue,
            linked: Linked::Already,
            assigned: None,
            placed_under: None,
            labelled: None,
            moved_item: None,
        }
    }
}

/// How `start` came to the issue.
enum Linked {
    /// An issue recorded the branch already.
    Already,
    /// It created the issue, recording the branch.
    Created,
    /// An earlier `start` created the issue and stopped before recording the branch, which this
    /// one recorded.
    Adopted,
    /// The issue it named recorded no branch and records this one now.
    Bound,
    /// The issue it named recorded the branch `from` and records this one now.
    Rebound { from: String },
}

/// The issue `start` works on, on `branch`: the unfinished one recording the branch, else the one
/// it names, else one an earlier `start` created and was stopped before linking, else one it
/// creates, under the issue of the roadmap item it names or, when it says the work goes under no
/// item, under none, and none at all, with nothing written, when it says neither; brought to the
/// title and description it gives, assigned as [`Assigning`] says when it has no assignee, and
/// refused when not in the project it names or not under that item's issue. The project, the member
/// named and the item are found, and an issue it did not create is checked against them, before the
/// branch is recorded; the issue carries the label of the item's area, when the item records one,
/// and the item's issue is moved to `in_progress` once the work under it starts, and is assigned to
/// nobody.
fn started(
    git: &Git,
    multica: &Multica,
    reads: &mut Reads<'_>,
    start: &Start,
    branch: &str,
    recording: Option<Issue>,
) -> Result<Started, WorkError> {
    let project = start
        .project
        .as_deref()
        .map(|name| multica.project(name))
        .transpose()?;
    let assigning = Assigning::of(multica, start, reads.ran_in())?;
    let item = named_item(reads, start, project.as_ref())?;
    let mut created_for = None;
    let receipt = Receipt::of(git, branch)?;
    let (issue, linked) = match (recording, &start.issue) {
        (Some(recording), Some(named)) => {
            let named = multica.issue(named)?;
            if named.id != recording.id {
                return Err(WorkError::BranchRecordedByAnother {
                    branch: branch.to_owned(),
                    recorded: recording.key,
                });
            }
            (recording, Linked::Already)
        }
        (Some(recording), None) => (recording, Linked::Already),
        (None, Some(named)) => {
            let named = multica.issue(named)?;
            in_project(&named, project.as_ref())?;
            linked(multica, reads, start, branch, named)?
        }
        (None, None) => {
            let earlier = match receipt.read()? {
                Some(id) => adopted(
                    multica,
                    reads,
                    &receipt,
                    branch,
                    &id,
                    project.as_ref(),
                    start.placement.expected(item.as_ref()),
                )?,
                None => None,
            };
            if let Some(earlier) = earlier {
                earlier
            } else {
                let title = start.title_to_create(branch)?;
                created_for = assigning.member(multica)?;
                created(
                    multica,
                    reads,
                    &receipt,
                    &NewWork {
                        title,
                        description: start.description.as_ref(),
                        project: project.as_ref(),
                        parent: item.as_ref(),
                        assignee: created_for.as_ref(),
                    },
                    branch,
                )?
            }
        }
    };
    receipt.remove()?;
    in_project(&issue, project.as_ref())?;
    let placing = placed_under(&issue, item.as_ref())?;
    let assigning = match (&linked, &issue.assignee) {
        (Linked::Created, _) | (_, Some(_)) => None,
        (_, None) => assigning.member(multica)?,
    };
    let description = start.description_of(reads, &issue)?;
    let update = IssueUpdate {
        title: start.title.as_deref().filter(|title| *title != issue.title),
        description: description
            .as_deref()
            .filter(|description| *description != issue.description),
        on_pull_request_merge: matches!(linked, Linked::Bound | Linked::Rebound { .. })
            .then_some(OnMerge::LeaveStatus),
        assignee: assigning
            .as_ref()
            .map(|member| NewAssignee::Member(&member.id)),
        parent: placing.map(|item| &item.id),
    };
    multica.update_issue(&issue.id, &update)?;
    let placed_under = placing.map(|item| item.key.clone());
    let labelled = label_area(multica, item.as_ref(), &issue)?;
    let assigned = match linked {
        Linked::Created => created_for,
        Linked::Adopted | Linked::Already | Linked::Bound | Linked::Rebound { .. } => assigning,
    }
    .map(|member| member.name);
    let moved_item = start_item(multica, reads.catalog(), item.as_ref())?;
    Ok(Started {
        issue,
        linked,
        assigned,
        placed_under,
        labelled,
        moved_item,
    })
}

/// Whom `start` assigns the issue the work is to when it has no assignee.
enum Assigning {
    /// The member --assignee names.
    Named(Named<UserId>),
    /// The member `multica` is signed in as, the identity Coflight writes as outside a run; read
    /// only when an issue needs it.
    SignedIn,
    /// Nobody: in a run Coflight writes as the run's agent, while `multica` signed in with the run
    /// token answers with the runtime's owner.
    Nobody,
}

impl Assigning {
    /// Whom `start`, running where `ran_in` says, assigns, the member --assignee names found.
    fn of(multica: &Multica, start: &Start, ran_in: &RanIn) -> Result<Self, MulticaError> {
        Ok(match &start.assignee {
            Some(name) => Self::Named(multica.member(name)?),
            None if *ran_in == RanIn::Run => Self::Nobody,
            None => Self::SignedIn,
        })
    }

    /// The member to assign, reading who `multica` is signed in as when that is the one.
    fn member(&self, multica: &Multica) -> Result<Option<Named<UserId>>, MulticaError> {
        Ok(match self {
            Self::Named(member) => Some(member.clone()),
            Self::SignedIn => {
                let user = multica.signed_in_user()?;
                Some(Named {
                    id: user.id,
                    name: user.name,
                })
            }
            Self::Nobody => None,
        })
    }
}

/// The issue of the roadmap item `start` names the work goes under, refused when not in `project`.
fn named_item(
    reads: &Reads<'_>,
    start: &Start,
    project: Option<&Project>,
) -> Result<Option<Issue>, WorkError> {
    let Placement::UnderItem(name) = &start.placement else {
        return Ok(None);
    };
    let item = roadmap::item_named(reads.recording(), name)?;
    in_project(&item, project)?;
    Ok(Some(item))
}

/// Refuses `issue` when it is not where `expected` says.
fn under(issue: &Issue, expected: Expected<'_>) -> Result<(), WorkError> {
    match expected {
        Expected::UnderItem(item) if issue.parent.as_ref() != Some(&item.id) => {
            Err(WorkError::NotUnderItem {
                key: issue.key.clone(),
                item: item.key.clone(),
            })
        }
        Expected::UnderNoIssue if issue.parent.is_some() => Err(WorkError::UnderAnIssue {
            key: issue.key.clone(),
        }),
        _ => Ok(()),
    }
}

/// The issue of the roadmap item named, `item`, that `issue` is to become a sub-issue of: none when
/// no item is named or `issue` is under it already. An issue under another, or in another project,
/// is refused, since moving it there is a person's call.
fn placed_under<'a>(
    issue: &Issue,
    item: Option<&'a Issue>,
) -> Result<Option<&'a Issue>, WorkError> {
    match item {
        Some(item) if issue.parent.as_ref() == Some(&item.id) => Ok(None),
        Some(item)
            if issue.parent.is_none() && issue.id != item.id && issue.project == item.project =>
        {
            Ok(Some(item))
        }
        Some(item) => Err(WorkError::UnderAnother {
            key: issue.key.clone(),
            item: item.key.clone(),
        }),
        None => Ok(None),
    }
}

/// When `item`, the issue of the roadmap item the work goes under if any, records an area, puts
/// that area's label on `issue` unless it carries it, and says which area's label it put.
fn label_area(
    multica: &Multica,
    item: Option<&Issue>,
    issue: &Issue,
) -> Result<Option<String>, MulticaError> {
    let Some(area) = item.and_then(roadmap::area_of) else {
        return Ok(None);
    };
    if area_label::on(issue, area).is_some() {
        return Ok(None);
    }
    let label = AreaLabels::new(multica).of(area)?;
    multica.add_label(&issue.id, &label)?;
    Ok(Some(area.to_owned()))
}

/// Moves `item`, the issue of the roadmap item the work goes under if any, to `in_progress` while
/// its work has not started, as [`issue_status::keep`] lets it, and gives its key when it did.
fn start_item(
    multica: &Multica,
    catalog: &StatusCatalog,
    item: Option<&Issue>,
) -> Result<Option<IssueKey>, WorkError> {
    let Some(item) =
        item.filter(|item| catalog.category(&item.status) == Some(&StatusCategory::Unstarted))
    else {
        return Ok(None);
    };
    let started = StatusKey::in_progress();
    Ok(
        match status_change(multica, catalog, item, started.clone())? {
            Change::Moved { .. } => {
                multica.set_status(&item.id, &started, RunStart::Suppressed)?;
                Some(item.key.clone())
            }
            Change::Created | Change::Unchanged | Change::Left { .. } => None,
        },
    )
}

/// Refuses `issue` when `project` names a project it is not in.
fn in_project(issue: &Issue, project: Option<&Project>) -> Result<(), WorkError> {
    match project {
        Some(project) if issue.project.as_ref() != Some(&project.id) => {
            Err(WorkError::OtherProject {
                key: issue.key.clone(),
                in_project: issue.project.clone(),
            })
        }
        _ => Ok(()),
    }
}

/// Links `issue` to `branch`: recording it when the issue records no branch, or moving the record
/// to it when `start.rebind` asks and the issue records another, after withdrawing the snapshot and
/// scope notices published from that branch.
fn linked(
    multica: &Multica,
    reads: &mut Reads<'_>,
    start: &Start,
    branch: &str,
    issue: Issue,
) -> Result<(Issue, Linked), WorkError> {
    issue_branch::in_repository(&issue, reads.repository())?;
    let recorded = issue_branch::recorded(&issue)?.map(str::to_owned);
    if recorded.as_deref() == Some(branch) {
        return Ok((issue, Linked::Already));
    }
    if let Some(recorded) = &recorded
        && !start.rebind
    {
        return Err(WorkError::IssueRecordsAnother {
            key: issue.key.clone(),
            recorded: recorded.clone(),
            branch: branch.to_owned(),
        });
    }
    let base_branch = reads.base_branch(issue.project.as_ref())?;
    issue_branch::claim(
        multica,
        reads.catalog(),
        Some(&issue.id),
        branch,
        base_branch.name(),
        reads.repository(),
    )?;
    Ok(if let Some(from) = recorded {
        publish::clear(reads, &issue)?;
        issue_branch::rebind(multica, &issue, branch, reads.repository())?;
        (issue, Linked::Rebound { from })
    } else {
        issue_branch::record(multica, &issue, branch, reads.repository())?;
        (issue, Linked::Bound)
    })
}

/// The issue `start` creates when nothing it can link is there.
struct NewWork<'a> {
    title: &'a str,
    description: Option<&'a Description>,
    /// The project it must be in.
    project: Option<&'a Project>,
    /// The issue of the roadmap item it goes under, whose project it is created in.
    parent: Option<&'a Issue>,
    assignee: Option<&'a Named<UserId>>,
}

/// Creates `new` in `in_progress` and records `branch` for it. Multica creates no issue while an
/// unfinished one of the same project and parent has the same title, so a `start` stopped before
/// Multica answered is followed by no second issue: the next one is refused and Multica names the
/// first. Once Multica answers, `receipt` keeps the issue until the caller removes it, so that a
/// `start` stopped before the branch is recorded is finished by the next one.
fn created(
    multica: &Multica,
    reads: &mut Reads<'_>,
    receipt: &Receipt,
    new: &NewWork<'_>,
    branch: &str,
) -> Result<(Issue, Linked), WorkError> {
    let project = match (
        new.parent.and_then(|item| item.project.clone()),
        new.project,
    ) {
        (Some(project), _) => project,
        (None, Some(project)) => project.id.clone(),
        (None, None) => base_branch::sole_project(multica, reads.repository())?.id,
    };
    let base_branch = reads.base_branch(Some(&project))?;
    issue_branch::claim(
        multica,
        reads.catalog(),
        None,
        branch,
        base_branch.name(),
        reads.repository(),
    )?;
    let text = Text::of(reads.language(Some(&project))?);
    let issue = multica
        .create_issue(&NewIssue {
            title: new.title,
            description: &new
                .description
                .map_or_default(|description| description.drawn(text)),
            project: project.as_ref(),
            parent: new.parent.map(|item| &item.id),
            assignee: new.assignee.map(|member| NewAssignee::Member(&member.id)),
            status: Some(&StatusKey::in_progress()),
            on_pull_request_merge: Some(OnMerge::LeaveStatus),
        })
        .map_err(|cause| WorkError::NotCreated {
            title: new.title.to_owned(),
            cause: Box::new(cause),
        })?;
    // A checkout that cannot keep the receipt, such as one whose git directory a sandbox holds
    // read-only, still records the branch: should that fail, the error names the issue to link.
    receipt.keep(&issue.id).ok();
    record_created(multica, reads, issue, branch, Linked::Created)
}

/// The issue an earlier `start` on `branch` created, `id`, with the branch recorded for it now; or
/// `None` once that issue ended, as when a person cancelled it, so that `start` creates another.
/// Refused, with nothing written, when the issue is not in `project` or not where `expected` says,
/// since that start was asked for other work.
fn adopted(
    multica: &Multica,
    reads: &Reads<'_>,
    receipt: &Receipt,
    branch: &str,
    id: &str,
    project: Option<&Project>,
    expected: Expected<'_>,
) -> Result<Option<(Issue, Linked)>, WorkError> {
    let issue = multica.issue(id).map_err(|cause| WorkError::Adopting {
        branch: branch.to_owned(),
        path: receipt.path.clone(),
        cause: Box::new(cause),
    })?;
    if !reads.catalog().unfinished().contains(&issue.status) {
        return Ok(None);
    }
    in_project(&issue, project)
        .and_then(|()| under(&issue, expected))
        .map_err(|cause| WorkError::NotAdoptable {
            branch: branch.to_owned(),
            key: issue.key.clone(),
            cause: Box::new(cause),
        })?;
    record_created(multica, reads, issue, branch, Linked::Adopted).map(Some)
}

/// Records `branch` for `issue`, which `start` created. When another issue recorded the branch at
/// the same moment with a lower number, that one keeps it: `issue` is cancelled, as far as its
/// status lets it, and the other is worked on, as one that recorded the branch already.
fn record_created(
    multica: &Multica,
    reads: &Reads<'_>,
    issue: Issue,
    branch: &str,
    linked: Linked,
) -> Result<(Issue, Linked), WorkError> {
    match issue_branch::record(multica, &issue, branch, reads.repository()) {
        Ok(()) => Ok((issue, linked)),
        Err(BranchError::Taken { holder, .. }) => {
            match status_change(multica, reads.catalog(), &issue, StatusKey::cancelled())? {
                Change::Moved { .. } => {
                    multica.set_status(&issue.id, &StatusKey::cancelled(), RunStart::Suppressed)?;
                }
                Change::Left { left, .. } => {
                    return Err(WorkError::DuplicateStays {
                        key: issue.key,
                        holder,
                        branch: branch.to_owned(),
                        left,
                    });
                }
                Change::Created | Change::Unchanged => {}
            }
            Ok((multica.issue(holder.as_ref())?, Linked::Already))
        }
        Err(cause) => Err(WorkError::Unrecorded {
            key: issue.key,
            branch: branch.to_owned(),
            cause: Box::new(cause),
        }),
    }
}

/// Where a checkout keeps the issue `start` created on a branch until the issue records the branch,
/// so that a `start` stopped in between is finished by the next one on the branch. It is in the git
/// common directory, named for the branch, since git checks a branch out in one worktree at a time,
/// and holds the issue's id.
struct Receipt {
    path: PathBuf,
}

impl Receipt {
    fn of(git: &Git, branch: &str) -> Result<Self, WorkError> {
        Ok(Self {
            path: git
                .common_dir()?
                .join("coflight")
                .join("work-start")
                .join(sha256::hex(branch.as_bytes())),
        })
    }

    fn kept(&self, cause: io::Error) -> WorkError {
        WorkError::Receipt {
            path: self.path.clone(),
            cause,
        }
    }

    /// The id of the issue it keeps.
    fn read(&self) -> Result<Option<String>, WorkError> {
        match fs::read_to_string(&self.path) {
            Ok(id) => Ok(Some(id)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(self.kept(error)),
        }
    }

    /// Keeps `issue`, replacing the file whole so a reader never sees half of one.
    fn keep(&self, issue: &IssueId) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let written = self.path.with_extension("new");
        fs::write(&written, issue.as_ref())?;
        fs::rename(&written, &self.path)
    }

    fn remove(&self) -> Result<(), WorkError> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(self.kept(error)),
        }
    }
}

/// What keeping `issue` in `wanted` asks for, as [`issue_status::keep`] says; a move is the
/// caller's to make.
fn status_change(
    multica: &Multica,
    catalog: &StatusCatalog,
    issue: &Issue,
    wanted: StatusKey,
) -> Result<Change, WorkError> {
    // A status that is the one wanted already, or backlog, is kept whatever the project follows, so
    // the projects are read only for an issue that may move.
    let follows_workflow = match &issue.project {
        Some(project) if issue.status != wanted && !issue.status.is_backlog() => multica
            .projects()?
            .iter()
            .any(|listed| listed.id == *project && listed.workflow.is_some()),
        _ => false,
    };
    Ok(
        match issue_status::keep(&issue.status, &wanted, catalog, follows_workflow) {
            Keep::Already => Change::Unchanged,
            Keep::Left(left) => Change::Left { wanted, left },
            Keep::Move => Change::Moved {
                from: issue.status.clone(),
            },
        },
    )
}

/// The status change of `timeline` a call's comment follows: the last one, for a call that moves
/// the issue, or, for one that leaves it in `staying_in`, the last one before the change that
/// brought it there; `None` before the first. A call repeated while the issue stays where an
/// earlier one left it finds the change that one found, and so leaves no second comment; one made
/// after the issue has been in another status finds a later change, and says so again, so the
/// issue's last word is never a status it has left.
fn preceding_change(
    timeline: &[TimelineEntry],
    staying_in: Option<&StatusKey>,
) -> Option<ActivityId> {
    let changes: Vec<&StatusChange> = timeline
        .iter()
        .filter_map(|entry| match entry {
            TimelineEntry::StatusChanged(change) => Some(change),
            TimelineEntry::Comment(_) => None,
        })
        .collect();
    let before = match staying_in {
        None => changes.len(),
        Some(status) => changes.iter().rposition(|change| change.to == *status)?,
    };
    before.checked_sub(1).map(|last| changes[last].id.clone())
}

/// The comment a call leaves: what the verb says of the work, then the values it was given.
struct Said<'a> {
    call: &'a Call,
    branch: &'a str,
    rebound: Option<&'a (String, String)>,
    /// The status the call leaves the issue in.
    status: &'a StatusKey,
}

impl Said<'_> {
    /// Whether the call was given anything to record beyond its verb.
    fn has_values(&self) -> bool {
        let call = self.call;
        call.message.is_some()
            || call.commit.is_some()
            || self.rebound.is_some()
            || match &call.verb {
                Verb::Review {
                    round,
                    pull_request,
                } => round.is_some() || pull_request.is_some(),
                Verb::Wait { on } => !on.is_empty(),
                Verb::Land { pull_request } => pull_request.is_some(),
                Verb::Start(_) | Verb::Note | Verb::Drop => false,
            }
    }

    /// The idempotency key of the comment on `issue`, left after the status change `after`
    /// ([`preceding_change`]): the same call with the same values leaves it once while the issue
    /// stays where it left it, wherever it runs, so where it ran is not part of it.
    fn key(&self, issue: &Issue, after: Option<&ActivityId>) -> String {
        let (call, status) = (self.call, self.status);
        let mut material = format!(
            "{}\n{}\n{status}\n{}\n{}\n{}\n",
            issue.id.as_ref(),
            call.verb.name(),
            call.message.as_deref().unwrap_or_default(),
            call.commit.as_ref().map_or("", AsRef::as_ref),
            after.map_or("", AsRef::as_ref),
        );
        match &call.verb {
            Verb::Review {
                round,
                pull_request,
            } => {
                let _ = write!(
                    material,
                    "{}\n{}",
                    round.map_or_default(|round| round.to_string()),
                    pull_request.as_deref().unwrap_or_default()
                );
            }
            Verb::Wait { on } => {
                for blocker in on {
                    let _ = writeln!(material, "{blocker}");
                }
            }
            Verb::Land { pull_request } => {
                let _ = write!(material, "{}", pull_request.as_deref().unwrap_or_default());
            }
            Verb::Start(_) | Verb::Note | Verb::Drop => {}
        }
        if let Some((from, to)) = self.rebound {
            let _ = write!(material, "\n{from}\n{to}");
        }
        format!("coflight-work-{}", sha256::hex(material.as_bytes()))
    }

    /// The comment's first line, the one Multica's inbox and notifications show: what the verb
    /// did, then the call's message, which says it for the people following the issue. A review
    /// is a round handed over or one reviewed and waiting to land, so its line names the round
    /// and leaves which to the message.
    fn headline(&self, text: &Text) -> String {
        let done = match &self.call.verb {
            Verb::Start(_) => text.work_started(self.branch),
            Verb::Review {
                round: Some(round), ..
            } => text.work_in_review_round(*round),
            Verb::Review { round: None, .. } => text.work_in_review(),
            Verb::Wait { .. } => text.work_waiting(),
            Verb::Note => text.work_noted(),
            Verb::Land { .. } => text.work_landed(),
            Verb::Drop => text.work_dropped(),
        };
        match (&self.call.verb, &self.call.message) {
            (Verb::Note, Some(message)) => message.clone(),
            (_, Some(message)) => format!("{done}: {message}"),
            (_, None) => format!("{done}."),
        }
    }

    /// As Multica shows it to the people following the issue, saying where the call ran.
    fn in_voice(&self, voice: &Voice) -> String {
        let (call, text) = (self.call, voice.text);
        let mut said = issue_comment::opening(&self.headline(text), &[]);
        let mut facts = Vec::new();
        if let Some((from, to)) = self.rebound {
            facts.push(text.work_branch_moved(from.as_str(), to.as_str()));
        }
        if let Some(commit) = &call.commit {
            facts.push(format!("commit: `{}`", commit.short()));
        }
        match &call.verb {
            Verb::Review {
                pull_request: Some(url),
                ..
            }
            | Verb::Land {
                pull_request: Some(url),
            } => facts.push(format!("pull request: {url}")),
            Verb::Wait { on } if !on.is_empty() => {
                let keys: Vec<String> = on.iter().map(ToString::to_string).collect();
                facts.push(text.work_waits_on(keys.join(", ")));
            }
            _ => {}
        }
        facts.extend(voice.fact());
        for fact in &facts {
            let _ = writeln!(said, "- {fact}");
        }
        if !facts.is_empty() {
            said.push('\n');
        }
        let left_in = call.verb.wanted().is_some().then_some(self.status);
        said + &marker(left_in, voice)
    }
}

impl Outcome {
    /// As `coflight work --format json` reports it.
    pub(crate) fn reported(&self) -> WorkOutcome {
        match self {
            Self::Skipped(skip) => WorkOutcome::Skipped(match skip {
                Skip::Detached => WorkSkip::Detached,
                Skip::OtherBranch { expected, current } => WorkSkip::OtherBranch {
                    expected: expected.clone(),
                    current: current.clone(),
                },
                Skip::NoIssue { branch } => WorkSkip::NoIssue {
                    branch: branch.clone(),
                },
                Skip::SeveralFinished { branch, keys } => WorkSkip::SeveralFinished {
                    branch: branch.clone(),
                    issues: keys.iter().map(ToString::to_string).collect(),
                },
            }),
            Self::Worked(worked) => {
                let issue = WorkedIssue {
                    issue: worked.key.to_string(),
                    project: worked.project.as_ref().map(ToString::to_string),
                    status: worked.status.to_string(),
                    commented: worked.comment.is_some(),
                };
                match &worked.change {
                    Change::Created => WorkOutcome::Created { issue },
                    Change::Moved { from } => WorkOutcome::Moved {
                        issue,
                        from: from.to_string(),
                    },
                    Change::Unchanged => WorkOutcome::Unchanged { issue },
                    Change::Left { wanted, left } => WorkOutcome::Left {
                        issue,
                        wanted: wanted.to_string(),
                        reason: match left {
                            Left::Backlog => LeftReason::Backlog,
                            Left::Workflow(_) => LeftReason::Workflow,
                            Left::Ended(_) => LeftReason::Ended,
                            Left::Unknown(_) => LeftReason::Unknown,
                        },
                    },
                }
            }
        }
    }
}

/// As the person or the tool that called the verb reads it.
impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let worked = match self {
            Self::Skipped(Skip::Detached) => {
                return f.write_str("Nothing written: HEAD is on no branch.");
            }
            Self::Skipped(Skip::OtherBranch { expected, current }) => {
                return write!(
                    f,
                    "Nothing written: HEAD is on `{current}`, not on `{expected}`."
                );
            }
            Self::Skipped(Skip::NoIssue { branch }) => {
                return write!(
                    f,
                    "Nothing written: no issue records the branch `{branch}` in this repository; `coflight work start` links one."
                );
            }
            Self::Skipped(Skip::SeveralFinished { branch, keys }) => {
                return write!(
                    f,
                    "Nothing written: {} all record the branch `{branch}` and all are finished, so none of them is its issue; `coflight work start` links the work on it now.",
                    keys.iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            Self::Worked(worked) => worked,
        };
        write!(f, "{worked}")
    }
}

/// What a call did to its issue, as a sentence or two.
impl fmt::Display for Worked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let worked = self;
        let key = &worked.key;
        if let Some((from, to)) = &worked.rebound {
            write!(
                f,
                "{key} records the branch `{to}` now, in place of `{from}`. "
            )?;
        }
        match &worked.change {
            Change::Created => write!(f, "Created {key} in `{}`.", worked.status)?,
            Change::Moved { from } => {
                write!(f, "Moved {key} from `{from}` to `{}`.", worked.status)?;
            }
            Change::Unchanged => write!(f, "{key} stays in `{}`.", worked.status)?,
            Change::Left { left, .. } => f.write_str(left.told(key).trim_start())?,
        }
        if let Some(member) = &worked.assigned {
            write!(f, " Assigned it to {member}.")?;
        }
        if let Some(item) = &worked.placed_under {
            write!(
                f,
                " Made it a sub-issue of its roadmap item's issue {item}."
            )?;
        }
        if let Some(area) = &worked.labelled {
            write!(
                f,
                " Put the label of its roadmap item's area, `{area}`, on it."
            )?;
        }
        if let Some(item) = &worked.moved_item {
            write!(
                f,
                " Moved its roadmap item's issue {item} to `in_progress`."
            )?;
        }
        if let Some((item, to)) = &worked.closed_item {
            write!(
                f,
                " Moved its roadmap item's issue {item} to `{to}` and said so on it: the roadmap no longer plans the item and every sub-issue of it is finished."
            )?;
        }
        if worked.comment.is_some() {
            f.write_str(" Its comment is on the issue.")?;
        }
        Ok(())
    }
}

/// The checkout and the fake `multica` the tests of the commands that keep issues share.
#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use coflight_contract::{WorkOutcome, WorkedIssue};
    use jiff::Timestamp;

    use super::*;
    use crate::agent_cli::tests::{
        CLAUDE_ID, CODEX_ID, in_both, in_claude_code, in_codex, outside,
    };
    use crate::publish::Publishing;

    /// A `multica` signed in as the member `profile` holds, whose issues are the folders
    /// `issues/<id>`, each holding its `key`, `number`, `title`, `status` and, when it has them,
    /// `description`, `project`, `blocked-by` (a key to a line), `pr-auto-complete`, `assignee` (a
    /// member's user id) or `assignee-agent` (an agent's id) and its metadata as `meta-<key>`, a
    /// string unless `numeric-<key>` marks it a number. A listing filters them by the statuses,
    /// project and metadata it names, and `issue children` lists those whose `parent` is the issue.
    /// A comment is saved as the issue's `comment-<n>` unless its idempotency key was given before,
    /// and refused once while `refuse-comment` is there. A status move and a saved comment are the
    /// issue's timeline, in the order they came. Each call is appended to `calls`; each metadata
    /// write and status move to `writes`, and a status move that would start a run is refused, as is
    /// the next one while `refuse-status` is there. While `refuse-metadata` is there, the next
    /// metadata write is refused; while `drop-create-answer` is, the next issue is created but its
    /// answer lost. As Multica does, it creates no issue while an unfinished one of the same project
    /// and parent has the same title, nor one from an empty description.
    /// When `race` names an issue, the first branch recorded is recorded for that issue at the same
    /// moment, as another checkout claiming it would. The workspace's labels are the files
    /// `labels/<id>`, each holding its name, and an issue's `labels` holds the ids on it, a line
    /// each. A label is created unless one has its name, and refused once while `refuse-label` is
    /// there; while `race-label` is, the next one is created by another at the same moment and its
    /// create refused. Creating, putting on and taking off a label are writes.
    const FAKE_MULTICA: &str = r#"#!/bin/bash
dir="${0%/*}"
printf '%s\n' "$*" >> "$dir/calls"
newline=$'\n' quote='"' backslash='\'
# These read the board with builtins alone: a listing reads each field of each issue, and a process
# for each would take most of a test's time.
#
# Sets `text` to standard input, without the newlines it ends with.
read_all() {
  text=''
  IFS= read -r -d '' text
  while [ "${text%"$newline"}" != "$text" ]; do text="${text%"$newline"}"; done
}
# Sets `text` to what the file holds, or to nothing, failing, when there is no file.
slurp() { text=''; [ -f "$1" ] && read_all < "$1"; }
holds() { slurp "$1"; [ "$text" = "$2" ]; }
# `slurp`, as the inside of a JSON string.
slurp_json() {
  slurp "$1" || return 1
  text=${text//"$backslash"/"$backslash$backslash"}
  text=${text//"$quote"/"$backslash$quote"}
  text=${text//"$newline"/"${backslash}n"}
}
# A field that is null when there is no file.
field() {
  if slurp_json "$2"; then printf '"%s": "%s", ' "$1" "$text"; else printf '"%s": null, ' "$1"; fi
}
meta() {
  local sep='' file field
  for file in "$1"/meta-*; do
    slurp_json "$file" || continue
    field="${file##*/meta-}"
    [ -f "$1/numeric-$field" ] || text="$quote$text$quote"
    printf '%s"%s": %s' "$sep" "$field" "$text"
    sep=', '
  done
}
blockers() {
  local sep='' key
  [ -f "$1/blocked-by" ] && while read -r key; do
    printf '%s{"id": "id-%s", "identifier": "%s", "closed": false}' "$sep" "$key" "$key"
    sep=', '
  done < "$1/blocked-by"
}
labelled() {
  local sep='' label
  [ -f "$1/labels" ] && while read -r label; do
    slurp_json "$dir/labels/$label"
    printf '%s{"id": "%s", "name": "%s"}' "$sep" "$label" "$text"
    sep=', '
  done < "$1/labels"
}
json() {
  slurp "$1/number"
  printf '{"id": "%s", "number": %s, ' "${1##*/}" "$text"
  field identifier "$1/key"
  field title "$1/title"
  field description "$1/description"
  field status "$1/status"
  field project_id "$1/project"
  field parent_issue_id "$1/parent"
  if [ -f "$1/assignee-agent" ]; then
    printf '"assignee_type": "agent", '; field assignee_id "$1/assignee-agent"
  elif [ -f "$1/assignee" ]; then
    printf '"assignee_type": "member", '; field assignee_id "$1/assignee"
  else
    printf '"assignee_type": null, "assignee_id": null, '
  fi
  printf '"metadata": {'; meta "$1"
  printf '}, "blocked_by": ['; blockers "$1"
  printf '], "labels": ['; labelled "$1"
  printf ']}'
}
# Sets `i` to the issue's folder.
find_issue() {
  for i in "$dir"/issues/*; do
    if [ "${i##*/}" = "$1" ] || holds "$i/key" "$1"; then return 0; fi
  done
  echo "no issue $1" >&2
  exit 1
}
case "$1 $2" in
  "issue list")
    shift 2
    statuses='' project='' key='' value=''
    while [ $# -gt 0 ]; do
      case "$1" in
        --status) statuses=",$2,"; shift 2 ;;
        --project) project="$2"; shift 2 ;;
        --metadata)
          pair=${2#"$quote"} pair=${pair%"$quote"} pair=${pair//"$quote$quote"/"$quote"}
          key="${pair%%=*}"; value=${pair#*=} value=${value#"$quote"} value=${value%"$quote"}
          shift 2 ;;
        *) shift ;;
      esac
    done
    sep=''
    printf '{"issues": ['
    for i in "$dir"/issues/*; do
      [ -d "$i" ] || continue
      slurp "$i/status"
      case "$statuses" in *",$text,"*) ;; *) continue ;; esac
      [ -z "$project" ] || holds "$i/project" "$project" || continue
      [ -z "$key" ] || holds "$i/meta-$key" "$value" || continue
      printf '%s' "$sep"; json "$i"
      sep=', '
    done
    printf '], "has_more": false}' ;;
  "issue get") find_issue "$3"; json "$i" ;;
  "issue children")
    sep=''
    printf '{"stages": [], "unstaged": ['
    for i in "$dir"/issues/*; do
      holds "$i/parent" "$3" || continue
      printf '%s' "$sep"; json "$i"
      sep=', '
    done
    printf ']}' ;;
  "issue create")
    title='' project='' parent=''
    previous=''
    for arg in "$@"; do
      case "$previous" in
        --title) title="$arg" ;;
        --project) project="$arg" ;;
        --parent) parent="$arg" ;;
      esac
      case "$arg" in
        --description-stdin)
          read_all; description="$text"
          [ -n "$description" ] || { echo "stdin content for --description-stdin is empty" >&2; exit 1; } ;;
      esac
      previous="$arg"
    done
    for i in "$dir"/issues/*; do
      [ -d "$i" ] || continue
      slurp "$i/status"
      case "$text" in done|cancelled) continue ;; esac
      holds "$i/title" "$title" && holds "$i/project" "$project" && holds "$i/parent" "$parent" || continue
      echo "Active duplicate issue exists: $(cat "$i/key") $title (status: $(cat "$i/status")). Set allow_duplicate=true or use --allow-duplicate to create another." >&2
      exit 1
    done
    slurp "$dir/next" || text=20
    n="$text"
    echo $((n + 1)) > "$dir/next"
    i="$dir/issues/issue-$n"
    mkdir -p "$i"
    printf 'APP-%s' "$n" > "$i/key"
    printf '%s' "$n" > "$i/number"
    printf 'todo' > "$i/status"
    shift 2
    while [ $# -gt 0 ]; do
      case "$1" in
        --title) printf '%s' "$2" > "$i/title"; shift 2 ;;
        --description-stdin) printf '%s' "$description" > "$i/description"; shift ;;
        --project) printf '%s' "$2" > "$i/project"; shift 2 ;;
        --status) printf '%s' "$2" > "$i/status"; shift 2 ;;
        --pr-auto-complete) printf '%s' "$2" > "$i/pr-auto-complete"; shift 2 ;;
        --assignee-id) printf '%s' "$2" > "$i/assignee"; shift 2 ;;
        --parent) printf '%s' "$2" > "$i/parent"; shift 2 ;;
        *) shift ;;
      esac
    done
    if [ -f "$dir/drop-create-answer" ]; then
      rm "$dir/drop-create-answer"; echo "connection reset" >&2; exit 1
    fi
    json "$i" ;;
  "issue update")
    find_issue "$3"
    shift 3
    while [ $# -gt 0 ]; do
      case "$1" in
        --title) printf '%s' "$2" > "$i/title"; shift 2 ;;
        --description-stdin) cat > "$i/description"; shift ;;
        --pr-auto-complete) printf '%s' "$2" > "$i/pr-auto-complete"; shift 2 ;;
        --blocked-by) echo "$2" >> "$i/blocked-by"; shift 2 ;;
        --assignee-id) printf '%s' "$2" > "$i/assignee"; shift 2 ;;
        --parent) printf '%s' "$2" > "$i/parent"; shift 2 ;;
        *) echo "unexpected: $1" >&2; exit 1 ;;
      esac
    done ;;
  "issue status")
    [ "$5" = --no-start ] || { echo "a run would start" >&2; exit 1; }
    if [ -f "$dir/refuse-status" ]; then
      rm "$dir/refuse-status"; echo "refused" >&2; exit 1
    fi
    find_issue "$3"
    echo "status ${i##*/} $4" >> "$dir/writes"
    slurp "$dir/activities" || text=0
    n=$((text + 1))
    echo "$n" > "$dir/activities"
    slurp "$i/status"
    printf '{"type": "activity", "id": "activity-%s", "actor_type": "member", "actor_id": "user-lee", "created_at": "2026-12-06T10:00:00Z", "action": "status_changed", "details": {"from": "%s", "to": "%s"}}\n' \
      "$n" "$text" "$4" >> "$i/timeline"
    printf '%s' "$4" > "$i/status" ;;
  "issue metadata")
    if [ -f "$dir/refuse-metadata" ]; then
      rm "$dir/refuse-metadata"; echo "refused" >&2; exit 1
    fi
    find_issue "$4"
    echo "$3 ${i##*/} $6" >> "$dir/writes"
    case "$3" in
      set)
        printf '%s' "$8" > "$i/meta-$6"
        if [ "${10}" = number ]; then : > "$i/numeric-$6"; elif [ -f "$i/numeric-$6" ]; then rm "$i/numeric-$6"; fi
        if [ "$6" = coflight.branch ] && [ -f "$dir/race" ]; then
          other="$dir/issues/$(cat "$dir/race")"
          rm "$dir/race"
          printf '%s' "$8" > "$other/meta-coflight.branch"
          cp "$i/meta-coflight.repository" "$other/"
        fi ;;
      delete) rm -f "$i/meta-$6" "$i/numeric-$6" ;;
    esac ;;
  "issue comment")
    if [ "$3" = list ]; then
      find_issue "$4"
      printf '[%s]' "$(sed -n '/"type": "comment"/s/"actor_/"author_/gp' "$i/timeline" | paste -sd, -)"
      exit
    fi
    [ "$3" = add ] || { echo "unexpected: $*" >&2; exit 1; }
    if [ -f "$dir/refuse-comment" ]; then
      rm "$dir/refuse-comment"; cat > /dev/null; echo "refused" >&2; exit 1
    fi
    find_issue "$4"
    key=''; [ "$6" = --idempotency-key ] && key="$7"
    slurp "$dir/keys"
    if [ -n "$key" ] && [[ "$newline$text$newline" = *"$newline$key$newline"* ]]; then
      cat > /dev/null
    else
      [ -z "$key" ] || echo "$key" >> "$dir/keys"
      n=1
      while [ -f "$i/comment-$n" ]; do n=$((n + 1)); done
      cat > "$i/comment-$n"
      slurp_json "$i/comment-$n"
      printf '{"type": "comment", "id": "comment-%s-%s", "actor_type": "member", "actor_id": "user-lee", "created_at": "2026-12-06T10:00:00Z", "updated_at": "2026-12-06T10:00:00Z", "content": "%s"}\n' \
        "${i##*/}" "$n" "$text" >> "$i/timeline"
    fi
    printf '{"id": "c-1", "revision": 1}' ;;
  "label list")
    sep=''
    printf '['
    for label in "$dir"/labels/*; do
      slurp_json "$label" || continue
      printf '%s{"id": "%s", "name": "%s"}' "$sep" "${label##*/}" "$text"
      sep=', '
    done
    printf ']' ;;
  "label create")
    for label in "$dir"/labels/*; do
      [ -f "$label" ] && holds "$label" "$4" || continue
      echo "a label named $4 exists" >&2; exit 1
    done
    if [ -f "$dir/refuse-label" ]; then
      rm "$dir/refuse-label"; echo "refused" >&2; exit 1
    fi
    mkdir -p "$dir/labels"
    slurp "$dir/next-label" || text=1
    n="$text"
    echo $((n + 1)) > "$dir/next-label"
    printf '%s' "$4" > "$dir/labels/label-$n"
    if [ -f "$dir/race-label" ]; then
      rm "$dir/race-label"; echo "a label named $4 exists" >&2; exit 1
    fi
    echo "label create label-$n $4 $6" >> "$dir/writes"
    printf '{"id": "label-%s", "name": "%s", "color": "%s"}' "$n" "$4" "$6" ;;
  "issue label")
    find_issue "$4"
    [ -f "$dir/labels/$5" ] || { echo "no label $5" >&2; exit 1; }
    echo "label $3 ${i##*/} $5" >> "$dir/writes"
    kept=''
    [ -f "$i/labels" ] && while read -r label; do
      [ "$label" = "$5" ] || kept="$kept$label$newline"
    done < "$i/labels"
    [ "$3" = remove ] || kept="$kept$5$newline"
    printf '%s' "$kept" > "$i/labels"
    printf '[]' ;;
  "issue timeline")
    find_issue "$3"
    printf '['
    slurp "$i/timeline"
    text=${text//"$newline"/,}
    printf '%s]' "$text" ;;
  "issue-status list")
    printf '['
    sep=''
    for status in backlog todo in_progress in_review blocked done cancelled; do
      printf '%s{"key": "%s", "category": "%s"}' "$sep" "$status" "$status"
      sep=', '
    done
    printf ']' ;;
  "project list") cat "$dir/projects" ;;
  "workspace member") cat "$dir/members" ;;
  "user profile") cat "$dir/profile" ;;
  "project resource") cat "$dir/resources-$4" 2>/dev/null || echo '[]' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    pub(crate) const BRANCH: &str = "feature/sign-in";

    /// A checkout on [`BRANCH`] cloned from a remote whose default branch is `main`, and the fake
    /// `multica` beside it, whose project `project-3` lists the remote and `project-4` does not,
    /// whose members are Kim and Lee, and which is signed in as Lee.
    pub(crate) struct Board {
        pub(crate) root: tempfile::TempDir,
        pub(crate) work: PathBuf,
        pub(crate) git: Git,
        pub(crate) multica: Multica,
    }

    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// Commits everything in `work`, on `main`, and pushes it.
    fn land(work: &Path) {
        git(work, &["add", "--all"]);
        git(
            work,
            &[
                "-c",
                "user.name=Someone",
                "-c",
                "user.email=someone@example.com",
                "commit",
                "--quiet",
                "--message",
                "landed",
            ],
        );
        git(work, &["push", "--quiet", "origin", "main"]);
    }

    impl Board {
        pub(crate) fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path();
            git(
                dir,
                &[
                    "init",
                    "--quiet",
                    "--bare",
                    "--initial-branch=main",
                    "remote.git",
                ],
            );
            git(dir, &["clone", "--quiet", "remote.git", "work"]);
            let work = dir.join("work");
            fs::write(work.join("coflight.toml"), "version = 0\n").unwrap();
            land(&work);
            git(&work, &["remote", "set-head", "origin", "--auto"]);
            git(&work, &["switch", "--quiet", "--create", BRANCH]);
            let url = git(&work, &["remote", "get-url", "origin"]);
            fs::write(
                dir.join("projects"),
                r#"[{"id": "project-3", "title": "App", "visibility": "workspace"}, {"id": "project-4", "title": "Billing", "visibility": "workspace"}]"#,
            )
            .unwrap();
            fs::write(
                dir.join("resources-project-3"),
                format!(
                    r#"[{{"resource_type": "github_repo", "resource_ref": {{"url": "{url}"}}}}]"#
                ),
            )
            .unwrap();
            fs::write(
                dir.join("members"),
                r#"[{"user_id": "user-kim", "name": "Kim"}, {"user_id": "user-lee", "name": "Lee"}]"#,
            )
            .unwrap();
            fs::write(dir.join("profile"), r#"{"id": "user-lee", "name": "Lee"}"#).unwrap();
            fs::create_dir(dir.join("issues")).unwrap();
            let multica = dir.join("multica");
            fs::write(&multica, FAKE_MULTICA).unwrap();
            fs::set_permissions(&multica, fs::Permissions::from_mode(0o755)).unwrap();
            Self {
                git: Git::discover(&work).unwrap(),
                multica: Multica::new(multica),
                work,
                root,
            }
        }

        /// Lands `contract` as the repository's contract on `main`, leaving the checkout on
        /// [`BRANCH`], which started before it.
        pub(crate) fn declares(&self, contract: &str) {
            git(&self.work, &["switch", "--quiet", "main"]);
            fs::write(self.work.join("coflight.toml"), contract).unwrap();
            land(&self.work);
            git(&self.work, &["switch", "--quiet", BRANCH]);
        }

        /// Adds the issue `APP-<number>` of `project-3` in `status`, recording `branch` in the
        /// checkout's repository when one is given.
        pub(crate) fn issue(&self, number: u32, status: &str, branch: Option<&str>) {
            let issue = self.root.path().join(format!("issues/issue-{number}"));
            fs::create_dir(&issue).unwrap();
            fs::write(issue.join("key"), format!("APP-{number}")).unwrap();
            fs::write(issue.join("number"), number.to_string()).unwrap();
            fs::write(issue.join("title"), "Sign-in").unwrap();
            fs::write(issue.join("status"), status).unwrap();
            fs::write(issue.join("project"), "project-3").unwrap();
            if let Some(branch) = branch {
                fs::write(issue.join("meta-coflight.branch"), branch).unwrap();
                fs::write(
                    issue.join("meta-coflight.repository"),
                    self.git.repository().unwrap().as_str(),
                )
                .unwrap();
            }
        }

        /// What the issue `APP-<number>` keeps in `file`, if anything.
        pub(crate) fn read(&self, number: u32, file: &str) -> Option<String> {
            fs::read_to_string(
                self.root
                    .path()
                    .join(format!("issues/issue-{number}/{file}")),
            )
            .ok()
        }

        fn comments(&self, number: u32) -> Vec<String> {
            (1..)
                .map_while(|n| self.read(number, &format!("comment-{n}")))
                .collect()
        }

        pub(crate) fn writes(&self) -> String {
            fs::read_to_string(self.root.path().join("writes")).unwrap_or_default()
        }

        /// Adds the workspace label `name`, whose id is `id`.
        pub(crate) fn label(&self, id: &str, name: &str) {
            let labels = self.root.path().join("labels");
            fs::create_dir_all(&labels).unwrap();
            fs::write(labels.join(id), name).unwrap();
        }

        /// The names of the labels on `APP-<number>`, in the order they were put on.
        pub(crate) fn labels(&self, number: u32) -> Vec<String> {
            self.read(number, "labels")
                .unwrap_or_default()
                .lines()
                .map(|id| fs::read_to_string(self.root.path().join("labels").join(id)).unwrap())
                .collect()
        }

        pub(crate) fn calls(&self) -> String {
            fs::read_to_string(self.root.path().join("calls")).unwrap_or_default()
        }

        /// What `call` does when a person calls it outside any agent session.
        fn run(&self, call: &Call) -> Result<Outcome, WorkError> {
            self.run_in(call, outside())
        }

        fn run_in(&self, call: &Call, ran_in: RanIn) -> Result<Outcome, WorkError> {
            run(&self.git, &self.multica, call, ran_in)
        }

        fn worked(&self, call: &Call) -> Worked {
            self.worked_in(call, outside())
        }

        fn worked_in(&self, call: &Call, ran_in: RanIn) -> Worked {
            match self.run_in(call, ran_in).unwrap() {
                Outcome::Worked(worked) => *worked,
                skipped @ Outcome::Skipped(_) => panic!("{skipped}"),
            }
        }
    }

    pub(crate) fn now() -> Timestamp {
        "2026-12-06T10:00:00Z".parse().unwrap()
    }

    fn call(verb: Verb) -> Call {
        Call {
            verb,
            expected_branch: None,
            message: None,
            commit: None,
        }
    }

    fn start(start: Start) -> Call {
        call(Verb::Start(start))
    }

    fn status(key: &str) -> StatusKey {
        StatusKey::from(key)
    }

    #[test]
    fn start_creates_the_issue_of_a_branch_once_in_the_one_project_listing_the_repository() {
        let board = Board::new();
        let starting = |assignee: &str| {
            start(Start {
                title: Some("Sign-in".to_owned()),
                description: Some(Description::Markdown(
                    "People sign in with a passkey.".to_owned(),
                )),
                assignee: Some(assignee.to_owned()),
                placement: Placement::UnderNoItem,
                ..Start::default()
            })
        };

        let outcome = board.run(&starting("kim")).unwrap();
        assert_eq!(
            outcome.to_string(),
            "Created APP-20 in `in_progress`. Assigned it to Kim. Its comment is on the issue."
        );
        assert_eq!(
            outcome.reported(),
            WorkOutcome::Created {
                issue: WorkedIssue {
                    issue: "APP-20".to_owned(),
                    project: Some("project-3".to_owned()),
                    status: "in_progress".to_owned(),
                    commented: true,
                }
            }
        );
        assert_eq!(
            [
                "status",
                "project",
                "description",
                "pr-auto-complete",
                "assignee",
                "meta-coflight.branch"
            ]
            .map(|file| board.read(20, file)),
            [
                "in_progress",
                "project-3",
                "People sign in with a passkey.",
                "off",
                "user-kim",
                BRANCH
            ]
            .map(|text| Some(text.to_owned()))
        );
        let comments = board.comments(20);
        assert_eq!(comments.len(), 1);
        assert_eq!(
            comments[0],
            format!(
                "{}\n\n{}",
                started_on_branch(),
                marker::block(KIND, "version=0 status=in_progress")
            )
        );

        let writes = board.writes();
        let again = board.worked(&starting("lee"));
        assert_eq!(
            (
                again.key.as_ref(),
                again.change,
                again.comment.is_some(),
                again.assigned
            ),
            ("APP-20", Change::Unchanged, false, None)
        );
        assert_eq!(board.read(20, "assignee").as_deref(), Some("user-kim"));
        assert_eq!(board.writes(), writes);
        assert_eq!(board.comments(20).len(), 1);
        assert!(!board.calls().contains("issue update"), "{}", board.calls());
    }

    #[test]
    fn start_assigns_a_linked_issue_only_while_it_has_no_assignee_and_names_no_member_by_guess() {
        let board = Board::new();
        board.issue(7, "todo", Some(BRANCH));
        let assigning = |assignee: &str| {
            start(Start {
                assignee: Some(assignee.to_owned()),
                ..Start::default()
            })
        };

        assert!(matches!(
            board.run(&assigning("Le")),
            Err(WorkError::Multica(MulticaError::NoMemberNamed { .. }))
        ));
        assert_eq!(board.writes(), "");
        assert_eq!(board.read(7, "assignee"), None);

        let outcome = board.run(&assigning("lee")).unwrap();
        assert_eq!(
            outcome.to_string(),
            "Moved APP-7 from `todo` to `in_progress`. Assigned it to Lee. Its comment is on the issue."
        );
        assert_eq!(board.read(7, "assignee").as_deref(), Some("user-lee"));
        assert_eq!(board.worked(&assigning("kim")).assigned, None);
        assert_eq!(board.read(7, "assignee").as_deref(), Some("user-lee"));
    }

    #[test]
    fn start_assigns_an_issue_with_no_assignee_to_the_signed_in_member_and_leaves_any_assignee_as_it_is()
     {
        let board = Board::new();
        let issues = board.root.path().join("issues");
        for (number, file, assignee) in [
            (7, "assignee", "user-kim"),
            (8, "assignee-agent", "agent-1"),
        ] {
            let branch = format!("feature/{number}");
            board.issue(number, "todo", Some(&branch));
            fs::write(issues.join(format!("issue-{number}/{file}")), assignee).unwrap();
            git(&board.work, &["switch", "--quiet", "--create", &branch]);
            assert_eq!(board.worked(&start(Start::default())).assigned, None);
            assert_eq!(board.read(number, file).as_deref(), Some(assignee));
        }
        let calls = board.calls();
        assert!(
            !calls.contains("issue update") && !calls.contains("user profile"),
            "{calls}"
        );

        board.issue(9, "todo", Some("feature/9"));
        git(&board.work, &["switch", "--quiet", "--create", "feature/9"]);
        let outcome = board.run(&start(Start::default())).unwrap();
        assert_eq!(
            outcome.to_string(),
            "Moved APP-9 from `todo` to `in_progress`. Assigned it to Lee. Its comment is on the issue."
        );
        assert_eq!(board.read(9, "assignee").as_deref(), Some("user-lee"));
    }

    #[test]
    fn start_in_a_run_assigns_only_the_member_it_names() {
        let board = Board::new();
        board.issue(7, "todo", Some(BRANCH));
        let started = board.worked_in(&start(Start::default()), RanIn::Run);
        assert_eq!(
            (started.change, started.assigned),
            (
                Change::Moved {
                    from: status("todo")
                },
                None
            )
        );
        assert_eq!(board.read(7, "assignee"), None);
        assert!(!board.calls().contains("user profile"), "{}", board.calls());

        let named = board.worked_in(
            &start(Start {
                assignee: Some("kim".to_owned()),
                ..Start::default()
            }),
            RanIn::Run,
        );
        assert_eq!(named.assigned.as_deref(), Some("Kim"));
    }

    #[test]
    fn an_issue_is_written_in_the_language_the_base_branch_declares_now() {
        let board = Board::new();
        board.declares("version = 0\nlanguage = \"ko\"\n");
        let lines = |line: &str| vec![line.to_owned()];
        let started = board.worked(&start(Start {
            title: Some("Sign-in".to_owned()),
            description: Some(Description::Brief(Box::new(Brief {
                background: lines("비밀번호로만 로그인합니다."),
                goal: lines("이메일 링크로 로그인합니다."),
                non_goals: Vec::new(),
                impact: lines("앱 사용자"),
                acceptance_criteria: lines("링크로 로그인됩니다."),
            }))),
            placement: Placement::UnderNoItem,
            ..Start::default()
        }));
        assert_eq!(started.change, Change::Created);
        assert_eq!(
            board.read(20, "description").as_deref(),
            Some(
                "### 배경\n- 비밀번호로만 로그인합니다.\n\n### 목표\n- 이메일 링크로 로그인합니다.\n\n### 영향\n- 앱 사용자\n\n### 완료 조건\n1. 링크로 로그인됩니다."
            )
        );
        let said = board.comments(20);
        assert!(
            said[0].starts_with(&format!("`{BRANCH}`에서 작업을 진행합니다.\n")),
            "{said:?}"
        );
    }

    #[test]
    fn a_verb_s_comment_says_which_agent_sessions_it_ran_in_and_its_marker_keeps_their_ids() {
        let board = Board::new();
        board.issue(7, "in_progress", Some(BRANCH));
        for (n, (ran_in, fact, fields)) in [
            (
                in_claude_code(),
                Some("- Session: Claude Code `1a5b3c47`"),
                format!(" claude_code={CLAUDE_ID}"),
            ),
            (
                in_codex(),
                Some("- Session: Codex `3a4b5c6d`"),
                format!(" codex={CODEX_ID}"),
            ),
            (
                in_both(),
                Some("- Session: Claude Code `1a5b3c47`, Codex `3a4b5c6d`"),
                format!(" claude_code={CLAUDE_ID} codex={CODEX_ID}"),
            ),
            (outside(), None, String::new()),
            (RanIn::Run, None, String::new()),
        ]
        .into_iter()
        .enumerate()
        {
            let message = format!("Record {n}.");
            board.worked_in(
                &Call {
                    message: Some(message.clone()),
                    ..call(Verb::Note)
                },
                ran_in,
            );
            let facts = fact.map_or_else(String::new, |fact| format!("{fact}\n\n"));
            assert_eq!(
                board.comments(7)[n],
                format!(
                    "{message}\n\n{facts}{}",
                    marker::block(KIND, &format!("version=0{fields}"))
                )
            );
        }
    }

    #[test]
    fn the_same_call_from_another_agent_session_writes_nothing() {
        let board = Board::new();
        board.issue(7, "in_progress", Some(BRANCH));
        let review = Call {
            commit: CommitSha::parse("abc1234def5678901234567890abcdef12345678"),
            ..call(Verb::Review {
                round: Some(1),
                pull_request: None,
            })
        };
        board.worked_in(&review, in_claude_code());
        let (writes, comments) = (board.writes(), board.comments(7));
        assert_eq!(comments.len(), 1);
        for ran_in in [in_codex(), in_both(), outside(), RanIn::Run] {
            assert_eq!(board.worked_in(&review, ran_in).change, Change::Unchanged);
        }
        assert_eq!(board.writes(), writes);
        assert_eq!(board.comments(7), comments);
    }

    #[test]
    fn a_checkout_reads_what_was_said_since_the_last_report_before_its_own_first_one() {
        let board = Board::new();
        board.issue(7, "in_review", Some(BRANCH));
        let said = |id: &str, at: &str, content: &str| {
            format!(
                r#"{{"type": "comment", "id": "{id}", "actor_type": "member", "actor_id": "user-kim", "created_at": "2026-12-06T{at}:00Z", "updated_at": "2026-12-06T{at}:00Z", "content": {}}}"#,
                serde_json::json!(content)
            ) + "\n"
        };
        fs::write(
            board.root.path().join("issues/issue-7/timeline"),
            said("before", "07:00", "Answered in the review.")
                + &said("review", "08:00", &marker::block(KIND, "version=0"))
                + &said("asked", "09:00", "Keep the old link too."),
        )
        .unwrap();

        board.worked(&start(Start::default()));
        board.worked(&Call {
            message: Some("Paused.".to_owned()),
            ..call(Verb::Note)
        });
        assert_eq!(board.comments(7).len(), 2);

        let read = new_comments::of_worktrees(&board.git, &board.multica, false)
            .unwrap()
            .to_string();
        assert!(
            read.contains("Keep the old link too.")
                && !read.contains("Answered in the review.")
                && !read.contains("Paused."),
            "{read}"
        );
    }

    fn creations(board: &Board) -> usize {
        board.calls().matches("issue create").count()
    }

    /// Makes `APP-<number>` the issue of the roadmap item `key`, known also by `refs`.
    fn item(board: &Board, number: u32, key: &str, refs: &str) {
        board.issue(number, "todo", None);
        let issue = board.root.path().join(format!("issues/issue-{number}"));
        fs::write(issue.join("title"), key).unwrap();
        fs::write(issue.join("meta-coflight.roadmap_item"), key).unwrap();
        fs::write(issue.join("meta-coflight.roadmap_refs"), refs).unwrap();
        fs::write(
            issue.join("meta-coflight.repository"),
            board.git.repository().unwrap().as_str(),
        )
        .unwrap();
    }

    #[test]
    fn start_under_a_roadmap_item_creates_a_sub_issue_of_its_issue_and_starts_that_once() {
        let board = Board::new();
        item(&board, 5, "sign-in", r#"["plan-auth"]"#);
        item(&board, 6, "reset", r#"["plan-auth"]"#);
        board.issue(7, "todo", None);
        fs::write(
            board
                .root
                .path()
                .join("issues/issue-7/meta-coflight.repository"),
            board.git.repository().unwrap().as_str(),
        )
        .unwrap();
        let under = |parent: &str| {
            start(Start {
                title: Some("Sign-in form".to_owned()),
                placement: Placement::UnderItem(parent.to_owned()),
                ..Start::default()
            })
        };

        for (parent, refused) in [
            (
                "plan-auth",
                "`plan-auth` is the key or a ref of several roadmap items, whose issues are APP-5, APP-6",
            ),
            (
                "export",
                "no unfinished issue of this repository keeps a roadmap item whose key or ref is `export`",
            ),
            // The key the board shows for the item's issue names the item to use instead.
            (
                "app-5",
                "`APP-5` is the issue of the roadmap item `sign-in`, and `--parent` takes the item's key: give `--parent sign-in`",
            ),
            ("APP-7", "`APP-7` is an issue that keeps no roadmap item"),
        ] {
            let error = board.run(&under(parent)).unwrap_err().to_string();
            assert!(error.starts_with(refused), "{error}");
        }
        assert_eq!(board.writes(), "");

        let created = board.run(&under("sign-in")).unwrap();
        assert!(
            created
                .to_string()
                .ends_with("Moved its roadmap item's issue APP-5 to `in_progress`. Its comment is on the issue."),
            "{created}"
        );
        assert_eq!(
            [
                board.read(20, "parent"),
                board.read(20, "project"),
                board.read(5, "status"),
                board.read(20, "assignee"),
                board.read(5, "assignee"),
            ],
            [
                Some("issue-5".to_owned()),
                Some("project-3".to_owned()),
                Some("in_progress".to_owned()),
                Some("user-lee".to_owned()),
                None
            ]
        );
        let again = board.worked(&under("sign-in"));
        assert_eq!((again.change, again.moved_item), (Change::Unchanged, None));

        let refused = board.run(&under("reset")).unwrap_err();
        assert!(
            matches!(refused, WorkError::UnderAnother { .. }),
            "{refused}"
        );
    }

    #[test]
    fn start_under_a_roadmap_item_puts_the_label_of_the_item_s_area_on_the_issue_once() {
        let board = Board::new();
        item(&board, 5, "sign-in", "[]");
        item(&board, 6, "reset", "[]");
        fs::write(
            board
                .root
                .path()
                .join("issues/issue-5/meta-coflight.roadmap_area"),
            "Accounts",
        )
        .unwrap();
        let under = |parent: &str| {
            start(Start {
                title: Some(format!("{parent} form")),
                placement: Placement::UnderItem(parent.to_owned()),
                ..Start::default()
            })
        };

        let created = board.run(&under("sign-in")).unwrap();
        assert!(
            created
                .to_string()
                .contains(" Put the label of its roadmap item's area, `Accounts`, on it."),
            "{created}"
        );
        assert_eq!(
            (board.labels(20), board.labels(5)),
            (vec!["Accounts".to_owned()], Vec::<String>::new())
        );
        let writes = board.writes();
        assert_eq!(board.worked(&under("sign-in")).labelled, None);
        assert_eq!(board.writes(), writes);

        // Work under an item in no area gets no label.
        git(
            &board.work,
            &["switch", "--quiet", "--create", "feature/reset"],
        );
        let called = board.calls().len();
        assert_eq!(board.worked(&under("reset")).labelled, None);
        assert!(
            !board.calls()[called..].contains("label"),
            "{}",
            board.calls()
        );
    }

    #[test]
    fn start_under_a_roadmap_item_makes_the_issue_the_branch_records_a_sub_issue_of_its_issue() {
        let board = Board::new();
        item(&board, 5, "sign-in", "[]");
        board.issue(7, "in_progress", Some(BRANCH));

        let placed = board
            .run(&start(Start {
                placement: Placement::UnderItem("sign-in".to_owned()),
                ..Start::default()
            }))
            .unwrap();
        assert!(
            placed.to_string().contains(
                "Made it a sub-issue of its roadmap item's issue APP-5. Moved its roadmap item's issue APP-5 to `in_progress`."
            ),
            "{placed}"
        );
        assert_eq!(
            [board.read(7, "parent"), board.read(5, "status")],
            [Some("issue-5".to_owned()), Some("in_progress".to_owned())]
        );
    }

    #[test]
    fn start_creates_an_issue_only_when_told_whether_its_work_is_roadmap_work() {
        let board = Board::new();
        let titled = |placement| {
            start(Start {
                title: Some("Sign-in".to_owned()),
                placement,
                ..Start::default()
            })
        };

        let refused = board.run(&titled(Placement::Unsaid)).unwrap_err();
        let message = refused.to_string();
        assert!(
            matches!(refused, WorkError::PlacementNotSaid(_))
                && message.contains("--parent <item>")
                && message.contains("--no-parent"),
            "{message}"
        );
        let calls = board.calls();
        assert!(
            [
                "issue create",
                "issue update",
                "issue comment",
                "issue metadata",
                "issue status"
            ]
            .iter()
            .all(|write| !calls.contains(write)),
            "{calls}"
        );
        assert!(!board.work.join(".git/coflight/work-start").exists());

        let created = board.worked(&titled(Placement::UnderNoItem));
        assert_eq!(
            (
                created.key.as_ref(),
                created.change,
                board.read(20, "parent")
            ),
            ("APP-20", Change::Created, None)
        );
        let again = board.worked(&titled(Placement::Unsaid));
        assert_eq!(
            (again.key.as_ref(), again.change),
            ("APP-20", Change::Unchanged)
        );

        git(
            &board.work,
            &["switch", "--quiet", "--create", "feature/reset"],
        );
        board.issue(7, "todo", None);
        let linked = board.worked(&start(Start {
            issue: Some("APP-7".to_owned()),
            ..Start::default()
        }));
        assert_eq!(linked.key.as_ref(), "APP-7");
        assert_eq!(creations(&board), 1);
    }

    #[test]
    fn a_start_stopped_before_recording_the_branch_of_its_issue_is_finished_by_the_next_one() {
        let board = Board::new();
        let creating = start(Start {
            title: Some("Sign-in".to_owned()),
            placement: Placement::UnderNoItem,
            ..Start::default()
        });
        fs::write(board.root.path().join("refuse-metadata"), "").unwrap();
        assert!(matches!(
            board.run(&creating),
            Err(WorkError::Unrecorded { .. })
        ));
        assert_eq!(
            [
                board.read(20, "status"),
                board.read(20, "meta-coflight.branch")
            ],
            [Some("in_progress".to_owned()), None]
        );

        let finished = board.worked(&start(Start::default()));
        assert_eq!(
            (finished.key.as_ref(), finished.change),
            ("APP-20", Change::Created)
        );
        assert_eq!(
            board.read(20, "meta-coflight.branch").as_deref(),
            Some(BRANCH)
        );
        assert_eq!(creations(&board), 1);
        assert_eq!(board.worked(&creating).change, Change::Unchanged);
    }

    #[test]
    fn landing_the_last_sub_issue_of_an_item_the_roadmap_no_longer_plans_closes_its_issue() {
        let board = Board::new();
        item(&board, 5, "sign-in", "[]");
        let issues = board.root.path().join("issues");
        let left = issues.join("issue-5/meta-coflight.roadmap_left");
        fs::write(&left, "2026-12-06T09:00:00Z").unwrap();
        board.issue(7, "in_progress", Some(BRANCH));
        board.issue(8, "in_progress", Some("feature/reset"));
        for number in [7, 8] {
            fs::write(issues.join(format!("issue-{number}/parent")), "issue-5").unwrap();
        }
        let land = call(Verb::Land { pull_request: None });

        assert_eq!(board.worked(&land).closed_item, None);
        fs::write(issues.join("issue-8/status"), "done").unwrap();
        fs::remove_file(&left).unwrap();
        assert_eq!(board.worked(&land).closed_item, None);
        assert_eq!(board.read(5, "status").as_deref(), Some("todo"));

        fs::write(&left, "2026-12-06T09:00:00Z").unwrap();
        let landed = board.run(&land).unwrap();
        assert!(
            landed.to_string().ends_with(
                "Moved its roadmap item's issue APP-5 to `done` and said so on it: the roadmap no longer plans the item and every sub-issue of it is finished."
            ),
            "{landed}"
        );
        assert_eq!(
            (board.read(5, "status"), board.comments(5)),
            (
                Some("done".to_owned()),
                vec![
                    "/note The roadmap no longer plans this item and every sub-issue is finished, so this moves the issue to `done`.\n\n```coflight\nclosed version=0 to=done\n```\n"
                        .to_owned()
                ]
            )
        );
    }

    #[test]
    fn a_stopped_start_is_finished_only_by_one_asking_for_the_project_and_item_its_issue_is_in() {
        let board = Board::new();
        item(&board, 5, "sign-in", "[]");
        item(&board, 6, "reset", "[]");
        let titled = |placement: Placement, project: Option<&str>| {
            start(Start {
                title: Some("Sign-in form".to_owned()),
                placement,
                project: project.map(str::to_owned),
                ..Start::default()
            })
        };
        let under = |key: &str| Placement::UnderItem(key.to_owned());
        fs::write(board.root.path().join("refuse-metadata"), "").unwrap();
        assert!(matches!(
            board.run(&titled(under("sign-in"), None)),
            Err(WorkError::Unrecorded { .. })
        ));
        let stopped = board.writes();

        for (asked, refused) in [
            (
                titled(under("reset"), None),
                "APP-20 is not a sub-issue of APP-6",
            ),
            (
                titled(Placement::UnderNoItem, None),
                "APP-20 is a sub-issue of another issue, and --no-parent says the work goes under none",
            ),
            (
                titled(Placement::Unsaid, Some("Billing")),
                "APP-20 is in project-3, not in the project --project names",
            ),
        ] {
            let error = board.run(&asked).unwrap_err();
            assert!(
                matches!(error, WorkError::NotAdoptable { .. })
                    && error.to_string().contains(refused),
                "{error}"
            );
        }
        assert_eq!(board.writes(), stopped);

        let finished = board.worked(&titled(under("sign-in"), None));
        assert_eq!(
            (
                finished.key.as_ref(),
                finished.change,
                finished.moved_item.as_ref().map(AsRef::as_ref)
            ),
            ("APP-20", Change::Created, Some("APP-5"))
        );
        assert_eq!(
            board.read(20, "meta-coflight.branch").as_deref(),
            Some(BRANCH)
        );
    }

    #[test]
    fn a_checkout_that_cannot_keep_the_receipt_still_creates_the_issue_and_records_the_branch() {
        let board = Board::new();
        let receipts = board.work.join(".git/coflight/work-start");
        fs::create_dir_all(&receipts).unwrap();
        fs::set_permissions(&receipts, fs::Permissions::from_mode(0o555)).unwrap();

        let created = board.worked(&start(Start {
            title: Some("Sign-in".to_owned()),
            placement: Placement::UnderNoItem,
            ..Start::default()
        }));
        fs::set_permissions(&receipts, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            (created.key.as_ref(), created.change),
            ("APP-20", Change::Created)
        );
        assert_eq!(
            board.read(20, "meta-coflight.branch").as_deref(),
            Some(BRANCH)
        );
    }

    #[test]
    fn an_issue_a_stopped_start_left_is_not_taken_up_once_a_person_ended_it() {
        let board = Board::new();
        let creating = start(Start {
            title: Some("Sign-in".to_owned()),
            placement: Placement::UnderNoItem,
            ..Start::default()
        });
        fs::write(board.root.path().join("refuse-metadata"), "").unwrap();
        assert!(board.run(&creating).is_err());
        fs::write(
            board.root.path().join("issues/issue-20/status"),
            "cancelled",
        )
        .unwrap();

        let created = board.worked(&creating);
        assert_eq!(
            (created.key.as_ref(), created.change),
            ("APP-21", Change::Created)
        );
        assert_eq!(board.read(20, "meta-coflight.branch"), None);
    }

    #[test]
    fn a_start_stopped_before_multica_answered_is_followed_by_no_second_issue() {
        let board = Board::new();
        let creating = start(Start {
            title: Some("Sign-in".to_owned()),
            placement: Placement::UnderNoItem,
            ..Start::default()
        });
        fs::write(board.root.path().join("drop-create-answer"), "").unwrap();
        assert!(matches!(
            board.run(&creating),
            Err(WorkError::NotCreated { .. })
        ));
        let refused = board.run(&creating).unwrap_err().to_string();
        assert!(
            refused.contains("Active duplicate issue exists: APP-20 Sign-in")
                && refused.contains("coflight work start --issue <key>"),
            "{refused}"
        );
        assert_eq!(board.read(21, "key"), None);

        let linked = board.worked(&start(Start {
            issue: Some("APP-20".to_owned()),
            ..Start::default()
        }));
        assert_eq!(linked.key.as_ref(), "APP-20");
        assert_eq!(board.worked(&creating).change, Change::Unchanged);

        // Once that issue lands, the branch starts a new one.
        board.worked(&call(Verb::Land { pull_request: None }));
        assert_eq!(board.worked(&creating).key.as_ref(), "APP-21");
    }

    fn started_on_branch() -> String {
        format!("Working on `{BRANCH}`.")
    }

    fn headlines(comments: &[String]) -> Vec<&str> {
        comments
            .iter()
            .map(|comment| comment.lines().next().unwrap())
            .collect()
    }

    fn moves(statuses: &[&str]) -> String {
        statuses.iter().fold(String::new(), |mut moves, status| {
            let _ = writeln!(moves, "status issue-7 {status}");
            moves
        })
    }

    #[test]
    fn a_branch_used_again_after_its_issues_ended_gets_an_issue_for_the_work_on_it_now() {
        let board = Board::new();
        board.issue(3, "done", Some(BRANCH));
        board.issue(5, "cancelled", Some(BRANCH));
        let review = call(Verb::Review {
            round: None,
            pull_request: None,
        });
        assert_eq!(
            board.run(&review).unwrap().reported(),
            WorkOutcome::Skipped(WorkSkip::SeveralFinished {
                branch: BRANCH.to_owned(),
                issues: vec!["APP-3".to_owned(), "APP-5".to_owned()],
            })
        );
        assert_eq!(board.writes(), "");

        let outcome = board
            .run(&start(Start {
                title: Some("Sign-in".to_owned()),
                placement: Placement::UnderNoItem,
                ..Start::default()
            }))
            .unwrap();
        assert_eq!(
            outcome.to_string(),
            "Created APP-20 in `in_progress`. Assigned it to Lee. Its comment is on the issue."
        );
        assert_eq!(
            board.read(20, "meta-coflight.branch").as_deref(),
            Some(BRANCH)
        );
        board.worked(&review);
        assert_eq!(board.read(20, "status").as_deref(), Some("in_review"));
        assert_eq!(board.read(3, "status").as_deref(), Some("done"));
        assert_eq!(board.read(5, "status").as_deref(), Some("cancelled"));
    }

    #[test]
    fn a_verb_moves_the_status_once_and_leaves_its_comment_once_for_the_same_values() {
        let board = Board::new();
        board.issue(7, "todo", Some(BRANCH));
        fs::write(board.root.path().join("refuse-comment"), "").unwrap();
        assert!(board.run(&start(Start::default())).is_err());
        assert_eq!(board.read(7, "status").as_deref(), Some("todo"));

        let started = board.worked(&start(Start::default()));
        assert_eq!(
            started.change,
            Change::Moved {
                from: status("todo")
            }
        );
        let review = Call {
            commit: CommitSha::parse("abc1234def5678901234567890abcdef12345678"),
            ..call(Verb::Review {
                round: Some(1),
                pull_request: None,
            })
        };
        let reviewed = board.worked(&review);
        assert_eq!(
            (reviewed.change, reviewed.status),
            (
                Change::Moved {
                    from: status("in_progress")
                },
                status("in_review")
            )
        );
        board.worked(&review);
        let linked = board.worked(&call(Verb::Review {
            round: Some(1),
            pull_request: Some("https://git.example.com/app/pull/7".to_owned()),
        }));
        assert_eq!(linked.change, Change::Unchanged);
        let fixing = board.worked(&Call {
            message: Some("rewording the error as the review asked.".to_owned()),
            ..start(Start::default())
        });
        assert_eq!(
            fixing.change,
            Change::Moved {
                from: status("in_review")
            }
        );

        let comments = board.comments(7);
        assert_eq!(
            headlines(&comments),
            [
                started_on_branch().as_str(),
                "In review, round 1.",
                "In review, round 1.",
                &format!("Working on `{BRANCH}`: rewording the error as the review asked."),
            ],
            "{comments:#?}"
        );
        assert!(
            comments[1].contains("- commit: `abc1234def56`"),
            "{comments:#?}"
        );
        assert!(
            comments[2].contains("- pull request: https://git.example.com/app/pull/7"),
            "{comments:#?}"
        );
        assert_eq!(
            comments[3].matches("as the review asked").count(),
            1,
            "{comments:#?}"
        );
        assert_eq!(
            board.writes(),
            moves(&["in_progress", "in_review", "in_progress"])
        );
    }

    #[test]
    fn a_wait_adds_its_blocker_once_and_a_return_to_the_work_says_so_again_once() {
        let board = Board::new();
        board.issue(7, "todo", Some(BRANCH));
        board.worked(&start(Start::default()));

        let wait = Call {
            message: Some("the payment API to be agreed".to_owned()),
            ..call(Verb::Wait {
                on: vec![IssueKey::from("APP-5")],
            })
        };
        board.worked(&wait);
        board.worked(&wait);
        assert_eq!(board.read(7, "blocked-by").as_deref(), Some("APP-5\n"));
        let noted = board.worked(&Call {
            message: Some("Agreed the scope with the payment team again.".to_owned()),
            ..call(Verb::Note)
        });
        assert_eq!(
            (noted.change, noted.status),
            (Change::Unchanged, status("blocked"))
        );
        // A return refused before it moved leaves its comment once, when it is called again.
        fs::write(board.root.path().join("refuse-status"), "").unwrap();
        assert!(board.run(&start(Start::default())).is_err());
        let resumed = board.worked(&start(Start::default()));
        assert_eq!(
            (resumed.change, resumed.comment.is_some()),
            (
                Change::Moved {
                    from: status("blocked")
                },
                true
            )
        );
        let again = board.worked(&start(Start::default()));
        assert_eq!(again.change, Change::Unchanged);

        let comments = board.comments(7);
        assert_eq!(
            headlines(&comments),
            [
                started_on_branch().as_str(),
                "Waiting: the payment API to be agreed",
                "Agreed the scope with the payment team again.",
                started_on_branch().as_str(),
            ],
            "{comments:#?}"
        );
        assert!(
            comments[1].contains("- Waiting for: APP-5"),
            "{comments:#?}"
        );
        assert_eq!(
            board.writes(),
            moves(&["in_progress", "blocked", "in_progress"])
        );
    }

    #[test]
    fn land_withdraws_the_snapshot_before_the_issue_is_done_and_landing_again_writes_nothing() {
        let board = Board::new();
        board.issue(7, "in_review", Some(BRANCH));
        fs::write(board.work.join("form.txt"), "form").unwrap();
        publish::publish(
            &board.git,
            &board.multica,
            &Publishing::Work { issue: None },
            None,
            outside(),
            now(),
        )
        .unwrap();
        assert!(board.read(7, "meta-coflight.snapshot").is_some());
        let published = board.writes();

        let landed = board.worked(&call(Verb::Land { pull_request: None }));
        assert_eq!(
            (landed.change, landed.comment.is_some()),
            (
                Change::Moved {
                    from: status("in_review")
                },
                true
            )
        );
        assert_eq!(
            board.writes().strip_prefix(&published),
            Some("delete issue-7 coflight.snapshot\nstatus issue-7 done\n")
        );
        assert_eq!(board.comments(7).len(), 1);

        let landed_again = board.worked(&call(Verb::Land { pull_request: None }));
        assert_eq!(
            (landed_again.change, landed_again.comment.is_some()),
            (Change::Unchanged, false)
        );
        assert_eq!(
            board.writes().strip_prefix(&published),
            Some("delete issue-7 coflight.snapshot\nstatus issue-7 done\n")
        );
    }

    #[test]
    fn a_verb_leaves_an_issue_a_person_parked_in_backlog_where_it_is_and_says_so() {
        let board = Board::new();
        board.issue(7, "backlog", Some(BRANCH));

        let outcome = board.run(&call(Verb::Review {
            round: None,
            pull_request: None,
        }));
        assert_eq!(
            outcome.unwrap().to_string(),
            "APP-7 stays in `backlog`: moving it out is a member's to make."
        );
        assert_eq!(board.writes(), "");
        assert_eq!(board.comments(7).len(), 0);
    }

    #[test]
    fn start_moves_a_named_issue_from_another_branch_only_when_asked_and_never_out_of_its_project()
    {
        let board = Board::new();
        board.issue(7, "todo", Some("feature/old"));
        let named = |rebind, project: Option<&str>| {
            start(Start {
                issue: Some("APP-7".to_owned()),
                rebind,
                project: project.map(str::to_owned),
                ..Start::default()
            })
        };

        let refused = board.run(&named(false, None)).unwrap_err();
        assert!(
            matches!(refused, WorkError::IssueRecordsAnother { .. })
                && refused.to_string().contains("--rebind"),
            "{refused}"
        );
        assert!(matches!(
            board.run(&named(true, Some("Billing"))),
            Err(WorkError::OtherProject { .. })
        ));
        assert_eq!(board.writes(), "");

        let outcome = board.run(&named(true, Some("App"))).unwrap();
        assert_eq!(
            outcome.to_string(),
            "APP-7 records the branch `feature/sign-in` now, in place of `feature/old`. Moved APP-7 from `todo` to `in_progress`. Assigned it to Lee. Its comment is on the issue."
        );
        assert_eq!(
            ["meta-coflight.branch", "pr-auto-complete"].map(|file| board.read(7, file)),
            [Some(BRANCH.to_owned()), Some("off".to_owned())]
        );
        let comments = board.comments(7);
        assert!(
            comments[0].contains("- Moved the branch: `feature/old` → `feature/sign-in`"),
            "{comments:#?}"
        );
    }

    #[test]
    fn a_start_that_loses_the_branch_to_an_issue_recording_it_at_once_cancels_the_issue_it_made() {
        let board = Board::new();
        board.issue(3, "in_progress", None);
        // Multica creates one of two issues with the same title, so the two checkouts gave others.
        fs::write(
            board.root.path().join("issues/issue-3/title"),
            "Sign-in form",
        )
        .unwrap();
        fs::write(board.root.path().join("race"), "issue-3").unwrap();

        let worked = board.worked(&start(Start {
            title: Some("Sign-in".to_owned()),
            placement: Placement::UnderNoItem,
            ..Start::default()
        }));
        assert_eq!(
            (worked.key.as_ref(), worked.change),
            ("APP-3", Change::Unchanged)
        );
        assert_eq!(
            [
                board.read(20, "status"),
                board.read(20, "meta-coflight.branch"),
                board.read(3, "meta-coflight.branch"),
            ],
            [Some("cancelled".to_owned()), None, Some(BRANCH.to_owned())]
        );
    }

    #[test]
    fn a_start_that_loses_the_branch_leaves_the_issue_it_made_where_a_member_parked_it_and_says_so()
    {
        let board = Board::new();
        board.issue(3, "in_progress", None);
        fs::write(
            board.root.path().join("issues/issue-3/title"),
            "Sign-in form",
        )
        .unwrap();
        fs::write(board.root.path().join("refuse-metadata"), "").unwrap();
        assert!(matches!(
            board.run(&start(Start {
                title: Some("Sign-in".to_owned()),
                placement: Placement::UnderNoItem,
                ..Start::default()
            })),
            Err(WorkError::Unrecorded { .. })
        ));
        fs::write(board.root.path().join("issues/issue-20/status"), "backlog").unwrap();
        fs::write(board.root.path().join("race"), "issue-3").unwrap();

        let error = board.run(&start(Start::default())).unwrap_err();
        assert!(
            matches!(error, WorkError::DuplicateStays { .. })
                && error.to_string().contains("APP-20 stays in `backlog`"),
            "{error}"
        );
        assert_eq!(
            [
                board.read(20, "status"),
                board.read(20, "meta-coflight.branch"),
                board.read(3, "meta-coflight.branch"),
            ],
            [Some("backlog".to_owned()), None, Some(BRANCH.to_owned())]
        );
        assert_eq!(board.worked(&start(Start::default())).key.as_ref(), "APP-3");
    }

    #[test]
    fn a_call_waits_while_another_holds_the_worktree_and_then_writes() {
        let board = Board::new();
        board.issue(7, "todo", Some(BRANCH));
        let held = publish::hold(&board.git).unwrap();
        let released = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        let started = std::time::Instant::now();
        let outcome = board
            .run(&call(Verb::Review {
                round: None,
                pull_request: None,
            }))
            .unwrap();
        released.join().unwrap();
        assert!(started.elapsed() >= std::time::Duration::from_millis(300));
        assert!(matches!(outcome, Outcome::Worked(_)), "{outcome:?}");
        assert_eq!(board.read(7, "status").as_deref(), Some("in_review"));
    }

    #[test]
    fn a_call_writes_nothing_off_the_branch_it_expects_or_on_no_branch() {
        let board = Board::new();
        board.issue(7, "todo", Some(BRANCH));
        let review = |expected: Option<&str>| Call {
            expected_branch: expected.map(str::to_owned),
            ..call(Verb::Review {
                round: None,
                pull_request: None,
            })
        };
        let skipped = |call: &Call| match board.run(call).unwrap() {
            Outcome::Skipped(skip) => skip,
            Outcome::Worked(worked) => panic!("{worked:?}"),
        };

        assert_eq!(
            skipped(&review(Some("feature/other"))),
            Skip::OtherBranch {
                expected: "feature/other".to_owned(),
                current: BRANCH.to_owned()
            }
        );
        git(
            &board.work,
            &["switch", "--quiet", "--create", "feature/unlinked"],
        );
        assert_eq!(
            skipped(&review(None)),
            Skip::NoIssue {
                branch: "feature/unlinked".to_owned()
            }
        );
        git(&board.work, &["switch", "--quiet", "--detach"]);
        assert_eq!(skipped(&review(None)), Skip::Detached);
        assert_eq!(board.writes(), "");
        assert_eq!(board.read(7, "status").as_deref(), Some("todo"));
    }
}
