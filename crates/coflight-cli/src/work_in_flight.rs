//! The work in flight of a workspace: the unfinished issues of the projects asked for, each with its
//! blockers, what its checkout published, the finished roadmap item it is left under and its last run
//! when an agent or a squad has it, and for those under way when their timeline last recorded
//! something, what among them waits on a person to decide, with the finished issues of items their
//! roadmaps still plan, and each project's roadmap by area.
//! Gathered when asked from Multica alone, the issues under way first; nothing is kept between
//! gatherings.

pub(crate) mod doc;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use coflight_multica::{
    AgentId, Assignee, Blocker, Comment, CommentId, Issue, IssueId, IssueRun, IssueScope, Multica,
    MulticaError, Named, Project, ProjectId, RunState, SquadId, StatusCatalog, StatusCategory,
    StatusKey, TimelineEntry, UserId,
};
use jiff::Timestamp;

use crate::branches::Absent;
use crate::roadmap::RoadmapLines;
use crate::scope_notice::{self, SharedScope};
use crate::snapshot::Published;
use crate::{issue_branch, issue_comment, roadmap, work};

/// How many rows a table of the work in flight shows, the most relevant first.
const SHOWN: usize = 20;

/// Which projects a gathering reads.
#[derive(Debug)]
pub(crate) enum Projects {
    /// Every project the signed-in identity can see, and the issues in no project.
    All,
    /// The projects named, whether or not they hold an unfinished issue.
    Named(Vec<Project>),
}

impl Projects {
    /// The projects `names` names, each as [`Project::named`] reads a name, or all of them when it
    /// names none.
    pub(crate) fn named(multica: &Multica, names: &[String]) -> Result<Self, MulticaError> {
        if names.is_empty() {
            return Ok(Self::All);
        }
        let listed = multica.projects()?;
        let mut projects: Vec<Project> = Vec::new();
        for name in names {
            let project = Project::named(&listed, name)?;
            if !projects.iter().any(|named| named.id == project.id) {
                projects.push(project);
            }
        }
        Ok(Self::Named(projects))
    }
}

/// The work in flight of a workspace at one moment, as far as the identity that gathered it can
/// see.
#[derive(Debug)]
pub(crate) struct WorkInFlight {
    /// When it was gathered.
    pub(crate) at: Timestamp,
    pub(crate) projects: Projects,
    /// The unfinished issues, by project.
    pub(crate) groups: Vec<Group>,
    /// The finished issues of roadmap items their roadmaps still plan, as `coflight roadmap`
    /// recorded them, by number.
    pub(crate) ended_items: Vec<EndedItem>,
}

/// A finished issue of a roadmap item its roadmap still plans, which `coflight roadmap` recorded as
/// wanted back ([`roadmap::WANTED_KEY`]): only a person can tell whether the item is done or its
/// issue goes back to work.
#[derive(Debug)]
pub(crate) struct EndedItem {
    pub(crate) issue: Issue,
    pub(crate) grouping: Grouping,
}

/// The unfinished issues of one project, or of none.
#[derive(Debug)]
pub(crate) struct Group {
    pub(crate) grouping: Grouping,
    /// Those under way first, each the most recently recorded first.
    pub(crate) issues: Vec<Tracked>,
}

impl Group {
    /// Its issues that are work under way.
    pub(crate) fn work(&self) -> impl Iterator<Item = &Tracked> {
        self.issues
            .iter()
            .filter(|tracked| tracked.under_way && !tracked.is_plan())
    }

    /// How many of its issues are started roadmap items that are only their plan.
    pub(crate) fn plans(&self) -> usize {
        self.issues
            .iter()
            .filter(|tracked| tracked.is_plan())
            .count()
    }

    /// How many of its issues are planned work not started yet.
    pub(crate) fn not_started(&self) -> usize {
        self.issues
            .iter()
            .filter(|tracked| !tracked.under_way)
            .count()
    }
}

#[derive(Debug)]
pub(crate) enum Grouping {
    Project(Project),
    /// A project the issues name that the project list does not hold, such as an archived one.
    Unlisted(ProjectId),
    NoProject,
}

/// One unfinished issue.
#[derive(Debug)]
pub(crate) struct Tracked {
    pub(crate) issue: Issue,
    /// Who has it, by the name Multica shows, or by id when Multica lists no name.
    pub(crate) assignee: Option<String>,
    /// Whether its work is under way: its status is not one of those not started yet, or it records
    /// a branch. One that is neither is planned work, such as a roadmap item's issue before its work
    /// begins.
    pub(crate) under_way: bool,
    /// The category of its status, or `None` when the status catalog does not hold its status.
    pub(crate) category: Option<StatusCategory>,
    pub(crate) recorded: Recorded,
    pub(crate) runs: Runs,
    pub(crate) item_above: ItemAbove,
}

/// Whether the issue is left under a roadmap item's issue that is finished: the roadmap said the
/// item was done or dropped, or a person closed its issue, while this work under it was not over.
#[derive(Debug, Clone)]
pub(crate) enum ItemAbove {
    /// Its parent is none, unfinished, no item issue, or one the signed-in identity cannot see.
    NotFinished,
    Unreadable,
    Finished(Box<Issue>),
}

/// When the issue's timeline last recorded a status change or a comment: what people and sessions
/// did on it. A tool's metadata write, such as a snapshot, records nothing there, though it moves
/// the issue's `last_activity_at`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Recorded {
    /// Its work is not under way, so it is only counted and its timeline is not read.
    NotRead,
    Unreadable,
    Nothing,
    At(Box<Latest>),
}

/// The last thing a timeline records, and what its latest comment says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Latest {
    pub(crate) at: Timestamp,
    /// The line its latest comment opens with, as Multica's inbox shows it, leaving out the threads
    /// of scope notices, which tell of another issue's work, and what a work verb said of a status
    /// the issue has left. A work verb moves the status after its comment, so the last record is
    /// often the move and the words are the comment's.
    pub(crate) comment: Option<String>,
}

#[derive(Debug)]
pub(crate) enum Runs {
    /// A member has the issue, or nobody does, so its runs are not read.
    NotRead,
    Unreadable,
    Read {
        /// Whether a run of it is queued or going.
        running: bool,
        latest: Option<Box<IssueRun>>,
    },
}

