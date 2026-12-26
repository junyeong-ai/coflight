//! The work in flight of a workspace as a Multica doc, for the people who follow the work: what
//! waits on a person to decide first, then each project's roadmap by area, then the issues under way
//! by project, all in tables, since Multica's mobile app shows a Mermaid block as code. It ends with
//! a marker the next write reads: the digest of what it says, so a gathering that found nothing new
//! writes nothing, and the proof that Coflight wrote it, so a doc a person wrote is never replaced.

use std::fmt::Write as _;

use coflight_multica::{
    Blocker, DocId, Issue, IssueRun, Multica, MulticaError, Project, RunState, User, Visibility,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::{
    Area, AreaItem, Decisions, EndedItem, Group, Grouping, ItemAbove, ItemWork, Listed, Projects,
    Recorded, RoadmapByArea, Runs, SHOWN, Tracked, WorkInFlight,
};
use crate::planned_scopes::Planned;
use crate::roadmap::{self, RoadmapLines};
use crate::snapshot::{self, Published, ScopesFrom};
use crate::{marker, sha256};

/// How many of an issue's scopes its row names.
const PUBLISHED_SCOPES: usize = 3;

/// How many characters of a comment's first line a cell shows of an issue nobody is asked about.
const COMMENT_SHOWN: usize = 100;

/// The title of a doc this writes.
const TITLE: &str = "진행 중인 작업";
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
/// that only some of them can.
pub(crate) fn write(
    multica: &Multica,
    projects: Projects,
    target: &Target,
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
    let body = body(&work, &viewer, zone);
    let digest = sha256::hex(body.as_bytes());
    let content = format!(
        "{}{body}\n{}",
        heading(&work, zone),
        marker::block(KIND, &format!("version={VERSION} digest={digest}"))
    );
    match target {
        Target::New => Ok(Written::Created(multica.create_doc(TITLE, &content)?.id)),
        Target::Existing(id) => {
            let doc = multica.doc(id)?;
            match digest_in(&doc.content) {
                None => Err(DocError::NotWritten(id.clone())),
                Some(written) if written == digest => Ok(Written::Unchanged(id.clone())),
                Some(_) => {
                    multica.update_doc(id, doc.revision, &content)?;
                    Ok(Written::Updated(id.clone()))
                }
            }
        }
    }
}

/// `work` as the Markdown a doc holds, without the marker, for `viewer`, who gathered it, with its
/// times in `zone`.
pub(crate) fn render(work: &WorkInFlight, viewer: &User, zone: &TimeZone) -> String {
    heading(work, zone) + &body(work, viewer, zone)
}

/// The title and when the work was gathered: the part of a doc that changes at every gathering.
fn heading(work: &WorkInFlight, zone: &TimeZone) -> String {
    format!("# {TITLE}\n\n- 모은 때: {}\n", local(work.at, zone))
}

/// What the doc says of the work: the counts and whose view it is, what waits on a person to
/// decide, each project's roadmap by area, the issues waiting on others, the issues naming the same
/// scopes, and the issues under way by project. The roadmap comes before the issue-by-issue tables,
/// so that a person who plans reads the shape of the work before its rows.
fn body(work: &WorkInFlight, viewer: &User, zone: &TimeZone) -> String {
    let time = |at: Timestamp| local(at, zone);
    let decisions = work.decisions();
    let mut body = String::new();
    let _ = writeln!(
        body,
        "- 사람이 정할 일 {}건. {}입니다.",
        decisions.count(),
        counts(&work.groups)
    );
    let unreadable = work.unreadable();
    if unreadable > 0 {
        let _ = writeln!(
            body,
            "- 이슈 {unreadable}건은 타임라인, 실행이나 상위 이슈를 읽지 못했습니다. 표에 \"읽을 수 없음\"으로 보입니다."
        );
    }
    let _ = writeln!(
        body,
        "- 모은 사람: {}. 이 사람이 볼 수 있는 이슈만 담습니다.",
        cell(&viewer.name)
    );
    if let Projects::Named(projects) = &work.projects {
        let titles: Vec<String> = projects
            .iter()
            .map(|project| cell(&project.title))
            .collect();
        let _ = writeln!(body, "- 프로젝트: {}", titles.join(", "));
    }
    body.push_str("- 이 문서는 모은 때의 사본입니다.\n");
    let _ = writeln!(
        body,
        "- 시각은 모두 UTC{} 기준입니다.",
        work.at.to_zoned_datetime(zone.clone()).strftime("%:z")
    );
    for_a_person(&mut body, &decisions, &time);
    by_area(&mut body, work, &time);
    table(
        &mut body,
        "## 다른 이슈를 기다리는 이슈",
        &["이슈", "프로젝트", "기다리는 이슈"],
        &work.blocked(),
        |entry| {
            let waits: Vec<String> = entry
                .fact
                .iter()
                .map(|blocker| blocker_cell(blocker, work.holds(&blocker.issue)))
                .collect();
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping),
                waits.join("<br>"),
            ]
        },
    );
    sharing(&mut body, work);
    by_project(&mut body, work, &time);
    body
}

/// How much of `groups` is work under way, started items that are only plans and so have nobody on
/// them, when there are any, and issues not started.
fn counts(groups: &[Group]) -> String {
    let sum = |count: fn(&Group) -> usize| groups.iter().map(count).sum::<usize>();
    let mut counts = format!("진행 중인 작업 {}건", sum(|group| group.work().count()));
    let plans = sum(Group::plans);
    if plans > 0 {
        let _ = write!(counts, ", 담당 없이 시작된 로드맵 항목 {plans}건");
    }
    let _ = write!(counts, ", 시작 전 이슈 {}건", sum(Group::not_started));
    counts
}

