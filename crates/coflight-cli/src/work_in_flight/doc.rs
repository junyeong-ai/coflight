//! The work in flight of a workspace as a Multica doc, for the people who follow the work: what
//! waits on a person to decide first, then each project's roadmap by area, then the issues under way
//! by project, all in tables, since Multica's mobile app shows a Mermaid block as code. It ends with
//! a marker the next write reads: the language and the digest of what it says, so a gathering that
//! found nothing new writes nothing unless another language is asked for, and the proof that Coflight
//! wrote it, so a doc a person wrote is never replaced.

use std::fmt::Write as _;

use coflight_contract::Language;
use coflight_multica::{
    Blocker, DocId, Issue, IssueRun, Multica, MulticaError, Project, RunState, User, Visibility,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::{
    Area, AreaItem, Decisions, EndedItem, Group, Grouping, ItemAbove, ItemWork, Listed, Projects,
    Recorded, RoadmapByArea, Runs, SHOWN, Tracked, WorkInFlight,
};
use crate::board_text::Text;
use crate::planned_scopes::Planned;
use crate::roadmap::{self, RoadmapLines};
use crate::snapshot::{self, Published, ScopesFrom};
use crate::{issue_comment, marker, sha256};

/// How many of an issue's scopes its row names.
const PUBLISHED_SCOPES: usize = 3;

/// How many characters of a comment's first line a cell shows of an issue nobody is asked about.
const COMMENT_SHOWN: usize = 100;

/// The kind of the marker that ends a doc this writes.
const KIND: &str = "work-in-flight";
/// The version of that marker's form.
const VERSION: u32 = 0;

/// Where a gathering is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// A doc made for it.
    New,
    /// A doc an earlier write made.
    Existing(DocId),
}

/// What writing did, to which doc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Written {
    Created(DocId),
    Updated(DocId),
    /// The doc already said the same.
    Unchanged(DocId),
}

/// How a gathering is shown: in whose words, and with its times in which zone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shown<'a> {
    pub(crate) text: &'static Text,
    pub(crate) zone: &'a TimeZone,
}

impl Shown<'_> {
    /// `at` in its zone, to the minute; the zone's offset is said once, at the top.
    fn time(self, at: Timestamp) -> String {
        at.to_zoned_datetime(self.zone.clone())
            .strftime("%Y-%m-%d %H:%M")
            .to_string()
    }
}

/// Why a gathering was not written.
#[derive(Debug, thiserror::Error)]
pub(crate) enum DocError {
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error(
        "a doc is read by every member of the workspace, so it does not show the projects gathered across the whole workspace; name the projects to show"
    )]
    WholeWorkspace,
    #[error(
        "project `{0}` is not visible to the whole workspace, so a doc everyone reads does not show it"
    )]
    NotShared(String),
    #[error(
        "doc `{0}` does not end with the marker Coflight writes, so it is not replaced; it may be a doc a person wrote"
    )]
    NotWritten(DocId),
}

/// Gathers the work in flight of `projects` and writes it to `target`, when they are named projects
/// the whole workspace can see. A doc is read by every member of the workspace, so it shows no project
/// that only some of them can. It is written in `language`, or else in the one the doc was last
/// written in, a new one in English: it gathers projects of several repositories, so none of their
/// contracts says it.
pub(crate) fn write(
    multica: &Multica,
    projects: Projects,
    target: &Target,
    language: Option<Language>,
    zone: &TimeZone,
) -> Result<Written, DocError> {
    let Projects::Named(named) = &projects else {
        return Err(DocError::WholeWorkspace);
    };
    if let Some(project) = named
        .iter()
        .find(|project| project.visibility != Visibility::Workspace)
    {
        return Err(DocError::NotShared(project.title.clone()));
    }
    let viewer = multica.signed_in_user()?;
    let work = super::gather(multica, projects)?;
    let written = |language: Language| {
        let shown = Shown {
            text: Text::of(language),
            zone,
        };
        let body = body(&work, &viewer, shown);
        let digest = sha256::hex(body.as_bytes());
        let content = format!(
            "{}{body}\n{}",
            heading(&work, shown),
            marker::block(
                KIND,
                &format!(
                    "version={VERSION} language={} digest={digest}",
                    language.tag()
                )
            )
        );
        (content, digest)
    };
    match target {
        Target::New => {
            let language = language.unwrap_or_default();
            let (content, _) = written(language);
            let title = Text::of(language).doc_title();
            Ok(Written::Created(multica.create_doc(&title, &content)?.id))
        }
        Target::Existing(id) => {
            let doc = multica.doc(id)?;
            let Some(last) = LastWritten::of(&doc.content) else {
                return Err(DocError::NotWritten(id.clone()));
            };
            let language = language.unwrap_or(last.language);
            let (content, digest) = written(language);
            if last.language == language && last.digest == digest {
                return Ok(Written::Unchanged(id.clone()));
            }
            multica.update_doc(id, doc.revision, &content)?;
            Ok(Written::Updated(id.clone()))
        }
    }
}

/// `work` as the Markdown a doc holds, without the marker, for `viewer`, who gathered it.
pub(crate) fn render(work: &WorkInFlight, viewer: &User, shown: Shown<'_>) -> String {
    heading(work, shown) + &body(work, viewer, shown)
}

/// The title and when the work was gathered: the part of a doc that changes at every gathering.
fn heading(work: &WorkInFlight, shown: Shown<'_>) -> String {
    format!(
        "# {}\n\n- {}\n",
        shown.text.doc_title(),
        shown.text.doc_gathered_at(shown.time(work.at))
    )
}

/// What the doc says of the work: the counts and whose view it is, what waits on a person to
/// decide, each project's roadmap by area, the issues waiting on others, the issues naming the same
/// scopes, and the issues under way by project. The roadmap comes before the issue-by-issue tables,
/// so that a person who plans reads the shape of the work before its rows.
fn body(work: &WorkInFlight, viewer: &User, shown: Shown<'_>) -> String {
    let text = shown.text;
    let decisions = work.decisions();
    let mut facts = vec![counts(&decisions, &work.groups, text)];
    let unreadable = work.unreadable();
    if unreadable > 0 {
        facts.push(text.doc_unread(unreadable));
    }
    facts.push(text.doc_gathered_by(cell(&viewer.name)));
    if let Projects::Named(projects) = &work.projects {
        let titles: Vec<String> = projects
            .iter()
            .map(|project| cell(&project.title))
            .collect();
        facts.push(text.doc_projects(titles.join(", ")));
    }
    facts.push(text.doc_copy());
    let offset = work.at.to_zoned_datetime(shown.zone.clone());
    facts.push(text.doc_times(offset.strftime("%:z").to_string()));
    let mut body = String::new();
    for fact in facts {
        let _ = writeln!(body, "- {fact}");
    }
    for_a_person(&mut body, &decisions, shown);
    by_area(&mut body, work, shown);
    table(
        &mut body,
        &format!("## {}", text.doc_blocked()),
        &[
            text.column_issue(),
            text.column_project(),
            text.column_blockers(),
        ],
        &work.blocked(),
        text,
        |entry| {
            let waits: Vec<String> = entry
                .fact
                .iter()
                .map(|blocker| blocker_cell(blocker, work.holds(&blocker.issue), text))
                .collect();
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping, text),
                waits.join("<br>"),
            ]
        },
    );
    sharing(&mut body, work, text);
    by_project(&mut body, work, shown);
    body
}

/// How much waits on a person to decide, and how much of `groups` is work under way, started items
/// that are only plans and so have nobody on them, when there are any, and issues not started.
fn counts(decisions: &Decisions<'_>, groups: &[Group], text: &Text) -> String {
    let sum = |count: fn(&Group) -> usize| groups.iter().map(count).sum::<usize>();
    let (under_way, not_started) = (sum(|group| group.work().count()), sum(Group::not_started));
    match sum(Group::plans) {
        0 => text.doc_counts(decisions.count(), under_way, not_started),
        plans => text.doc_counts_with_plans(decisions.count(), under_way, plans, not_started),
    }
}