/// The unfinished issues of `projects`, with the timelines of those under way read, and the runs
/// of those an agent or a squad has.
pub(crate) fn gather(multica: &Multica, projects: Projects) -> Result<WorkInFlight, MulticaError> {
    let at = Timestamp::now();
    let catalog = multica.status_catalog()?;
    let unfinished = catalog.unfinished();
    let (listed, issues) = match &projects {
        Projects::All => (
            multica.projects()?,
            multica.issues(IssueScope::Workspace, &unfinished)?,
        ),
        Projects::Named(named) => {
            let mut issues = Vec::new();
            for project in named {
                issues.extend(multica.issues(IssueScope::Project(&project.id), &unfinished)?);
            }
            (named.clone(), issues)
        }
    };
    let names = Names::read(multica)?;
    let items_above = items_above(multica, &catalog, &issues);
    let ended_items = ended_items(multica, &catalog, &projects, &listed)?;
    let mut tracked: Vec<Tracked> = issues
        .into_iter()
        .map(|issue| {
            let under_way = under_way(&issue, &catalog);
            Tracked {
                item_above: issue
                    .parent
                    .as_ref()
                    .and_then(|parent| items_above.get(parent))
                    .cloned()
                    .unwrap_or(ItemAbove::NotFinished),
                assignee: names.assignee(&issue),
                under_way,
                category: catalog.category(&issue.status).cloned(),
                recorded: if under_way {
                    recorded(multica, &issue)
                } else {
                    Recorded::NotRead
                },
                runs: runs(multica, &issue),
                issue,
            }
        })
        .collect();
    tracked.sort_by_key(|tracked| {
        (
            Reverse(tracked.under_way),
            Reverse(tracked.recorded_at()),
            Reverse(tracked.issue.last_activity_at),
        )
    });
    Ok(WorkInFlight {
        at,
        projects,
        groups: group(tracked, listed),
        ended_items,
    })
}

/// The finished item issues of `projects` that `coflight roadmap` recorded as wanted back, with
/// their projects among `listed`.
fn ended_items(
    multica: &Multica,
    catalog: &StatusCatalog,
    projects: &Projects,
    listed: &[Project],
) -> Result<Vec<EndedItem>, MulticaError> {
    let unfinished = catalog.unfinished();
    let finished: Vec<StatusKey> = catalog
        .all()
        .into_iter()
        .filter(|status| !unfinished.contains(status))
        .collect();
    let mut ended: Vec<EndedItem> = multica
        .issues_with_metadata(roadmap::WANTED_KEY, StatusKey::todo().as_ref(), &finished)?
        .into_iter()
        .filter(|issue| {
            roadmap::item_key(issue).is_some()
                && match projects {
                    Projects::All => true,
                    Projects::Named(named) => named
                        .iter()
                        .any(|project| issue.project.as_ref() == Some(&project.id)),
                }
        })
        .map(|issue| EndedItem {
            grouping: match &issue.project {
                None => Grouping::NoProject,
                Some(id) => listed.iter().find(|project| project.id == *id).map_or_else(
                    || Grouping::Unlisted(id.clone()),
                    |project| Grouping::Project(project.clone()),
                ),
            },
            issue,
        })
        .collect();
    ended.sort_by_key(|ended| ended.issue.number);
    Ok(ended)
}

/// Whether `issue`'s work is under way, as [`Tracked::under_way`] says.
fn under_way(issue: &Issue, catalog: &StatusCatalog) -> bool {
    catalog.category(&issue.status) != Some(&StatusCategory::Unstarted)
        || issue_branch::records_one(issue)
}

/// What each parent of `issues`, the unfinished issues gathered, that is not among them says as
/// [`ItemAbove`], each read once: one among them is unfinished.
fn items_above(
    multica: &Multica,
    catalog: &StatusCatalog,
    issues: &[Issue],
) -> BTreeMap<IssueId, ItemAbove> {
    let gathered: BTreeSet<&IssueId> = issues.iter().map(|issue| &issue.id).collect();
    let parents: BTreeSet<&IssueId> = issues
        .iter()
        .filter_map(|issue| issue.parent.as_ref())
        .filter(|parent| !gathered.contains(parent))
        .collect();
    let unfinished = catalog.unfinished();
    parents
        .into_iter()
        .map(|parent| {
            let above = match multica.issue_seen(parent) {
                Err(_) => ItemAbove::Unreadable,
                Ok(Some(issue))
                    if roadmap::item_key(&issue).is_some()
                        && !unfinished.contains(&issue.status) =>
                {
                    ItemAbove::Finished(Box::new(issue))
                }
                Ok(_) => ItemAbove::NotFinished,
            };
            (parent.clone(), above)
        })
        .collect()
}

fn recorded(multica: &Multica, issue: &Issue) -> Recorded {
    match multica.timeline(&issue.id) {
        Ok(timeline) => last_recorded(&timeline, &issue.status),
        Err(_) => Recorded::Unreadable,
    }
}

fn runs(multica: &Multica, issue: &Issue) -> Runs {
    if !matches!(
        issue.assignee,
        Some(Assignee::Agent(_) | Assignee::Squad(_))
    ) {
        return Runs::NotRead;
    }
    match multica.issue_runs(&issue.id) {
        Ok(runs) => Runs::Read {
            running: runs
                .iter()
                .any(|run| matches!(run.state, RunState::InFlight(_))),
            latest: runs.into_iter().next().map(Box::new),
        },
        Err(_) => Runs::Unreadable,
    }
}

fn last_recorded(timeline: &[TimelineEntry], status: &StatusKey) -> Recorded {
    let comments: Vec<&Comment> = timeline
        .iter()
        .filter_map(|entry| match entry {
            TimelineEntry::Comment(comment) if !comment.deleted => Some(comment),
            TimelineEntry::Comment(_) | TimelineEntry::StatusChanged(_) => None,
        })
        .collect();
    let notices: Vec<&CommentId> = comments
        .iter()
        .filter(|comment| scope_notice::is_notice(comment))
        .map(|comment| &comment.id)
        .collect();
    let latest_comment = comments
        .iter()
        .filter(|comment| {
            !notices.contains(&&comment.id)
                && comment
                    .parent
                    .as_ref()
                    .is_none_or(|parent| !notices.contains(&parent))
                && work::left_in(&comment.content).is_none_or(|left_in| left_in == *status)
        })
        .max_by_key(|comment| comment.created_at);
    timeline
        .iter()
        .filter_map(|entry| match entry {
            TimelineEntry::Comment(comment) if !comment.deleted => Some(comment.created_at),
            TimelineEntry::Comment(_) => None,
            TimelineEntry::StatusChanged(change) => Some(change.at),
        })
        .max()
        .map_or(Recorded::Nothing, |at| {
            Recorded::At(Box::new(Latest {
                at,
                comment: latest_comment
                    .map(|comment| issue_comment::first_line(&comment.content).to_owned()),
            }))
        })
}