/// What waits on a person to decide, each kind in a table when there are any, under what the
/// person can do about it: first the decisions roadmaps leave people, then what is out of order
/// about pieces of work and about roadmap items.
fn for_a_person(body: &mut String, decisions: &Decisions<'_>, time: &impl Fn(Timestamp) -> String) {
    body.push_str("\n## 사람이 정할 일\n");
    if decisions.count() == 0 {
        body.push_str("\n없습니다.\n");
        return;
    }
    explained_table(
        body,
        "### 결정을 기다리는 로드맵 항목",
        "이 결정이 나와야 작업을 시작하거나 이어 갈 수 있습니다. 이슈의 설명을 읽고 결정을 댓글로 남겨 주세요. \
         로드맵이 그 결정을 반영하면 이 목록에서 빠집니다.",
        &["항목", "프로젝트", "정할 것"],
        &decisions.left_to_decide,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping),
                line_cells(&entry.fact).join("<br>"),
            ]
        },
    );
    about_work(body, decisions, time);
    about_items(body, decisions);
}

/// What waits on a person about pieces of work: their runs, waits, branches, and the finished items
/// they are left under.
fn about_work(body: &mut String, decisions: &Decisions<'_>, time: &impl Fn(Timestamp) -> String) {
    explained_table(
        body,
        "### 멈춘 실행",
        "에이전트나 스쿼드가 맡은 이슈의 마지막 실행이 실패하거나 취소된 뒤 다시 돌지 않았습니다. \
         다시 맡기거나, 담당을 바꾸거나, 이슈를 닫아 주세요.",
        &["이슈", "프로젝트", "담당", "마지막 실행"],
        &decisions.stopped,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping),
                assignee_cell(entry.tracked),
                run_cell(entry.fact, time),
            ]
        },
    );
    explained_table(
        body,
        "### 차단 이슈 없이 기다리는 이슈",
        "어느 이슈가 끝나도 풀리지 않고, 최근 댓글에 적힌 일이 되어야 작업이 이어집니다. 맡은 일이면 \
         해 주세요. 그 일이 다른 이슈라면 차단 이슈로 이어 주세요. 그 일이 끝났는데도 `blocked`로 남아 \
         있으면 상태를 옮겨 주세요.",
        &["이슈", "프로젝트", "담당", "마지막 기록", "최근 댓글"],
        &decisions.waiting,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping),
                assignee_cell(entry.tracked),
                recorded_cell(entry.tracked, time),
                comment_cell(entry.tracked, None),
            ]
        },
    );
    explained_table(
        body,
        "### branch를 찾을 수 없는 이슈",
        "이슈가 기록한 branch가 checkout에도 remote에도 없어, 작업이 어떻게 됐는지 저장소가 알려 주지 \
         못합니다. 반영됐으면 `done`, 그만뒀으면 `cancelled`로 옮겨 주세요. 다른 branch에서 이어 가면 그 \
         branch에서 `coflight work start --issue <이슈 키> --rebind`를 실행해 주세요.",
        &["이슈", "프로젝트", "담당", "찾지 못한 때", "branch"],
        &decisions.absent,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping),
                assignee_cell(entry.tracked),
                time(entry.fact.since),
                format!("`{}`", cell(&entry.fact.branch)),
            ]
        },
    );
    explained_table(
        body,
        "### 끝난 로드맵 항목 아래에 남은 이슈",
        "위 로드맵 항목은 끝났는데 이 이슈는 끝나지 않았습니다. 이 작업도 끝났으면 닫고, 이어 가면 이어 갈 \
         항목 아래로 옮겨 주세요.",
        &["이슈", "프로젝트", "상태", "담당", "끝난 항목"],
        &decisions.left_under_finished,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping),
                format!("`{}`", entry.tracked.issue.status),
                assignee_cell(entry.tracked),
                finished_item_cell(entry.fact, &entry.tracked.issue),
            ]
        },
    );
}

/// What waits on a person about roadmap items: those the roadmap left whose issues Coflight did not
/// close, and those it plans whose issues ended.
fn about_items(body: &mut String, decisions: &Decisions<'_>) {
    explained_table(
        body,
        "### 로드맵에서 빠져 사람이 닫을 항목",
        "로드맵이 더는 계획하지 않는데 Coflight가 닫지 않은 항목입니다. 로드맵이 끝냈는지 그만뒀는지 \
         말하지 않았거나, 사람이 둔 상태에 있어 옮기지 않았습니다. 끝냈으면 `done`, 그만뒀으면 \
         `cancelled`로 옮겨 주세요.",
        &["이슈", "프로젝트", "상태"],
        &decisions.departed,
        |entry| {
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping),
                format!("`{}`", entry.tracked.issue.status),
            ]
        },
    );
    explained_table(
        body,
        "### 계획에 남았는데 이슈가 끝난 로드맵 항목",
        "로드맵은 아직 이 항목을 계획하는데 이슈는 끝났습니다. 항목이 끝났으면 로드맵에서 빼고, 남은 \
         일이 있으면 이슈를 다시 열어 주세요.",
        &["항목", "프로젝트", "상태"],
        decisions.ended_items,
        |ended: &EndedItem| {
            vec![
                issue_cell(&ended.issue),
                group_cell(&ended.grouping),
                format!("`{}`", ended.issue.status),
            ]
        },
    );
}