/// What waits on a person to decide, each kind in a table when there are any, under what the
/// person can do about it: first the decisions roadmaps leave people, then what is out of order
/// about pieces of work and about roadmap items.
fn for_a_person(body: &mut String, decisions: &Decisions<'_>, shown: Shown<'_>) {
    let text = shown.text;
    let _ = writeln!(body, "\n## {}", text.doc_person());
    if decisions.count() == 0 {
        let _ = writeln!(body, "\n{}", text.doc_person_nothing());
        return;
    }
    explained_table(
        body,
        &format!("### {}", text.doc_decisions()),
        &text.doc_decisions_do(),
        &[
            text.column_item(),
            text.column_project(),
            text.column_decisions(),
        ],
        &decisions.left_to_decide,
        text,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping, text),
                line_cells(&entry.fact, text).join("<br>"),
            ]
        },
    );
    about_work(body, decisions, shown);
    about_items(body, decisions, text);
}

/// What waits on a person about pieces of work: their runs, waits, branches, and the finished items
/// they are left under.
fn about_work(body: &mut String, decisions: &Decisions<'_>, shown: Shown<'_>) {
    let text = shown.text;
    explained_table(
        body,
        &format!("### {}", text.doc_stopped()),
        &text.doc_stopped_do(),
        &[
            text.column_issue(),
            text.column_project(),
            text.column_assignee(),
            text.column_run(),
        ],
        &decisions.stopped,
        text,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping, text),
                assignee_cell(entry.tracked, text),
                run_cell(entry.fact, shown),
            ]
        },
    );
    explained_table(
        body,
        &format!("### {}", text.doc_waiting()),
        &text.doc_waiting_do(),
        &[
            text.column_issue(),
            text.column_project(),
            text.column_assignee(),
            text.column_recorded(),
            text.column_comment(),
        ],
        &decisions.waiting,
        text,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping, text),
                assignee_cell(entry.tracked, text),
                recorded_cell(entry.tracked, shown),
                comment_cell(entry.tracked, None, text),
            ]
        },
    );
    explained_table(
        body,
        &format!("### {}", text.doc_absent()),
        &text.doc_absent_do(),
        &[
            text.column_issue(),
            text.column_project(),
            text.column_assignee(),
            text.column_absent_since(),
            text.column_branch(),
        ],
        &decisions.absent,
        text,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping, text),
                assignee_cell(entry.tracked, text),
                shown.time(entry.fact.since),
                format!("`{}`", cell(&entry.fact.branch)),
            ]
        },
    );
    explained_table(
        body,
        &format!("### {}", text.doc_left_under()),
        &text.doc_left_under_do(),
        &[
            text.column_issue(),
            text.column_project(),
            text.column_status(),
            text.column_assignee(),
            text.column_finished_item(),
        ],
        &decisions.left_under_finished,
        text,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping, text),
                format!("`{}`", entry.tracked.issue.status),
                assignee_cell(entry.tracked, text),
                finished_item_cell(entry.fact, &entry.tracked.issue),
            ]
        },
    );
}

/// What waits on a person about roadmap items: those the roadmap left whose issues Coflight did not
/// close, and those it plans whose issues ended.
fn about_items(body: &mut String, decisions: &Decisions<'_>, text: &Text) {
    explained_table(
        body,
        &format!("### {}", text.doc_departed()),
        &text.doc_departed_do(),
        &[
            text.column_issue(),
            text.column_project(),
            text.column_status(),
        ],
        &decisions.departed,
        text,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping, text),
                format!("`{}`", entry.tracked.issue.status),
            ]
        },
    );
    explained_table(
        body,
        &format!("### {}", text.doc_ended()),
        &text.doc_ended_do(),
        &[
            text.column_item(),
            text.column_project(),
            text.column_status(),
        ],
        decisions.ended_items,
        text,
        |ended: &EndedItem| {
            vec![
                issue_cell(&ended.issue),
                group_cell(&ended.grouping, text),
                format!("`{}`", ended.issue.status),
            ]
        },
    );
}

/// The pairs of issues under way that name a scope both, as their scope notices tell them. Nobody is
/// asked to decide anything about a pair, so it is not counted among what waits on a person.
fn sharing(body: &mut String, work: &WorkInFlight, text: &Text) {
    explained_table(
        body,
        &format!("## {}", text.doc_sharing()),
        &text.doc_sharing_how(),
        &[
            text.column_issue(),
            text.column_project(),
            text.column_sharing_issue(),
            text.column_scopes(),
        ],
        &work.sharing(),
        text,
        |entry| {
            let (other, shared) = &entry.fact;
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping, text),
                issue_cell(&other.issue),
                first_scopes(shared.iter().map(|shared| &shared.scope), text),
            ]
        },
    );
}