/// The issues by project: projects by title, then those the list does not hold, then the issues in
/// no project.
fn group(tracked: Vec<Tracked>, projects: Vec<Project>) -> Vec<Group> {
    let mut projects: BTreeMap<ProjectId, Project> = projects
        .into_iter()
        .map(|project| (project.id.clone(), project))
        .collect();
    let mut by_project: BTreeMap<Option<ProjectId>, Vec<Tracked>> = BTreeMap::new();
    for tracked in tracked {
        by_project
            .entry(tracked.issue.project.clone())
            .or_default()
            .push(tracked);
    }
    let mut groups: Vec<Group> = by_project
        .into_iter()
        .map(|(project, issues)| Group {
            grouping: match project {
                None => Grouping::NoProject,
                Some(id) => projects
                    .remove(&id)
                    .map_or(Grouping::Unlisted(id), Grouping::Project),
            },
            issues,
        })
        .collect();
    groups.sort_by(|left, right| left.grouping.order().cmp(&right.grouping.order()));
    groups
}

impl Grouping {
    fn order(&self) -> (u8, &str) {
        match self {
            Self::Project(project) => (0, &project.title),
            Self::Unlisted(id) => (1, id.as_ref()),
            Self::NoProject => (2, ""),
        }
    }
}

/// The names Multica shows for the members, agents and squads issues are assigned to.
struct Names {
    members: BTreeMap<UserId, String>,
    agents: BTreeMap<AgentId, String>,
    squads: BTreeMap<SquadId, String>,
}

impl Names {
    fn read(multica: &Multica) -> Result<Self, MulticaError> {
        fn by_id<Id: Ord>(named: Vec<Named<Id>>) -> BTreeMap<Id, String> {
            named
                .into_iter()
                .map(|named| (named.id, named.name))
                .collect()
        }
        Ok(Self {
            members: by_id(multica.members()?),
            agents: by_id(multica.agents()?),
            squads: by_id(multica.squads()?),
        })
    }

    fn assignee(&self, issue: &Issue) -> Option<String> {
        fn named<Id: Ord + ToString>(names: &BTreeMap<Id, String>, id: &Id) -> String {
            names.get(id).cloned().unwrap_or_else(|| id.to_string())
        }
        issue.assignee.as_ref().map(|assignee| match assignee {
            Assignee::Member(id) => named(&self.members, id),
            Assignee::Agent(id) => named(&self.agents, id),
            Assignee::Squad(id) => named(&self.squads, id),
            Assignee::Other(kind) => kind.clone(),
        })
    }
}

impl WorkInFlight {
    /// Every unfinished issue, with its group.
    pub(crate) fn issues(&self) -> impl Iterator<Item = (&Group, &Tracked)> {
        self.groups
            .iter()
            .flat_map(|group| group.issues.iter().map(move |tracked| (group, tracked)))
    }

    /// How many of the issues have a timeline, runs or a parent Multica did not give.
    pub(crate) fn unreadable(&self) -> usize {
        self.issues()
            .filter(|(_, tracked)| {
                tracked.recorded == Recorded::Unreadable
                    || matches!(tracked.runs, Runs::Unreadable)
                    || matches!(tracked.item_above, ItemAbove::Unreadable)
            })
            .count()
    }