/// The pairs of issues under way that name a scope both, as their scope notices tell them. Nobody is
/// asked to decide anything about a pair, so it is not counted among what waits on a person.
fn sharing(body: &mut String, work: &WorkInFlight) {
    explained_table(
        body,
        "## 같은 범위를 내는 이슈",
        "두 이슈의 작업이 저장소가 정한 같은 범위를 바꿉니다. 범위 알림이 두 이슈에 서로를 알립니다.",
        &["이슈", "프로젝트", "함께 내는 이슈", "범위"],
        &work.sharing(),
        |entry| {
            let (other, shared) = &entry.fact;
            vec![
                issue_cell(&entry.tracked.issue),
                group_cell(&entry.group.grouping),
                issue_cell(&other.issue),
                first_scopes(shared.iter().map(|shared| &shared.scope)),
            ]
        },
    );
}

/// The roadmap of each project that holds an item issue its roadmap plans: each area's counts and
/// its next item, with the work under no item issue after them, then each item started or waiting,
/// by area. The items not started that wait for nothing are counted, not listed: the board lists
/// them.
fn by_area(body: &mut String, work: &WorkInFlight, time: &impl Fn(Timestamp) -> String) {
    let roadmaps: Vec<(&Group, RoadmapByArea<'_>)> = work
        .groups
        .iter()
        .filter_map(|group| work.roadmap_by_area(group).map(|roadmap| (group, roadmap)))
        .collect();
    if roadmaps.is_empty() {
        return;
    }
    body.push_str("\n## 영역별 로드맵\n");
    for (group, roadmap) in &roadmaps {
        let _ = writeln!(body, "\n### {}\n", group_cell(&group.grouping));
        area_counts(body, roadmap);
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
            let headings: Vec<&str> = columns.iter().map(|column| column.heading()).collect();
            // Every one, since no other table shows an item that is only its plan.
            every_row(body, &headings, &items, |(area, item)| {
                columns
                    .iter()
                    .map(|column| column.cell(area, item, work, time))
                    .collect()
            });
        }
    }
}

