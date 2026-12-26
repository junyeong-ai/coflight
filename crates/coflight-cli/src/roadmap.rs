//! `coflight roadmap`: keeps an issue on the board for each item of the repository's roadmap, as
//! the command its contract declares prints them, so that people see the work not started yet and
//! comment on it there. The roadmap stays in git. An item's issue follows its item until it records
//! a branch, as the work's own issue, and Coflight closes it only when the roadmap says the item was
//! done or dropped, or when it cannot tell and every sub-issue the work was broken into is finished.
//! An item that leaves the roadmap without being done is recorded on its issue, so that its key,
//! coming back, takes the issue up again. An issue it closes says why in a note. An item's area,
//! its place there in an ordered roadmap, what it leaves people to decide and what it awaits are
//! recorded on its issue, and the area shows as a workspace label on the issue and the unfinished
//! sub-issues under it ([`area_label`]). A run writes only what changed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::process::Command;
use std::time::Duration;

use coflight_contract::{
    PlannedItem, RepoContract, RoadmapCommand, RoadmapItem, RoadmapItems, RoadmapItemsError,
    ScopesCommand,
};
use coflight_multica::{
    Issue, IssueId, IssueKey, IssueScope, IssueUpdate, LabelId, MetadataValue, Multica,
    MulticaError, NewIssue, Project, ProjectId, RepositoryIdentity, RunStart, StatusCatalog,
    StatusCategory, StatusKey, TimelineEntry,
};
use coflight_process::{Captured, output_within};
use jiff::Timestamp;

use crate::agent_cli::RanIn;
use crate::area_label::{self, AreaLabels};
use crate::base_branch::{self, BaseBranchError, ProjectError};
use crate::base_branch_head::{BaseBranchHead, BaseBranchHeadError};
use crate::board_text::{Text, Voice};
use crate::brief;
use crate::git::{Git, GitError};
use crate::issue_branch;
use crate::issue_comment;
use crate::issue_status::{self, Keep, Left};
use crate::marker;
use crate::output;
use crate::planned_scopes::{self, DeclareError};
use crate::publish::{self, PublishError, Reads};
use crate::snapshot::Scope;
use crate::timeout::Failed;
use coflight_contract::CommitSha;

/// The metadata key an item issue records its item's key under.
pub(crate) const ITEM_KEY: &str = "coflight.roadmap_item";
/// The metadata key an item issue records its item's refs under, as a JSON array.
const REFS_KEY: &str = "coflight.roadmap_refs";
/// The metadata key an item issue records under when its item left the roadmap and Coflight did
/// not close the issue on a done answer: the roadmap answered `dropped` or `unknown`, or its answer
/// would have closed the issue where a person keeps it.
const LEFT_KEY: &str = "coflight.roadmap_left";
/// The metadata key a finished item issue records the status its roadmap wants it back in under,
/// while the roadmap plans its item: people ended the issue, or work that took it over landed, and
/// only a person can tell whether the item is done or its issue goes back to work.
pub(crate) const WANTED_KEY: &str = "coflight.roadmap_wants";
/// The metadata key an item issue records its item's area under.
pub(crate) const AREA_KEY: &str = "coflight.roadmap_area";
/// The metadata key an item issue records its item's place in its area under, counted from 1, when
/// the roadmap lists each area's items in the order work takes them.
pub(crate) const ORDER_KEY: &str = "coflight.roadmap_order";
/// The metadata key an item issue records what its item leaves people to decide under, as a JSON
/// array.
const DECISIONS_KEY: &str = "coflight.roadmap_decisions";
/// The metadata key an item issue records what its item awaits under, as a JSON array.
const AWAITS_KEY: &str = "coflight.roadmap_awaits";

/// The area `issue`, an item issue, records, if any.
pub(crate) fn area_of(issue: &Issue) -> Option<&str> {
    match issue.metadata.get(AREA_KEY) {
        Some(MetadataValue::String(area)) => Some(area),
        _ => None,
    }
}

/// The place in its area `issue`, an item issue, records, if its roadmap is ordered.
pub(crate) fn order_of(issue: &Issue) -> Option<u32> {
    match issue.metadata.get(ORDER_KEY) {
        Some(MetadataValue::Number(place)) => {
            place.as_u64().and_then(|place| u32::try_from(place).ok())
        }
        _ => None,
    }
}

/// What a roadmap names of one kind that stands before the work on an item, as the item's issue
/// records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RoadmapLines {
    /// Each in the roadmap's words, none when it names nothing.
    Lines(Vec<String>),
    /// What the issue records cannot be read.
    Unreadable,
}

impl RoadmapLines {
    /// What the item of `issue`, an item issue, leaves people to decide.
    pub(crate) fn decisions(issue: &Issue) -> Self {
        Self::under(issue, DECISIONS_KEY)
    }

    /// What the item of `issue`, an item issue, awaits.
    pub(crate) fn awaits(issue: &Issue) -> Self {
        Self::under(issue, AWAITS_KEY)
    }

    fn under(issue: &Issue, key: &str) -> Self {
        match issue.metadata.get(key) {
            None => Self::Lines(Vec::new()),
            Some(MetadataValue::String(json)) => {
                serde_json::from_str(json).map_or(Self::Unreadable, Self::Lines)
            }
            Some(_) => Self::Unreadable,
        }
    }

    pub(crate) fn names_nothing(&self) -> bool {
        matches!(self, Self::Lines(lines) if lines.is_empty())
    }
}

/// Whether the item of `issue`, an item issue, waits for something its roadmap names: a decision it
/// leaves people or something it awaits.
pub(crate) fn waits(issue: &Issue) -> bool {
    !RoadmapLines::decisions(issue).names_nothing() || !RoadmapLines::awaits(issue).names_nothing()
}

/// What a run is asked.
#[derive(Debug, Clone, Default)]
pub(crate) struct Asked {
    /// The project new items' issues are created in, by title or id; else the one project that
    /// lists the repository.
    pub(crate) project: Option<String>,
    /// Read the roadmap and the board, say what would be written, and write nothing.
    pub(crate) dry_run: bool,
}

/// Why a run wrote nothing.
#[derive(Debug, thiserror::Error)]
pub(crate) enum RoadmapError {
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
    Declare(#[from] DeclareError),
    #[error(
        "{issue} is the item's issue, but does not record the item yet: {cause}; the next run takes it up"
    )]
    Unrecorded {
        issue: IssueKey,
        cause: MulticaError,
    },
    #[error("the base branch `{branch}` has no `{file}` at {head}, so it declares no roadmap", file = RepoContract::FILE)]
    NoContract { branch: String, head: CommitSha },
    #[error(transparent)]
    BaseBranchHead(#[from] BaseBranchHeadError),
    #[error(
        "`{file}` on the base branch `{branch}` at {head} declares no `[roadmap]` command",
        file = RepoContract::FILE
    )]
    NoCommand { branch: String, head: CommitSha },
    #[error("the roadmap command could not be started: {0}")]
    Spawn(io::Error),
    #[error("the roadmap command {failed}; nothing was written. Its output:\n{output}")]
    Failed { failed: Failed, output: String },
    #[error(
        "the roadmap command printed what is not `{file}`; nothing was written:\n{cause}",
        file = RoadmapItems::schema_file()
    )]
    Unreadable { cause: RoadmapItemsError },
    #[error("the roadmap command's items cannot be kept; nothing was written:\n{}", .0.join("\n"))]
    Invalid(Vec<String>),
}

/// What a run did, or would do, to each item's issue.
#[derive(Debug)]
pub(crate) enum Kept {
    /// What a dry run would write.
    Planned(Vec<(String, Step)>),
    /// What a run wrote.
    Written(Vec<(String, Did)>),
}

/// What an item's issue asks for, as read before anything is written.
#[derive(Debug)]
pub(crate) enum Step {
    /// The item has no issue: one is created.
    Create(PlannedItem),
    /// Its issue is brought to it in `fields` and `labels`, none when it matches.
    Align {
        issue: Issue,
        item: PlannedItem,
        fields: Vec<Field>,
        labels: Labelling,
    },
    /// It is on the roadmap again, and its issue records that it left: the record goes, the issue
    /// is reopened when `reopen`, and it is brought to the item in `fields` and `labels`.
    Return {
        issue: Issue,
        item: PlannedItem,
        fields: Vec<Field>,
        labels: Labelling,
        reopen: bool,
    },
    /// Its issue moves to `to`, for `why`, with a note saying so.
    Close {
        issue: Issue,
        to: StatusKey,
        why: Closing,
    },
    /// The roadmap cannot tell whether it was done or dropped, and its issue has not been told: a
    /// note on it asks people to close it, or says it closes once its open sub-issues finish when
    /// `sub_issues_open`, and that it is reopened if the key comes back when `reopens`. The issue
    /// records that the item left.
    Note {
        issue: Issue,
        key: String,
        reopens: bool,
        sub_issues_open: bool,
    },
    /// Its issue stays where it is though the roadmap's answer would close it, as `told` says. It
    /// records that the item left, so that a person is asked to close it, and its place in its area
    /// and what it leaves people to decide and awaits go, since only an item the roadmap plans has them.
    Kept {
        issue: Issue,
        told: Told,
    },
    /// The roadmap plans the item, but its issue is finished and stays so, as `told` says. The
    /// issue records the status the roadmap wants it back in, so that a person is asked about it.
    Wanted {
        issue: Issue,
        told: Told,
    },
    Told(Told),
    Failed(String),
}

/// Why a run closes an item's issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Closing {
    /// The roadmap says the item was done, for `reason` when it gives one.
    Done { reason: Option<String> },
    /// The roadmap says the item was dropped, for `reason` when it gives one.
    Dropped { reason: Option<String> },
    /// The roadmap cannot tell whether it was done or dropped, and every sub-issue the work was
    /// broken into is finished: done if one of them is, else dropped.
    SubIssuesFinished,
}

impl Closing {
    /// Whether the item left without the roadmap saying it was done, which its issue records so
    /// that the key coming back reopens it.
    fn records_left(&self) -> bool {
        !matches!(self, Self::Done { .. })
    }

    /// The one line of inline Markdown the roadmap gave for why it ended the item, if it gave one.
    fn reason(&self) -> Option<&str> {
        match self {
            Self::Done { reason } | Self::Dropped { reason } => reason.as_deref(),
            Self::SubIssuesFinished => None,
        }
    }
}

/// What a run says of an item's issue and writes nothing for.
#[derive(Debug)]
pub(crate) enum Told {
    /// Its issue records a branch, so the work keeps it.
    Working(IssueKey),
    /// Its issue stays where it is though the roadmap's answer would move it to `wanted`.
    Left {
        issue: IssueKey,
        wanted: StatusKey,
        left: Left,
    },
    /// The roadmap plans it, but people ended its issue: nothing creates another.
    Ended { issue: IssueKey, status: StatusKey },
    /// The roadmap cannot tell whether it was done or dropped: its issue stays, as it was told.
    Unknown(IssueKey),
}

/// What a run did to an item's issue.
#[derive(Debug)]
pub(crate) enum Did {
    /// It created `issue`, with the label of `area` when the item has one.
    Created {
        issue: IssueKey,
        area: Option<String>,
    },
    /// It took up `issue`, an unfinished issue of the project with the item's title, beside which
    /// Multica creates no other, and brought it to the item in `fields` and `labels`.
    Adopted {
        issue: IssueKey,
        fields: Vec<Field>,
        labels: Labelling,
    },
    Aligned {
        issue: IssueKey,
        fields: Vec<Field>,
        labels: Labelling,
    },
    Returned {
        issue: IssueKey,
        fields: Vec<Field>,
        labels: Labelling,
        reopened: bool,
    },
    Closed {
        issue: IssueKey,
        to: StatusKey,
        why: Closing,
    },
    Noted(IssueKey),
    Told(Told),
    Failed(String),
}

/// What of an item's issue follows the item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Title,
    Description,
    Refs,
    PlannedScopes,
    /// Its area, which it records under [`AREA_KEY`].
    Area,
    /// Its place in its area, which it records under [`ORDER_KEY`].
    Place,
    /// What it leaves people to decide, which it records under [`DECISIONS_KEY`].
    Decisions,
    /// What it awaits, which it records under [`AWAITS_KEY`].
    Awaits,
}