    /// The issues an agent or a squad has, with no run going and the last one, which failed or was
    /// cancelled. One left under a finished item is not among them, as
    /// [`WorkInFlight::waiting_on_no_issue`] says.
    pub(crate) fn stopped(&self) -> Vec<Listed<'_, &IssueRun>> {
        self.listed(|tracked| {
            tracked
                .finished_item_above()
                .is_none()
                .then(|| tracked.stopped_run())
                .flatten()
        })
    }

    /// Whether `issue` is one of the unfinished issues gathered.
    pub(crate) fn holds(&self, issue: &IssueId) -> bool {
        self.gathered(issue).is_some()
    }

    /// `issue`, when it is one of the unfinished issues gathered.
    pub(crate) fn gathered(&self, issue: &IssueId) -> Option<&Tracked> {
        self.issues()
            .map(|(_, tracked)| tracked)
            .find(|tracked| tracked.issue.id == *issue)
    }

    /// The issues in `blocked` with no unfinished blocker: what they wait on is no issue, so no issue
    /// finishing releases them. One left under a finished item is not among them: whether its work
    /// goes on at all comes before what it waits on. Nor is an item whose roadmap says which
    /// decision it waits on ([`WorkInFlight::left_to_decide`]).
    pub(crate) fn waiting_on_no_issue(&self) -> Vec<Listed<'_, ()>> {
        self.listed(|tracked| {
            (tracked.issue.status == StatusKey::blocked()
                && tracked.waits_on().next().is_none()
                && tracked.finished_item_above().is_none()
                && tracked.left_to_decide().is_none())
            .then_some(())
        })
    }

    /// The issues of the items whose roadmap leaves people a decision, started or not, with each
    /// decision.
    pub(crate) fn left_to_decide(&self) -> Vec<Listed<'_, RoadmapLines>> {
        self.listed(Tracked::left_to_decide)
    }

    /// The issues left under a finished item issue, with that item issue: only a person can tell
    /// whether the work goes on, under another item or none, or is over too.
    pub(crate) fn left_under_finished(&self) -> Vec<Listed<'_, &Issue>> {
        self.listed(Tracked::finished_item_above)
    }

    /// The issues whose branch a `coflight branches` run found held neither by its checkout nor by
    /// the remote, while the repository could not tell where the work stands: only a person can tell
    /// whether the work goes on elsewhere or is over. One left under a finished item is not among
    /// them, as [`WorkInFlight::waiting_on_no_issue`] says.
    pub(crate) fn absent(&self) -> Vec<Listed<'_, Absent>> {
        self.listed(|tracked| {
            tracked
                .finished_item_above()
                .is_none()
                .then(|| Absent::of(&tracked.issue))
                .flatten()
        })
    }

    /// The issues of roadmap items the roadmap no longer plans that Coflight leaves to a person to
    /// close, since no unfinished sub-issue of them is gathered to close them when it finishes. A
    /// sub-issue in a project not gathered is not seen.
    pub(crate) fn departed(&self) -> Vec<Listed<'_, ()>> {
        self.listed(|tracked| {
            let id = &tracked.issue.id;
            (roadmap::has_left(&tracked.issue)
                && !self
                    .issues()
                    .any(|(_, other)| other.issue.parent.as_ref() == Some(id)))
            .then_some(())
        })
    }

    /// Whether a sub-issue of `issue` gathered is under way, as [`Tracked::under_way`] says. One in a
    /// project not gathered is not seen.
    fn sub_issue_under_way(&self, issue: &Issue) -> bool {
        self.issues()
            .any(|(_, other)| other.issue.parent.as_ref() == Some(&issue.id) && other.under_way)
    }

    /// Where the work of `item`, a started item issue, stands. `coflight work start` moves an item
    /// issue to `in_progress` when the work under it starts, and it stays there while the roadmap
    /// plans the item, after that work stopped, so its status alone does not say.
    pub(crate) fn item_work(&self, item: &Tracked) -> ItemWork {
        if item.issue.status == StatusKey::blocked() {
            ItemWork::Waiting
        } else if !item.started()
            || issue_branch::records_one(&item.issue)
            || self.sub_issue_under_way(&item.issue)
        {
            ItemWork::UnderWay
        } else if roadmap::waits(&item.issue) {
            ItemWork::Waiting
        } else if item.issue.assignee.is_some() {
            ItemWork::UnderWay
        } else {
            ItemWork::Resting
        }
    }

    /// How many of the sub-issues of `issue` gathered are unfinished. A sub-issue in a project not
    /// gathered is not seen.
    fn unfinished_sub_issues(&self, issue: &Issue) -> usize {
        self.issues()
            .filter(|(_, other)| other.issue.parent.as_ref() == Some(&issue.id))
            .count()
    }

    /// The pairs of issues that name a scope both, as a scope notice tells them: compared with each
    /// other, of one project or recording one repository, at least one with a snapshot, and with
    /// what each names known. Each pair once, the issue listed first holding it.
    pub(crate) fn sharing(&self) -> Vec<Listed<'_, (&Tracked, Vec<SharedScope>)>> {
        let issues: Vec<(&Group, &Tracked)> = self.issues().collect();
        let named: Vec<_> = issues
            .iter()
            .map(|(_, tracked)| scope_notice::named_by(&tracked.issue))
            .collect();
        let publishing: Vec<bool> = issues
            .iter()
            .map(|(_, tracked)| Published::of(&tracked.issue).snapshot().is_some())
            .collect();
        let mut pairs = Vec::new();
        for (index, (group, tracked)) in issues.iter().enumerate() {
            let Some(ours) = &named[index] else {
                continue;
            };
            for (later, (_, other)) in issues.iter().enumerate().skip(index + 1) {
                let Some(theirs) = &named[later] else {
                    continue;
                };
                if !(publishing[index] || publishing[later]) || !alike(&tracked.issue, &other.issue)
                {
                    continue;
                }
                let shared = scope_notice::shared(ours, theirs);
                if !shared.is_empty() {
                    pairs.push(Listed {
                        group,
                        tracked,
                        fact: (*other, shared),
                    });
                }
            }
        }
        pairs
    }

    /// What waits on a person to decide: the decisions roadmaps leave people, and what is out of
    /// order and nothing but a person ends. Issues
    /// naming the same scopes are not among it, since a scope notice tells their sessions of each
    /// other, nor is a started roadmap item under which nothing is under way, since a plan rests
    /// between its pieces of work.
    pub(crate) fn decisions(&self) -> Decisions<'_> {
        Decisions {
            left_to_decide: self.left_to_decide(),
            stopped: self.stopped(),
            waiting: self.waiting_on_no_issue(),
            absent: self.absent(),
            left_under_finished: self.left_under_finished(),
            departed: self.departed(),
            ended_items: &self.ended_items,
        }
    }

    /// The issues that wait on an unfinished issue, with the issues they wait on.
    pub(crate) fn blocked(&self) -> Vec<Listed<'_, Vec<&Blocker>>> {
        self.listed(|tracked| {
            let waits: Vec<&Blocker> = tracked.waits_on().collect();
            (!waits.is_empty()).then_some(waits)
        })
    }

    /// The roadmap `group`'s item issues plan, by area, or `None` when it holds no item issue its
    /// roadmap still plans. An item issue the roadmap no longer plans is not its roadmap's: a person
    /// closes it ([`WorkInFlight::departed`]), or its sub-issues finishing do.
    pub(crate) fn roadmap_by_area<'a>(&'a self, group: &'a Group) -> Option<RoadmapByArea<'a>> {
        let mut named: BTreeMap<&str, Vec<&Tracked>> = BTreeMap::new();
        let mut unnamed: Vec<&Tracked> = Vec::new();
        for tracked in &group.issues {
            if !planned_item(&tracked.issue) {
                continue;
            }
            match roadmap::area_of(&tracked.issue) {
                Some(area) => named.entry(area).or_default().push(tracked),
                None => unnamed.push(tracked),
            }
        }
        if named.is_empty() && unnamed.is_empty() {
            return None;
        }
        let mut areas: Vec<Area<'a>> = named
            .into_iter()
            .map(|(name, items)| self.area(Some(name), items))
            .collect();
        if !unnamed.is_empty() {
            areas.push(self.area(None, unnamed));
        }
        Some(RoadmapByArea {
            areas,
            outside: self.outside(group),
        })
    }

    /// The work of `group` that sits under no item issue.
    fn outside(&self, group: &Group) -> Outside {
        let (waiting, under_way): (Vec<&Tracked>, Vec<&Tracked>) = group
            .work()
            .filter(|tracked| {
                roadmap::item_key(&tracked.issue).is_none() && self.under_no_item(&tracked.issue)
            })
            .partition(|tracked| tracked.issue.status == StatusKey::blocked());
        Outside {
            under_way: under_way.len(),
            waiting: waiting.len(),
        }
    }

    /// The area named `name`, holding `items`, item issues its roadmap plans.
    fn area<'a>(&'a self, name: Option<&'a str>, mut items: Vec<&'a Tracked>) -> Area<'a> {
        items.sort_by_key(|tracked| (roadmap::order_of(&tracked.issue), tracked.issue.number));
        let mut area = Area {
            name,
            under_way: Vec::new(),
            waiting: Vec::new(),
            resting: Vec::new(),
            not_started: 0,
            not_started_waiting: Vec::new(),
            next: None,
        };
        // By place, then by number, an item with no place first: the first not started with a
        // place is the next.
        for tracked in items {
            let item = AreaItem {
                tracked,
                unfinished_sub_issues: self.unfinished_sub_issues(&tracked.issue),
            };
            if !tracked.under_way {
                area.not_started += 1;
                if roadmap::waits(&tracked.issue) {
                    area.not_started_waiting.push(item);
                }
                if area.next.is_none() && roadmap::order_of(&tracked.issue).is_some() {
                    area.next = Some(tracked);
                }
                continue;
            }
            match self.item_work(tracked) {
                ItemWork::UnderWay => area.under_way.push(item),
                ItemWork::Waiting => area.waiting.push(item),
                ItemWork::Resting => area.resting.push(item),
            }
        }
        area
    }

    /// Whether `issue` sits under no item issue: no issue above it is one, and the topmost has no
    /// parent. One with an issue above it that was not gathered, finished or in a project not
    /// gathered, cannot be told, and is not counted as under none.
    fn under_no_item(&self, issue: &Issue) -> bool {
        let mut above = issue.parent.as_ref();
        // Each step reaches another gathered issue, so a chain of parents that does not loop ends
        // within as many steps as there are issues gathered.
        for _ in 0..=self.issues().count() {
            let Some(parent) = above else {
                return true;
            };
            match self.gathered(parent) {
                Some(tracked) if roadmap::item_key(&tracked.issue).is_none() => {
                    above = tracked.issue.parent.as_ref();
                }
                Some(_) | None => return false,
            }
        }
        false
    }

    fn listed<'a, T>(&'a self, fact: impl Fn(&'a Tracked) -> Option<T>) -> Vec<Listed<'a, T>> {
        self.issues()
            .filter_map(|(group, tracked)| {
                fact(tracked).map(|fact| Listed {
                    group,
                    tracked,
                    fact,
                })
            })
            .collect()
    }
}