/// How the items of each area of `roadmap` stand, and how much work sits under no item, for which no
/// area is known.
fn area_counts(body: &mut String, roadmap: &RoadmapByArea<'_>) {
    let mut columns = vec![
        "영역",
        "진행 중",
        "기다림",
        "진행 중인 하위 이슈 없음",
        "시작 전",
    ];
    let shows_next = roadmap.areas.iter().any(|area| area.next.is_some());
    if shows_next {
        columns.push("다음 항목");
    }
    let mut counts: Vec<Vec<String>> = roadmap
        .areas
        .iter()
        .map(|area| {
            vec![
                area_cell(area),
                area.under_way.len().to_string(),
                area.waiting.len().to_string(),
                area.resting.len().to_string(),
                not_started_cell(area),
                area.next
                    .map_or_else(String::new, |item| issue_cell(&item.issue)),
            ]
        })
        .collect();
    let outside = roadmap.outside;
    if outside.under_way + outside.waiting > 0 {
        counts.push(vec![
            "로드맵 항목 밖의 작업".to_owned(),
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

    fn heading(self) -> &'static str {
        match self {
            Self::Area => "영역",
            Self::Item => "항목",
            Self::Status => "상태",
            Self::Waits => "기다리는 것",
            Self::SubIssues => "끝나지 않은 하위 이슈",
            Self::Recorded => "마지막 기록",
            Self::Comment => "최근 댓글",
            Self::Published => "게시",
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
        time: &impl Fn(Timestamp) -> String,
    ) -> String {
        let tracked = item.tracked;
        match self {
            Self::Area => area_cell(area),
            Self::Item => issue_cell(&tracked.issue),
            Self::Status => {
                let status = format!("`{}`", tracked.issue.status);
                if tracked.under_way && work.item_work(tracked) == ItemWork::Resting {
                    format!("{status}<br>{NONE_UNDER_WAY}")
                } else {
                    status
                }
            }
            Self::Waits => waits(tracked).join("<br>"),
            Self::SubIssues => item.unfinished_sub_issues.to_string(),
            Self::Recorded => recorded_cell(tracked, time),
            Self::Comment => comment_cell(tracked, Some(COMMENT_SHOWN)),
            Self::Published => published_cell(tracked),
        }
    }
}

/// What an item under which no work is under way, and which waits for nothing, says of itself.
const NONE_UNDER_WAY: &str = "진행 중인 하위 이슈 없음";

fn filled<C: Copy>(columns: &[C], is_filled: impl Fn(C) -> bool) -> Vec<C> {
    columns
        .iter()
        .copied()
        .filter(|column| is_filled(*column))
        .collect()
}

/// A table of the work under way of each project, and a line for each project named that has none.
fn by_project(body: &mut String, work: &WorkInFlight, time: &impl Fn(Timestamp) -> String) {
    body.push_str("\n## 프로젝트별 진행 중인 작업\n");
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
        let _ = writeln!(body, "\n### {}\n", group_cell(&group.grouping));
        let under_way: Vec<&Tracked> = group.work().collect();
        if under_way.is_empty() {
            body.push_str("진행 중인 작업이 없습니다.\n");
        } else {
            work_table(body, &under_way, work, time);
        }
        let plans = group.plans();
        if plans > 0 {
            let _ = writeln!(
                body,
                "\n담당 없이 시작된 로드맵 항목 {plans}건은 영역별 로드맵에 있습니다."
            );
        }
        let not_started = group.not_started();
        if not_started > 0 {
            let _ = writeln!(
                body,
                "\n시작 전 이슈 {not_started}건은 표에 넣지 않았습니다."
            );
        }
    }
    for project in empty {
        let _ = writeln!(
            body,
            "\n### {}\n\n진행 중인 작업이 없습니다.",
            cell(&project.title)
        );
    }
}

/// A table of `issues`, work under way, with the columns any of them fills.
fn work_table(
    body: &mut String,
    issues: &[&Tracked],
    work: &WorkInFlight,
    time: &impl Fn(Timestamp) -> String,
) {
    let columns = filled(&Column::ALL, |column| {
        issues.iter().any(|tracked| column.filled_by(tracked))
    });
    let headings: Vec<&str> = columns.iter().map(|column| column.heading()).collect();
    rows(body, &headings, issues, |tracked| {
        columns
            .iter()
            .map(|column| column.cell(tracked, work, time))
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

    fn heading(self) -> &'static str {
        match self {
            Self::Issue => "이슈",
            Self::Parent => "상위 이슈",
            Self::Status => "상태",
            Self::Assignee => "담당",
            Self::Recorded => "마지막 기록",
            Self::Comment => "최근 댓글",
            Self::Run => "마지막 실행",
            Self::Published => "게시",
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

    fn cell(
        self,
        tracked: &Tracked,
        work: &WorkInFlight,
        time: &impl Fn(Timestamp) -> String,
    ) -> String {
        match self {
            Self::Issue => issue_cell(&tracked.issue),
            Self::Parent => parent_cell(tracked, work),
            Self::Status => status_cell(tracked, work),
            Self::Assignee => assignee_cell(tracked),
            Self::Recorded => recorded_cell(tracked, time),
            Self::Comment => comment_cell(tracked, Some(COMMENT_SHOWN)),
            Self::Run => runs_cell(tracked, time),
            Self::Published => published_cell(tracked),
        }
    }
}

/// `at` in `zone`, to the minute; the zone's offset is said once, at the top.
fn local(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned_datetime(zone.clone())
        .strftime("%Y-%m-%d %H:%M")
        .to_string()
}

/// The digest the marker at the end of `content` records, when it ends with one.
fn digest_in(content: &str) -> Option<&str> {
    let lines: Vec<&str> = content.trim_end().lines().collect();
    let last = marker::find(&lines, KIND).pop()?;
    (last.closed && last.opening + 3 == lines.len())
        .then(|| marker::field(last.fields, "digest"))
        .flatten()
}

/// A table of `entries` under `heading` and the paragraph `explanation`, which says what the table
/// holds or what to do about it, or nothing when there are none.
fn explained_table<E>(
    body: &mut String,
    heading: &str,
    explanation: &str,
    columns: &[&str],
    entries: &[E],
    row: impl Fn(&E) -> Vec<String>,
) {
    if entries.is_empty() {
        return;
    }
    let _ = writeln!(body, "\n{heading}\n\n{explanation}\n");
    rows(body, columns, entries, row);
}

/// A table of `entries` under `heading`, or nothing when there are none.
fn table<T>(
    body: &mut String,
    heading: &str,
    columns: &[&str],
    entries: &[Listed<'_, T>],
    row: impl Fn(&Listed<'_, T>) -> Vec<String>,
) {
    if entries.is_empty() {
        return;
    }
    let _ = writeln!(body, "\n{heading}\n");
    rows(body, columns, entries, row);
}

/// A table of `entries`, up to [`SHOWN`] rows, and how many more there are.
fn rows<T>(body: &mut String, columns: &[&str], entries: &[T], row: impl Fn(&T) -> Vec<String>) {
    every_row(body, columns, &entries[..entries.len().min(SHOWN)], row);
    if entries.len() > SHOWN {
        let _ = writeln!(body, "\n외 {}건", entries.len() - SHOWN);
    }
}

/// A table of every one of `entries`, for a summary whose rows are all read.
fn every_row<T>(
    body: &mut String,
    columns: &[&str],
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
        "[{}](mention://issue/{}) {}",
        issue.key,
        issue.id,
        cell(&issue.title)
    )
}

/// A blocker by its key, with its title only when it is one of the issues gathered: one gathered
/// from elsewhere may sit in a project that not everyone reading can see, and Multica does not
/// say whether it does.
fn blocker_cell(blocker: &Blocker, gathered: bool) -> String {
    let mut text = format!("[{}](mention://issue/{})", blocker.key, blocker.issue);
    if gathered {
        let _ = write!(text, " {}", cell(&blocker.title));
    } else {
        text.push_str(" (여기 모으지 않은 이슈)");
    }
    if blocker.by_stage {
        text.push_str(" (앞 단계)");
    }
    text
}

/// The finished item issue `item` above `issue` and the status it ended in, with its title only when
/// it is in the project of `issue`, whose issues are shown: one in another project may not be for
/// everyone reading to see.
fn finished_item_cell(item: &Issue, issue: &Issue) -> String {
    let shown = if item.project == issue.project {
        issue_cell(item)
    } else {
        format!("[{}](mention://issue/{})", item.key, item.id)
    };
    format!("{shown} (`{}`)", item.status)
}

fn area_cell(area: &Area<'_>) -> String {
    area.name.map_or_else(|| "영역 없음".to_owned(), cell)
}

/// How many items of `area` have not started, and how many of them wait on something first.
fn not_started_cell(area: &Area<'_>) -> String {
    match area.not_started_waiting.len() {
        0 => area.not_started.to_string(),
        waiting => format!("{} (기다림 {waiting})", area.not_started),
    }
}

fn group_cell(grouping: &Grouping) -> String {
    match grouping {
        Grouping::Project(project) => cell(&project.title),
        Grouping::Unlisted(id) => format!("목록에 없는 프로젝트 `{id}`"),
        Grouping::NoProject => "프로젝트 없음".to_owned(),
    }
}

fn assignee_cell(tracked: &Tracked) -> String {
    tracked
        .assignee
        .as_deref()
        .map_or_else(|| "없음".to_owned(), cell)
}

fn publishes(tracked: &Tracked) -> bool {
    !matches!(Published::of(&tracked.issue), Published::None)
        || !matches!(Planned::of(&tracked.issue), Planned::None)
}

/// What the issue published: the scopes its branch changes, as its snapshot says, and the scopes
/// it plans.
fn published_cell(tracked: &Tracked) -> String {
    let planned = match Planned::of(&tracked.issue) {
        Planned::None => String::new(),
        Planned::Unreadable(_) => "예정: 읽을 수 없음".to_owned(),
        Planned::Declared(planned) => format!("예정: {}", first_scopes(planned.scopes.keys())),
    };
    let snapshot = snapshot_text(tracked);
    match (snapshot.is_empty(), planned.is_empty()) {
        (false, false) => format!("{snapshot}<br>{planned}"),
        (true, _) => planned,
        (false, true) => snapshot,
    }
}

/// The first scopes of `scopes`, with how many more there are.
fn first_scopes<'a>(scopes: impl ExactSizeIterator<Item = &'a snapshot::Scope>) -> String {
    let more = scopes.len().saturating_sub(PUBLISHED_SCOPES);
    let shown: Vec<String> = scopes
        .take(PUBLISHED_SCOPES)
        .map(|scope| format!("`{}`", cell(scope.as_str())))
        .collect();
    if more > 0 {
        format!("{} 외 {more}", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

/// What the issue's snapshot says: its scopes, with the agent sessions that last published it.
fn snapshot_text(tracked: &Tracked) -> String {
    let snapshot = match Published::of(&tracked.issue) {
        Published::None => return String::new(),
        Published::Unreadable(_) => return "읽을 수 없음".to_owned(),
        Published::Snapshot(snapshot) => snapshot,
    };
    let mut text = if snapshot.scopes_from == ScopesFrom::NoCommand {
        "게시 중: 범위 명령 없음".to_owned()
    } else if snapshot.scopes.is_empty() {
        "게시 중".to_owned()
    } else {
        format!("게시 중: {}", first_scopes(snapshot.scopes.keys()))
    };
    if !snapshot.sessions.is_empty() {
        let _ = write!(text, "<br>세션: {}", snapshot.sessions);
    }
    text
}

/// The issue's status, and, for a roadmap item's issue that waits or rests ([`ItemWork`]), what its
/// roadmap says it waits for first, or that no sub-issue of it is under way.
fn status_cell(tracked: &Tracked, work: &WorkInFlight) -> String {
    let status = format!("`{}`", tracked.issue.status);
    if roadmap::item_key(&tracked.issue).is_none() {
        return status;
    }
    let why = match (work.item_work(tracked), &waits(tracked)[..]) {
        (ItemWork::Resting, _) => NONE_UNDER_WAY.to_owned(),
        (ItemWork::UnderWay, _) | (ItemWork::Waiting, []) => return status,
        (ItemWork::Waiting, [wait]) => format!("기다림: {wait}"),
        (ItemWork::Waiting, [first, others @ ..]) => {
            format!("기다림: {first} 외 {}건", others.len())
        }
    };
    format!("{status}<br>{why}")
}

/// What the roadmap says the item of the issue waits for, the decisions it leaves people first.
fn waits(tracked: &Tracked) -> Vec<String> {
    [
        RoadmapLines::decisions(&tracked.issue),
        RoadmapLines::awaits(&tracked.issue),
    ]
    .iter()
    .flat_map(line_cells)
    .collect()
}

/// Each of `lines` as it stands in a table cell.
fn line_cells(lines: &RoadmapLines) -> Vec<String> {
    match lines {
        RoadmapLines::Lines(lines) => lines.iter().map(|line| cell(line.trim())).collect(),
        RoadmapLines::Unreadable => vec!["읽을 수 없음".to_owned()],
    }
}

/// When the issue's timeline last recorded something, or nothing for one not started, whose timeline
/// is not read.
fn recorded_cell(tracked: &Tracked, time: &impl Fn(Timestamp) -> String) -> String {
    match &tracked.recorded {
        Recorded::NotRead => String::new(),
        Recorded::Unreadable => "읽을 수 없음".to_owned(),
        Recorded::Nothing => "없음".to_owned(),
        Recorded::At(latest) => time(latest.at),
    }
}

/// The line the issue's latest comment opens with, cut to `shown` characters when that is given.
fn comment_cell(tracked: &Tracked, shown: Option<usize>) -> String {
    match &tracked.recorded {
        Recorded::NotRead => String::new(),
        Recorded::Unreadable => "읽을 수 없음".to_owned(),
        Recorded::Nothing => "없음".to_owned(),
        Recorded::At(latest) => {
            let Some(line) = &latest.comment else {
                return "없음".to_owned();
            };
            match shown.and_then(|shown| line.char_indices().nth(shown)) {
                Some((end, _)) => cell(&format!("{}…", &line[..end])),
                None => cell(line),
            }
        }
    }
}

/// The issue's parent, with its title only when it is one of the issues gathered, as a blocker is
/// shown, or the finished item issue it is left under ([`finished_item_cell`]).
fn parent_cell(tracked: &Tracked, work: &WorkInFlight) -> String {
    match &tracked.issue.parent {
        None => String::new(),
        Some(parent) => match (&tracked.item_above, work.gathered(parent)) {
            (_, Some(gathered)) => issue_cell(&gathered.issue),
            (ItemAbove::Finished(item), None) => finished_item_cell(item, &tracked.issue),
            (ItemAbove::Unreadable, None) => "읽을 수 없음".to_owned(),
            (ItemAbove::NotFinished, None) => {
                format!("[여기 모으지 않은 이슈](mention://issue/{parent})")
            }
        },
    }
}

fn runs_cell(tracked: &Tracked, time: &impl Fn(Timestamp) -> String) -> String {
    match &tracked.runs {
        Runs::NotRead => String::new(),
        Runs::Unreadable => "읽을 수 없음".to_owned(),
        Runs::Read { running: true, .. } => "도는 중".to_owned(),
        Runs::Read {
            running: false,
            latest: None,
        } => "없음".to_owned(),
        Runs::Read {
            running: false,
            latest: Some(run),
        } => run_cell(run, time),
    }
}

fn run_cell(run: &IssueRun, time: &impl Fn(Timestamp) -> String) -> String {
    let state = match &run.state {
        RunState::InFlight(status) => format!("`{status}`"),
        RunState::Completed => "끝남".to_owned(),
        RunState::Failed => "실패".to_owned(),
        RunState::Cancelled => "취소".to_owned(),
    };
    let mut text = format!(
        "{state} ({})",
        time(run.completed_at.unwrap_or(run.created_at))
    );
    if let Some(failure) = &run.failure {
        let _ = write!(text, ": {}", cell(failure));
    }
    text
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

    /// A timeline whose one comment, posted at 10:00, opens with `line`.
    fn commented(line: &str) -> serde_json::Value {
        json!([
            {"type": "comment", "id": "comment-1", "actor_type": "member", "actor_id": "kim",
             "created_at": "2026-12-03T10:00:00Z", "updated_at": "2026-12-03T10:00:00Z",
             "content": format!("{line}\n\n본문")},
        ])
    }

    /// Answers `doc get` with what the last write left in `doc.md`, at `revision`.
    fn keep_doc(root: &Path, revision: u64) {
        let content = fs::read_to_string(root.join("doc.md")).unwrap();
        write_json(
            root,
            "doc.json",
            &json!({"id": "doc-1", "title": TITLE, "revision": revision, "content": content}),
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
            &commented("`plan/sign-in`에서 작업을 진행합니다."),
        );

        let created = write(&multica, app(&multica), &Target::New, &zone).unwrap();
        assert_eq!(created, Written::Created(DocId::from("doc-1")));
        let created_with = fs::read_to_string(root.join("create-args")).unwrap();
        assert!(
            created_with.contains("--visibility\nworkspace\n"),
            "{created_with}"
        );
        let content = fs::read_to_string(root.join("doc.md")).unwrap();
        assert!(
            content.starts_with("# 진행 중인 작업\n\n- 모은 때: 2026-")
                && content.contains("- 사람이 정할 일 0건. 진행 중인 작업 1건, 시작 전 이슈 0건입니다.\n- 모은 사람: Kim.")
                && content.contains("| 이슈 | 상태 | 담당 | 마지막 기록 | 최근 댓글 |\n")
                && content.contains("| [APP-1](mention://issue/issue-1) Sign \\| in | `in_progress` | 없음 | 2026-12-03 10:00 | `plan/sign-in`에서 작업을 진행합니다. |\n"),
            "{content}"
        );
        let marker = content.lines().rev().nth(1).unwrap();
        assert!(
            marker.starts_with("work-in-flight version=0 digest="),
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
            write(&multica, app(&multica), &doc, &zone).unwrap(),
            Written::Unchanged(DocId::from("doc-1"))
        );
        assert!(!root.join("update-args").exists());

        write_json(
            root,
            "timeline-issue-1.json",
            &commented("1차 review 단계입니다."),
        );
        assert_eq!(
            write(&multica, app(&multica), &doc, &zone).unwrap(),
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
                .contains("| 1차 review 단계입니다. |")
        );

        write_json(
            root,
            "doc.json",
            &json!({"id": "doc-1", "title": TITLE, "revision": 4, "content": "# 진행 중인 작업\n\n사람이 쓴 메모\n"}),
        );
        assert!(matches!(
            write(&multica, app(&multica), &doc, &zone),
            Err(DocError::NotWritten(id)) if id == DocId::from("doc-1")
        ));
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
        let shown = render(&work, &viewer, &TimeZone::UTC);

        assert!(
            shown.contains("| [APP-1](mention://issue/issue-1) Work 1 | App | [APP-9](mention://issue/issue-9) (여기 모으지 않은 이슈)<br>[APP-2](mention://issue/issue-2) Work 2 |")
                && !shown.contains("Secret plan")
                && shown.contains("- 이슈 1건은 타임라인, 실행이나 상위 이슈를 읽지 못했습니다.")
                && shown.contains("| 읽을 수 없음 |"),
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
        let shown = render(&work, &viewer, &TimeZone::UTC);

        assert!(
            shown.contains(
                "| 게시 중: `api:a`, `api:b`, `api:c` 외 1<br>세션: Claude Code `1a5b3c47`, Codex |\n| [APP-2]"
            )
                && shown.contains("| [APP-2](mention://issue/issue-2) Work 2 | `in_progress` | 없음 | 없음 | 없음 | 게시 중: `api:a`<br>예정: `unit:y` |\n")
                && shown.contains("| [APP-3](mention://issue/issue-3) Work 3 | `in_progress` | 없음 | 없음 | 없음 |  |\n")
                && shown.contains("| 예정: `unit:y` |\n")
                && shown.contains("| 게시 중: `api:e` |\n")
                && !shown.contains("만료"),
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
            "결제 팀의 답을 기다립니다. {}끝",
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
                 "content": format!("/note {why}\n\n본문")},
                {"type": "activity", "id": "move-1", "actor_type": "member", "actor_id": "kim",
                 "actor_name": "KIM", "action": "status_changed", "created_at": "2026-12-03T10:01:30Z",
                 "details": {"from": "in_progress", "to": "blocked"}},
                {"type": "comment", "id": "notice-1", "actor_type": "member", "actor_id": "lee",
                 "created_at": "2026-12-03T10:02:00Z", "updated_at": "2026-12-03T10:02:00Z",
                 "content": format!("/note APP-9의 작업이 이 이슈와 같은 범위 1개를 냅니다.\n\n{}",
                     marker::block("scope-notice", "version=0 issue=issue-9 state=live"))},
                {"type": "comment", "id": "reply-1", "parent_id": "notice-1", "actor_type": "member",
                 "actor_id": "lee", "created_at": "2026-12-03T10:03:00Z", "updated_at": "2026-12-03T10:03:00Z",
                 "content": "/note APP-9의 작업과 같은 범위를 낸다는 알림을 거둡니다."},
            ]),
        );

        let work = super::super::gather(&multica, app(&multica)).unwrap();
        let viewer = multica.signed_in_user().unwrap();
        let shown = render(&work, &viewer, &TimeZone::UTC);

        assert!(
            shown.contains("- 사람이 정할 일 2건. 진행 중인 작업 4건, 시작 전 이슈 4건입니다.")
                && shown.find("## 사람이 정할 일") < shown.find("## 다른 이슈를 기다리는 이슈")
                && !part(&shown, "사람이 정할 일").contains("같은 범위"),
            "{shown}"
        );
        let on_hold = section(&shown, "### 차단 이슈 없이 기다리는 이슈");
        assert!(
            on_hold.contains(&format!("| [APP-1](mention://issue/issue-1) Work 1 | App | 없음 | 2026-12-03 10:03 | {why} |"))
                && !on_hold.contains("APP-8"),
            "{shown}"
        );
        let departed = section(&shown, "### 로드맵에서 빠져 사람이 닫을 항목");
        assert!(
            departed.contains("| [APP-2](mention://issue/issue-2) Work 2 | App |")
                && !departed.contains("APP-3"),
            "{shown}"
        );
        let sharing = section(&shown, "## 같은 범위를 내는 이슈");
        assert!(
            sharing.contains("| [APP-5](mention://issue/issue-5) Work 5 | App | [APP-6](mention://issue/issue-6) Work 6 | `api:a` |")
                && sharing.contains("| [APP-5](mention://issue/issue-5) Work 5 | App | [APP-7](mention://issue/issue-7) Work 7 | `api:a` |")
                && rows_in(sharing) == 2,
            "{shown}"
        );
        let app = section(part(&shown, "프로젝트별 진행 중인 작업"), "### App\n");
        assert!(
            app.contains("시작 전 이슈 4건은 표에 넣지 않았습니다.")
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
        let shown = render(&work, &viewer, &TimeZone::UTC);

        assert!(shown.contains("- 사람이 정할 일 3건."), "{shown}");
        let asked = part(&shown, "사람이 정할 일");
        assert!(
            asked.contains("\n\n### 결정을 기다리는 로드맵 항목\n")
                && asked.find("### ") == asked.find("### 결정을")
                && asked.contains("| [APP-1](mention://issue/issue-1) Work 1 | App | Lee picks a \\| b<br>Kim names the owner |")
                && asked.contains("| [APP-2](mention://issue/issue-2) Work 2 | App | Lee approves the budget |")
                && !asked.contains("APP-3"),
            "{shown}"
        );
        let blocked = section(asked, "### 차단 이슈 없이 기다리는 이슈");
        assert!(
            blocked.contains("APP-4") && !blocked.contains("APP-1"),
            "{shown}"
        );
        let roadmap = part(&shown, "영역별 로드맵");
        assert!(
            roadmap.contains("| 영역 없음 | 0 | 1 | 0 | 2 (기다림 2) |")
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
        let shown = render(&work, &viewer, &TimeZone::UTC);

        assert!(shown.contains("- 사람이 정할 일 1건."), "{shown}");
        let absent = section(&shown, "### branch를 찾을 수 없는 이슈");
        assert!(
            absent.contains("반영됐으면 `done`, 그만뒀으면 `cancelled`로 옮겨 주세요.")
                && absent.contains("`coflight work start --issue <이슈 키> --rebind`")
                && absent.contains("| [APP-1](mention://issue/issue-1) Work 1 | App | 없음 | 2026-12-03 09:00 | `feature/gone` |")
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
        let shown = render(&work, &viewer, &TimeZone::UTC);

        assert!(
            shown.contains("- 사람이 정할 일 2건.")
                && shown.contains("- 이슈 1건은 타임라인, 실행이나 상위 이슈를 읽지 못했습니다.")
                && !shown.contains("### 차단 이슈 없이 기다리는 이슈")
                && !shown.contains("### branch를 찾을 수 없는 이슈"),
            "{shown}"
        );
        let left = section(&shown, "### 끝난 로드맵 항목 아래에 남은 이슈");
        assert!(
            left.contains("| [APP-1](mention://issue/issue-1) Work 1 | App | `blocked` | 없음 | [APP-10](mention://issue/issue-10) Work 10 (`cancelled`) |")
                && left.contains("| [APP-2](mention://issue/issue-2) Work 2 | App | `in_progress` | 없음 | [APP-11](mention://issue/issue-11) (`done`) |")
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
        let shown = render(&work, &viewer, &TimeZone::UTC);

        let ended = section(&shown, "### 계획에 남았는데 이슈가 끝난 로드맵 항목");
        assert!(
            shown.contains("- 사람이 정할 일 2건.")
                && ended.contains("남은 일이 있으면 이슈를 다시 열어 주세요.")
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
            &commented("순서를 바꾸면 좋겠습니다."),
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
        let shown = render(&work, &viewer, &TimeZone::UTC);

        assert!(
            shown.contains("- 사람이 정할 일 1건. 진행 중인 작업 5건, 담당 없이 시작된 로드맵 항목 3건, 시작 전 이슈 0건입니다.")
                && !part(&shown, "사람이 정할 일").contains("로드맵 항목"),
            "{shown}"
        );
        let app = section(part(&shown, "프로젝트별 진행 중인 작업"), "### App\n");
        let row = |number: u32, assignee: &str, status: &str| {
            format!(
                "| [APP-{number}](mention://issue/issue-{number}) Work {number} |  | {status} | {assignee} |"
            )
        };
        assert!(
            app.contains(&row(4, "없음", "`in_progress`"))
                && app.contains(&row(5, "Lee", "`in_progress`"))
                && app.contains(&row(6, "Lee", "`in_progress`<br>기다림: A price 외 1건"))
                && app.contains("담당 없이 시작된 로드맵 항목 3건은 영역별 로드맵에 있습니다.")
                && rows_in(app) == 5,
            "{shown}"
        );
        let roadmap = part(&shown, "영역별 로드맵");
        assert!(
            roadmap.contains("| 영역 없음 | 4 | 1 | 1 | 0 |\n")
                && roadmap.contains(
                    "| 영역 | 항목 | 상태 | 기다리는 것 | 끝나지 않은 하위 이슈 | 마지막 기록 | 최근 댓글 | 게시 |\n"
                )
                && roadmap.contains(
                    "| 영역 없음 | [APP-1](mention://issue/issue-1) Work 1 | `in_progress`<br>진행 중인 하위 이슈 없음 |  | 0 | 2026-12-03 10:00 | 순서를 바꾸면 좋겠습니다. | 예정: `unit:y` |\n"
                )
                && roadmap.contains(
                    "| 영역 없음 | [APP-6](mention://issue/issue-6) Work 6 | `in_progress` | A price<br>A date | 0 | 없음 | 없음 |  |\n"
                )
                && roadmap.matches("진행 중인 하위 이슈 없음").count() == 2,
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
            render(&work, &viewer, &TimeZone::UTC)
        };

        let ordered = shown(true);
        assert_eq!(
            part(&ordered, "영역별 로드맵"),
            "## 영역별 로드맵\n\
             \n\
             ### App\n\
             \n\
             | 영역 | 진행 중 | 기다림 | 진행 중인 하위 이슈 없음 | 시작 전 | 다음 항목 |\n\
             | --- | --- | --- | --- | --- | --- |\n\
             | Accounts | 2 | 0 | 1 | 2 (기다림 1) | [APP-2](mention://issue/issue-2) Work 2 |\n\
             | Billing | 0 | 2 | 0 | 1 | [APP-6](mention://issue/issue-6) Work 6 |\n\
             | 영역 없음 | 0 | 0 | 0 | 1 |  |\n\
             | 로드맵 항목 밖의 작업 | 2 | 1 |  |  |  |\n\
             \n\
             | 영역 | 항목 | 상태 | 기다리는 것 | 끝나지 않은 하위 이슈 | 마지막 기록 |\n\
             | --- | --- | --- | --- | --- | --- |\n\
             | Accounts | [APP-1](mention://issue/issue-1) Work 1 | `in_progress` | The security team's answer | 2 | 없음 |\n\
             | Accounts | [APP-18](mention://issue/issue-18) Work 18 | `in_progress` |  | 0 | 없음 |\n\
             | Accounts | [APP-16](mention://issue/issue-16) Work 16 | `in_progress`<br>진행 중인 하위 이슈 없음 |  | 0 | 없음 |\n\
             | Accounts | [APP-3](mention://issue/issue-3) Work 3 | `backlog` | The mail team opens the domain | 0 |  |\n\
             | Billing | [APP-4](mention://issue/issue-4) Work 4 | `blocked` |  | 0 | 없음 |\n\
             | Billing | [APP-17](mention://issue/issue-17) Work 17 | `in_progress` | The bank \\| opens the account<br>A price | 0 | 없음 |\n",
            "{ordered}"
        );
        assert!(
            ordered.find("\n## 사람이 정할 일\n") < ordered.find("\n## 영역별 로드맵\n")
                && ordered.find("\n## 영역별 로드맵\n")
                    < ordered.find("\n## 프로젝트별 진행 중인 작업\n"),
            "{ordered}"
        );

        let unordered = shown(false);
        assert!(
            part(&unordered, "영역별 로드맵").contains(
                "| 영역 | 진행 중 | 기다림 | 진행 중인 하위 이슈 없음 | 시작 전 |\n| --- | --- | --- | --- | --- |\n| Accounts | 2 | 0 | 1 | 2 (기다림 1) |\n"
            ) && !unordered.contains("다음 항목"),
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
            write(&multica, Projects::All, &Target::New, &zone),
            Err(DocError::WholeWorkspace)
        ));
        let projects =
            Projects::named(&multica, &["p-app".to_owned(), "p-secret".to_owned()]).unwrap();
        assert!(matches!(
            write(&multica, projects, &Target::New, &zone),
            Err(DocError::NotShared(title)) if title == "Secret"
        ));
        let calls = fs::read_to_string(root.join("calls")).unwrap();
        assert_eq!(calls, "project list\n");
    }
}