/// The roadmap of each project that holds an item issue its roadmap plans: each area's counts and
/// its next item, with the work under no item issue after them, then each item started or waiting,
/// by area. The items not started that wait for nothing are counted, not listed: the board lists
/// them.
fn by_area(body: &mut String, work: &WorkInFlight, shown: Shown<'_>) {
    let roadmaps: Vec<(&Group, RoadmapByArea<'_>)> = work
        .groups
        .iter()
        .filter_map(|group| work.roadmap_by_area(group).map(|roadmap| (group, roadmap)))
        .collect();
    if roadmaps.is_empty() {
        return;
    }
    let text = shown.text;
    let _ = writeln!(body, "\n## {}", text.doc_areas());
    for (group, roadmap) in &roadmaps {
        let _ = writeln!(body, "\n### {}\n", group_cell(&group.grouping, text));
        area_counts(body, roadmap, text);
        let items: Vec<(&Area<'_>, &AreaItem<'_>)> = roadmap
            .areas
            .iter()
            .flat_map(|area| area.listed().map(move |item| (area, item)))
            .collect();
        if !items.is_empty() {
            body.push('\n');
            let columns = filled(&ItemColumn::ALL, |column| {
                items.iter().any(|(_, item)| column.filled_by(item.tracked))
            });
            let headings: Vec<String> = columns.iter().map(|column| column.heading(text)).collect();
            // Every one, since no other table shows an item that is only its plan.
            every_row(body, &headings, &items, |(area, item)| {
                columns
                    .iter()
                    .map(|column| column.cell(area, item, work, shown))
                    .collect()
            });
        }
    }
}

/// How the items of each area of `roadmap` stand, and how much work sits under no item, for which no
/// area is known.
fn area_counts(body: &mut String, roadmap: &RoadmapByArea<'_>, text: &Text) {
    let mut columns = vec![
        text.column_area(),
        text.column_under_way(),
        text.column_waiting(),
        text.column_resting(),
        text.column_not_started(),
    ];
    let shows_next = roadmap.areas.iter().any(|area| area.next.is_some());
    if shows_next {
        columns.push(text.column_next());
    }
    let mut counts: Vec<Vec<String>> = roadmap
        .areas
        .iter()
        .map(|area| {
            vec![
                area_cell(area, text),
                area.under_way.len().to_string(),
                area.waiting.len().to_string(),
                area.resting.len().to_string(),
                not_started_cell(area, text),
                area.next
                    .map_or_else(String::new, |item| issue_cell(&item.issue)),
            ]
        })
        .collect();
    let outside = roadmap.outside;
    if outside.under_way + outside.waiting > 0 {
        counts.push(vec![
            text.doc_outside_items(),
            outside.under_way.to_string(),
            outside.waiting.to_string(),
            String::new(),
            String::new(),
            String::new(),
        ]);
    }
    every_row(body, &columns, &counts, |row| row[..columns.len()].to_vec());
}

/// A column of the table of a roadmap's items. One that only some roadmaps fill, such as what an
/// item waits for, is left out of a table no row of which fills it.
#[derive(Debug, Clone, Copy)]
enum ItemColumn {
    Area,
    Item,
    Status,
    Waits,
    SubIssues,
    Recorded,
    Comment,
    Published,
}

impl ItemColumn {
    const ALL: [Self; 8] = [
        Self::Area,
        Self::Item,
        Self::Status,
        Self::Waits,
        Self::SubIssues,
        Self::Recorded,
        Self::Comment,
        Self::Published,
    ];

    fn heading(self, text: &Text) -> String {
        match self {
            Self::Area => text.column_area(),
            Self::Item => text.column_item(),
            Self::Status => text.column_status(),
            Self::Waits => text.column_awaits(),
            Self::SubIssues => text.column_sub_issues(),
            Self::Recorded => text.column_recorded(),
            Self::Comment => text.column_comment(),
            Self::Published => text.column_published(),
        }
    }

    fn filled_by(self, item: &Tracked) -> bool {
        match self {
            Self::Area | Self::Item | Self::Status | Self::SubIssues | Self::Recorded => true,
            Self::Waits => roadmap::waits(&item.issue),
            Self::Comment => {
                matches!(&item.recorded, Recorded::At(latest) if latest.comment.is_some())
            }
            Self::Published => publishes(item),
        }
    }

    fn cell(
        self,
        area: &Area<'_>,
        item: &AreaItem<'_>,
        work: &WorkInFlight,
        shown: Shown<'_>,
    ) -> String {
        let tracked = item.tracked;
        let text = shown.text;
        match self {
            Self::Area => area_cell(area, text),
            Self::Item => issue_cell(&tracked.issue),
            Self::Status => {
                let status = format!("`{}`", tracked.issue.status);
                if tracked.under_way && work.item_work(tracked) == ItemWork::Resting {
                    format!("{status}<br>{}", text.cell_resting())
                } else {
                    status
                }
            }
            Self::Waits => waits(tracked, text).join("<br>"),
            Self::SubIssues => item.unfinished_sub_issues.to_string(),
            Self::Recorded => recorded_cell(tracked, shown),
            Self::Comment => comment_cell(tracked, Some(COMMENT_SHOWN), text),
            Self::Published => published_cell(tracked, text),
        }
    }
}

fn filled<C: Copy>(columns: &[C], is_filled: impl Fn(C) -> bool) -> Vec<C> {
    columns
        .iter()
        .copied()
        .filter(|column| is_filled(*column))
        .collect()
}

/// A table of the work under way of each project, and a line for each project named that has none.
fn by_project(body: &mut String, work: &WorkInFlight, shown: Shown<'_>) {
    let text = shown.text;
    let _ = writeln!(body, "\n## {}", text.doc_projects_work());
    let empty: Vec<&Project> = match &work.projects {
        Projects::Named(projects) => projects
            .iter()
            .filter(|project| {
                !work.groups.iter().any(|group| {
                    matches!(&group.grouping, Grouping::Project(held) if held.id == project.id)
                })
            })
            .collect(),
        Projects::All => Vec::new(),
    };
    for group in &work.groups {
        let _ = writeln!(body, "\n### {}\n", group_cell(&group.grouping, text));
        let under_way: Vec<&Tracked> = group.work().collect();
        if under_way.is_empty() {
            let _ = writeln!(body, "{}", text.doc_no_work());
        } else {
            work_table(body, &under_way, work, shown);
        }
        let plans = group.plans();
        if plans > 0 {
            let _ = writeln!(body, "\n{}", text.doc_plans(plans));
        }
        let not_started = group.not_started();
        if not_started > 0 {
            let _ = writeln!(body, "\n{}", text.doc_not_started(not_started));
        }
    }
    for project in empty {
        let _ = writeln!(
            body,
            "\n### {}\n\n{}",
            cell(&project.title),
            text.doc_no_work()
        );
    }
}

/// A table of `issues`, work under way, with the columns any of them fills.
fn work_table(body: &mut String, issues: &[&Tracked], work: &WorkInFlight, shown: Shown<'_>) {
    let columns = filled(&Column::ALL, |column| {
        issues.iter().any(|tracked| column.filled_by(tracked))
    });
    let headings: Vec<String> = columns
        .iter()
        .map(|column| column.heading(shown.text))
        .collect();
    rows(body, &headings, issues, shown.text, |tracked| {
        columns
            .iter()
            .map(|column| column.cell(tracked, work, shown))
            .collect()
    });
}

/// A column of the table of issues under way. One that only some ways of working fill, such as a
/// parent issue, a snapshot or an agent's runs, is left out of a table no row of which fills it.
#[derive(Debug, Clone, Copy)]
enum Column {
    Issue,
    Parent,
    Status,
    Assignee,
    Recorded,
    Comment,
    Run,
    Published,
}

impl Column {
    const ALL: [Self; 8] = [
        Self::Issue,
        Self::Parent,
        Self::Status,
        Self::Assignee,
        Self::Recorded,
        Self::Comment,
        Self::Run,
        Self::Published,
    ];

    fn heading(self, text: &Text) -> String {
        match self {
            Self::Issue => text.column_issue(),
            Self::Parent => text.column_parent(),
            Self::Status => text.column_status(),
            Self::Assignee => text.column_assignee(),
            Self::Recorded => text.column_recorded(),
            Self::Comment => text.column_comment(),
            Self::Run => text.column_run(),
            Self::Published => text.column_published(),
        }
    }

    /// Whether `tracked` has something for the column to show.
    fn filled_by(self, tracked: &Tracked) -> bool {
        match self {
            Self::Issue | Self::Status | Self::Assignee | Self::Recorded | Self::Comment => true,
            Self::Parent => tracked.issue.parent.is_some(),
            Self::Run => !matches!(tracked.runs, Runs::NotRead),
            Self::Published => publishes(tracked),
        }
    }

    fn cell(self, tracked: &Tracked, work: &WorkInFlight, shown: Shown<'_>) -> String {
        let text = shown.text;
        match self {
            Self::Issue => issue_cell(&tracked.issue),
            Self::Parent => parent_cell(tracked, work, text),
            Self::Status => status_cell(tracked, work, text),
            Self::Assignee => assignee_cell(tracked, text),
            Self::Recorded => recorded_cell(tracked, shown),
            Self::Comment => comment_cell(tracked, Some(COMMENT_SHOWN), text),
            Self::Run => runs_cell(tracked, shown),
            Self::Published => published_cell(tracked, text),
        }
    }
}

/// What the marker at the end of a doc records of its last write.
struct LastWritten<'a> {
    language: Language,
    digest: &'a str,
}

impl<'a> LastWritten<'a> {
    /// What the marker that ends `content` records, when it ends with one. One naming no language
    /// records English.
    fn of(content: &'a str) -> Option<Self> {
        let lines: Vec<&str> = content.trim_end().lines().collect();
        let last = marker::find(&lines, KIND).pop()?;
        if !last.closed || last.opening + 3 != lines.len() {
            return None;
        }
        Some(Self {
            language: match marker::field(last.fields, "language") {
                Some(tag) => Language::tagged(tag)?,
                None => Language::default(),
            },
            digest: marker::field(last.fields, "digest")?,
        })
    }
}

/// A table of `entries` under `heading` and the paragraph `explanation`, which says what the table
/// holds or what to do about it, or nothing when there are none.
fn explained_table<E>(
    body: &mut String,
    heading: &str,
    explanation: &str,
    columns: &[String],
    entries: &[E],
    text: &Text,
    row: impl Fn(&E) -> Vec<String>,
) {
    if entries.is_empty() {
        return;
    }
    let _ = writeln!(body, "\n{heading}\n\n{explanation}\n");
    rows(body, columns, entries, text, row);
}