/// What waits on a person to decide, each kind with the issues it holds. An issue left under a
/// finished item is in no other kind.
pub(crate) struct Decisions<'a> {
    pub(crate) left_to_decide: Vec<Listed<'a, RoadmapLines>>,
    pub(crate) stopped: Vec<Listed<'a, &'a IssueRun>>,
    pub(crate) waiting: Vec<Listed<'a, ()>>,
    pub(crate) absent: Vec<Listed<'a, Absent>>,
    pub(crate) left_under_finished: Vec<Listed<'a, &'a Issue>>,
    pub(crate) departed: Vec<Listed<'a, ()>>,
    pub(crate) ended_items: &'a [EndedItem],
}

impl Decisions<'_> {
    pub(crate) fn count(&self) -> usize {
        self.left_to_decide.len()
            + self.stopped.len()
            + self.waiting.len()
            + self.absent.len()
            + self.left_under_finished.len()
            + self.departed.len()
            + self.ended_items.len()
    }
}

/// Where the work of a started item issue stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemWork {
    /// Work under it is under way, or it is the work itself: it records a branch, or somebody has it
    /// and its roadmap names nothing it waits for.
    UnderWay,
    /// It is `blocked`, or no work under it is under way and its roadmap names what it waits for, a
    /// decision left to people or anything else.
    Waiting,
    /// Nobody has it, no work under it is under way and its roadmap names nothing it waits for, such
    /// as one whose last sub-issue landed while the roadmap still plans it.
    Resting,
}

/// Whether `issue` is the issue of a roadmap item its roadmap still plans.
fn planned_item(issue: &Issue) -> bool {
    roadmap::item_key(issue).is_some() && !roadmap::has_left(issue)
}

/// An unfinished issue, with what a list holds it for.
#[derive(Debug)]
pub(crate) struct Listed<'a, T> {
    pub(crate) group: &'a Group,
    pub(crate) tracked: &'a Tracked,
    pub(crate) fact: T,
}

/// A project's roadmap by area, as its unfinished item issues show it.
#[derive(Debug)]
pub(crate) struct RoadmapByArea<'a> {
    /// The areas by name, then the items that record none.
    pub(crate) areas: Vec<Area<'a>>,
    pub(crate) outside: Outside,
}

/// How much of a project's work sits under no item issue: work outside the roadmap, or linked to no
/// item by mistake. No area is known for it, so an area with nothing under way may still have some.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Outside {
    pub(crate) under_way: usize,
    /// How many are `blocked`.
    pub(crate) waiting: usize,
}

/// The unfinished items of one area of a roadmap. Each list is by place, then by number.
#[derive(Debug)]
pub(crate) struct Area<'a> {
    /// The area's name, or `None` for the items that record none.
    pub(crate) name: Option<&'a str>,
    /// The started items whose work is under way ([`ItemWork::UnderWay`]).
    pub(crate) under_way: Vec<AreaItem<'a>>,
    /// The started items waiting ([`ItemWork::Waiting`]).
    pub(crate) waiting: Vec<AreaItem<'a>>,
    /// The started items under which nothing is under way or waited for ([`ItemWork::Resting`]).
    pub(crate) resting: Vec<AreaItem<'a>>,
    /// How many items have not started.
    pub(crate) not_started: usize,
    /// Those of them the roadmap names something they wait for.
    pub(crate) not_started_waiting: Vec<AreaItem<'a>>,
    /// The item not started with the lowest place, when one records a place: the next, when the
    /// roadmap lists each area's items in the order work takes them.
    pub(crate) next: Option<&'a Tracked>,
}