/// What a run puts on, or takes off, an item's issue and the unfinished sub-issues under it of the
/// labels of areas ([`area_label`]): the label of the item's area on those that lack it, and the
/// label of the area the issue records off those that carry it once the item left that area. No
/// other label is touched.
#[derive(Debug, Default)]
pub(crate) struct Labelling {
    /// The item's area, and the issues that lack its label.
    put: Option<(String, Vec<Issue>)>,
    /// The area the item left, and the issues that carry its label, each with the label.
    taken: Option<(String, Vec<(Issue, LabelId)>)>,
}

/// Keeps the issues of the roadmap the checkout `git`'s repository declares, as `asked`, at `now`,
/// from where `ran_in` says.
pub(crate) fn run(
    git: &Git,
    multica: &Multica,
    asked: &Asked,
    ran_in: RanIn,
    now: Timestamp,
) -> Result<Kept, RoadmapError> {
    let mut reads = Reads::new(multica, git, ran_in)?;
    let projects = multica.projects()?;
    let project = match &asked.project {
        Some(name) => Project::named(&projects, name)?,
        None => base_branch::sole_project(multica, reads.repository())?,
    };
    let base_branch = reads.base_branch(Some(&project.id))?;
    let branch = base_branch.name();
    git.fetch_branches(&[branch])?;
    let at_head = BaseBranchHead::read(git, &base_branch)?;
    let voice = Voice::new(at_head.language(), reads.ran_in().clone());
    let head = at_head.commit;
    let Some(contract) = at_head.contract else {
        return Err(RoadmapError::NoContract {
            branch: branch.to_owned(),
            head,
        });
    };
    let Some(command) = &contract.roadmap else {
        return Err(RoadmapError::NoCommand {
            branch: branch.to_owned(),
            head,
        });
    };
    let tracked = tracked(reads.recording());
    let items = listed(git, command, branch, &head, tracked.keys())?;
    let scopes = checked(&items, &tracked, contract.scopes.as_ref())?;
    let areas_shown = items
        .items
        .iter()
        .any(|item| matches!(item, RoadmapItem::Planned(planned) if planned.area.is_some()))
        || tracked
            .values()
            .flatten()
            .any(|issue| area_of(issue).is_some());
    let unfinished = if areas_shown {
        multica.issues(IssueScope::Workspace, &reads.catalog().unfinished())?
    } else {
        Vec::new()
    };
    let board = Board {
        places: places(&items),
        multica,
        voice,
        catalog: reads.catalog().clone(),
        repository: reads.repository().clone(),
        workflows: projects
            .iter()
            .filter(|listed| listed.workflow.is_some())
            .map(|listed| listed.id.clone())
            .collect(),
        project,
        unfinished,
        now,
    };
    let mut steps = Vec::new();
    for item in items.items {
        let key = item.key().to_owned();
        let planned = board.steps(item, tracked.get(&key).map_or(&[], Vec::as_slice), &scopes);
        match planned {
            Ok(planned) => steps.extend(planned.into_iter().map(|step| (key.clone(), step))),
            Err(error) => steps.push((key, Step::Failed(error.to_string()))),
        }
    }
    if asked.dry_run {
        return Ok(Kept::Planned(steps));
    }
    Ok(Kept::Written(board.write(&mut reads, steps, &scopes)))
}

/// The unfinished item issues among `recording`, by their items' keys.
fn tracked(recording: &[Issue]) -> BTreeMap<String, Vec<Issue>> {
    let mut tracked: BTreeMap<String, Vec<Issue>> = BTreeMap::new();
    for issue in recording {
        if let Some(key) = item_key(issue) {
            tracked
                .entry(key.to_owned())
                .or_default()
                .push(issue.clone());
        }
    }
    tracked
}

/// The key of the item `issue` keeps, if it is an item issue.
pub(crate) fn item_key(issue: &Issue) -> Option<&str> {
    match issue.metadata.get(ITEM_KEY) {
        Some(MetadataValue::String(key)) if !key.is_empty() => Some(key),
        _ => None,
    }
}

/// The refs of the item `issue` keeps, none when it records none or ones that cannot be read.
fn item_refs(issue: &Issue) -> Vec<String> {
    match issue.metadata.get(REFS_KEY) {
        Some(MetadataValue::String(json)) => serde_json::from_str(json).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Why no one item issue is the one a name names.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ItemError {
    #[error(
        "no unfinished issue of this repository keeps a roadmap item whose key or ref is `{0}`; `coflight roadmap` creates the issues of the roadmap's items"
    )]
    None(String),
    #[error(
        "`{issue}` is the issue of the roadmap item `{item}`, and `--parent` takes the item's key: give `--parent {item}`"
    )]
    IssueOfItem { issue: IssueKey, item: String },
    #[error(
        "`{0}` is an issue that keeps no roadmap item; `--parent` takes the key or a ref of a roadmap item"
    )]
    NotAnItem(IssueKey),
    #[error(
        "`{name}` is the key or a ref of several roadmap items, whose issues are {}; give the key of the one you mean",
        listed_keys(.issues.iter())
    )]
    Several { name: String, issues: Vec<IssueKey> },
}

/// The one item issue among `recording`, the unfinished issues of a repository, whose item has the
/// key or a ref `name`. A `name` that is the key of one of those issues instead, as the board shows
/// it, is refused with the item that issue keeps, if any.
pub(crate) fn item_named(recording: &[Issue], name: &str) -> Result<Issue, ItemError> {
    let mut named: Vec<&Issue> = recording
        .iter()
        .filter(|issue| {
            item_key(issue).is_some_and(|key| key == name)
                || item_refs(issue).iter().any(|reference| reference == name)
        })
        .collect();
    match named.len() {
        0 => Err(
            match recording
                .iter()
                .find(|issue| issue.key.as_ref().eq_ignore_ascii_case(name))
            {
                Some(issue) => match item_key(issue) {
                    Some(item) => ItemError::IssueOfItem {
                        issue: issue.key.clone(),
                        item: item.to_owned(),
                    },
                    None => ItemError::NotAnItem(issue.key.clone()),
                },
                None => ItemError::None(name.to_owned()),
            },
        ),
        1 => Ok(named.remove(0).clone()),
        _ => Err(ItemError::Several {
            name: name.to_owned(),
            issues: named.into_iter().map(|issue| issue.key.clone()).collect(),
        }),
    }
}

/// What `command` prints, given the `tracked` keys, for the roadmap the base branch `branch` holds
/// at `head`.
fn listed<'a>(
    git: &Git,
    command: &RoadmapCommand,
    branch: &str,
    head: &CommitSha,
    tracked: impl Iterator<Item = &'a String>,
) -> Result<RoadmapItems, RoadmapError> {
    let mut run = Command::new("sh");
    run.arg("-c")
        .arg(command.run.as_ref())
        .current_dir(git.root())
        .env(RepoContract::BASE_BRANCH_VARIABLE, branch)
        .env(RepoContract::BASE_BRANCH_HEAD_VARIABLE, head.to_string());
    let input = tracked.fold(String::new(), |mut input, key| {
        input.push_str(key);
        input.push('\n');
        input
    });
    let limit =
        Duration::try_from(command.timeout.duration()).expect("a timeout is a positive duration");
    match output_within(&mut run, Some(input.as_bytes()), limit).map_err(RoadmapError::Spawn)? {
        Captured::TimedOut => Err(RoadmapError::Failed {
            failed: Failed::TimedOut(command.timeout),
            output: String::new(),
        }),
        Captured::Exited(printed) if printed.status.success() => {
            RoadmapItems::parse(&String::from_utf8_lossy(&printed.stdout))
                .map_err(|cause| RoadmapError::Unreadable { cause })
        }
        Captured::Exited(printed) => {
            let mut written = printed.stdout;
            written.extend(printed.stderr);
            Err(RoadmapError::Failed {
                failed: Failed::Exited(printed.status),
                output: output::tail(&written),
            })
        }
    }
}

/// The scopes of each planned item, once every tracked key has an answer and every scope is one
/// the contract's scopes command accepts.
fn checked(
    items: &RoadmapItems,
    tracked: &BTreeMap<String, Vec<Issue>>,
    command: Option<&ScopesCommand>,
) -> Result<BTreeMap<String, BTreeSet<Scope>>, RoadmapError> {
    let answered: BTreeSet<&str> = items.items.iter().map(RoadmapItem::key).collect();
    let mut problems: Vec<String> = tracked
        .keys()
        .filter(|key| !answered.contains(key.as_str()))
        .map(|key| format!("`{key}` was given as a tracked key but is not answered"))
        .collect();
    let mut scopes = BTreeMap::new();
    for item in &items.items {
        if let RoadmapItem::Planned(item) = item {
            match planned_scopes::scopes_of(&item.scopes, command) {
                Ok(checked) => {
                    scopes.insert(item.key.clone(), checked);
                }
                Err(error) => problems.push(format!("`{}`: {error}", item.key)),
            }
        }
    }
    if problems.is_empty() {
        Ok(scopes)
    } else {
        Err(RoadmapError::Invalid(problems))
    }
}

/// The place of each planned item among `items` in its area, by its key, counted from 1 in the
/// order the roadmap lists them: none for an item in no area, and none at all when the roadmap does
/// not say that it lists them in the order work takes them.
fn places(items: &RoadmapItems) -> BTreeMap<String, u32> {
    let mut places = BTreeMap::new();
    if !items.ordered {
        return places;
    }
    let mut counted: BTreeMap<&str, u32> = BTreeMap::new();
    for item in &items.items {
        if let RoadmapItem::Planned(PlannedItem {
            key,
            area: Some(area),
            ..
        }) = item
        {
            let place = counted.entry(area).or_default();
            *place += 1;
            places.insert(key.clone(), *place);
        }
    }
    places
}

/// What a run reads once and writes through.
struct Board<'a> {
    multica: &'a Multica,
    /// How what is written on the items' issues reads.
    voice: Voice,
    catalog: StatusCatalog,
    repository: RepositoryIdentity,
    /// The projects that follow a workflow of their own.
    workflows: BTreeSet<ProjectId>,
    /// Where new items' issues are created.
    project: Project,
    /// The place of each planned item in its area, by its key, when the roadmap is ordered.
    places: BTreeMap<String, u32>,
    /// The workspace's unfinished issues, among which an item issue's sub-issues are found: read
    /// once, before anything is written, and only where an item gives an area or an issue records one.
    unfinished: Vec<Issue>,
    now: Timestamp,
}