/// A table of `entries` under `heading`, or nothing when there are none.
fn table<T>(
    body: &mut String,
    heading: &str,
    columns: &[String],
    entries: &[Listed<'_, T>],
    text: &Text,
    row: impl Fn(&Listed<'_, T>) -> Vec<String>,
) {
    if entries.is_empty() {
        return;
    }
    let _ = writeln!(body, "\n{heading}\n");
    rows(body, columns, entries, text, row);
}

/// A table of `entries`, up to [`SHOWN`] rows, and how many more there are.
fn rows<T>(
    body: &mut String,
    columns: &[String],
    entries: &[T],
    text: &Text,
    row: impl Fn(&T) -> Vec<String>,
) {
    every_row(body, columns, &entries[..entries.len().min(SHOWN)], row);
    if entries.len() > SHOWN {
        let _ = writeln!(body, "\n{}", text.doc_more(entries.len() - SHOWN));
    }
}

/// A table of every one of `entries`, for a summary whose rows are all read.
fn every_row<T>(
    body: &mut String,
    columns: &[String],
    entries: &[T],
    row: impl Fn(&T) -> Vec<String>,
) {
    let _ = writeln!(body, "| {} |", columns.join(" | "));
    let _ = writeln!(body, "|{}", " --- |".repeat(columns.len()));
    for entry in entries {
        let _ = writeln!(body, "| {} |", row(entry).join(" | "));
    }
}

/// `text` as it stands in a table cell.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ")
}

fn issue_cell(issue: &Issue) -> String {
    format!(
        "{} {}",
        issue_comment::mention(&issue.key, &issue.id),
        cell(&issue.title)
    )
}

/// A blocker by its key, with its title only when it is one of the issues gathered: one gathered
/// from elsewhere may sit in a project that not everyone reading can see, and Multica does not
/// say whether it does.
fn blocker_cell(blocker: &Blocker, gathered: bool, text: &Text) -> String {
    let mut shown = issue_comment::mention(&blocker.key, &blocker.issue);
    if gathered {
        let _ = write!(shown, " {}", cell(&blocker.title));
    } else {
        let _ = write!(shown, " ({})", text.cell_not_gathered());
    }
    if blocker.by_stage {
        let _ = write!(shown, " ({})", text.cell_earlier_stage());
    }
    shown
}

/// The finished item issue `item` above `issue` and the status it ended in, with its title only when
/// it is in the project of `issue`, whose issues are shown: one in another project may not be for
/// everyone reading to see.
fn finished_item_cell(item: &Issue, issue: &Issue) -> String {
    let shown = if item.project == issue.project {
        issue_cell(item)
    } else {
        issue_comment::mention(&item.key, &item.id)
    };
    format!("{shown} (`{}`)", item.status)
}

fn area_cell(area: &Area<'_>, text: &Text) -> String {
    area.name.map_or_else(|| text.cell_no_area(), cell)
}

/// How many items of `area` have not started, and how many of them wait on something first.
fn not_started_cell(area: &Area<'_>, text: &Text) -> String {
    match area.not_started_waiting.len() {
        0 => area.not_started.to_string(),
        waiting => text.cell_not_started_waiting(area.not_started, waiting),
    }
}

fn group_cell(grouping: &Grouping, text: &Text) -> String {
    match grouping {
        Grouping::Project(project) => cell(&project.title),
        Grouping::Unlisted(id) => text.cell_unlisted_project(id.as_ref()),
        Grouping::NoProject => text.cell_no_project(),
    }
}

fn assignee_cell(tracked: &Tracked, text: &Text) -> String {
    tracked
        .assignee
        .as_deref()
        .map_or_else(|| text.cell_none(), cell)
}

fn publishes(tracked: &Tracked) -> bool {
    !matches!(Published::of(&tracked.issue), Published::None)
        || !matches!(Planned::of(&tracked.issue), Planned::None)
}

/// What the issue published: the scopes its branch changes, as its snapshot says, and the scopes
/// it plans.
fn published_cell(tracked: &Tracked, text: &Text) -> String {
    let planned = match Planned::of(&tracked.issue) {
        Planned::None => String::new(),
        Planned::Unreadable(_) => text.cell_planned(text.cell_unreadable()),
        Planned::Declared(planned) => text.cell_planned(first_scopes(planned.scopes.keys(), text)),
    };
    let snapshot = snapshot_cell(tracked, text);
    match (snapshot.is_empty(), planned.is_empty()) {
        (false, false) => format!("{snapshot}<br>{planned}"),
        (true, _) => planned,
        (false, true) => snapshot,
    }
}

/// The first scopes of `scopes`, with how many more there are.
fn first_scopes<'a>(
    scopes: impl ExactSizeIterator<Item = &'a snapshot::Scope>,
    text: &Text,
) -> String {
    let more = scopes.len().saturating_sub(PUBLISHED_SCOPES);
    let shown: Vec<String> = scopes
        .take(PUBLISHED_SCOPES)
        .map(|scope| format!("`{}`", cell(scope.as_str())))
        .collect();
    if more > 0 {
        text.cell_scopes_and_more(shown.join(", "), more)
    } else {
        shown.join(", ")
    }
}

/// What the issue's snapshot says: its scopes, with the agent sessions that last published it.
fn snapshot_cell(tracked: &Tracked, text: &Text) -> String {
    let snapshot = match Published::of(&tracked.issue) {
        Published::None => return String::new(),
        Published::Unreadable(_) => return text.cell_unreadable(),
        Published::Snapshot(snapshot) => snapshot,
    };
    let mut shown = if snapshot.scopes_from == ScopesFrom::NoCommand {
        text.cell_published_no_command()
    } else if snapshot.scopes.is_empty() {
        text.cell_published()
    } else {
        text.cell_published_scopes(first_scopes(snapshot.scopes.keys(), text))
    };
    if !snapshot.sessions.is_empty() {
        let _ = write!(shown, "<br>{}", text.session(snapshot.sessions.to_string()));
    }
    shown
}

/// The issue's status, and, for a roadmap item's issue that waits or rests ([`ItemWork`]), what its
/// roadmap says it waits for first, or that no sub-issue of it is under way.
fn status_cell(tracked: &Tracked, work: &WorkInFlight, text: &Text) -> String {
    let status = format!("`{}`", tracked.issue.status);
    if roadmap::item_key(&tracked.issue).is_none() {
        return status;
    }
    let why = match (work.item_work(tracked), &waits(tracked, text)[..]) {
        (ItemWork::Resting, _) => text.cell_resting(),
        (ItemWork::UnderWay, _) | (ItemWork::Waiting, []) => return status,
        (ItemWork::Waiting, [wait]) => text.cell_waits(wait.as_str()),
        (ItemWork::Waiting, [first, others @ ..]) => {
            text.cell_waits_and_more(first.as_str(), others.len())
        }
    };
    format!("{status}<br>{why}")
}

/// What the roadmap says the item of the issue waits for, the decisions it leaves people first.
fn waits(tracked: &Tracked, text: &Text) -> Vec<String> {
    [
        RoadmapLines::decisions(&tracked.issue),
        RoadmapLines::awaits(&tracked.issue),
    ]
    .iter()
    .flat_map(|lines| line_cells(lines, text))
    .collect()
}

/// Each of `lines` as it stands in a table cell.
fn line_cells(lines: &RoadmapLines, text: &Text) -> Vec<String> {
    match lines {
        RoadmapLines::Lines(lines) => lines.iter().map(|line| cell(line.trim())).collect(),
        RoadmapLines::Unreadable => vec![text.cell_unreadable()],
    }
}

/// When the issue's timeline last recorded something, or nothing for one not started, whose timeline
/// is not read.
fn recorded_cell(tracked: &Tracked, shown: Shown<'_>) -> String {
    match &tracked.recorded {
        Recorded::NotRead => String::new(),
        Recorded::Unreadable => shown.text.cell_unreadable(),
        Recorded::Nothing => shown.text.cell_none(),
        Recorded::At(latest) => shown.time(latest.at),
    }
}

/// The line the issue's latest comment opens with, cut to `cut` characters when that is given.
fn comment_cell(tracked: &Tracked, cut: Option<usize>, text: &Text) -> String {
    match &tracked.recorded {
        Recorded::NotRead => String::new(),
        Recorded::Unreadable => text.cell_unreadable(),
        Recorded::Nothing => text.cell_none(),
        Recorded::At(latest) => {
            let Some(line) = &latest.comment else {
                return text.cell_none();
            };
            match cut.and_then(|cut| line.char_indices().nth(cut)) {
                Some((end, _)) => cell(&format!("{}…", &line[..end])),
                None => cell(line),
            }
        }
    }
}

/// The issue's parent, with its title only when it is one of the issues gathered, as a blocker is
/// shown, or the finished item issue it is left under ([`finished_item_cell`]).
fn parent_cell(tracked: &Tracked, work: &WorkInFlight, text: &Text) -> String {
    match &tracked.issue.parent {
        None => String::new(),
        Some(parent) => match (&tracked.item_above, work.gathered(parent)) {
            (_, Some(gathered)) => issue_cell(&gathered.issue),
            (ItemAbove::Finished(item), None) => finished_item_cell(item, &tracked.issue),
            (ItemAbove::Unreadable, None) => text.cell_unreadable(),
            (ItemAbove::NotFinished, None) => {
                issue_comment::mention(text.cell_not_gathered(), parent)
            }
        },
    }
}