impl<'a> Area<'a> {
    /// The items a person reads one by one: each started, and each not started that waits.
    pub(crate) fn listed(&self) -> impl Iterator<Item = &AreaItem<'a>> {
        self.under_way
            .iter()
            .chain(&self.waiting)
            .chain(&self.resting)
            .chain(&self.not_started_waiting)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AreaItem<'a> {
    pub(crate) tracked: &'a Tracked,
    /// How many of its sub-issues gathered are unfinished. A sub-issue in a project not gathered is
    /// not seen.
    pub(crate) unfinished_sub_issues: usize,
}

/// Whether a scope notice compares `issue` and `other`: neither is the other or its parent or
/// sub-issue, and they are of one project or record one repository.
fn alike(issue: &Issue, other: &Issue) -> bool {
    let repository = |issue| issue_branch::recorded_repository(issue).ok().flatten();
    scope_notice::compared(issue, other)
        && ((issue.project.is_some() && issue.project == other.project)
            || repository(issue).is_some_and(|recorded| Some(recorded) == repository(other)))
}

impl Tracked {
    /// Whether it is a started roadmap item's issue that is only the item's plan: it records no
    /// branch and nobody has it, so the work is its sub-issues. One somebody has is work with or
    /// without a branch, since people work on items no branch carries.
    pub(crate) fn is_plan(&self) -> bool {
        self.under_way
            && planned_item(&self.issue)
            && !issue_branch::records_one(&self.issue)
            && self.issue.assignee.is_none()
    }

    /// What its roadmap leaves people to decide about its item, when it is the issue of an item the
    /// roadmap plans and there is any.
    fn left_to_decide(&self) -> Option<RoadmapLines> {
        planned_item(&self.issue)
            .then(|| RoadmapLines::decisions(&self.issue))
            .filter(|decisions| !decisions.names_nothing())
    }

    /// Whether its status is in the started category.
    fn started(&self) -> bool {
        self.category == Some(StatusCategory::Started)
    }

    /// When its timeline last recorded a status change or a comment, when that was read.
    fn recorded_at(&self) -> Option<Timestamp> {
        match &self.recorded {
            Recorded::At(latest) => Some(latest.at),
            Recorded::NotRead | Recorded::Unreadable | Recorded::Nothing => None,
        }
    }

    /// The last run, when no run is going and it failed or was cancelled.
    fn stopped_run(&self) -> Option<&IssueRun> {
        match &self.runs {
            Runs::Read {
                running: false,
                latest: Some(run),
            } if matches!(run.state, RunState::Failed | RunState::Cancelled) => Some(run.as_ref()),
            Runs::NotRead | Runs::Unreadable | Runs::Read { .. } => None,
        }
    }

    /// The finished item issue it is left under, if any.
    fn finished_item_above(&self) -> Option<&Issue> {
        match &self.item_above {
            ItemAbove::Finished(item) => Some(item.as_ref()),
            ItemAbove::NotFinished | ItemAbove::Unreadable => None,
        }
    }