impl Board<'_> {
    /// What `item` asks of `issues`, the unfinished issues that keep it.
    fn steps(
        &self,
        item: RoadmapItem,
        issues: &[Issue],
        scopes: &BTreeMap<String, BTreeSet<Scope>>,
    ) -> Result<Vec<Step>, MulticaError> {
        let (wanted, why) = match item {
            RoadmapItem::Planned(item) => {
                let scopes = scopes.get(&item.key);
                return Ok(vec![match issues {
                    [] => match self.ended(&item.key)? {
                        Some(ended) if self.reopens(&ended) => Step::Return {
                            fields: self.differences(&ended, &item, scopes),
                            labels: self.labelling(&ended, &item),
                            issue: ended,
                            item,
                            reopen: true,
                        },
                        Some(ended) if has_left(&ended) && self.follows_workflow(&ended) => {
                            Step::Wanted {
                                told: Told::Left {
                                    issue: ended.key.clone(),
                                    wanted: StatusKey::todo(),
                                    left: Left::Workflow(ended.status.clone()),
                                },
                                issue: ended,
                            }
                        }
                        Some(ended) => Step::Wanted {
                            told: Told::Ended {
                                issue: ended.key.clone(),
                                status: ended.status.clone(),
                            },
                            issue: ended,
                        },
                        None => Step::Create(item),
                    },
                    [issue] if has_left(issue) => Step::Return {
                        fields: self.differences(issue, &item, scopes),
                        labels: self.labelling(issue, &item),
                        issue: issue.clone(),
                        item,
                        reopen: false,
                    },
                    [issue] => {
                        let fields = self.differences(issue, &item, scopes);
                        let labels = self.labelling(issue, &item);
                        if fields.is_empty()
                            && labels.is_empty()
                            && issue_branch::records_one(issue)
                        {
                            Step::Told(Told::Working(issue.key.clone()))
                        } else {
                            Step::Align {
                                fields,
                                labels,
                                issue: issue.clone(),
                                item,
                            }
                        }
                    }
                    shared => Step::Failed(format!(
                        "several unfinished issues keep it ({}); cancel all but one",
                        listed_keys(shared.iter().map(|issue| &issue.key))
                    )),
                }]);
            }
            RoadmapItem::Unknown { key } => {
                let mut steps = Vec::new();
                for issue in issues {
                    let finished = sub_issues_finished(self.multica, &self.catalog, issue)?;
                    steps.extend(match finished {
                        SubIssues::Finished(to) => {
                            self.close(issue, &to, Closing::SubIssuesFinished)
                        }
                        _ if has_left(issue) => Some(Step::Told(Told::Unknown(issue.key.clone()))),
                        finished => Some(Step::Note {
                            issue: issue.clone(),
                            key: key.clone(),
                            reopens: !issue_branch::records_one(issue)
                                && !self.follows_workflow(issue),
                            sub_issues_open: finished == SubIssues::Open,
                        }),
                    });
                }
                return Ok(steps);
            }
            RoadmapItem::Done { reason, .. } => (StatusKey::done(), Closing::Done { reason }),
            RoadmapItem::Dropped { reason, .. } => {
                (StatusKey::cancelled(), Closing::Dropped { reason })
            }
        };
        Ok(issues
            .iter()
            .filter_map(|issue| self.close(issue, &wanted, why.clone()))
            .collect())
    }

    /// What closing `issue` in `to` for `why` asks, where its status lets it be moved.
    fn close(&self, issue: &Issue, to: &StatusKey, why: Closing) -> Option<Step> {
        match issue_status::keep(
            &issue.status,
            to,
            &self.catalog,
            self.follows_workflow(issue),
        ) {
            Keep::Already => None,
            Keep::Move => Some(Step::Close {
                issue: issue.clone(),
                to: to.clone(),
                why,
            }),
            Keep::Left(left) => Some(Step::Kept {
                told: Told::Left {
                    issue: issue.key.clone(),
                    wanted: to.clone(),
                    left,
                },
                issue: issue.clone(),
            }),
        }
    }

    /// Writes `steps`, each with the planned scopes of its item among `scopes`, and takes back what
    /// the roadmap no longer wants, saying what each did by its item's key.
    fn write(
        &self,
        reads: &mut Reads<'_>,
        steps: Vec<(String, Step)>,
        scopes: &BTreeMap<String, BTreeSet<Scope>>,
    ) -> Vec<(String, Did)> {
        // A status wanted is taken back only after a run that answered every item: an item it
        // could not answer may still want its issue back.
        let answered = !steps
            .iter()
            .any(|(_, step)| matches!(step, Step::Failed(_)));
        let wanted: BTreeSet<IssueId> = steps
            .iter()
            .filter_map(|(_, step)| match step {
                Step::Wanted { issue, .. } => Some(issue.id.clone()),
                _ => None,
            })
            .collect();
        // Issues are created after every other write, whatever order the roadmap lists its items
        // in: Multica refuses a second unfinished issue with a title, so an issue this run closes
        // or renames has to give its title up before an item that takes it over is created.
        let (creates, others): (Vec<_>, Vec<_>) = steps
            .into_iter()
            .enumerate()
            .partition(|(_, (_, step))| matches!(step, Step::Create(_)));
        let mut area_labels = AreaLabels::new(self.multica);
        let mut written: Vec<_> = others
            .into_iter()
            .chain(creates)
            .map(|(at, (key, step))| {
                let did = self
                    .apply(reads, &mut area_labels, step, scopes.get(&key))
                    .unwrap_or_else(|error| Did::Failed(error.to_string()));
                (at, key, did)
            })
            .collect();
        written.sort_by_key(|(at, _, _)| *at);
        let mut written: Vec<(String, Did)> = written
            .into_iter()
            .map(|(_, key, did)| (key, did))
            .collect();
        if answered {
            written.extend(self.unwant(&wanted));
        }
        written
    }

    /// Takes back the status a roadmap wanted from each issue of this repository that records one
    /// while this run wanted none of it: its item left the roadmap, or people brought the issue back
    /// to work. What could not be taken back is told by the item's key.
    fn unwant(&self, wanted: &BTreeSet<IssueId>) -> Vec<(String, Did)> {
        let issues = match self.multica.issues_with_metadata(
            WANTED_KEY,
            StatusKey::todo().as_ref(),
            &self.catalog.all(),
        ) {
            Ok(issues) => issues,
            Err(error) => return vec![(WANTED_KEY.to_owned(), Did::Failed(error.to_string()))],
        };
        issues
            .into_iter()
            .filter(|issue| {
                !wanted.contains(&issue.id)
                    && matches!(issue_branch::recorded_repository(issue), Ok(Some(recorded)) if recorded == self.repository)
            })
            .filter_map(|issue| {
                self.multica
                    .delete_metadata(&issue.id, WANTED_KEY)
                    .err()
                    .map(|error| {
                        let key = item_key(&issue).map_or_else(|| issue.key.to_string(), str::to_owned);
                        (key, Did::Failed(error.to_string()))
                    })
            })
            .collect()
    }

    /// Whether `issue`'s project follows a workflow of its own, whose statuses Coflight leaves to it.
    fn follows_workflow(&self, issue: &Issue) -> bool {
        issue
            .project
            .as_ref()
            .is_some_and(|project| self.workflows.contains(project))
    }

    /// Whether the ended `issue` is reopened when its item comes back to the roadmap: its item left
    /// without the roadmap saying it was done, so it was closed as dropped or by people who could not
    /// tell either, and no branch or workflow of its own keeps it.
    fn reopens(&self, issue: &Issue) -> bool {
        has_left(issue) && !issue_branch::records_one(issue) && !self.follows_workflow(issue)
    }

    /// The latest finished issue of this repository that kept the item `key`, if people ended one.
    fn ended(&self, key: &str) -> Result<Option<Issue>, MulticaError> {
        let unfinished = self.catalog.unfinished();
        let finished: Vec<StatusKey> = self
            .catalog
            .all()
            .into_iter()
            .filter(|status| !unfinished.contains(status))
            .collect();
        Ok(self
            .multica
            .issues_with_metadata(ITEM_KEY, key, &finished)?
            .into_iter()
            .filter(|issue| {
                matches!(issue_branch::recorded_repository(issue), Ok(Some(recorded)) if recorded == self.repository)
            })
            .max_by_key(|issue| issue.number))
    }

    /// What of `issue` differs from `item`, whose planned scopes are `scopes`: every field while
    /// the issue records no branch, and once it records one, as the work's own issue, only the
    /// item's area, its place there, what it leaves people to decide and what it awaits, which say
    /// where the roadmap puts the work and what is in its way rather than what it is.
    fn differences(
        &self,
        issue: &Issue,
        item: &PlannedItem,
        scopes: Option<&BTreeSet<Scope>>,
    ) -> Vec<Field> {
        let mut differing = Vec::new();
        if !issue_branch::records_one(issue) {
            let scopes = scopes.cloned().unwrap_or_default();
            differing.extend([
                (Field::Title, issue.title != item.title),
                (
                    Field::Description,
                    issue.description != described(item, self.voice.text),
                ),
                (
                    Field::Refs,
                    recorded_json(issue, REFS_KEY) != list_json(&item.refs).as_deref(),
                ),
                (
                    Field::PlannedScopes,
                    planned_scopes::declaring(issue, scopes, self.now).changed,
                ),
            ]);
        }
        differing.extend([
            (Field::Area, area_of(issue) != item.area.as_deref()),
            (
                Field::Place,
                order_of(issue) != self.places.get(&item.key).copied(),
            ),
            (
                Field::Decisions,
                recorded_json(issue, DECISIONS_KEY) != list_json(&item.decisions).as_deref(),
            ),
            (
                Field::Awaits,
                recorded_json(issue, AWAITS_KEY) != list_json(&item.awaits).as_deref(),
            ),
        ]);
        differing
            .into_iter()
            .filter_map(|(field, differs)| differs.then_some(field))
            .collect()
    }

    /// What of the labels of areas `issue`, the issue of `item`, and the unfinished sub-issues
    /// under it ask for, as [`Labelling`] says.
    fn labelling(&self, issue: &Issue, item: &PlannedItem) -> Labelling {
        let area = item.area.as_deref();
        let left = area_of(issue)
            .filter(|recorded| area.is_none_or(|area| !area_label::same(recorded, area)));
        if area.is_none() && left.is_none() {
            return Labelling::default();
        }
        let issues: Vec<Issue> = std::iter::once(issue)
            .chain(self.unfinished_sub_issues(issue))
            .cloned()
            .collect();
        let put = area.map(|area| {
            let lacking: Vec<Issue> = issues
                .iter()
                .filter(|issue| area_label::on(issue, area).is_none())
                .cloned()
                .collect();
            (area.to_owned(), lacking)
        });
        let taken = left.map(|left| {
            let carrying: Vec<(Issue, LabelId)> = issues
                .iter()
                .filter_map(|issue| {
                    area_label::on(issue, left).map(|label| (issue.clone(), label.id.clone()))
                })
                .collect();
            (left.to_owned(), carrying)
        });
        Labelling {
            put: put.filter(|(_, lacking)| !lacking.is_empty()),
            taken: taken.filter(|(_, carrying)| !carrying.is_empty()),
        }
    }

    /// The unfinished sub-issues of `issue`, found among the workspace's unfinished issues: a
    /// sub-issue may be in any project.
    fn unfinished_sub_issues(&self, issue: &Issue) -> impl Iterator<Item = &Issue> {
        self.unfinished
            .iter()
            .filter(move |listed| listed.parent.as_ref() == Some(&issue.id))
    }

    /// Does what `step` asks, bringing an issue to its item's planned `scopes` and finding the
    /// labels of areas among `area_labels`.
    fn apply(
        &self,
        reads: &mut Reads<'_>,
        area_labels: &mut AreaLabels<'_>,
        step: Step,
        scopes: Option<&BTreeSet<Scope>>,
    ) -> Result<Did, RoadmapError> {
        match step {
            Step::Create(item) => self.created(area_labels, &item, scopes),
            Step::Align {
                issue,
                item,
                fields,
                labels: labelling,
            } => {
                self.carry_area(area_labels, &issue, &item, &fields, &labelling)?;
                self.align(&issue, &item, &fields, scopes)?;
                Ok(Did::Aligned {
                    issue: issue.key,
                    fields,
                    labels: labelling,
                })
            }
            Step::Return {
                issue,
                item,
                fields,
                labels: labelling,
                reopen,
            } => {
                if reopen {
                    self.multica
                        .set_status(&issue.id, &StatusKey::todo(), RunStart::Suppressed)?;
                }
                self.multica.delete_metadata(&issue.id, LEFT_KEY)?;
                self.carry_area(area_labels, &issue, &item, &fields, &labelling)?;
                self.align(&issue, &item, &fields, scopes)?;
                Ok(Did::Returned {
                    issue: issue.key,
                    fields,
                    labels: labelling,
                    reopened: reopen,
                })
            }
            Step::Close { issue, to, why } => {
                if issue_branch::records_one(&issue) {
                    publish::clear(reads, &issue)?;
                }
                if why.records_left() {
                    self.multica
                        .set_metadata(&issue.id, LEFT_KEY, &self.now.to_string())?;
                }
                close_item(self.multica, &issue, &to, &why, &self.voice)?;
                Ok(Did::Closed {
                    issue: issue.key,
                    to,
                    why,
                })
            }
            Step::Note {
                issue,
                key,
                reopens,
                sub_issues_open,
            } => {
                self.multica.comment(
                    &issue.id,
                    None,
                    &left_note(&key, reopens, sub_issues_open, &self.voice),
                )?;
                self.multica
                    .set_metadata(&issue.id, LEFT_KEY, &self.now.to_string())?;
                self.unplan(&issue)?;
                Ok(Did::Noted(issue.key))
            }
            Step::Kept { issue, told } => {
                if !has_left(&issue) {
                    self.multica
                        .set_metadata(&issue.id, LEFT_KEY, &self.now.to_string())?;
                }
                self.unplan(&issue)?;
                Ok(Did::Told(told))
            }
            Step::Wanted { issue, told } => {
                if !wanted_back(&issue) {
                    self.multica
                        .set_metadata(&issue.id, WANTED_KEY, StatusKey::todo().as_ref())?;
                }
                Ok(Did::Told(told))
            }
            Step::Told(told) => Ok(Did::Told(told)),
            Step::Failed(error) => Ok(Did::Failed(error)),
        }
    }

    /// Creates the issue of `item`, or takes up the one Multica names when it refuses to create
    /// another with the item's title beside it, and records the item on it, with the label of its
    /// area from `area_labels`. It is created in `todo`, not `backlog`, where a person parks work:
    /// the roadmap plans the item.
    fn created(
        &self,
        area_labels: &mut AreaLabels<'_>,
        item: &PlannedItem,
        scopes: Option<&BTreeSet<Scope>>,
    ) -> Result<Did, RoadmapError> {
        let description = described(item, self.voice.text);
        let created = self.multica.create_issue(&NewIssue {
            title: &item.title,
            description: &description,
            project: self.project.id.as_ref(),
            parent: None,
            assignee: None,
            status: Some(&StatusKey::todo()),
            on_pull_request_merge: None,
        });
        let (issue, adopted) = match created {
            Ok(issue) => (issue, false),
            Err(refused) => match self.adoptable(item)? {
                Some(issue) => (issue, true),
                None => return Err(refused.into()),
            },
        };
        let recorded = issue_branch::record_repository(self.multica, &issue, &self.repository)
            .and_then(|()| match item_key(&issue) {
                Some(_) => Ok(()),
                None => self.multica.set_metadata(&issue.id, ITEM_KEY, &item.key),
            });
        if let Err(cause) = recorded {
            return Err(RoadmapError::Unrecorded {
                issue: issue.key,
                cause,
            });
        }
        let fields = self.differences(&issue, item, scopes);
        // A new issue has no sub-issue yet, so its labels need no listing.
        let labelling = if adopted {
            self.labelling(&issue, item)
        } else {
            Labelling {
                put: item
                    .area
                    .as_ref()
                    .map(|area| (area.clone(), vec![issue.clone()])),
                taken: None,
            }
        };
        self.carry_area(area_labels, &issue, item, &fields, &labelling)?;
        self.align(&issue, item, &fields, scopes)?;
        Ok(if adopted {
            Did::Adopted {
                issue: issue.key,
                fields,
                labels: labelling,
            }
        } else {
            Did::Created {
                issue: issue.key,
                area: item.area.clone(),
            }
        })
    }

    /// The one unfinished issue of the project with `item`'s title, beside which Multica creates no
    /// other, that may be its issue: one that keeps no other item and records no other repository.
    fn adoptable(&self, item: &PlannedItem) -> Result<Option<Issue>, MulticaError> {
        let mut eligible: Vec<Issue> = self
            .multica
            .issues_titled(
                &self.project.id,
                None,
                &item.title,
                &self.catalog.unfinished(),
            )?
            .into_iter()
            .filter(|issue| {
                item_key(issue).is_none_or(|key| key == item.key)
                    && issue_branch::recorded_repository(issue).is_ok_and(|recorded| {
                        recorded.is_none_or(|recorded| recorded == self.repository)
                    })
            })
            .collect();
        Ok(match eligible.len() {
            1 => eligible.pop(),
            _ => None,
        })
    }

    /// Takes the label of the area the item left off the issues `labelling` names, records the
    /// item's area on `issue` when `fields` says it differs, and only then puts the label of its
    /// area, found or created among `area_labels`, on the issues lacking it. So the area recorded
    /// names every area label a run put, wherever a run stopped, and the next one takes it off
    /// when the area moves again. A sub-issue moved here from another item, or one finished while
    /// the area moved and reopened later, may still carry another area's label: only the labels
    /// of the area recorded and the item's area are Coflight's to change.
    fn carry_area(
        &self,
        area_labels: &mut AreaLabels<'_>,
        issue: &Issue,
        item: &PlannedItem,
        fields: &[Field],
        labelling: &Labelling,
    ) -> Result<(), MulticaError> {
        if let Some((_, carrying)) = &labelling.taken {
            for (carrier, label) in carrying {
                self.multica.remove_label(&carrier.id, label)?;
            }
        }
        if fields.contains(&Field::Area) {
            match &item.area {
                Some(area) => self.multica.set_metadata(&issue.id, AREA_KEY, area)?,
                None => self.multica.delete_metadata(&issue.id, AREA_KEY)?,
            }
        }
        if let Some((area, lacking)) = &labelling.put {
            let label = area_labels.of(area)?;
            for unlabelled in lacking {
                self.multica.add_label(&unlabelled.id, &label)?;
            }
        }
        Ok(())
    }

    /// Takes away the place in its area, the decisions and the waits that `issue` records, if any, as
    /// its item leaves the roadmap while the issue stays open: only an item the roadmap plans has
    /// them.
    fn unplan(&self, issue: &Issue) -> Result<(), MulticaError> {
        for key in [ORDER_KEY, DECISIONS_KEY, AWAITS_KEY] {
            if issue.metadata.contains_key(key) {
                self.multica.delete_metadata(&issue.id, key)?;
            }
        }
        Ok(())
    }

    /// Records `list` on `issue` under `key` as a JSON array, or takes the record away when `list`
    /// is empty.
    fn record_list(&self, issue: &Issue, key: &str, list: &[String]) -> Result<(), MulticaError> {
        match list_json(list) {
            Some(json) => self.multica.set_metadata(&issue.id, key, &json),
            None => self.multica.delete_metadata(&issue.id, key),
        }
    }

    /// Writes `fields` of `item` on `issue`, but its area, which [`Board::carry_area`] records.
    fn align(
        &self,
        issue: &Issue,
        item: &PlannedItem,
        fields: &[Field],
        scopes: Option<&BTreeSet<Scope>>,
    ) -> Result<(), RoadmapError> {
        let description = described(item, self.voice.text);
        self.multica.update_issue(
            &issue.id,
            &IssueUpdate {
                title: fields
                    .contains(&Field::Title)
                    .then_some(item.title.as_str()),
                description: fields
                    .contains(&Field::Description)
                    .then_some(description.as_str()),
                ..IssueUpdate::default()
            },
        )?;
        if fields.contains(&Field::Refs) {
            self.record_list(issue, REFS_KEY, &item.refs)?;
        }
        if fields.contains(&Field::PlannedScopes) {
            planned_scopes::declare(
                self.multica,
                issue,
                scopes.cloned().unwrap_or_default(),
                self.now,
            )?;
        }
        if fields.contains(&Field::Place) {
            match self.places.get(&item.key) {
                Some(place) => self
                    .multica
                    .set_metadata_number(&issue.id, ORDER_KEY, *place)?,
                None => self.multica.delete_metadata(&issue.id, ORDER_KEY)?,
            }
        }
        if fields.contains(&Field::Decisions) {
            self.record_list(issue, DECISIONS_KEY, &item.decisions)?;
        }
        if fields.contains(&Field::Awaits) {
            self.record_list(issue, AWAITS_KEY, &item.awaits)?;
        }
        Ok(())
    }
}

