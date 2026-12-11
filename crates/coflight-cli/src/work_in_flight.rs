//! The work in flight of a workspace: the unfinished issues of the projects asked for, each with its
//! blockers, what its checkout published and its last run when an agent or a squad has it, and for
//! those under way when their timeline last recorded something, and what among them waits on a
//! person to decide. Gathered when asked from
//! Multica alone, the issues under way first; nothing is kept between gatherings.

pub(crate) mod doc;

use std::cmp::Reverse;
use std::collections::BTreeMap;

use coflight_multica::{
    AgentId, Assignee, Blocker, Comment, CommentId, Issue, IssueId, IssueRun, IssueScope, Multica,
    MulticaError, Named, Project, ProjectId, RunState, SquadId, StatusCatalog, StatusCategory,
    StatusKey, TimelineEntry, UserId,
};
use jiff::Timestamp;

use crate::scope_notice::{self, SharedScope};
use crate::snapshot::Published;
use crate::{issue_branch, issue_comment, roadmap};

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
}

/// The unfinished issues of one project, or of none.
#[derive(Debug)]
pub(crate) struct Group {
    pub(crate) grouping: Grouping,
    /// Those under way first, each the most recently recorded first.
    pub(crate) issues: Vec<Tracked>,
}

impl Group {
    /// Its issues whose work is under way.
    pub(crate) fn under_way(&self) -> impl Iterator<Item = &Tracked> {
        self.issues.iter().filter(|tracked| tracked.under_way)
    }