fn runs_cell(tracked: &Tracked, shown: Shown<'_>) -> String {
    match &tracked.runs {
        Runs::NotRead => String::new(),
        Runs::Unreadable => shown.text.cell_unreadable(),
        Runs::Read { running: true, .. } => shown.text.cell_run_running(),
        Runs::Read {
            running: false,
            latest: None,
        } => shown.text.cell_none(),
        Runs::Read {
            running: false,
            latest: Some(run),
        } => run_cell(run, shown),
    }
}

fn run_cell(run: &IssueRun, shown: Shown<'_>) -> String {
    let state = match &run.state {
        RunState::InFlight(status) => format!("`{status}`"),
        RunState::Completed => shown.text.cell_run_completed(),
        RunState::Failed => shown.text.cell_run_failed(),
        RunState::Cancelled => shown.text.cell_run_cancelled(),
    };
    let mut ran = format!(
        "{state} ({})",
        shown.time(run.completed_at.unwrap_or(run.created_at))
    );
    if let Some(failure) = &run.failure {
        let _ = write!(ran, ": {}", cell(failure));
    }
    ran
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde_json::json;

    use super::super::tests::{fake_multica, issue, roadmap_in_areas, write as write_json};
    use super::*;
    use crate::agent_cli::tests::CLAUDE_ID;

    fn app(multica: &Multica) -> Projects {
        Projects::named(multica, &["p-app".to_owned()]).unwrap()
    }

    /// `work` in English, with its times in UTC.
    fn in_english(work: &WorkInFlight, viewer: &User) -> String {
        let shown = Shown {
            text: Text::of(Language::English),
            zone: &TimeZone::UTC,
        };
        render(work, viewer, shown)
    }

    /// A timeline whose one comment, posted at 10:00, opens with `line`.
    fn commented(line: &str) -> serde_json::Value {
        json!([
            {"type": "comment", "id": "comment-1", "actor_type": "member", "actor_id": "kim",
             "created_at": "2026-12-03T10:00:00Z", "updated_at": "2026-12-03T10:00:00Z",
             "content": format!("{line}\n\nBody")},
        ])
    }

    /// Answers `doc get` with what the last write left in `doc.md`, at `revision`.
    fn keep_doc(root: &Path, revision: u64) {
        let content = fs::read_to_string(root.join("doc.md")).unwrap();
        write_json(
            root,
            "doc.json",
            &json!({"id": "doc-1", "title": "Work in flight", "revision": revision, "content": content}),
        );
    }

    #[test]
    fn a_doc_is_written_when_what_it_says_changed_and_never_over_a_doc_coflight_did_not_write() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let zone = TimeZone::UTC;
        let mut started = issue(1, Some("p-app"), "in_progress", 5);
        started["title"] = "Sign | in".into();
        started["metadata"] = json!({"coflight.branch": "plan/sign-in"});
        write_json(
            root,
            "issues.json",
            &json!({"issues": [&started], "has_more": false}),
        );
        write_json(
            root,
            "timeline-issue-1.json",
            &commented("Working on `plan/sign-in`."),
        );

        let created = write(&multica, app(&multica), &Target::New, None, &zone).unwrap();
        assert_eq!(created, Written::Created(DocId::from("doc-1")));
        let created_with = fs::read_to_string(root.join("create-args")).unwrap();
        assert!(
            created_with.contains("--visibility\nworkspace\n"),
            "{created_with}"
        );
        let content = fs::read_to_string(root.join("doc.md")).unwrap();
        assert!(
            content.starts_with("# Work in flight\n\n- Gathered at: 2026-")
                && content.contains("- Waiting on a person: 0. Work under way: 1. Issues not started: 0.\n- Gathered by: Kim.")
                && content.contains("| Issue | Status | Assignee | Last recorded | Latest comment |\n")
                && content.contains("| [APP-1](mention://issue/issue-1) Sign \\| in | `in_progress` | none | 2026-12-03 10:00 | Working on `plan/sign-in`. |\n"),
            "{content}"
        );
        let marker = content.lines().rev().nth(1).unwrap();
        assert!(
            marker.starts_with("work-in-flight version=0 language=en digest="),
            "{content}"
        );

        keep_doc(root, 3);
        let doc = Target::Existing(DocId::from("doc-1"));
        // A metadata write the doc does not show moves only `last_activity_at`.
        started["last_activity_at"] = "2026-12-03T10:45:00Z".into();
        write_json(
            root,
            "issues.json",
            &json!({"issues": [&started], "has_more": false}),
        );
        assert_eq!(
            write(&multica, app(&multica), &doc, None, &zone).unwrap(),
            Written::Unchanged(DocId::from("doc-1"))
        );
        assert!(!root.join("update-args").exists());

        write_json(
            root,
            "timeline-issue-1.json",
            &commented("In review, round 1."),
        );
        assert_eq!(
            write(&multica, app(&multica), &doc, None, &zone).unwrap(),
            Written::Updated(DocId::from("doc-1"))
        );
        let update = fs::read_to_string(root.join("update-args")).unwrap();
        assert!(
            update.starts_with("doc\nupdate\ndoc-1\n--base-revision\n3\n"),
            "{update}"
        );
        assert!(
            fs::read_to_string(root.join("doc.md"))
                .unwrap()
                .contains("| In review, round 1. |")
        );

        write_json(
            root,
            "doc.json",
            &json!({"id": "doc-1", "title": "Work in flight", "revision": 4, "content": "# Work in flight\n\nA person's note\n"}),
        );
        assert!(matches!(
            write(&multica, app(&multica), &doc, None, &zone),
            Err(DocError::NotWritten(id)) if id == DocId::from("doc-1")
        ));
    }

    #[test]
    fn a_doc_takes_the_language_asked_for_and_keeps_it() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        write_json(
            root,
            "issues.json",
            &json!({"issues": [issue(1, Some("p-app"), "in_progress", 5)], "has_more": false}),
        );
        write_json(root, "timeline-issue-1.json", &commented("Under way."));
        let written = |target: &Target, language| {
            write(&multica, app(&multica), target, language, &TimeZone::UTC).unwrap()
        };
        let doc = Target::Existing(DocId::from("doc-1"));
        let korean = Some(Language::Korean);

        written(&Target::New, None);
        keep_doc(root, 1);
        assert_eq!(
            written(&doc, korean),
            Written::Updated(DocId::from("doc-1"))
        );
        let content = fs::read_to_string(root.join("doc.md")).unwrap();
        assert!(
            content.starts_with("# 진행 중인 작업\n")
                && content.contains("| 이슈 | 상태 | 담당 | 마지막 기록 | 최근 댓글 |\n"),
            "{content}"
        );
        keep_doc(root, 2);
        assert_eq!(
            written(&doc, None),
            Written::Unchanged(DocId::from("doc-1")),
            "a doc does not stay in the language it was written in"
        );

        fs::write(root.join("doc.md"), content.replace(" language=ko", "")).unwrap();
        keep_doc(root, 3);
        assert_eq!(
            written(&doc, korean),
            Written::Updated(DocId::from("doc-1")),
            "a doc whose marker names no language does not record the one asked for"
        );
    }

    #[test]
    fn an_issue_gathered_from_elsewhere_shows_no_title_and_what_was_not_read_is_counted() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let mut waiting = issue(1, Some("p-app"), "todo", 5);
        waiting["blocked_by"] = json!([
            {"id": "issue-9", "identifier": "APP-9", "title": "Secret plan", "closed": false, "via": "manual"},
            {"id": "issue-2", "identifier": "APP-2", "title": "Work 2", "closed": false, "via": "manual"},
        ]);
        write_json(
            root,
            "issues.json",
            &json!({"issues": [waiting, issue(2, Some("p-app"), "in_progress", 4)], "has_more": false}),
        );
        fs::write(root.join("timeline-issue-2.json"), "not JSON").unwrap();

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = in_english(&work, &viewer);

        assert!(
            shown.contains("| [APP-1](mention://issue/issue-1) Work 1 | App | [APP-9](mention://issue/issue-9) (issue not gathered here)<br>[APP-2](mention://issue/issue-2) Work 2 |")
                && !shown.contains("Secret plan")
                && shown.contains("- Issues whose timeline, runs or parent issue could not be read: 1.")
                && shown.contains("| unreadable |"),
            "{shown}"
        );
    }

    #[test]
    fn a_doc_names_the_first_scopes_of_a_snapshot_the_sessions_that_wrote_it_and_the_scopes_planned()
     {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let snapshot = |scopes: &[&str], sessions: Option<serde_json::Value>| {
            let scopes: serde_json::Map<String, serde_json::Value> = scopes
                .iter()
                .map(|scope| ((*scope).to_owned(), json!("2026-12-03T09:00:00Z")))
                .collect();
            let mut snapshot = json!({
                "published_at": "2026-01-01T10:00:00Z", "base": "a".repeat(40), "scopes": scopes,
            });
            if let Some(sessions) = sessions {
                snapshot["sessions"] = sessions;
            }
            json!({"coflight.snapshot": snapshot.to_string()})
        };
        let mut in_sessions = issue(1, Some("p-app"), "in_progress", 5);
        in_sessions["metadata"] = snapshot(
            &["api:a", "api:b", "api:c", "api:d"],
            Some(json!({"claude_code": {"id": CLAUDE_ID}, "codex": "unnamed"})),
        );
        let planned = json!({"scopes": {"unit:y": "2026-12-03T08:00:00Z"}}).to_string();
        let mut both = issue(2, Some("p-app"), "in_progress", 4);
        both["metadata"] = snapshot(&["api:a"], None);
        both["metadata"]["coflight.planned_scopes"] = json!(planned);
        let mut planning = issue(4, Some("p-app"), "in_progress", 2);
        planning["metadata"] = json!({"coflight.planned_scopes": planned});
        let mut outside = issue(5, Some("p-app"), "in_progress", 1);
        outside["metadata"] = snapshot(&["api:e"], None);
        write_json(
            root,
            "issues.json",
            &json!({"issues": [in_sessions, both, issue(3, Some("p-app"), "in_progress", 3), planning, outside], "has_more": false}),
        );

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = in_english(&work, &viewer);

        assert!(
            shown.contains(
                "| published: `api:a`, `api:b`, `api:c` and 1 more<br>Session: Claude Code `1a5b3c47`, Codex |\n| [APP-2]"
            )
                && shown.contains("| [APP-2](mention://issue/issue-2) Work 2 | `in_progress` | none | none | none | published: `api:a`<br>planned: `unit:y` |\n")
                && shown.contains("| [APP-3](mention://issue/issue-3) Work 3 | `in_progress` | none | none | none |  |\n")
                && shown.contains("| planned: `unit:y` |\n")
                && shown.contains("| published: `api:e` |\n")
                && !shown.contains("expired"),
            "{shown}"
        );
    }

    /// How many issue rows `text` holds.
    fn rows_in(text: &str) -> usize {
        text.lines()
            .filter(|line| line.starts_with("| [APP-"))
            .count()
    }

    /// The text under `heading` in `doc`, up to the next heading.
    fn section<'a>(doc: &'a str, heading: &str) -> &'a str {
        let start = doc
            .find(heading)
            .unwrap_or_else(|| panic!("{heading} in {doc}"));
        let rest = &doc[start + heading.len()..];
        rest.find("\n#").map_or(rest, |end| &rest[..end])
    }

    /// The part of `doc` from its `## ` heading `heading` up to the next `## ` heading.
    fn part<'a>(doc: &'a str, heading: &str) -> &'a str {
        let start = doc
            .find(&format!("\n## {heading}\n"))
            .unwrap_or_else(|| panic!("{heading} in {doc}"))
            + 1;
        let rest = &doc[start..];
        rest[1..].find("\n## ").map_or(rest, |end| &rest[..=end])
    }

    #[test]
    fn a_doc_puts_what_waits_on_a_person_first_and_only_counts_the_work_not_started() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let since = "2026-12-03T09:00:00Z";
        // Longer than a cell shows of an issue nobody is asked about.
        let why = format!(
            "Waiting for the payment team's answer. {}end",
            "가".repeat(COMMENT_SHOWN)
        );
        let planned =
            json!({"coflight.planned_scopes": json!({"scopes": {"api:a": since}}).to_string()});
        let mut on_hold = issue(1, Some("p-app"), "blocked", 9);
        on_hold["blocked_by"] = json!([]);
        let mut waiting = issue(8, Some("p-app"), "blocked", 8);
        waiting["blocked_by"] = json!([
            {"id": "issue-1", "identifier": "APP-1", "title": "Work 1", "closed": false, "via": "manual"},
        ]);
        let mut departed = issue(2, Some("p-app"), "todo", 7);
        departed["metadata"] = json!({"coflight.roadmap_left": since});
        let mut closing = issue(3, Some("p-app"), "todo", 6);
        closing["metadata"] = json!({"coflight.roadmap_left": since});
        let mut sub_issue = issue(4, Some("p-app"), "in_progress", 5);
        sub_issue["parent_issue_id"] = "issue-3".into();
        let mut publishing = issue(5, Some("p-app"), "in_progress", 4);
        publishing["metadata"] = json!({
            "coflight.branch": "feature/a",
            "coflight.snapshot": json!({
                "published_at": since, "base": "a".repeat(40), "scopes": {"api:a": since},
            }).to_string(),
        });
        let mut first_plan = issue(6, Some("p-app"), "todo", 3);
        first_plan["metadata"] = planned.clone();
        let mut second_plan = issue(7, Some("p-app"), "todo", 2);
        second_plan["metadata"] = planned;
        write_json(
            root,
            "issues.json",
            &json!({"issues": [on_hold, waiting, departed, closing, sub_issue, publishing, first_plan, second_plan], "has_more": false}),
        );
        write_json(
            root,
            "timeline-issue-1.json",
            &json!([
                {"type": "comment", "id": "comment-1", "actor_type": "member", "actor_id": "kim",
                 "created_at": "2026-12-03T10:00:00Z", "updated_at": "2026-12-03T10:00:00Z",
                 "content": format!("/note {why}\n\nBody")},
                {"type": "activity", "id": "move-1", "actor_type": "member", "actor_id": "kim",
                 "actor_name": "KIM", "action": "status_changed", "created_at": "2026-12-03T10:01:30Z",
                 "details": {"from": "in_progress", "to": "blocked"}},
                {"type": "comment", "id": "notice-1", "actor_type": "member", "actor_id": "lee",
                 "created_at": "2026-12-03T10:02:00Z", "updated_at": "2026-12-03T10:02:00Z",
                 "content": format!("/note The work on APP-9 touches 1 scope this issue touches too.\n\n{}",
                     marker::block("scope-notice", "version=0 issue=issue-9 state=live"))},
                {"type": "comment", "id": "reply-1", "parent_id": "notice-1", "actor_type": "member",
                 "actor_id": "lee", "created_at": "2026-12-03T10:03:00Z", "updated_at": "2026-12-03T10:03:00Z",
                 "content": "/note This withdraws the notice that the work on APP-9 shares scopes with this issue."},
            ]),
        );

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = in_english(&work, &viewer);

        assert!(
            shown.contains("- Waiting on a person: 2. Work under way: 4. Issues not started: 4.")
                && shown.find("## Waiting on a person")
                    < shown.find("## Issues waiting for other issues")
                && !part(&shown, "Waiting on a person").contains("scopes"),
            "{shown}"
        );
        let on_hold = section(&shown, "### Issues waiting with no blocker");
        assert!(
            on_hold.contains(&format!("| [APP-1](mention://issue/issue-1) Work 1 | App | none | 2026-12-03 10:03 | {why} |"))
                && !on_hold.contains("APP-8"),
            "{shown}"
        );
        let departed = section(&shown, "### Items off the roadmap for a person to close");
        assert!(
            departed.contains("| [APP-2](mention://issue/issue-2) Work 2 | App |")
                && !departed.contains("APP-3"),
            "{shown}"
        );
        let sharing = section(&shown, "## Issues that share scopes");
        assert!(
            sharing.contains("| [APP-5](mention://issue/issue-5) Work 5 | App | [APP-6](mention://issue/issue-6) Work 6 | `api:a` |")
                && sharing.contains("| [APP-5](mention://issue/issue-5) Work 5 | App | [APP-7](mention://issue/issue-7) Work 7 | `api:a` |")
                && rows_in(sharing) == 2,
            "{shown}"
        );
        let app = section(part(&shown, "Work under way by project"), "### App\n");
        assert!(
            app.contains("Issues not started, left out of the table: 4.")
                && app.contains("| [APP-4](mention://issue/issue-4) Work 4 | [APP-3](mention://issue/issue-3) Work 3 | `in_progress` |")
                && !app.contains("`todo`")
                && rows_in(app) == 4,
            "{shown}"
        );
    }

    #[test]
    fn a_doc_asks_first_for_the_decisions_a_roadmap_leaves_people_and_for_nothing_else_of_their_items()
     {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let item = |number: u32, status: &str, metadata: serde_json::Value| {
            let mut item = issue(number, Some("p-app"), status, number);
            item["metadata"] = metadata;
            item["metadata"]["coflight.roadmap_item"] = json!(format!("item-{number}"));
            item
        };
        let picks = json!(["Lee picks a | b", "Kim names the owner"]).to_string();
        let lines = |line: &str| json!([line]).to_string();
        write_json(
            root,
            "issues.json",
            &json!({"issues": [
                item(1, "blocked", json!({"coflight.roadmap_decisions": picks})),
                item(2, "todo", json!({
                    "coflight.roadmap_decisions": lines("Lee approves the budget"),
                    "coflight.roadmap_awaits": lines("The bank opens the account"),
                })),
                item(3, "todo", json!({"coflight.roadmap_awaits": lines("The mail team's step")})),
                issue(4, Some("p-app"), "blocked", 4),
            ], "has_more": false}),
        );

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = in_english(&work, &viewer);

        assert!(shown.contains("- Waiting on a person: 3."), "{shown}");
        let asked = part(&shown, "Waiting on a person");
        assert!(
            asked.contains("\n\n### Roadmap items waiting for a decision\n")
                && asked.find("### ") == asked.find("### Roadmap items waiting for a decision")
                && asked.contains("| [APP-1](mention://issue/issue-1) Work 1 | App | Lee picks a \\| b<br>Kim names the owner |")
                && asked.contains("| [APP-2](mention://issue/issue-2) Work 2 | App | Lee approves the budget |")
                && !asked.contains("APP-3"),
            "{shown}"
        );
        let blocked = section(asked, "### Issues waiting with no blocker");
        assert!(
            blocked.contains("APP-4") && !blocked.contains("APP-1"),
            "{shown}"
        );
        let roadmap = part(&shown, "Roadmap by area");
        assert!(
            roadmap.contains("| No area | 0 | 1 | 0 | 2 (2 waiting) |")
                && roadmap.contains("| Lee approves the budget<br>The bank opens the account |"),
            "{shown}"
        );
    }

    #[test]
    fn a_doc_lists_an_issue_whose_branch_is_gone_while_it_records_that_branch() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let absent =
            |branch: &str| json!({"branch": branch, "since": "2026-12-03T09:00:00Z"}).to_string();
        let mut gone = issue(1, Some("p-app"), "in_progress", 2);
        gone["metadata"] = json!({
            "coflight.branch": "feature/gone",
            "coflight.branch_absent": absent("feature/gone"),
        });
        let mut moved_on = issue(2, Some("p-app"), "in_progress", 1);
        moved_on["metadata"] = json!({
            "coflight.branch": "feature/now",
            "coflight.branch_absent": absent("feature/before"),
        });
        write_json(
            root,
            "issues.json",
            &json!({"issues": [gone, moved_on], "has_more": false}),
        );

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = in_english(&work, &viewer);

        assert!(shown.contains("- Waiting on a person: 1."), "{shown}");
        let absent = section(&shown, "### Issues whose branch cannot be found");
        assert!(
            absent.contains("Move the issue to `done` if it landed, or to `cancelled` if it was dropped.")
                && absent.contains("`coflight work start --issue <issue key> --rebind`")
                && absent.contains("| [APP-1](mention://issue/issue-1) Work 1 | App | none | 2026-12-03 09:00 | `feature/gone` |")
                && rows_in(absent) == 1,
            "{shown}"
        );
    }

    #[test]
    fn a_doc_asks_a_person_about_an_issue_left_under_a_finished_item_before_anything_else_about_it()
    {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let under = |number: u32, status: &str, parent: &str| {
            let mut sub_issue = issue(number, Some("p-app"), status, 20 - number);
            sub_issue["parent_issue_id"] = parent.into();
            sub_issue
        };
        let item = |number: u32, project: &str, status: &str| {
            let mut item = issue(number, Some(project), status, 0);
            item["metadata"] = json!({"coflight.roadmap_item": format!("item-{number}")});
            item
        };
        for above in [
            item(10, "p-app", "cancelled"),
            item(11, "p-other", "done"),
            // Finished, but no item issue: what a person closed by hand is theirs.
            issue(12, Some("p-app"), "done", 0),
            // An item issue in a project not gathered that is not finished.
            item(13, "p-other", "in_progress"),
        ] {
            let name = format!("{}.json", above["id"].as_str().unwrap());
            write_json(root, &name, &above);
        }
        fs::write(root.join("issue-14.json"), "not JSON").unwrap();
        // Whether its work goes on at all comes before where its branch went.
        let mut gone = under(2, "in_progress", "issue-11");
        gone["metadata"] = json!({
            "coflight.branch": "feature/gone",
            "coflight.branch_absent": json!({"branch": "feature/gone", "since": "2026-12-03T09:00:00Z"}).to_string(),
        });
        write_json(
            root,
            "issues.json",
            &json!({"issues": [
                under(1, "blocked", "issue-10"),
                gone,
                under(3, "in_progress", "issue-12"),
                under(4, "in_progress", "issue-13"),
                under(5, "in_progress", "issue-14"),
                under(6, "in_progress", "issue-99"),
            ], "has_more": false}),
        );

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = in_english(&work, &viewer);

        assert!(
            shown.contains("- Waiting on a person: 2.")
                && shown.contains(
                    "- Issues whose timeline, runs or parent issue could not be read: 1."
                )
                && !shown.contains("### Issues waiting with no blocker")
                && !shown.contains("### Issues whose branch cannot be found"),
            "{shown}"
        );
        let left = section(&shown, "### Issues left under a finished roadmap item");
        assert!(
            left.contains("| [APP-1](mention://issue/issue-1) Work 1 | App | `blocked` | none | [APP-10](mention://issue/issue-10) Work 10 (`cancelled`) |")
                && left.contains("| [APP-2](mention://issue/issue-2) Work 2 | App | `in_progress` | none | [APP-11](mention://issue/issue-11) (`done`) |")
                && rows_in(left) == 2
                && !shown.contains("Work 11"),
            "{shown}"
        );
    }

    #[test]
    fn a_doc_asks_a_person_about_an_item_issue_that_ended_while_its_roadmap_plans_it() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        write_json(
            root,
            "issues.json",
            &json!({"issues": [], "has_more": false}),
        );
        let ended = |number: u32, project: &str, status: &str| {
            let mut ended = issue(number, Some(project), status, 0);
            ended["metadata"] = json!({
                "coflight.roadmap_item": format!("item-{number}"),
                "coflight.roadmap_wants": "todo",
            });
            ended
        };
        // An issue that keeps no item, and one in a project not gathered, are not asked about.
        let mut no_item = issue(4, Some("p-app"), "done", 0);
        no_item["metadata"] = json!({"coflight.roadmap_wants": "todo"});
        write_json(
            root,
            "wanted.json",
            &json!({"issues": [ended(2, "p-app", "done"), ended(3, "p-other", "done"), ended(1, "p-app", "cancelled"), no_item], "has_more": false}),
        );

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = in_english(&work, &viewer);

        let ended = section(&shown, "### Planned roadmap items whose issue ended");
        assert!(
            shown.contains("- Waiting on a person: 2.")
                && ended.contains("if work is left, reopen the issue.")
                && ended
                    .contains("| [APP-1](mention://issue/issue-1) Work 1 | App | `cancelled` |")
                && ended.find("| [APP-1](mention://issue/issue-1) Work 1 | App | `cancelled` |")
                    < ended.find("| [APP-2](mention://issue/issue-2) Work 2 | App | `done` |")
                && rows_in(ended) == 2,
            "{shown}"
        );
    }

    #[test]
    fn a_doc_shows_an_item_nobody_has_in_its_roadmap_alone_and_asks_nobody_about_it() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let item = |number: u32, status: &str| {
            let mut item = issue(number, Some("p-app"), status, 10 - number);
            item["metadata"] = json!({"coflight.roadmap_item": format!("item-{number}")});
            item
        };
        let under = |number: u32, status: &str, parent: &str| {
            let mut sub_issue = issue(number, Some("p-app"), status, 10 - number);
            sub_issue["parent_issue_id"] = parent.into();
            sub_issue
        };
        // A person's opinion and the scopes it plans show with the item, which has no other row.
        let mut resting = item(1, "in_progress");
        resting["metadata"]["coflight.planned_scopes"] =
            json!({"scopes": {"unit:y": "2026-12-03T08:00:00Z"}})
                .to_string()
                .into();
        write_json(
            root,
            "timeline-issue-1.json",
            &commented("Could we change the order?"),
        );
        let going = item(2, "in_progress");
        let going_under = under(3, "blocked", "issue-2");
        // An item that records a branch, or that somebody has, is the work itself.
        let mut branched = item(4, "in_progress");
        branched["metadata"]["coflight.branch"] = "coflight/APP-4".into();
        let mut held = item(5, "in_progress");
        held["assignee_type"] = "member".into();
        held["assignee_id"] = "lee".into();
        let mut held_waiting = item(6, "in_progress");
        held_waiting["assignee_type"] = "member".into();
        held_waiting["assignee_id"] = "lee".into();
        held_waiting["metadata"]["coflight.roadmap_awaits"] =
            json!(["A price", "A date"]).to_string().into();
        // A sub-issue not moved yet whose branch is recorded is under way all the same.
        let started = item(7, "in_progress");
        let mut started_under = under(8, "todo", "issue-7");
        started_under["metadata"] = json!({"coflight.branch": "coflight/APP-8"});
        write_json(
            root,
            "issues.json",
            &json!({"issues": [resting, going, going_under, branched, held, held_waiting, started, started_under], "has_more": false}),
        );

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = in_english(&work, &viewer);

        assert!(
            shown.contains("- Waiting on a person: 1. Work under way: 5. Roadmap items started with nobody assigned: 3. Issues not started: 0.")
                && !part(&shown, "Waiting on a person").contains("roadmap item"),
            "{shown}"
        );
        let app = section(part(&shown, "Work under way by project"), "### App\n");
        let row = |number: u32, assignee: &str, status: &str| {
            format!(
                "| [APP-{number}](mention://issue/issue-{number}) Work {number} |  | {status} | {assignee} |"
            )
        };
        assert!(
            app.contains(&row(4, "none", "`in_progress`"))
                && app.contains(&row(5, "Lee", "`in_progress`"))
                && app.contains(&row(6, "Lee", "`in_progress`<br>waiting for: A price and 1 more"))
                && app.contains("Roadmap items started with nobody assigned: 3. They are in the roadmap by area.")
                && rows_in(app) == 5,
            "{shown}"
        );
        let roadmap = part(&shown, "Roadmap by area");
        assert!(
            roadmap.contains("| No area | 4 | 1 | 1 | 0 |\n")
                && roadmap.contains(
                    "| Area | Item | Status | Waiting for | Unfinished sub-issues | Last recorded | Latest comment | Published |\n"
                )
                && roadmap.contains(
                    "| No area | [APP-1](mention://issue/issue-1) Work 1 | `in_progress`<br>no sub-issue under way |  | 0 | 2026-12-03 10:00 | Could we change the order? | planned: `unit:y` |\n"
                )
                && roadmap.contains(
                    "| No area | [APP-6](mention://issue/issue-6) Work 6 | `in_progress` | A price<br>A date | 0 | none | none |  |\n"
                )
                && roadmap.matches("no sub-issue under way").count() == 1,
            "{shown}"
        );
    }

    #[test]
    fn a_doc_sums_up_each_roadmap_by_area_before_the_work_and_lists_what_every_item_waits_for() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        let viewer = multica.signed_in_user().unwrap();
        let shown = |ordered: bool| {
            write_json(root, "issues.json", &roadmap_in_areas(ordered));
            let work = super::super::gather(&multica, Projects::All).unwrap();
            in_english(&work, &viewer)
        };

        let ordered = shown(true);
        assert_eq!(
            part(&ordered, "Roadmap by area"),
            "## Roadmap by area\n\
             \n\
             ### App\n\
             \n\
             | Area | Under way | Waiting | No sub-issue under way | Not started | Next item |\n\
             | --- | --- | --- | --- | --- | --- |\n\
             | Accounts | 2 | 0 | 1 | 2 (1 waiting) | [APP-2](mention://issue/issue-2) Work 2 |\n\
             | Billing | 0 | 2 | 0 | 1 | [APP-6](mention://issue/issue-6) Work 6 |\n\
             | No area | 0 | 0 | 0 | 1 |  |\n\
             | Work under no roadmap item | 2 | 1 |  |  |  |\n\
             \n\
             | Area | Item | Status | Waiting for | Unfinished sub-issues | Last recorded |\n\
             | --- | --- | --- | --- | --- | --- |\n\
             | Accounts | [APP-1](mention://issue/issue-1) Work 1 | `in_progress` | The security team's answer | 2 | none |\n\
             | Accounts | [APP-18](mention://issue/issue-18) Work 18 | `in_progress` |  | 0 | none |\n\
             | Accounts | [APP-16](mention://issue/issue-16) Work 16 | `in_progress`<br>no sub-issue under way |  | 0 | none |\n\
             | Accounts | [APP-3](mention://issue/issue-3) Work 3 | `backlog` | The mail team opens the domain | 0 |  |\n\
             | Billing | [APP-4](mention://issue/issue-4) Work 4 | `blocked` |  | 0 | none |\n\
             | Billing | [APP-17](mention://issue/issue-17) Work 17 | `in_progress` | The bank \\| opens the account<br>A price | 0 | none |\n",
            "{ordered}"
        );
        assert!(
            ordered.find("\n## Waiting on a person\n") < ordered.find("\n## Roadmap by area\n")
                && ordered.find("\n## Roadmap by area\n")
                    < ordered.find("\n## Work under way by project\n"),
            "{ordered}"
        );

        let unordered = shown(false);
        assert!(
            part(&unordered, "Roadmap by area").contains(
                "| Area | Under way | Waiting | No sub-issue under way | Not started |\n| --- | --- | --- | --- | --- |\n| Accounts | 2 | 0 | 1 | 2 (1 waiting) |\n"
            ) && !unordered.contains("Next item"),
            "{unordered}"
        );
    }

    #[test]
    fn a_doc_shows_no_project_only_some_of_the_workspace_can_see_and_gathers_nothing_then() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake_multica(root);
        write_json(
            root,
            "projects.json",
            &json!([
                {"id": "p-app", "title": "App", "visibility": "workspace"},
                {"id": "p-secret", "title": "Secret", "visibility": "private"},
            ]),
        );
        let zone = TimeZone::UTC;

        assert!(matches!(
            write(&multica, Projects::All, &Target::New, None, &zone),
            Err(DocError::WholeWorkspace)
        ));
        let projects =
            Projects::named(&multica, &["p-app".to_owned(), "p-secret".to_owned()]).unwrap();
        assert!(matches!(
            write(&multica, projects, &Target::New, None, &zone),
            Err(DocError::NotShared(title)) if title == "Secret"
        ));
        let calls = fs::read_to_string(root.join("calls")).unwrap();
        assert_eq!(calls, "project list\n");
    }
}