/// How far the sub-issues of an item's issue have got.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SubIssues {
    /// It has none, or it records a branch and is the work itself.
    None,
    /// Some are not finished.
    Open,
    /// All are finished; it is closed in this status.
    Finished(StatusKey),
}

/// How far the work `issue` was broken into has got: the sub-issues of an issue that records no
/// branch, as an issue that records one is the work itself.
fn sub_issues_finished(
    multica: &Multica,
    catalog: &StatusCatalog,
    issue: &Issue,
) -> Result<SubIssues, MulticaError> {
    if issue_branch::records_one(issue) {
        return Ok(SubIssues::None);
    }
    let sub_issues = multica.sub_issues(&issue.id)?;
    if sub_issues.is_empty() {
        return Ok(SubIssues::None);
    }
    let categories: Vec<Option<&StatusCategory>> = sub_issues
        .iter()
        .map(|sub_issue| catalog.category(&sub_issue.status))
        .collect();
    Ok(
        if categories.iter().all(|category| {
            matches!(
                category,
                Some(StatusCategory::Done | StatusCategory::Closed)
            )
        }) {
            SubIssues::Finished(if categories.contains(&Some(&StatusCategory::Done)) {
                StatusKey::done()
            } else {
                StatusKey::cancelled()
            })
        } else {
            SubIssues::Open
        },
    )
}

/// The status the unfinished `issue` of an item the roadmap no longer plans closes in now that its
/// work may have ended: `done` or `cancelled` once every sub-issue it was broken into is finished,
/// as a run closes it, so that whichever of the last sub-issue ending and the run comes later
/// closes it. `None` while one is open, or while the issue does not record that its item left,
/// which only a run that read the roadmap can tell.
pub(crate) fn closing_left_item(
    multica: &Multica,
    catalog: &StatusCatalog,
    issue: &Issue,
) -> Result<Option<StatusKey>, MulticaError> {
    if !has_left(issue) || !catalog.unfinished().contains(&issue.status) {
        return Ok(None);
    }
    Ok(match sub_issues_finished(multica, catalog, issue)? {
        SubIssues::Finished(to) => Some(to),
        SubIssues::None | SubIssues::Open => None,
    })
}

/// Whether `issue` records that its item left the roadmap and Coflight did not close it on a done
/// answer ([`LEFT_KEY`]).
pub(crate) fn has_left(issue: &Issue) -> bool {
    issue.metadata.contains_key(LEFT_KEY)
}

/// Whether `issue` records that its roadmap wants it back among the unfinished ([`WANTED_KEY`]).
fn wanted_back(issue: &Issue) -> bool {
    matches!(issue.metadata.get(WANTED_KEY), Some(MetadataValue::String(status)) if *status == StatusKey::todo().as_ref())
}

/// The marker a note closing an item's issue ends with, naming the status it moves the issue to.
const CLOSED: &str = "closed";

/// Moves the item issue `issue` to `to`, `done` or `cancelled`, for `why`, saying so on it first in
/// a note in `voice`. The note goes before the move, and is left only when none since
/// the issue's last status change already moves it to `to`, whoever posted it: a run or work verb
/// retried after the move failed leaves one note, a note someone deleted is left again, and a
/// roadmap whose answer changed in between gets a note for the status it now moves to. Two closings
/// at the same moment can each leave one.
pub(crate) fn close_item(
    multica: &Multica,
    issue: &Issue,
    to: &StatusKey,
    why: &Closing,
    voice: &Voice,
) -> Result<(), MulticaError> {
    let timeline = multica.timeline(&issue.id)?;
    let since_last_move = timeline
        .iter()
        .rposition(|entry| matches!(entry, TimelineEntry::StatusChanged(_)))
        .map_or(0, |at| at + 1);
    let to_name = to.to_string();
    let noted = timeline[since_last_move..].iter().any(|entry| match entry {
        TimelineEntry::Comment(comment) => {
            !comment.deleted
                && marker::last(&comment.content, CLOSED)
                    .is_some_and(|found| marker::field(found.fields, "to") == Some(&to_name))
        }
        TimelineEntry::StatusChanged(_) => false,
    });
    if !noted {
        multica.comment(&issue.id, None, &closing_note(to, why, voice))?;
    }
    multica.set_status(&issue.id, to, RunStart::Suppressed)
}

/// The note on an item's issue as it is moved to `to`, `done` or `cancelled`, for `why`, with the
/// roadmap's reason when it gave one, written in `voice`. It opens with `/note`, so it
/// starts no agent's run, and ends with a [`CLOSED`] marker naming `to`, by which a retry finds it.
/// The sessions following the item and its sub-issues read it as a new comment.
fn closing_note(to: &StatusKey, why: &Closing, voice: &Voice) -> String {
    let (text, status) = (voice.text, to.as_ref());
    let headline = match why {
        Closing::Done { .. } => text.roadmap_closed_as_done(status),
        Closing::Dropped { .. } => text.roadmap_closed_as_dropped(status),
        Closing::SubIssuesFinished => text.roadmap_closed_with_sub_issues(status),
    };
    let mut note = issue_comment::opening(&issue_comment::note(&headline), &[]);
    let facts: Vec<String> = why
        .reason()
        .map(|reason| text.roadmap_reason(reason))
        .into_iter()
        .chain(voice.fact())
        .collect();
    for fact in &facts {
        note.push_str("- ");
        note.push_str(fact);
        note.push('\n');
    }
    if !facts.is_empty() {
        note.push('\n');
    }
    note.push_str(&marker::block(
        CLOSED,
        &format!("version=0 to={to}{}", voice.marker_fields()),
    ));
    note
}

/// The note on an issue once the roadmap no longer plans its item `key` and cannot tell whether
/// it was done or dropped. It asks the people following it to close it, or, when
/// `sub_issues_open`, says it closes once its open sub-issues finish. It opens with `/note`, so it
/// starts no agent's run. It says the issue is reopened if the key comes back when `reopens`.
fn left_note(key: &str, reopens: bool, sub_issues_open: bool, voice: &Voice) -> String {
    let text = voice.text;
    let mut said = vec![text.roadmap_left(key)];
    said.push(if sub_issues_open {
        text.roadmap_left_to_sub_issues()
    } else {
        text.roadmap_left_to_close()
    });
    if reopens {
        said.push(text.roadmap_left_reopens());
    }
    let mut note = issue_comment::note(&said.join(" "));
    if let Some(fact) = voice.fact() {
        note.push_str("\n\n- ");
        note.push_str(&fact);
    }
    note
}