    /// The unfinished issues it waits on.
    fn waits_on(&self) -> impl Iterator<Item = &Blocker> {
        self.issue.blockers.iter().filter(|blocker| !blocker.closed)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use serde_json::{Value, json};

    use super::*;
    use crate::marker;

    /// A `multica` that answers from the JSON files beside it and logs each call's first two words
    /// to `calls`: `issues.json` for every issue list but one by metadata, which `wanted.json`
    /// answers, or none when it is not there, `<id>.json` for an issue, `timeline-<id>.json`
    /// and `runs-<id>.json` for its timeline and runs, `projects.json` for the project list,
    /// `doc.json` for a doc. An issue with no file is not found. It keeps a doc it is given in
    /// `doc.md`, and the arguments of a doc create and update in `create-args` and `update-args`.
    const FAKE_MULTICA: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$1 $2" >> "$here/calls"
case "$1 $2" in
  "project list") cat "$here/projects.json" ;;
  "issue list")
    case "$*" in
      *--metadata*) cat "$here/wanted.json" 2>/dev/null || printf '{"issues": [], "has_more": false}' ;;
      *) cat "$here/issues.json" ;;
    esac ;;
  "issue get") cat "$here/$3.json" 2>/dev/null || exit 4 ;;
  "issue timeline") cat "$here/timeline-$3.json" 2>/dev/null || printf '[]' ;;
  "issue runs") cat "$here/runs-$3.json" 2>/dev/null || printf '[]' ;;
  "issue-status list") printf '%s' '[{"key": "backlog", "category": "backlog"}, {"key": "todo", "category": "todo"}, {"key": "in_progress", "category": "in_progress"}, {"key": "blocked", "category": "blocked"}, {"key": "done", "category": "done"}]' ;;
  "workspace member") printf '%s' '[{"user_id": "kim", "name": "Kim", "role": "owner"}, {"user_id": "lee", "name": "Lee", "role": "member"}]' ;;
  "agent list") printf '%s' '[{"id": "agent-1", "name": "Reviewer"}]' ;;
  "squad list") printf '[]' ;;
  "user profile") printf '%s' '{"id": "kim", "name": "Kim"}' ;;
  "doc create") printf '%s\n' "$@" > "$here/create-args"; cat > "$here/doc.md"; printf '%s' '{"id": "doc-1", "title": "Work in flight", "revision": 1, "content": ""}' ;;
  "doc get") cat "$here/doc.json" ;;
  "doc update") printf '%s\n' "$@" > "$here/update-args"; cat > "$here/doc.md" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    /// The fake `multica` in `root`, answering for the project `p-app` titled App.
    pub(crate) fn fake_multica(root: &Path) -> Multica {
        let program = root.join("multica");
        fs::write(&program, FAKE_MULTICA).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let app = json!({"id": "p-app", "title": "App", "visibility": "workspace"});
        write(root, "projects.json", &json!([app]));
        Multica::new(program)
    }

    pub(crate) fn write(root: &Path, name: &str, value: &Value) {
        fs::write(root.join(name), value.to_string()).unwrap();
    }

    /// An issue as `multica issue list` lists it, last active at `minute` past ten.
    pub(crate) fn issue(number: u32, project: Option<&str>, status: &str, minute: u32) -> Value {
        json!({
            "id": format!("issue-{number}"), "identifier": format!("APP-{number}"), "number": number,
            "title": format!("Work {number}"), "description": null, "status": status,
            "project_id": project, "last_activity_at": format!("2026-12-03T10:{minute:02}:00Z"),
        })
    }

    /// The issues of a roadmap in areas and of the work around it, as `multica issue list` lists
    /// them, its items recording their places when `ordered`. Accounts plans APP-1, under way with
    /// two unfinished sub-issues though it awaits something, APP-18, which Lee has with no branch,
    /// APP-16, which nobody has and under which nothing is, and APP-2 and APP-3, not started, APP-3
    /// awaiting something; Billing plans APP-4 and APP-17, waiting, the one `blocked` and the other
    /// awaiting two things, and APP-6, not started, and holds APP-5, which left the roadmap; APP-7
    /// records no area.
    /// Under no item issue are APP-8, `blocked`, APP-12, which records no branch, and APP-9 under it;
    /// APP-15 is under APP-11, a sub-issue of APP-1, APP-13 under an issue not gathered, and APP-14
    /// in no project.
    pub(crate) fn roadmap_in_areas(ordered: bool) -> Value {
        let item = |number: u32, status: &str, area: Option<&str>, place: Option<u32>| {
            let mut item = issue(number, Some("p-app"), status, 20 - number);
            item["metadata"] = json!({"coflight.roadmap_item": format!("item-{number}")});
            if let Some(area) = area {
                item["metadata"]["coflight.roadmap_area"] = area.into();
            }
            if let Some(place) = place.filter(|_| ordered) {
                item["metadata"]["coflight.roadmap_order"] = place.into();
            }
            item
        };
        let work = |number: u32, status: &str, parent: Option<&str>, branch: bool| {
            let mut work = issue(number, Some("p-app"), status, 20 - number);
            work["parent_issue_id"] = parent.into();
            if branch {
                work["metadata"] = json!({"coflight.branch": format!("coflight/APP-{number}")});
            }
            work
        };
        let mut waiting = item(4, "blocked", Some("Billing"), Some(1));
        waiting["metadata"]["coflight.branch"] = "coflight/APP-4".into();
        let mut left = item(5, "todo", Some("Billing"), Some(2));
        left["metadata"]["coflight.roadmap_left"] = "2026-12-03T09:00:00Z".into();
        let awaiting = |mut item: Value, waits: &[&str]| {
            item["metadata"]["coflight.roadmap_awaits"] = json!(waits).to_string().into();
            item
        };
        let mut elsewhere = work(14, "in_progress", None, true);
        elsewhere["project_id"] = Value::Null;
        let mut held = item(18, "in_progress", Some("Accounts"), Some(5));
        held["assignee_type"] = "member".into();
        held["assignee_id"] = "lee".into();
        json!({"issues": [
            awaiting(item(1, "in_progress", Some("Accounts"), Some(1)), &["The security team's answer"]),
            item(16, "in_progress", Some("Accounts"), Some(4)),
            awaiting(item(3, "backlog", Some("Accounts"), Some(3)), &["The mail team opens the domain"]),
            awaiting(item(17, "in_progress", Some("Billing"), Some(4)), &["The bank | opens the account", "A price"]),
            item(2, "todo", Some("Accounts"), Some(2)),
            waiting,
            left,
            item(6, "todo", Some("Billing"), Some(3)),
            item(7, "todo", None, None),
            held,
            work(8, "blocked", None, true),
            work(9, "todo", Some("issue-12"), true),
            work(10, "in_progress", Some("issue-1"), true),
            work(11, "todo", Some("issue-1"), false),
            work(12, "in_progress", None, false),
            work(13, "in_progress", Some("issue-99"), true),
            elsewhere,
            work(15, "todo", Some("issue-11"), true),
        ], "has_more": false})
    }

    fn keys<'a, T>(listed: &[Listed<'a, T>]) -> Vec<&'a str> {
        listed
            .iter()
            .map(|entry| entry.tracked.issue.key.as_ref())
            .collect()
    }

    #[test]
    fn a_gathering_reads_the_timeline_of_each_issue_under_way_and_the_runs_of_each_an_agent_has() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let mut waiting = issue(3, Some("p-app"), "todo", 3);
        waiting["blocked_by"] = json!([
            {"id": "issue-1", "identifier": "APP-1", "title": "Work 1", "closed": false, "via": "manual"},
            {"id": "issue-4", "identifier": "APP-4", "title": "Work 4", "closed": false, "via": "stage"},
            {"id": "issue-5", "identifier": "APP-5", "title": "Work 5", "closed": true, "via": "manual"},
        ]);
        let mut branched = issue(1, Some("p-app"), "backlog", 5);
        branched["assignee_type"] = "member".into();
        branched["assignee_id"] = "lee".into();
        branched["metadata"] = json!({"coflight.branch": "plan/sign-in"});
        let mut reviewed = issue(2, Some("p-app"), "in_progress", 4);
        reviewed["assignee_type"] = "agent".into();
        reviewed["assignee_id"] = "agent-1".into();
        let mut going = issue(4, None, "in_progress", 2);
        going["assignee_type"] = "agent".into();
        going["assignee_id"] = "agent-1".into();
        write(
            root,
            "issues.json",
            &json!({"issues": [waiting, going, branched, reviewed], "has_more": false}),
        );
        write(
            root,
            "timeline-issue-2.json",
            &json!([
                {"type": "comment", "id": "comment-1", "actor_type": "member", "actor_id": "kim",
                 "created_at": "2026-12-03T10:03:00Z", "updated_at": "2026-12-03T10:03:00Z",
                 "content": "In review, round 1.\n\nBody"},
            ]),
        );

        let run = |status: &str| json!({"agent_id": "agent-1", "status": status, "created_at": "2026-12-03T09:00:00Z", "completed_at": null, "failure_reason": "the agent CLI exited", "error": null});
        write(
            root,
            "runs-issue-2.json",
            &json!([run("failed"), run("completed")]),
        );
        write(
            root,
            "runs-issue-4.json",
            &json!([run("running"), run("failed")]),
        );

        let work = gather(&multica, Projects::All).unwrap();

        let stopped = work.stopped();
        assert_eq!(keys(&stopped), ["APP-2"]);
        assert_eq!(
            stopped[0].fact.failure.as_deref(),
            Some("the agent CLI exited")
        );

        let blocked = work.blocked();
        assert_eq!(keys(&blocked), ["APP-3"]);
        let waits: Vec<(&str, bool)> = blocked[0]
            .fact
            .iter()
            .map(|blocker| (blocker.key.as_ref(), blocker.by_stage))
            .collect();
        assert_eq!(waits, [("APP-1", false), ("APP-4", true)]);
        let grouped: Vec<Vec<(&str, Option<&str>)>> = work
            .groups
            .iter()
            .map(|group| {
                group
                    .issues
                    .iter()
                    .map(|tracked| (tracked.issue.key.as_ref(), tracked.assignee.as_deref()))
                    .collect()
            })
            .collect();
        assert_eq!(
            grouped,
            [
                vec![
                    ("APP-2", Some("Reviewer")),
                    ("APP-1", Some("Lee")),
                    ("APP-3", None)
                ],
                vec![("APP-4", Some("Reviewer"))],
            ]
        );
        let reviewed = work.gathered(&IssueId::from("issue-2")).unwrap();
        assert!(matches!(
            &reviewed.recorded,
            Recorded::At(latest) if latest.comment.as_deref() == Some("In review, round 1.")
        ));
        assert_eq!(
            work.gathered(&IssueId::from("issue-3")).unwrap().recorded,
            Recorded::NotRead
        );
        let calls = fs::read_to_string(root.join("calls")).unwrap();
        let count = |called: &str| calls.lines().filter(|call| *call == called).count();
        assert_eq!((count("issue timeline"), count("issue runs")), (3, 2));
    }

    #[test]
    fn a_report_of_work_is_an_issue_s_latest_comment_only_while_the_issue_is_where_it_left_it() {
        let comment = |id: &str, minute: u32, content: &str| {
            json!({"type": "comment", "id": id, "actor_type": "member", "actor_id": "kim",
                   "created_at": format!("2026-12-03T10:{minute:02}:00Z"),
                   "updated_at": format!("2026-12-03T10:{minute:02}:00Z"), "content": content})
        };
        let reported = |line: &str, left_in: &str| {
            format!(
                "{line}\n\n{}",
                marker::block(work::KIND, &format!("version=0 status={left_in}"))
            )
        };
        let started = comment("c-1", 1, &reported("Working on it.", "in_progress"));
        let waits = comment("c-2", 2, &reported("Waiting: the answer", "blocked"));
        let latest = |status: &str, timeline: Vec<Value>| {
            let root = tempfile::tempdir().unwrap();
            let root = root.path();
            let multica = fake_multica(root);
            write(
                root,
                "issues.json",
                &json!({"issues": [issue(1, Some("p-app"), status, 1)], "has_more": false}),
            );
            write(root, "timeline-issue-1.json", &json!(timeline));
            let work = gather(&multica, Projects::All).unwrap();
            let Recorded::At(latest) = &work.groups[0].issues[0].recorded else {
                panic!("{:?}", work.groups);
            };
            (latest.at.to_string(), latest.comment.clone())
        };
        let at = |minute: u32, comment: Option<&str>| {
            (
                format!("2026-12-03T10:{minute:02}:00Z"),
                comment.map(str::to_owned),
            )
        };

        assert_eq!(
            latest("blocked", vec![started.clone(), waits.clone()]),
            at(2, Some("Waiting: the answer"))
        );
        // Moved back on the board, which leaves no comment.
        assert_eq!(
            latest("in_progress", vec![started, waits.clone()]),
            at(2, Some("Working on it."))
        );
        assert_eq!(latest("in_review", vec![waits.clone()]), at(2, None));
        // What people write, and a note a verb left, hold whatever the status.
        let said = comment("c-3", 3, "I checked it.");
        let noted = comment(
            "c-4",
            4,
            &format!("What is next\n\n{}", marker::block(work::KIND, "version=0")),
        );
        assert_eq!(
            latest("in_review", vec![waits.clone(), said]),
            at(3, Some("I checked it."))
        );
        assert_eq!(
            latest("in_review", vec![waits, noted]),
            at(4, Some("What is next"))
        );
    }

    #[test]
    fn a_roadmap_by_area_counts_the_items_it_plans_and_the_work_under_no_item() {
        fn items<'a>(items: &[AreaItem<'a>]) -> Vec<(&'a str, usize)> {
            items
                .iter()
                .map(|item| (item.tracked.issue.key.as_ref(), item.unfinished_sub_issues))
                .collect()
        }
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        write(root, "issues.json", &roadmap_in_areas(true));

        let work = gather(&multica, Projects::All).unwrap();

        let [app, no_project] = &work.groups[..] else {
            panic!("{:?}", work.groups);
        };
        assert!(work.roadmap_by_area(no_project).is_none());
        let roadmap = work.roadmap_by_area(app).unwrap();
        let areas: Vec<_> = roadmap
            .areas
            .iter()
            .map(|area| {
                (
                    area.name,
                    items(&area.under_way),
                    items(&area.waiting),
                    items(&area.resting),
                    (area.not_started, items(&area.not_started_waiting)),
                    area.next.map(|next| next.issue.key.as_ref()),
                )
            })
            .collect();
        assert_eq!(
            areas,
            [
                (
                    Some("Accounts"),
                    vec![("APP-1", 2), ("APP-18", 0)],
                    vec![],
                    vec![("APP-16", 0)],
                    (2, vec![("APP-3", 0)]),
                    Some("APP-2")
                ),
                (
                    Some("Billing"),
                    vec![],
                    vec![("APP-4", 0), ("APP-17", 0)],
                    vec![],
                    (1, vec![]),
                    Some("APP-6")
                ),
                (None, vec![], vec![], vec![], (1, vec![]), None),
            ]
        );
        assert_eq!(
            roadmap.outside,
            Outside {
                under_way: 2,
                waiting: 1
            }
        );
        let working: BTreeSet<&str> = app.work().map(|work| work.issue.key.as_ref()).collect();
        assert_eq!(
            working,
            BTreeSet::from([
                "APP-4", "APP-8", "APP-9", "APP-10", "APP-12", "APP-13", "APP-15", "APP-18"
            ])
        );
        assert_eq!((app.plans(), app.not_started()), (3, 6));
    }
}