    /// How many of its issues are planned work not started yet.
    pub(crate) fn not_started(&self) -> usize {
        self.issues.len() - self.under_way().count()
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
}

/// When the issue's timeline last recorded a status change or a comment: what people and sessions
/// did on it. A tool's metadata write, such as a snapshot's renewal, records nothing there, though
/// it moves the issue's `last_activity_at`.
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
    /// of scope notices, which tell of another issue's work. A work verb moves the status after its
    /// comment, so the last record is often the move and the words are the comment's.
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
    let mut tracked: Vec<Tracked> = issues
        .into_iter()
        .map(|issue| {
            let under_way = under_way(&issue, &catalog);
            Tracked {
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
    })
}

/// Whether `issue`'s work is under way, as [`Tracked::under_way`] says. A branch record that cannot
/// be read is a record all the same.
fn under_way(issue: &Issue, catalog: &StatusCatalog) -> bool {
    catalog.category(&issue.status) != Some(&StatusCategory::Unstarted)
        || !matches!(issue_branch::recorded(issue), Ok(None))
}

fn recorded(multica: &Multica, issue: &Issue) -> Recorded {
    match multica.timeline(&issue.id) {
        Ok(timeline) => last_recorded(&timeline),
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

fn last_recorded(timeline: &[TimelineEntry]) -> Recorded {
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

    /// How many of the issues have a timeline or runs Multica did not give.
    pub(crate) fn unreadable(&self) -> usize {
        self.issues()
            .filter(|(_, tracked)| {
                tracked.recorded == Recorded::Unreadable || matches!(tracked.runs, Runs::Unreadable)
            })
            .count()
    }

    /// The issues an agent or a squad has, with no run going and the last one, which failed or was
    /// cancelled.
    pub(crate) fn stopped(&self) -> Vec<Listed<'_, &IssueRun>> {
        self.listed(Tracked::stopped_run)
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
    /// finishing releases them.
    pub(crate) fn waiting_on_no_issue(&self) -> Vec<Listed<'_, ()>> {
        self.listed(|tracked| {
            (tracked.issue.status == StatusKey::blocked() && tracked.waits_on().next().is_none())
                .then_some(())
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

    /// Whether `item` is the issue of a roadmap item, in a started status and recording no branch,
    /// none of whose sub-issues gathered is under way, as [`Tracked::under_way`] says. `coflight work
    /// start` moves an item issue to `in_progress` when the work under it starts, and it stays there
    /// while the roadmap plans the item, after that work stopped, so its status alone reads as work
    /// under way. An item issue that records a branch is the work itself, and is under way as any
    /// work is. A sub-issue in a project not gathered is not seen.
    pub(crate) fn no_sub_issue_under_way(&self, item: &Tracked) -> bool {
        let id = &item.issue.id;
        roadmap::item_key(&item.issue).is_some()
            && item.started()
            && matches!(issue_branch::recorded(&item.issue), Ok(None))
            && !self
                .issues()
                .any(|(_, other)| other.issue.parent.as_ref() == Some(id) && other.under_way)
    }

    /// The pairs of issues that name a scope both, as a scope notice tells them: compared with each
    /// other, of one project or recording one repository, at least one with a snapshot that holds,
    /// and with what each names known. Each pair once, the issue listed first holding it.
    pub(crate) fn sharing(&self) -> Vec<Listed<'_, (&Tracked, Vec<SharedScope>)>> {
        let issues: Vec<(&Group, &Tracked)> = self.issues().collect();
        let named: Vec<_> = issues
            .iter()
            .map(|(_, tracked)| scope_notice::named_by(&tracked.issue, self.at))
            .collect();
        let publishing: Vec<bool> = issues
            .iter()
            .map(|(_, tracked)| {
                matches!(
                    Published::of(&tracked.issue, self.at),
                    Published::Current(_)
                )
            })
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

    /// What waits on a person to decide.
    pub(crate) fn decisions(&self) -> Decisions<'_> {
        Decisions {
            stopped: self.stopped(),
            waiting: self.waiting_on_no_issue(),
            departed: self.departed(),
            sharing: self.sharing(),
        }
    }

    /// The issues that wait on an unfinished issue, with the issues they wait on.
    pub(crate) fn blocked(&self) -> Vec<Listed<'_, Vec<&Blocker>>> {
        self.listed(|tracked| {
            let waits: Vec<&Blocker> = tracked.waits_on().collect();
            (!waits.is_empty()).then_some(waits)
        })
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

/// What waits on a person to decide, each kind with the issues it holds.
pub(crate) struct Decisions<'a> {
    pub(crate) stopped: Vec<Listed<'a, &'a IssueRun>>,
    pub(crate) waiting: Vec<Listed<'a, ()>>,
    pub(crate) departed: Vec<Listed<'a, ()>>,
    pub(crate) sharing: Vec<Listed<'a, (&'a Tracked, Vec<SharedScope>)>>,
}

impl Decisions<'_> {
    pub(crate) fn count(&self) -> usize {
        self.stopped.len() + self.waiting.len() + self.departed.len() + self.sharing.len()
    }
}

/// An unfinished issue, with what a list holds it for.
#[derive(Debug)]
pub(crate) struct Listed<'a, T> {
    pub(crate) group: &'a Group,
    pub(crate) tracked: &'a Tracked,
    pub(crate) fact: T,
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

    /// A `multica` that answers from the JSON files beside it and logs each call's first two words
    /// to `calls`: `issues.json` for every issue list, `timeline-<id>.json` and `runs-<id>.json`
    /// for an issue's timeline and runs, `projects.json` for the project list, `doc.json` for a doc. It keeps a doc it is
    /// given in `doc.md`, and the arguments of a doc update in `update-args`.
    const FAKE_MULTICA: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$1 $2" >> "$here/calls"
case "$1 $2" in
  "project list") cat "$here/projects.json" ;;
  "issue list") cat "$here/issues.json" ;;
  "issue timeline") cat "$here/timeline-$3.json" 2>/dev/null || printf '[]' ;;
  "issue runs") cat "$here/runs-$3.json" 2>/dev/null || printf '[]' ;;
  "issue-status list") printf '%s' '[{"key": "backlog", "category": "backlog"}, {"key": "todo", "category": "todo"}, {"key": "in_progress", "category": "in_progress"}, {"key": "blocked", "category": "blocked"}, {"key": "done", "category": "done"}]' ;;
  "workspace member") printf '%s' '[{"user_id": "kim", "name": "Kim", "role": "owner"}, {"user_id": "lee", "name": "Lee", "role": "member"}]' ;;
  "agent list") printf '%s' '[{"id": "agent-1", "name": "Reviewer"}]' ;;
  "squad list") printf '[]' ;;
  "user profile") printf '%s' '{"id": "kim", "name": "Kim"}' ;;
  "doc create") cat > "$here/doc.md"; printf '%s' '{"id": "doc-1", "title": "진행 중인 작업", "revision": 1, "content": ""}' ;;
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
                 "content": "1차 review 단계입니다.\n\n본문"},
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
            Recorded::At(latest) if latest.comment.as_deref() == Some("1차 review 단계입니다.")
        ));
        assert_eq!(
            work.gathered(&IssueId::from("issue-3")).unwrap().recorded,
            Recorded::NotRead
        );
        let calls = fs::read_to_string(root.join("calls")).unwrap();
        let count = |called: &str| calls.lines().filter(|call| *call == called).count();
        assert_eq!((count("issue timeline"), count("issue runs")), (3, 2));
    }
}