/// `list` as an item's issue records it, or `None` when it is empty.
fn list_json(list: &[String]) -> Option<String> {
    (!list.is_empty()).then(|| serde_json::to_string(list).expect("the entries are plain strings"))
}

/// The text `issue` records under `key`, if it records text there.
fn recorded_json<'a>(issue: &'a Issue, key: &str) -> Option<&'a str> {
    match issue.metadata.get(key) {
        Some(MetadataValue::String(json)) => Some(json),
        _ => None,
    }
}

/// The description of `item`'s issue, as Multica keeps it: where to change it, first so that it is
/// read before the description is edited here and stays out of the brief's last section, then what
/// it leaves people to decide, what it awaits, and its brief drawn. Multica drops a description's
/// last line break, so it ends without one.
fn described(item: &PlannedItem, text: &Text) -> String {
    let note = format!(
        "> {}",
        text.roadmap_item(item.key.as_str(), item.source.as_str())
    );
    let mut sections = vec![note];
    for (heading, lines) in [
        (text.heading_decisions(), &item.decisions),
        (text.heading_awaits(), &item.awaits),
    ] {
        if !lines.is_empty() {
            sections.push(brief::section(&heading, lines));
        }
    }
    sections.extend(
        item.brief
            .as_deref()
            .map(|brief| brief::markdown(brief, text)),
    );
    sections.join("\n\n")
}

fn listed_keys<'a>(keys: impl Iterator<Item = &'a IssueKey>) -> String {
    keys.map(AsRef::as_ref).collect::<Vec<&str>>().join(", ")
}

impl Field {
    fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Description => "description",
            Self::Refs => "refs",
            Self::PlannedScopes => "planned scopes",
            Self::Area => "area",
            Self::Place => "place in its area",
            Self::Decisions => "decisions",
            Self::Awaits => "waits",
        }
    }
}

impl Labelling {
    /// Whether it puts on and takes off no label.
    fn is_empty(&self) -> bool {
        self.put.is_none() && self.taken.is_none()
    }

    /// What it puts on and takes off, as clauses of a sentence, in the past when `done`.
    fn clauses(&self, done: bool) -> Vec<String> {
        let mut clauses = Vec::new();
        if let Some((area, lacking)) = &self.put {
            let keys: Vec<String> = lacking.iter().map(|issue| issue.key.to_string()).collect();
            clauses.push(format!("put the label `{area}` on {}", and_listed(&keys)));
        }
        if let Some((area, carrying)) = &self.taken {
            let keys: Vec<String> = carrying
                .iter()
                .map(|(issue, _)| issue.key.to_string())
                .collect();
            let take = if done { "took" } else { "take" };
            clauses.push(format!(
                "{take} the label `{area}` off {}",
                and_listed(&keys)
            ));
        }
        clauses
    }
}

/// The clause `bringing`, saying what a run brings to the item when it brings anything, then
/// those saying what it does of `labels`, in the past when `done`.
fn with_labels(bringing: Option<String>, labels: &Labelling, done: bool) -> Vec<String> {
    bringing.into_iter().chain(labels.clauses(done)).collect()
}

/// What a dry run would bring of `fields` to the item and do of `labels`, as the end of a
/// sentence.
fn bringing(fields: &[Field], labels: &Labelling) -> String {
    let bring =
        (!fields.is_empty()).then(|| format!("bring its {} to the item", fields_listed(fields)));
    match with_labels(bring, labels, false) {
        clauses if clauses.is_empty() => String::new(),
        clauses => format!(" and {}", and_listed(&clauses)),
    }
}

/// What a run brought of `fields` to the item and did of `labels`, as the end of a sentence.
fn brought(fields: &[Field], labels: &Labelling) -> String {
    let bring =
        (!fields.is_empty()).then(|| format!("brought its {} to the item", fields_listed(fields)));
    match with_labels(bring, labels, true) {
        clauses if clauses.is_empty() => String::new(),
        clauses => format!(", and {}", and_listed(&clauses)),
    }
}

/// The reason the roadmap gave for `why`, as the end of a line: nothing when it gave none.
fn giving(why: &Closing) -> String {
    why.reason().map_or_else(String::new, |reason| {
        format!(" The roadmap's reason: {reason}")
    })
}

/// `fields` as a sentence lists them: `title, description and refs`.
fn fields_listed(fields: &[Field]) -> String {
    let names: Vec<String> = fields.iter().map(|field| field.name().to_owned()).collect();
    and_listed(&names)
}

/// `names` as a sentence lists them: `a, b and c`.
fn and_listed(names: &[String]) -> String {
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

impl Kept {
    /// How many items' issues could not be kept.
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

/// As the person or the tool that ran it reads it: a line for each item's issue.
impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Planned(steps) if steps.is_empty() => writeln!(
                f,
                "The roadmap plans nothing and Coflight keeps no item of it."
            ),
            Self::Written(did) if did.is_empty() => writeln!(
                f,
                "The roadmap plans nothing and Coflight keeps no item of it."
            ),
            Self::Planned(steps) => {
                writeln!(f, "Nothing was written (--dry-run):")?;
                steps
                    .iter()
                    .try_for_each(|(key, step)| writeln!(f, "`{key}`: {}", Planning(step)))
            }
            Self::Written(did) => did
                .iter()
                .try_for_each(|(key, did)| writeln!(f, "`{key}`: {did}")),
        }
    }
}

/// A step as a dry run says it.
struct Planning<'a>(&'a Step);

impl fmt::Display for Planning<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Step::Create(PlannedItem {
                area: Some(area), ..
            }) => write!(
                f,
                "would create its issue and put the label `{area}` on it."
            ),
            Step::Create(_) => write!(f, "would create its issue."),
            Step::Align {
                issue,
                fields,
                labels,
                ..
            } => {
                let bring = (!fields.is_empty()).then(|| {
                    format!(
                        "bring the {} of {} to the item",
                        fields_listed(fields),
                        issue.key
                    )
                });
                match with_labels(bring, labels, false) {
                    clauses if clauses.is_empty() => {
                        write!(f, "{} is as the item says.", issue.key)
                    }
                    clauses => write!(f, "would {}.", and_listed(&clauses)),
                }
            }
            Step::Return {
                issue,
                fields,
                labels,
                reopen: true,
                ..
            } => write!(
                f,
                "would reopen {}, as the item is on the roadmap again{}.",
                issue.key,
                bringing(fields, labels)
            ),
            Step::Return {
                issue,
                fields,
                labels,
                ..
            } => write!(
                f,
                "would take the item, which is on the roadmap again, back onto {}{}.",
                issue.key,
                bringing(fields, labels)
            ),
            Step::Close {
                issue,
                to,
                why: Closing::SubIssuesFinished,
            } => write!(
                f,
                "the roadmap no longer plans it and cannot tell whether it was done or dropped, but every sub-issue of {} is finished: would move it to `{to}` and say so on it.",
                issue.key
            ),
            Step::Close { issue, to, why } => write!(
                f,
                "would move {} to `{to}` and say so on it.{}",
                issue.key,
                giving(why)
            ),
            Step::Note { issue, .. } => write!(
                f,
                "the roadmap no longer plans it and cannot tell whether it was done or dropped: would note on {} that people close it.",
                issue.key
            ),
            Step::Kept { told, .. } | Step::Wanted { told, .. } | Step::Told(told) => {
                write!(f, "{told}")
            }
            Step::Failed(error) => write!(f, "failed: {error}"),
        }
    }
}

impl fmt::Display for Told {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Working(issue) => write!(f, "{issue} records a branch, so its work keeps it."),
            Self::Left {
                issue,
                wanted,
                left,
            } => write!(
                f,
                "the roadmap's answer would move {issue} to `{wanted}`, but{}",
                left.told(issue)
            ),
            Self::Ended { issue, status } => write!(
                f,
                "the roadmap plans it, but {issue} is `{status}`, so no other issue is created: move {issue} back, or take the item off the roadmap."
            ),
            Self::Unknown(issue) => write!(
                f,
                "the roadmap no longer plans it and cannot tell whether it was done or dropped, so {issue} stays as it is."
            ),
        }
    }
}

impl fmt::Display for Did {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Created {
                issue,
                area: Some(area),
            } => write!(f, "created {issue} and put the label `{area}` on it."),
            Self::Created { issue, area: None } => write!(f, "created {issue}."),
            Self::Adopted {
                issue,
                fields,
                labels,
            } => write!(
                f,
                "took up {issue}, an unfinished issue of the project with its title{}.",
                brought(fields, labels)
            ),
            Self::Aligned {
                issue,
                fields,
                labels,
            } => {
                let bring = (!fields.is_empty()).then(|| {
                    format!(
                        "brought the {} of {issue} to the item",
                        fields_listed(fields)
                    )
                });
                match with_labels(bring, labels, true) {
                    clauses if clauses.is_empty() => write!(f, "{issue} is as the item says."),
                    clauses => write!(f, "{}.", and_listed(&clauses)),
                }
            }
            Self::Returned {
                issue,
                fields,
                labels,
                reopened: true,
            } => write!(
                f,
                "reopened {issue}, as the item is on the roadmap again{}.",
                brought(fields, labels)
            ),
            Self::Returned {
                issue,
                fields,
                labels,
                ..
            } => write!(
                f,
                "took the item, which is on the roadmap again, back onto {issue}{}.",
                brought(fields, labels)
            ),
            Self::Closed {
                issue,
                to,
                why: Closing::SubIssuesFinished,
            } => write!(
                f,
                "the roadmap no longer plans it and cannot tell whether it was done or dropped, but every sub-issue of {issue} is finished: moved it to `{to}` and said so on it."
            ),
            Self::Closed { issue, to, why } => {
                write!(
                    f,
                    "moved {issue} to `{to}` and said so on it.{}",
                    giving(why)
                )
            }
            Self::Noted(issue) => write!(
                f,
                "the roadmap no longer plans it and cannot tell whether it was done or dropped, so {issue} stays as it is; a note on it asks people to close it."
            ),
            Self::Told(told) => write!(f, "{told}"),
            Self::Failed(error) => write!(f, "failed: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;
    use crate::agent_cli::tests::in_claude_code;
    use crate::work::tests::{Board, now};

    /// Declares on the remote's `main` the scopes prefix `unit:` and a roadmap command that keeps
    /// the keys it is given in `tracked` and prints `items`, which each test writes.
    fn declared(board: &Board) {
        let root = board.root.path().display();
        board.declares(&format!(
            "version = 0\n\n[scopes]\nrun = \"true\"\nprefixes = [\"unit:\"]\n\n[roadmap]\nrun = \"cat > '{root}/tracked'; cat '{root}/items'\"\n"
        ));
    }

    /// Has the roadmap command print `items`, in the format's version.
    fn items(board: &Board, items: &serde_json::Value) {
        let printed = json!({"version": RoadmapItems::VERSION, "items": items});
        fs::write(board.root.path().join("items"), printed.to_string()).unwrap();
    }

    /// Has the roadmap command print `items`, saying it lists each area's items in the order work
    /// takes them.
    fn items_in_order(board: &Board, items: &serde_json::Value) {
        let printed = json!({"version": RoadmapItems::VERSION, "ordered": true, "items": items});
        fs::write(board.root.path().join("items"), printed.to_string()).unwrap();
    }

    fn planned(key: &str, title: &str) -> serde_json::Value {
        json!({"state": "planned", "key": key, "title": title, "source": format!("https://example.com/roadmap.md#{key}")})
    }

    fn in_area(key: &str, title: &str, area: &str) -> serde_json::Value {
        let mut item = planned(key, title);
        item["area"] = json!(area);
        item
    }

    fn kept(board: &Board, dry_run: bool) -> Result<Kept, RoadmapError> {
        let asked = Asked {
            project: None,
            dry_run,
        };
        run(&board.git, &board.multica, &asked, in_claude_code(), now())
    }

    fn said(board: &Board) -> String {
        kept(board, false).unwrap().to_string()
    }

    fn tracked_keys(board: &Board) -> String {
        fs::read_to_string(board.root.path().join("tracked")).unwrap()
    }

    #[test]
    fn a_run_creates_the_issues_of_new_items_as_a_dry_run_says_and_a_second_writes_nothing() {
        let board = Board::new();
        declared(&board);
        let mut sign_in = planned("sign-in", "Sign-in");
        sign_in["scopes"] = json!(["unit:auth"]);
        sign_in["refs"] = json!(["plan-auth"]);
        let mut reset = planned("reset", "Reset");
        reset["brief"] = json!({
            "background": ["Resets take a call."],
            "goal": ["A link by email resets a password."],
            "impact": ["Support"],
            "acceptance_criteria": ["A link resets it once."]
        });
        items(&board, &json!([sign_in, reset]));

        assert_eq!(
            kept(&board, true).unwrap().to_string(),
            "Nothing was written (--dry-run):\n`sign-in`: would create its issue.\n`reset`: would create its issue.\n"
        );
        assert_eq!(board.read(20, "key"), None);

        assert_eq!(
            said(&board),
            "`sign-in`: created APP-20.\n`reset`: created APP-21.\n"
        );
        assert_eq!(tracked_keys(&board), "");
        assert_eq!(
            [
                board.read(20, "title"),
                board.read(20, "status"),
                board.read(20, "description"),
                board.read(20, "meta-coflight.roadmap_item"),
                board.read(20, "meta-coflight.roadmap_refs"),
                board.read(20, "meta-coflight.repository"),
            ],
            [
                Some("Sign-in".to_owned()),
                Some("todo".to_owned()),
                Some("> This is the roadmap item `sign-in`. Until work on it starts, the title and the description follow [the source](https://example.com/roadmap.md#sign-in), so change them there, and leave your thoughts in a comment.".to_owned()),
                Some("sign-in".to_owned()),
                Some(r#"["plan-auth"]"#.to_owned()),
                Some(board.git.repository().unwrap().as_str().to_owned()),
            ]
        );
        assert!(
            board
                .read(20, "meta-coflight.planned_scopes")
                .is_some_and(|planned| planned.contains("unit:auth"))
        );
        assert_eq!(
            board.read(21, "description").as_deref(),
            Some(
                "> This is the roadmap item `reset`. Until work on it starts, the title and the description follow [the source](https://example.com/roadmap.md#reset), so change them there, and leave your thoughts in a comment.\n\n### Background\n- Resets take a call.\n\n### Goal\n- A link by email resets a password.\n\n### Impact\n- Support\n\n### Acceptance criteria\n1. A link resets it once."
            )
        );
        assert_eq!(
            [
                board.read(21, "meta-coflight.roadmap_refs"),
                board.read(21, "meta-coflight.planned_scopes")
            ],
            [None, None]
        );

        let writes = board.writes();
        assert_eq!(
            said(&board),
            "`sign-in`: APP-20 is as the item says.\n`reset`: APP-21 is as the item says.\n"
        );
        assert_eq!(board.writes(), writes);
        assert_eq!(tracked_keys(&board), "reset\nsign-in\n");
    }

    #[test]
    fn an_item_s_issue_records_its_area_and_its_place_there_and_rewrites_them_only_when_they_change()
     {
        let board = Board::new();
        declared(&board);
        items_in_order(
            &board,
            &json!([
                in_area("sign-in", "Sign-in", "Accounts"),
                in_area("export", "Export", "Billing"),
                in_area("reset", "Reset", "Accounts"),
                planned("search", "Search")
            ]),
        );
        said(&board);
        let recorded = |number| {
            (
                board.read(number, "meta-coflight.roadmap_area"),
                board.read(number, "meta-coflight.roadmap_order"),
            )
        };
        let some = |value: &str| Some(value.to_owned());
        assert_eq!(
            [recorded(20), recorded(21), recorded(22), recorded(23)],
            [
                (some("Accounts"), some("1")),
                (some("Billing"), some("1")),
                (some("Accounts"), some("2")),
                (None, None)
            ]
        );

        // Read back as recorded, the place as a number, nothing is written again.
        let writes = board.writes();
        assert_eq!(
            said(&board),
            "`sign-in`: APP-20 is as the item says.\n`export`: APP-21 is as the item says.\n`reset`: APP-22 is as the item says.\n`search`: APP-23 is as the item says.\n"
        );
        assert_eq!(board.writes(), writes);

        items_in_order(
            &board,
            &json!([
                in_area("reset", "Reset", "Accounts"),
                in_area("export", "Export", "Billing"),
                in_area("sign-in", "Sign-in", "Accounts"),
                in_area("search", "Search", "Billing")
            ]),
        );
        assert_eq!(
            kept(&board, true).unwrap().to_string(),
            "Nothing was written (--dry-run):\n`reset`: would bring the place in its area of APP-22 to the item.\n`export`: APP-21 is as the item says.\n`sign-in`: would bring the place in its area of APP-20 to the item.\n`search`: would bring the area and place in its area of APP-23 to the item and put the label `Billing` on APP-23.\n"
        );
        said(&board);
        assert_eq!(
            [recorded(20), recorded(21), recorded(22), recorded(23)],
            [
                (some("Accounts"), some("2")),
                (some("Billing"), some("1")),
                (some("Accounts"), some("1")),
                (some("Billing"), some("2"))
            ]
        );

        // A roadmap that no longer says its order gives no place, and an item that leaves its area
        // records none. An issue that records a branch keeps following its item's area.
        fs::write(
            board
                .root
                .path()
                .join("issues/issue-21/meta-coflight.branch"),
            "feature/export",
        )
        .unwrap();
        items(
            &board,
            &json!([
                in_area("reset", "Reset", "Accounts"),
                in_area("export", "Export again", "Accounts"),
                planned("sign-in", "Sign-in"),
                in_area("search", "Search", "Billing")
            ]),
        );
        assert_eq!(
            said(&board),
            "`reset`: brought the place in its area of APP-22 to the item.\n`export`: brought the area and place in its area of APP-21 to the item, put the label `Accounts` on APP-21 and took the label `Billing` off APP-21.\n`sign-in`: brought the area and place in its area of APP-20 to the item and took the label `Accounts` off APP-20.\n`search`: brought the place in its area of APP-23 to the item.\n"
        );
        assert_eq!(
            [recorded(20), recorded(21), recorded(22), recorded(23)],
            [
                (None, None),
                (some("Accounts"), None),
                (some("Accounts"), None),
                (some("Billing"), None)
            ]
        );
        assert_eq!(board.read(21, "title"), some("Export"));
        assert!(
            said(&board).contains("`export`: APP-21 records a branch, so its work keeps it.\n")
        );
    }

    #[test]
    fn an_item_s_issue_shows_and_records_what_it_waits_for_whether_or_not_it_records_a_branch() {
        let waiting = |decisions: &[&str], waits: &[&str]| {
            let mut item = planned("sign-in", "Sign-in");
            item["decisions"] = json!(decisions);
            item["awaits"] = json!(waits);
            item["brief"] = json!({
                "background": ["Only passwords sign people in."], "goal": ["A link signs people in."],
                "impact": ["App users"], "acceptance_criteria": ["A link signs in once."]
            });
            json!([item])
        };
        let board = Board::new();
        declared(&board);
        items(
            &board,
            &waiting(
                &["The product owner sets how long a link lasts."],
                &[
                    "The mail team opens the domain.",
                    "The security team's answer",
                ],
            ),
        );
        said(&board);
        let recorded = || {
            ["decisions", "awaits"]
                .map(|kind| board.read(20, &format!("meta-coflight.roadmap_{kind}")))
        };
        assert!(
            board.read(20, "description").is_some_and(|description| {
                description.contains("in a comment.\n\n### To decide\n- The product owner sets how long a link lasts.\n\n### Waiting for\n- The mail team opens the domain.\n- The security team's answer\n\n### Background\n")
            })
        );
        assert_eq!(
            recorded(),
            [
                r#"["The product owner sets how long a link lasts."]"#,
                r#"["The mail team opens the domain.","The security team's answer"]"#
            ]
            .map(|json| Some(json.to_owned()))
        );
        let writes = board.writes();
        assert_eq!(said(&board), "`sign-in`: APP-20 is as the item says.\n");
        assert_eq!(board.writes(), writes);

        items(&board, &waiting(&[], &["The security team's answer"]));
        assert_eq!(
            said(&board),
            "`sign-in`: brought the description, decisions and waits of APP-20 to the item.\n"
        );

        // The work's own issue keeps its description, and goes on saying what is in its way.
        let description = board.read(20, "description");
        fs::write(
            board
                .root
                .path()
                .join("issues/issue-20/meta-coflight.branch"),
            "feature/sign-in",
        )
        .unwrap();
        items(&board, &waiting(&[], &[]));
        assert_eq!(
            said(&board),
            "`sign-in`: brought the waits of APP-20 to the item.\n"
        );
        assert_eq!(
            (recorded(), board.read(20, "description")),
            ([None, None], description)
        );
    }

    /// Adds `APP-<number>` in `status` as a sub-issue of `APP-<parent>`.
    fn sub_issue(board: &Board, number: u32, status: &str, parent: u32) {
        board.issue(number, status, None);
        fs::write(
            board
                .root
                .path()
                .join(format!("issues/issue-{number}/parent")),
            format!("issue-{parent}"),
        )
        .unwrap();
    }

    #[test]
    fn an_area_s_label_goes_on_its_item_s_issue_and_unfinished_sub_issues_and_moves_with_the_area()
    {
        let board = Board::new();
        declared(&board);
        board.label("label-7", "Billing");
        board.label("label-8", "Urgent");
        let on = |number| board.labels(number).join(", ");
        items(
            &board,
            &json!([
                in_area("sign-in", "Sign-in", "Accounts"),
                in_area("export", "Export", "Billing"),
                planned("search", "Search")
            ]),
        );
        assert_eq!(
            kept(&board, true).unwrap().to_string(),
            "Nothing was written (--dry-run):\n`sign-in`: would create its issue and put the label `Accounts` on it.\n`export`: would create its issue and put the label `Billing` on it.\n`search`: would create its issue.\n"
        );
        assert_eq!(
            said(&board),
            "`sign-in`: created APP-20 and put the label `Accounts` on it.\n`export`: created APP-21 and put the label `Billing` on it.\n`search`: created APP-22.\n"
        );
        assert_eq!([on(20), on(21), on(22)], ["Accounts", "Billing", ""]);
        // The labels are listed once, and only the missing one is created, in the areas' colour.
        let calls = board.calls();
        assert_eq!(
            (
                calls.matches("label list").count(),
                calls.matches("label create").count()
            ),
            (1, 1)
        );
        assert!(
            calls.contains(&format!(
                "label create --name Accounts --color {}",
                area_label::COLOR
            )),
            "{calls}"
        );

        // An unfinished sub-issue gets the label beside its own; a finished one is left as it is.
        sub_issue(&board, 30, "in_progress", 20);
        sub_issue(&board, 31, "done", 20);
        fs::write(
            board.root.path().join("issues/issue-30/labels"),
            "label-8\n",
        )
        .unwrap();
        assert_eq!(
            said(&board),
            "`sign-in`: put the label `Accounts` on APP-30.\n`export`: APP-21 is as the item says.\n`search`: APP-22 is as the item says.\n"
        );
        assert_eq!([on(30), on(31)], ["Urgent, Accounts", ""]);
        let writes = board.writes();
        said(&board);
        assert_eq!(board.writes(), writes);

        // One item moves to another area and another leaves its, though its issue records a branch:
        // the labels of the areas left come off, and no label is deleted or otherwise touched.
        fs::write(
            board
                .root
                .path()
                .join("issues/issue-21/meta-coflight.branch"),
            "feature/export",
        )
        .unwrap();
        items(
            &board,
            &json!([
                in_area("sign-in", "Sign-in", "Billing"),
                planned("export", "Export"),
                planned("search", "Search")
            ]),
        );
        assert_eq!(
            kept(&board, true).unwrap().to_string(),
            "Nothing was written (--dry-run):\n`sign-in`: would bring the area of APP-20 to the item, put the label `Billing` on APP-20 and APP-30 and take the label `Accounts` off APP-20 and APP-30.\n`export`: would bring the area of APP-21 to the item and take the label `Billing` off APP-21.\n`search`: APP-22 is as the item says.\n"
        );
        assert_eq!(
            said(&board),
            "`sign-in`: brought the area of APP-20 to the item, put the label `Billing` on APP-20 and APP-30 and took the label `Accounts` off APP-20 and APP-30.\n`export`: brought the area of APP-21 to the item and took the label `Billing` off APP-21.\n`search`: APP-22 is as the item says.\n"
        );
        assert_eq!(
            [on(20), on(21), on(30), on(31)],
            ["Billing", "", "Urgent, Billing", ""]
        );
        let calls = board.calls();
        assert_eq!(
            (
                fs::read_dir(board.root.path().join("labels"))
                    .unwrap()
                    .count(),
                calls.contains("label delete") || calls.contains("label update")
            ),
            (3, false)
        );
        assert!(
            said(&board).contains("`export`: APP-21 records a branch, so its work keeps it.\n")
        );
    }

    #[test]
    fn a_label_another_created_first_is_the_area_s_and_one_not_created_leaves_the_area_to_the_next_run()
     {
        let board = Board::new();
        declared(&board);
        fs::write(board.root.path().join("race-label"), "").unwrap();
        items(&board, &json!([in_area("sign-in", "Sign-in", "Accounts")]));
        assert_eq!(
            said(&board),
            "`sign-in`: created APP-20 and put the label `Accounts` on it.\n"
        );
        assert_eq!(
            (
                board.labels(20),
                board.calls().matches("label list").count()
            ),
            (vec!["Accounts".to_owned()], 2)
        );

        // A create refused for another reason fails the item, whose issue records its area before
        // any label of it goes on, so the next run puts on the label it lacks.
        fs::write(board.root.path().join("refuse-label"), "").unwrap();
        items(
            &board,
            &json!([
                in_area("sign-in", "Sign-in", "Accounts"),
                in_area("export", "Export", "Billing")
            ]),
        );
        let kept = kept(&board, false).unwrap();
        let lines: Vec<String> = kept.to_string().lines().map(str::to_owned).collect();
        assert_eq!(kept.failed(), 1);
        assert!(
            lines[1].starts_with("`export`: failed: ") && lines[1].contains("refused"),
            "{}",
            lines[1]
        );
        assert_eq!(
            (
                board.read(21, "meta-coflight.roadmap_area"),
                board.labels(21)
            ),
            (Some("Billing".to_owned()), Vec::<String>::new())
        );
        assert_eq!(
            said(&board),
            "`sign-in`: APP-20 is as the item says.\n`export`: put the label `Billing` on APP-21.\n"
        );
    }

    #[test]
    fn an_area_s_label_goes_on_only_once_its_area_is_recorded_so_an_area_moved_back_leaves_no_other()
     {
        let board = Board::new();
        declared(&board);
        items(&board, &json!([in_area("sign-in", "Sign-in", "Accounts")]));
        said(&board);

        // The area's write is refused after the old label came off, before the new one went on.
        fs::write(board.root.path().join("refuse-metadata"), "").unwrap();
        items(&board, &json!([in_area("sign-in", "Sign-in", "Billing")]));
        assert_eq!(kept(&board, false).unwrap().failed(), 1);
        assert_eq!(
            (
                board.read(20, "meta-coflight.roadmap_area"),
                board.labels(20)
            ),
            (Some("Accounts".to_owned()), Vec::<String>::new())
        );

        items(&board, &json!([in_area("sign-in", "Sign-in", "Accounts")]));
        assert_eq!(
            said(&board),
            "`sign-in`: put the label `Accounts` on APP-20.\n"
        );
        assert_eq!(board.labels(20), ["Accounts"]);
    }

    #[test]
    fn an_area_renamed_only_in_case_is_recorded_as_the_roadmap_spells_it_and_keeps_its_label() {
        let board = Board::new();
        declared(&board);
        items(&board, &json!([in_area("sign-in", "Sign-in", "Accounts")]));
        said(&board);

        items(&board, &json!([in_area("sign-in", "Sign-in", "accounts")]));
        assert_eq!(
            said(&board),
            "`sign-in`: brought the area of APP-20 to the item.\n"
        );
        assert_eq!(
            (
                board.read(20, "meta-coflight.roadmap_area"),
                board.labels(20)
            ),
            (Some("accounts".to_owned()), vec!["Accounts".to_owned()])
        );
    }

    #[test]
    fn an_item_issue_left_open_after_its_item_leaves_the_roadmap_gives_up_its_place_and_waits() {
        let board = Board::new();
        declared(&board);
        let waiting = |key: &str, title: &str| {
            let mut item = in_area(key, title, "Accounts");
            item["decisions"] = json!(["The product owner sets the order."]);
            item["awaits"] = json!(["The security team's answer"]);
            item
        };
        items_in_order(
            &board,
            &json!([
                waiting("sign-in", "Sign-in"),
                waiting("reset", "Reset"),
                waiting("export", "Export")
            ]),
        );
        said(&board);
        for number in [20, 21] {
            fs::write(
                board
                    .root
                    .path()
                    .join(format!("issues/issue-{number}/status")),
                "backlog",
            )
            .unwrap();
        }

        // A person parked the first two; the roadmap cannot tell what became of the third.
        items_in_order(
            &board,
            &json!([
                {"state": "done", "key": "sign-in"},
                {"state": "dropped", "key": "reset"},
                {"state": "unknown", "key": "export"}
            ]),
        );
        let told = said(&board);
        assert!(
            told.contains("would move APP-20 to `done`")
                && told.contains("would move APP-21 to `cancelled`"),
            "{told}"
        );
        let recorded = |number| {
            (
                board.read(number, "status"),
                board.read(number, "meta-coflight.roadmap_area"),
                board.read(number, "meta-coflight.roadmap_order"),
                board
                    .read(number, "meta-coflight.roadmap_decisions")
                    .or_else(|| board.read(number, "meta-coflight.roadmap_awaits")),
                board.read(number, "meta-coflight.roadmap_left").is_some(),
            )
        };
        let status = |status: &str| Some(status.to_owned());
        let accounts = || Some("Accounts".to_owned());
        // The item said done is marked left too: a person keeps its issue, so a person is asked to
        // close it rather than the summary by area counting it as planned.
        assert_eq!(
            [recorded(20), recorded(21), recorded(22)],
            [
                (status("backlog"), accounts(), None, None, true),
                (status("backlog"), accounts(), None, None, true),
                (status("todo"), accounts(), None, None, true)
            ]
        );

        let writes = board.writes();
        said(&board);
        assert_eq!(board.writes(), writes);
    }

    #[test]
    fn an_item_s_issue_follows_it_until_it_records_a_branch_and_only_an_answer_closes_it() {
        let board = Board::new();
        declared(&board);
        let mut sign_in = planned("sign-in", "Sign-in");
        sign_in["scopes"] = json!(["unit:auth"]);
        sign_in["refs"] = json!(["plan-auth"]);
        items(&board, &json!([sign_in, planned("reset", "Reset")]));
        said(&board);
        fs::write(
            board
                .root
                .path()
                .join("issues/issue-21/meta-coflight.branch"),
            "feature/reset",
        )
        .unwrap();

        items(
            &board,
            &json!([
                planned("sign-in", "Sign-in form"),
                planned("reset", "Reset password")
            ]),
        );
        assert_eq!(
            said(&board),
            "`sign-in`: brought the title, refs and planned scopes of APP-20 to the item.\n`reset`: APP-21 records a branch, so its work keeps it.\n"
        );
        assert_eq!(
            [
                board.read(20, "title"),
                board.read(20, "meta-coflight.roadmap_refs"),
                board.read(20, "meta-coflight.planned_scopes"),
                board.read(21, "title"),
            ],
            [
                Some("Sign-in form".to_owned()),
                None,
                None,
                Some("Reset".to_owned())
            ]
        );

        // An answer left out, or a scope outside the contract's prefixes, writes nothing.
        let writes = board.writes();
        let mut outside = planned("sign-in", "Sign-in form");
        outside["scopes"] = json!(["api:auth"]);
        items(&board, &json!([outside]));
        let refused = kept(&board, false).unwrap_err().to_string();
        assert!(
            refused.contains("`reset` was given as a tracked key but is not answered")
                && refused.contains("`sign-in`: the contract at the base commit does not accept the planned scopes `api:auth`"),
            "{refused}"
        );
        assert_eq!(board.writes(), writes);

        items(
            &board,
            &json!([{"state": "done", "key": "sign-in"}, {"state": "dropped", "key": "reset"}]),
        );
        assert_eq!(
            said(&board),
            "`sign-in`: moved APP-20 to `done` and said so on it.\n`reset`: moved APP-21 to `cancelled` and said so on it.\n"
        );

        items(&board, &json!([planned("sign-in", "Sign-in form")]));
        assert_eq!(
            said(&board),
            "`sign-in`: the roadmap plans it, but APP-20 is `done`, so no other issue is created: move APP-20 back, or take the item off the roadmap.\n"
        );
        assert_eq!(board.read(22, "key"), None);

        // The issue records once that the roadmap wants it back, until that no longer holds: a
        // person brings it back to work, or the item leaves the roadmap.
        let wants = || board.read(20, "meta-coflight.roadmap_wants");
        assert_eq!(wants(), Some("todo".to_owned()));
        let writes = board.writes();
        said(&board);
        assert_eq!(board.writes(), writes);
        let status = board.root.path().join("issues/issue-20/status");
        fs::write(&status, "todo").unwrap();
        said(&board);
        assert_eq!(wants(), None);
        fs::write(&status, "done").unwrap();
        said(&board);
        assert_eq!(wants(), Some("todo".to_owned()));
        items(&board, &json!([]));
        said(&board);
        assert_eq!(wants(), None);
    }

    #[test]
    fn a_run_that_could_not_answer_an_item_takes_back_no_status_it_wanted() {
        let board = Board::new();
        declared(&board);
        items(&board, &json!([planned("sign-in", "Sign-in")]));
        said(&board);
        fs::write(board.root.path().join("issues/issue-20/status"), "done").unwrap();
        said(&board);
        let wants = || board.read(20, "meta-coflight.roadmap_wants");
        assert_eq!(wants(), Some("todo".to_owned()));

        // The item leaves the roadmap while two unfinished issues keep another, which fails.
        for number in [7, 8] {
            board.issue(number, "todo", None);
            let issue = board.root.path().join(format!("issues/issue-{number}"));
            fs::write(issue.join("meta-coflight.roadmap_item"), "reset").unwrap();
            fs::write(
                issue.join("meta-coflight.repository"),
                board.git.repository().unwrap().as_str(),
            )
            .unwrap();
        }
        items(&board, &json!([planned("reset", "Reset")]));
        let told = said(&board);
        assert!(told.contains("several unfinished issues keep it"), "{told}");
        assert_eq!(wants(), Some("todo".to_owned()));
    }

    #[test]
    fn an_item_takes_up_the_one_unfinished_issue_with_its_title_that_keeps_nothing_else() {
        let board = Board::new();
        declared(&board);
        // What a run stopped before it recorded the item leaves: an issue with the item's title.
        board.issue(7, "todo", None);
        // An issue that keeps another item, and one whose answer the roadmap does not know.
        board.issue(8, "todo", None);
        let other = board.root.path().join("issues/issue-8");
        fs::write(other.join("title"), "Reset").unwrap();
        fs::write(other.join("meta-coflight.roadmap_item"), "recover").unwrap();
        fs::write(
            other.join("meta-coflight.repository"),
            board.git.repository().unwrap().as_str(),
        )
        .unwrap();
        items(
            &board,
            &json!([planned("sign-in", "Sign-in"), planned("reset", "Reset"), {"state": "unknown", "key": "recover"}]),
        );

        let kept = kept(&board, false).unwrap();
        assert_eq!(kept.failed(), 1);
        let lines: Vec<String> = kept.to_string().lines().map(str::to_owned).collect();
        assert_eq!(
            lines[0],
            "`sign-in`: took up APP-7, an unfinished issue of the project with its title, and brought its description to the item."
        );
        assert!(
            lines[1].starts_with("`reset`: failed: ")
                && lines[1].contains("Active duplicate issue exists: APP-8 Reset"),
            "{}",
            lines[1]
        );
        assert_eq!(
            lines[2],
            "`recover`: the roadmap no longer plans it and cannot tell whether it was done or dropped, so APP-8 stays as it is; a note on it asks people to close it."
        );
        assert_eq!(
            [
                board.read(7, "meta-coflight.roadmap_item"),
                board.read(8, "meta-coflight.roadmap_item"),
                board.read(20, "key"),
            ],
            [Some("sign-in".to_owned()), Some("recover".to_owned()), None]
        );
    }

    #[test]
    fn an_item_listed_before_the_one_it_replaces_gets_its_title_in_the_same_run() {
        let board = Board::new();
        declared(&board);
        items(&board, &json!([planned("reset", "Reset")]));
        said(&board);

        items(
            &board,
            &json!([planned("reset-by-mail", "Reset"), {"state": "done", "key": "reset"}]),
        );
        assert_eq!(
            said(&board),
            "`reset-by-mail`: created APP-21.\n`reset`: moved APP-20 to `done` and said so on it.\n"
        );
        assert_eq!(
            board.read(21, "meta-coflight.roadmap_item"),
            Some("reset-by-mail".to_owned())
        );
    }

    #[test]
    fn an_item_that_leaves_undone_is_told_once_and_its_key_coming_back_takes_its_issue_up_again() {
        let board = Board::new();
        declared(&board);
        let all = |b: &str| {
            json!([
                planned("a", "Alpha"),
                planned("b", b),
                planned("c", "Gamma"),
                planned("d", "Delta")
            ])
        };
        items(&board, &all("Beta"));
        said(&board);
        fs::write(
            board
                .root
                .path()
                .join("issues/issue-23/meta-coflight.branch"),
            "feature/delta",
        )
        .unwrap();
        let left = |number| board.read(number, "meta-coflight.roadmap_left");
        let noted = |number, n| board.read(number, &format!("comment-{n}"));

        items(
            &board,
            &json!([
                {"state": "unknown", "key": "a"},
                {"state": "unknown", "key": "b"},
                {"state": "dropped", "key": "c"},
                {"state": "dropped", "key": "d"}
            ]),
        );
        assert_eq!(
            said(&board),
            "`a`: the roadmap no longer plans it and cannot tell whether it was done or dropped, so APP-20 stays as it is; a note on it asks people to close it.\n\
             `b`: the roadmap no longer plans it and cannot tell whether it was done or dropped, so APP-21 stays as it is; a note on it asks people to close it.\n\
             `c`: moved APP-22 to `cancelled` and said so on it.\n\
             `d`: moved APP-23 to `cancelled` and said so on it.\n"
        );
        assert_eq!(
            noted(20, 1).as_deref(),
            Some(
                "/note The roadmap no longer plans this item (`a`). It does not say whether the item was done or dropped, so this issue stays as it is. Move it to `done` if it was done, or to `cancelled` if it was dropped. If the item comes back to the roadmap after that, this issue is reopened.\n\n- Session: Claude Code `1a5b3c47`"
            )
        );
        let at = Some(now().to_string());
        assert_eq!(
            [left(20), left(21), left(22), left(23)],
            [at.clone(), at.clone(), at.clone(), at.clone()]
        );

        // Told once: a second run with the same answers writes nothing.
        let writes = board.writes();
        assert_eq!(
            said(&board),
            "`a`: the roadmap no longer plans it and cannot tell whether it was done or dropped, so APP-20 stays as it is.\n\
             `b`: the roadmap no longer plans it and cannot tell whether it was done or dropped, so APP-21 stays as it is.\n"
        );
        assert_eq!((board.writes(), noted(20, 2)), (writes, None));

        // People closed APP-20 as done, though they could not tell either; the items come back.
        fs::write(board.root.path().join("issues/issue-20/status"), "done").unwrap();
        items(&board, &all("Beta again"));
        assert_eq!(
            said(&board),
            "`a`: reopened APP-20, as the item is on the roadmap again.\n\
             `b`: took the item, which is on the roadmap again, back onto APP-21, and brought its title to the item.\n\
             `c`: reopened APP-22, as the item is on the roadmap again.\n\
             `d`: the roadmap plans it, but APP-23 is `cancelled`, so no other issue is created: move APP-23 back, or take the item off the roadmap.\n"
        );
        assert_eq!(
            [
                board.read(20, "status"),
                board.read(21, "title"),
                board.read(22, "status"),
                board.read(23, "status"),
            ],
            [
                Some("todo".to_owned()),
                Some("Beta again".to_owned()),
                Some("todo".to_owned()),
                Some("cancelled".to_owned()),
            ]
        );
        assert_eq!(
            [left(20), left(21), left(22), left(23)],
            [None, None, None, at]
        );
        assert_eq!(board.read(24, "key"), None);
    }

    #[test]
    fn an_item_the_roadmap_cannot_answer_closes_once_every_sub_issue_of_it_is_finished() {
        let board = Board::new();
        declared(&board);
        items(
            &board,
            &json!([
                planned("p", "Package"),
                planned("q", "Queue"),
                planned("r", "Rest")
            ]),
        );
        said(&board);
        let under = |number, status, parent| {
            board.issue(number, status, None);
            fs::write(
                board
                    .root
                    .path()
                    .join(format!("issues/issue-{number}/parent")),
                parent,
            )
            .unwrap();
        };
        under(30, "in_progress", "issue-20");
        under(31, "done", "issue-20");
        under(32, "cancelled", "issue-21");
        let unknown = json!([
            {"state": "unknown", "key": "p"},
            {"state": "unknown", "key": "q"},
            {"state": "unknown", "key": "r"}
        ]);
        items(&board, &unknown);
        assert_eq!(
            said(&board),
            "`p`: the roadmap no longer plans it and cannot tell whether it was done or dropped, so APP-20 stays as it is; a note on it asks people to close it.\n\
             `q`: the roadmap no longer plans it and cannot tell whether it was done or dropped, but every sub-issue of APP-21 is finished: moved it to `cancelled` and said so on it.\n\
             `r`: the roadmap no longer plans it and cannot tell whether it was done or dropped, so APP-22 stays as it is; a note on it asks people to close it.\n"
        );
        assert!(
            board
                .read(20, "comment-1")
                .is_some_and(|note| note
                    .contains("Once every sub-issue is finished, this issue closes too.")),
            "{:?}",
            board.read(20, "comment-1")
        );
        assert!(
            board
                .read(22, "comment-1")
                .is_some_and(|note| !note.contains("sub-issue")),
            "{:?}",
            board.read(22, "comment-1")
        );

        // The last open sub-issue of APP-20 finishes; the noted APP-22 stays for people to close.
        fs::write(board.root.path().join("issues/issue-30/status"), "done").unwrap();
        assert_eq!(
            said(&board),
            "`p`: the roadmap no longer plans it and cannot tell whether it was done or dropped, but every sub-issue of APP-20 is finished: moved it to `done` and said so on it.\n\
             `r`: the roadmap no longer plans it and cannot tell whether it was done or dropped, so APP-22 stays as it is.\n"
        );
        assert_eq!(
            board.read(21, "comment-1").as_deref(),
            Some(
                "/note The roadmap no longer plans this item and every sub-issue is finished, so this moves the issue to `cancelled`.\n\n- Session: Claude Code `1a5b3c47`\n\n```coflight\nclosed version=0 to=cancelled claude_code=7d0c5a3e-4b1f-4e2a-9c6d-2f8e1a5b3c47\n```\n"
            )
        );
        assert!(
            board
                .read(20, "comment-2")
                .is_some_and(|note| note.starts_with(
                    "/note The roadmap no longer plans this item and every sub-issue is finished, so this moves the issue to `done`."
                )),
            "{:?}",
            board.read(20, "comment-2")
        );
        let at = Some(now().to_string());
        assert_eq!(
            [
                board.read(20, "status"),
                board.read(21, "status"),
                board.read(22, "status"),
                board.read(20, "meta-coflight.roadmap_left"),
                board.read(21, "meta-coflight.roadmap_left"),
            ],
            [
                Some("done".to_owned()),
                Some("cancelled".to_owned()),
                Some("todo".to_owned()),
                at.clone(),
                at,
            ]
        );
    }

    #[test]
    fn an_item_s_issue_says_why_it_closes_once_however_its_writes_fail_and_again_each_time_it_closes()
     {
        let board = Board::new();
        declared(&board);
        items(
            &board,
            &json!([planned("sign-in", "Sign-in"), planned("reset", "Reset")]),
        );
        said(&board);
        let notes = |number: u32| -> Vec<String> {
            (1..)
                .map_while(|n| board.read(number, &format!("comment-{n}")))
                .collect()
        };
        let closed = |to: &str| {
            format!(
                "\n\n```coflight\nclosed version=0 to={to} claude_code=7d0c5a3e-4b1f-4e2a-9c6d-2f8e1a5b3c47\n```\n"
            )
        };
        let landed = "landed with [#1153](https://example.com/pr/1153)";
        items(
            &board,
            &json!([{"state": "done", "key": "sign-in", "reason": landed}, {"state": "dropped", "key": "reset"}]),
        );
        assert_eq!(
            kept(&board, true).unwrap().to_string(),
            format!(
                "Nothing was written (--dry-run):\n`sign-in`: would move APP-20 to `done` and say so on it. The roadmap's reason: {landed}\n`reset`: would move APP-21 to `cancelled` and say so on it.\n"
            )
        );

        // The note on APP-20 fails, so it does not move; APP-21 closes with its note.
        fs::write(board.root.path().join("refuse-comment"), "").unwrap();
        assert_eq!(kept(&board, false).unwrap().failed(), 1);
        assert_eq!(
            (board.read(20, "status").as_deref(), notes(20).len()),
            (Some("todo"), 0)
        );
        assert_eq!(
            notes(21),
            [format!(
                "/note The roadmap says this item was dropped, so this moves the issue to `cancelled`.\n\n- Session: Claude Code `1a5b3c47`{}",
                closed("cancelled")
            )]
        );

        // The move fails after the note: the next run moves it and leaves no second note.
        fs::write(board.root.path().join("refuse-status"), "").unwrap();
        assert_eq!(kept(&board, false).unwrap().failed(), 1);
        assert_eq!(
            (board.read(20, "status").as_deref(), notes(20).len()),
            (Some("todo"), 1)
        );
        let run = said(&board);
        assert!(
            run.starts_with(&format!(
                "`sign-in`: moved APP-20 to `done` and said so on it. The roadmap's reason: {landed}\n"
            )),
            "{run}"
        );
        assert_eq!(
            (board.read(20, "status").as_deref(), notes(20)),
            (
                Some("done"),
                vec![format!(
                    "/note The roadmap says this item is done, so this moves the issue to `done`.\n\n- Reason: {landed}\n- Session: Claude Code `1a5b3c47`{}",
                    closed("done")
                )]
            )
        );

        // The item comes back and is dropped again: its issue closes again, with a note of its own.
        items(&board, &json!([planned("reset", "Reset")]));
        said(&board);
        items(
            &board,
            &json!([{"state": "dropped", "key": "reset"}, planned("export", "Export"), planned("search", "Search")]),
        );
        let run = said(&board);
        assert!(
            run.starts_with("`reset`: moved APP-21 to `cancelled` and said so on it.\n"),
            "{run}"
        );
        assert_eq!(notes(21).len(), 2);
    }

    #[test]
    fn a_closing_note_someone_deleted_is_left_again_and_a_changed_answer_gets_a_note_of_its_own() {
        let board = Board::new();
        declared(&board);
        items(
            &board,
            &json!([planned("export", "Export"), planned("search", "Search")]),
        );
        said(&board);
        let notes = |number: u32| -> Vec<String> {
            (1..)
                .map_while(|n| board.read(number, &format!("comment-{n}")))
                .collect()
        };
        let closed = |to: &str| {
            format!(
                "\n\n```coflight\nclosed version=0 to={to} claude_code=7d0c5a3e-4b1f-4e2a-9c6d-2f8e1a5b3c47\n```\n"
            )
        };

        // A note someone deleted after the move failed is left again.
        items(
            &board,
            &json!([{"state": "done", "key": "export"}, planned("search", "Search")]),
        );
        fs::write(board.root.path().join("refuse-status"), "").unwrap();
        assert_eq!(kept(&board, false).unwrap().failed(), 1);
        let timeline = board.root.path().join("issues/issue-20/timeline");
        let deleted = fs::read_to_string(&timeline).unwrap().replace(
            "\"type\": \"comment\",",
            "\"type\": \"comment\", \"deleted_at\": \"2026-12-06T10:01:00Z\",",
        );
        fs::write(&timeline, deleted).unwrap();
        said(&board);
        assert_eq!(
            (board.read(20, "status").as_deref(), notes(20).len()),
            (Some("done"), 2)
        );

        // The roadmap's answer changes between a failed move and the next run: the issue moves where
        // the answer now says, with a note saying so.
        items(&board, &json!([{"state": "done", "key": "search"}]));
        fs::write(board.root.path().join("refuse-status"), "").unwrap();
        assert_eq!(kept(&board, false).unwrap().failed(), 1);
        items(&board, &json!([{"state": "dropped", "key": "search"}]));
        said(&board);
        let search = notes(21);
        assert_eq!(board.read(21, "status").as_deref(), Some("cancelled"));
        assert!(
            search.len() == 2
                && search[0].contains(&closed("done"))
                && search[1].contains(&closed("cancelled")),
            "{search:?}"
        );
    }
}
