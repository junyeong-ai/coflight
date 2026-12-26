//! New comments: what a checkout has not yet read of its issue's conversation, the answers to the
//! questions the issue asked on other issues included. `coflight new-comments` and its hook show
//! them and mark them read, so every session and hook of one checkout reads each comment once,
//! whenever it was opened. A checkout keeps, for each issue, where it has read up to in its
//! git common directory, which its worktrees share; nothing is written to Multica, whose inbox read
//! state belongs to the person.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::{self, Write as _};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use coflight_multica::{
    Actor, Comment, CommentId, Issue, IssueId, IssueKey, Multica, MulticaError, RepositoryIdentity,
    StatusCatalog, TimelineEntry,
};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::git::{Git, GitError};
use crate::issue_branch::{self, BranchError};
use crate::marker;
use crate::note;
use crate::question::{self, Question};
use crate::roadmap;
use crate::work;

pub(crate) mod hook;

/// Where a checkout has read an issue's conversation up to: the issue's own comments by when the
/// latest read was written, and each thread its questions started by how far it was read. The
/// threads are read after the issue, so a reply there can be later than a comment written on the
/// issue in between, which a time shared by both would pass over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ReadPosition {
    /// When the latest of the issue's own comments read was written, to the second, as Multica
    /// gives it.
    at: Timestamp,
    /// From when `ids` holds every one of the issue's own comments read, at most [`LATE`] before
    /// `at`. Without it, `ids` holds those written in `at`'s second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<Timestamp>,
    /// The issue's own comments read that were written from `from` on, which a read from there
    /// gives again.
    ids: BTreeSet<String>,
    /// The questions the issue asked on other issues, whose threads are read with it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    questions: BTreeSet<Question>,
    /// How far the thread of each question was read, by the question's comment. A question without
    /// one counts the replies written before `at` as read.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    threads: BTreeMap<String, Thread>,
    /// The revision of the issue and of each issue its questions were asked on, by issue id, as the
    /// listing taken before the read that reached this position said it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    revisions: BTreeMap<String, u64>,
}

/// How long before the latest comment read a read looks again. Multica dates a comment from when
/// its write began, and a write that began earlier can commit after a later one and after a read
/// of that one, so a comment can turn up dated before what was read. Multica bounds no write's
/// time, but a write ends with its request, which the `multica` CLI gives up on after 30 seconds; a
/// comment whose write outlasts this is still passed over.
const LATE: SignedDuration = SignedDuration::from_mins(10);

/// How far a checkout has read the thread one of its issue's questions started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Thread {
    /// Not read yet: the replies written before this time count as read. It is where the issue's
    /// own comments were read up to before the position first moved past them knowing the question,
    /// since the comments read then say nothing of the thread.
    Before(Timestamp),
    /// The replies read in it.
    Read(BTreeSet<String>),
}

impl ReadPosition {
    /// Before any comment.
    const START: Self = Self {
        at: Timestamp::UNIX_EPOCH,
        from: None,
        ids: BTreeSet::new(),
        questions: BTreeSet::new(),
        threads: BTreeMap::new(),
        revisions: BTreeMap::new(),
    };

    /// From when a read from this position asks for the issue's own comments.
    fn since(&self) -> Timestamp {
        self.from.unwrap_or(self.at)
    }

    /// Whether `comment`, one of the issue's own, was not read.
    fn precedes(&self, comment: &Comment) -> bool {
        comment.created_at > self.at
            || comment.created_at >= self.since() && !self.ids.contains(comment.id.as_ref())
    }

    /// Whether `reply`, in the thread of the question `asked`, was not read.
    fn precedes_reply(&self, asked: &Question, reply: &Comment) -> bool {
        match self.threads.get(&asked.comment) {
            Some(Thread::Read(read)) => !read.contains(reply.id.as_ref()),
            Some(Thread::Before(at)) => reply.created_at >= *at,
            None => reply.created_at >= self.at,
        }
    }

    /// The position after this one and every comment of `read`, the issue's own, knowing the
    /// questions those of them record. `listed` is every one of the issue's own comments from
    /// [`ReadPosition::since`] on, as the read that found `read` gave them, or `None` when that
    /// read did not ask for them and `read` is empty. A thread not read yet keeps counting as read
    /// only the replies before this position.
    fn past<'a>(
        mut self,
        read: impl IntoIterator<Item = &'a Comment>,
        listed: Option<&[Comment]>,
    ) -> Self {
        let before = self.at;
        let since = self.since();
        let mut read_now = BTreeSet::new();
        for comment in read {
            self.questions.extend(Question::recorded_in(comment));
            self.at = self.at.max(comment.created_at);
            read_now.insert(comment.id.as_ref());
        }
        if let Some(listed) = listed {
            let from = since.max(self.at - LATE);
            self.ids = listed
                .iter()
                .filter(|comment| comment.created_at >= from)
                .map(|comment| comment.id.as_ref())
                .filter(|id| read_now.contains(id) || self.ids.contains(*id))
                .map(str::to_owned)
                .collect();
            self.from = Some(from);
        }
        for asked in &self.questions {
            self.threads
                .entry(asked.comment.clone())
                .or_insert(Thread::Before(before));
        }
        self
    }
}

/// A new comment, and the question it answers when it is a reply in the thread of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heard {
    pub(crate) comment: Comment,
    pub(crate) answering: Option<Question>,
    /// The issue of the roadmap item the issue's work goes under, when it was written there.
    pub(crate) on_item: Option<IssueKey>,
}

/// Why the new comments could not be read or marked read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error(transparent)]
    Branch(#[from] BranchError),
    #[error("cannot keep where this checkout has read {issue} up to, in {path}: {cause}")]
    Kept {
        issue: IssueId,
        path: PathBuf,
        cause: io::Error,
    },
    #[error(
        "another read of {issue}'s new comments in this checkout was still under way at the deadline"
    )]
    Busy { issue: IssueId },
}

/// What a listing of the unfinished issues that record the repository, read just now, says of
/// them, or nothing when no listing was read.
///
/// It says each issue's revision, by which a read passes over an issue nothing was written on since
/// the read before it. Multica raises an issue's revision with every comment written on it, however
/// late the write commits, so an issue whose revision is still what the listing before that read
/// said holds no comment that read did not see. Its activity would not do: Multica keeps the later
/// of the two times when a write that began earlier commits after a later one. An issue the
/// listing does not hold is passed over by the revision it was read with itself, and one a
/// question was asked on is read.
///
/// It also holds the issues of roadmap items, among which a sub-issue's read finds its parent's: an
/// item issue records the repository while it is unfinished.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    revisions: HashMap<String, u64>,
    /// The item issues it holds, by id, or `None` when no listing was read.
    items: Option<HashMap<String, Issue>>,
}

impl Listing {
    /// What `issues`, as just listed, say.
    pub(crate) fn of<'a>(issues: impl IntoIterator<Item = &'a Issue> + Clone) -> Self {
        Self {
            revisions: issues
                .clone()
                .into_iter()
                .filter_map(|issue| Some((issue.id.to_string(), issue.revision?)))
                .collect(),
            items: Some(
                issues
                    .into_iter()
                    .filter(|issue| roadmap::item_key(issue).is_some())
                    .map(|issue| (issue.id.to_string(), issue.clone()))
                    .collect(),
            ),
        }
    }

    /// Whether `issue` is at the revision `seen` holds it at, by this listing, or else by `known`,
    /// its revision as it was read by itself.
    fn quiet(&self, issue: &str, known: Option<u64>, seen: &BTreeMap<String, u64>) -> bool {
        self.revisions
            .get(issue)
            .copied()
            .or(known)
            .is_some_and(|revision| seen.get(issue) == Some(&revision))
    }

    /// Records in `seen` what this listing, or else `known`, says of `issue`, which is read after it.
    fn note(&self, issue: &str, known: Option<u64>, seen: &mut BTreeMap<String, u64>) {
        if let Some(revision) = self.revisions.get(issue).copied().or(known) {
            seen.insert(issue.to_owned(), revision);
        }
    }

    /// The issue of the roadmap item `issue`'s work goes under, if its parent is one: found in the
    /// listing, or read when no listing was. The listing holds unfinished issues alone, so a parent
    /// it lacks that the checkout `git` has read before is read too, as one people ended while its
    /// work goes on; a parent never read costs no read.
    fn item(
        &self,
        git: &Git,
        multica: &Multica,
        issue: &Issue,
    ) -> Result<Option<Issue>, ReadError> {
        let Some(parent) = &issue.parent else {
            return Ok(None);
        };
        if let Some(items) = &self.items {
            if let Some(item) = items.get(parent.as_ref()) {
                return Ok(Some(item.clone()));
            }
            if !Held::keeps(git, parent)? {
                return Ok(None);
            }
        }
        Ok(Some(multica.issue(parent.as_ref())?)
            .filter(|parent| roadmap::item_key(parent).is_some()))
    }
}

/// Whether `comment` reports the issue's work, as a work verb's comment does, rather than saying
/// something to the people and sessions following it.
pub(crate) fn reports_work(comment: &Comment) -> bool {
    marker::last(&comment.content, work::KIND).is_some()
}

/// As [`read_new`], reading the roadmap item's issue only when `items_read` does not hold it yet,
/// then holding it. The worktrees of a clone share an item issue's read position, so one pass over
/// them reads its comments once, under the first worktree whose issue goes under it, rather than
/// once for each, waiting on its own hold of that position.
fn read_new_once(
    git: &Git,
    multica: &Multica,
    issue: &Issue,
    listing: &Listing,
    items_read: &mut BTreeSet<IssueId>,
) -> Result<Unread, ReadError> {
    let mut read = vec![read_one(git, multica, issue, listing, None)?];
    if let Some(item) = listing.item(git, multica, issue)?
        && items_read.insert(item.id.clone())
    {
        read.push(read_one(git, multica, &item, listing, Some(&item.key))?);
    }
    let mut heard: Vec<Heard> = read
        .iter_mut()
        .flat_map(|(heard, _)| std::mem::take(heard))
        .collect();
    name_members(multica, &mut heard);
    heard.sort_by(|left, right| {
        (left.comment.created_at, &left.comment.id)
            .cmp(&(right.comment.created_at, &right.comment.id))
    });
    Ok(Unread {
        heard: heard
            .into_iter()
            .filter(|heard| shown(&heard.comment))
            .collect(),
        readings: read.into_iter().map(|(_, reading)| reading).collect(),
    })
}

/// What [`read_new`] reads of `issue` alone, written on the item issue `on_item` names when it is
/// one, and what the read found, its read position held.
fn read_one(
    git: &Git,
    multica: &Multica,
    issue: &Issue,
    listing: &Listing,
    on_item: Option<&IssueKey>,
) -> Result<(Vec<Heard>, Reading), ReadError> {
    let held = Held::hold(git, &issue.id, multica.deadline())?;
    let position = match held.read()? {
        Some(position) => position,
        None => start(&multica.timeline(&issue.id)?),
    };
    // Every issue read here was read from Multica just now, so its own revision serves where the
    // listing lacks it.
    let known = issue.revision;
    let listed = if listing.quiet(issue.id.as_ref(), known, &position.revisions) {
        None
    } else {
        Some(multica.comments_since(&issue.id, position.since())?)
    };
    let here: Vec<Comment> = listed
        .iter()
        .flatten()
        .filter(|comment| position.precedes(comment))
        .cloned()
        .collect();
    let mut noted = BTreeMap::new();
    listing.note(issue.id.as_ref(), known, &mut noted);
    let mut heard: Vec<Heard> = here
        .iter()
        .map(|comment| Heard {
            comment: comment.clone(),
            answering: None,
            on_item: on_item.cloned(),
        })
        .collect();
    let mut threads = Vec::new();
    for asked in position.clone().past(&here, None).questions {
        if listing.quiet(&asked.issue, None, &position.revisions) {
            continue;
        }
        listing.note(&asked.issue, None, &mut noted);
        match multica.thread(&asked.issue_id(), &asked.comment_id())? {
            Some(thread) => {
                let replies: Vec<Comment> = thread
                    .into_iter()
                    .filter(|reply| reply.id.as_ref() != asked.comment)
                    .collect();
                heard.extend(
                    replies
                        .iter()
                        .filter(|reply| position.precedes_reply(&asked, reply))
                        .map(|reply| Heard {
                            comment: reply.clone(),
                            answering: Some(asked.clone()),
                            on_item: on_item.cloned(),
                        }),
                );
                threads.push((asked, Some(replies)));
            }
            None => threads.push((asked, None)),
        }
    }
    let reading = Reading {
        issue: issue.id.clone(),
        held,
        from: position,
        listed,
        here,
        threads,
        noted,
    };
    Ok((heard, reading))
}

/// Where a comment comes in the order new comments are shown: by when it was written, then by its
/// id.
fn order(comment: &Comment) -> (Timestamp, &CommentId) {
    (comment.created_at, &comment.id)
}

/// What one read of one issue found, its read position held against the checkout's other readers of
/// the issue until the position it reaches is written or the read is dropped.
#[derive(Debug)]
struct Reading {
    issue: IssueId,
    held: Held,
    /// The position the read started from.
    from: ReadPosition,
    /// Every one of the issue's own comments from where the read started, or `None` when it did not
    /// ask for them.
    listed: Option<Vec<Comment>>,
    /// The issue's own comments not read before, shown or not.
    here: Vec<Comment>,
    /// The thread of each question known once `here` was read that was not quiet: its replies, or
    /// `None` when the question was deleted.
    threads: Vec<(Question, Option<Vec<Comment>>)>,
    /// The revision the listing gives of the issue and of the issues the threads are on.
    noted: BTreeMap<String, u64>,
}

impl Reading {
    /// The position past every comment read, when `through` is `None` or no comment read comes
    /// after it, or else past only those up to `through` in the order comments are shown. The
    /// rest, and every issue's revision, are left for the next read.
    fn reached(&self, through: Option<(Timestamp, &CommentId)>) -> ReadPosition {
        let after = |comment: &Comment| through.is_some_and(|through| order(comment) > through);
        let left = self.here.iter().any(after)
            || self.threads.iter().any(|(asked, thread)| {
                thread
                    .iter()
                    .flatten()
                    .any(|reply| after(reply) && self.from.precedes_reply(asked, reply))
            });
        let mut next = if left {
            let mut next = self.from.clone().past(
                self.here.iter().filter(|comment| !after(comment)),
                self.listed.as_deref(),
            );
            // The threads of the questions the rest records were read too.
            next.questions
                .extend(self.here.iter().filter_map(Question::recorded_in));
            for asked in &next.questions {
                next.threads
                    .entry(asked.comment.clone())
                    .or_insert(Thread::Before(self.from.at));
            }
            next
        } else {
            let mut next = self.from.clone().past(&self.here, self.listed.as_deref());
            next.revisions.extend(self.noted.clone());
            next
        };
        for (asked, thread) in &self.threads {
            match thread {
                Some(replies) => {
                    let read = replies
                        .iter()
                        .filter(|reply| !after(reply) || !self.from.precedes_reply(asked, reply))
                        .map(|reply| reply.id.to_string());
                    next.threads
                        .insert(asked.comment.clone(), Thread::Read(read.collect()));
                }
                None => {
                    next.questions.remove(asked);
                }
            }
        }
        next.threads
            .retain(|comment, _| next.questions.iter().any(|asked| asked.comment == *comment));
        next.revisions.retain(|id, _| {
            id == self.issue.as_ref() || next.questions.iter().any(|asked| asked.issue == *id)
        });
        next
    }
}

/// New comments read and not yet marked read, with the reads that found them, whose positions are
/// held against the checkout's other readers of those issues until they are marked read or dropped
/// unread.
#[derive(Debug)]
pub(crate) struct Unread {
    heard: Vec<Heard>,
    readings: Vec<Reading>,
}

impl Unread {
    /// The comments, which stay unread for the next read until marked read.
    pub(crate) fn heard(&self) -> &[Heard] {
        &self.heard
    }

    /// Leaves out of [`Unread::heard`] the comments `delivered` says reach the session another way.
    /// Marking the comments read passes over them as over the rest.
    pub(crate) fn leave_out(&mut self, delivered: impl Fn(&Heard) -> bool) {
        self.heard.retain(|heard| !delivered(heard));
    }

    /// Marks the comments read, giving them.
    pub(crate) fn mark_read(self) -> Result<Vec<Heard>, ReadError> {
        for reading in &self.readings {
            reading.held.write(&reading.reached(None))?;
        }
        Ok(self.heard)
    }

    /// Marks read the oldest `shown` of the comments, those [`Unread::heard`] gives first, and what
    /// the read passed over before them; the rest stay unread for the next read. Given all of them,
    /// it marks what [`Unread::mark_read`] does; given none of several, nothing.
    pub(crate) fn mark_read_oldest(self, shown: usize) -> Result<(), ReadError> {
        let through = if shown >= self.heard.len() {
            None
        } else if let Some(last) = shown.checked_sub(1).and_then(|last| self.heard.get(last)) {
            Some(order(&last.comment))
        } else {
            return Ok(());
        };
        for reading in &self.readings {
            reading.held.write(&reading.reached(through))?;
        }
        Ok(())
    }
}

/// The issue a worktree's branch records, with its new comments.
#[derive(Debug)]
pub(crate) struct IssueComments {
    key: IssueKey,
    unread: Unread,
}

/// What reading worktrees found in each, in the order git lists them: the issue its branch records
/// with its new comments, `None` for a worktree on no issue, or why it could not be read.
#[derive(Debug)]
pub(crate) struct WorktreeComments(Vec<(PathBuf, Result<Option<IssueComments>, ReadError>)>);

impl WorktreeComments {
    /// Marks read every comment read, which should be shown first, and says which worktrees could
    /// not be read or marked read.
    pub(crate) fn mark_read(self) -> Result<(), String> {
        let mut failed = String::new();
        for (root, read) in self.0 {
            let marked = read.and_then(|read| match read {
                Some(IssueComments { unread, .. }) => unread.mark_read().map(drop),
                None => Ok(()),
            });
            if let Err(error) = marked {
                let gap = if failed.is_empty() { "" } else { "\n" };
                let _ = writeln!(
                    failed,
                    "{gap}The new comments of the issue {} is on could not be read: {error}",
                    root.display()
                );
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(failed)
        }
    }
}

/// As `coflight new-comments` prints it: each issue's new comments under a line naming it, or
/// nothing when there is nothing new.
impl fmt::Display for WorktreeComments {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = String::new();
        for (_, read) in &self.0 {
            if let Ok(Some(IssueComments { key, unread })) = read
                && !unread.heard().is_empty()
            {
                let gap = if text.is_empty() { "" } else { "\n" };
                let _ = writeln!(
                    text,
                    "{gap}New comments on {key} that this checkout has not read, oldest first:"
                );
                describe_heard(&mut text, unread.heard());
            }
        }
        f.write_str(&text)
    }
}

/// The new comments of the issue each worktree's branch records: the worktree of `git` alone, as
/// [`of_checkout`] reads it, or every worktree of its clone when `every` is set, read with what one
/// listing of the unfinished issues that record the repository says of their activity. A worktree
/// on no branch, or on one no issue records, holds none. A worktree that cannot be read does not
/// keep the others from it.
pub(crate) fn of_worktrees(
    git: &Git,
    multica: &Multica,
    every: bool,
) -> Result<WorktreeComments, ReadError> {
    if !every {
        return Ok(WorktreeComments(vec![(
            git.root().to_path_buf(),
            of_checkout(git, multica),
        )]));
    }
    let recorded = Recorded::read(git, multica)?;
    let mut items_read = BTreeSet::new();
    Ok(WorktreeComments(
        git.worktrees()?
            .into_iter()
            .filter(|root| root.is_dir())
            .map(|root| {
                let read = Git::discover(&root)
                    .map_err(ReadError::from)
                    .and_then(|worktree| {
                        recorded.issue_comments(multica, &worktree, &mut items_read)
                    });
                (root, read)
            })
            .collect(),
    ))
}

/// The new comments of the issue the branch of the checkout `git` records, or `None` when it is on
/// no branch or on one no issue records. The issue is found by the branch alone and read with no
/// listing, so the read costs the same however many unfinished issues record the repository.
pub(crate) fn of_checkout(
    git: &Git,
    multica: &Multica,
) -> Result<Option<IssueComments>, ReadError> {
    issue_branch::of_checkout(git, multica)?
        .map(|issue| of_issue(git, multica, issue))
        .transpose()
}

/// The new comments of `issue`, whose work the checkout `git` is on, read with no listing.
fn of_issue(git: &Git, multica: &Multica, issue: Issue) -> Result<IssueComments, ReadError> {
    let unread = read_new_once(
        git,
        multica,
        &issue,
        &Listing::default(),
        &mut BTreeSet::new(),
    )?;
    Ok(IssueComments {
        key: issue.key,
        unread,
    })
}

/// What one listing of the unfinished issues that record a clone's repository says, which the
/// reads of its worktrees share when every worktree is read.
struct Recorded {
    repository: RepositoryIdentity,
    catalog: StatusCatalog,
    recording: Vec<Issue>,
    listing: Listing,
}

impl Recorded {
    fn read(git: &Git, multica: &Multica) -> Result<Self, ReadError> {
        let repository = git.repository()?;
        let catalog = multica.status_catalog()?;
        let recording = issue_branch::recording(multica, &repository, &catalog.unfinished())?;
        let listing = Listing::of(&recording);
        Ok(Self {
            repository,
            catalog,
            recording,
            listing,
        })
    }

    /// The issue the branch of `worktree` records, with its new comments, or `None` when it is on
    /// no branch or on one no issue records.
    fn issue_comments(
        &self,
        multica: &Multica,
        worktree: &Git,
        items_read: &mut BTreeSet<IssueId>,
    ) -> Result<Option<IssueComments>, ReadError> {
        let Some(branch) = worktree.current_branch()? else {
            return Ok(None);
        };
        let Some(issue) = issue_branch::issue_on_listed(
            multica,
            &self.catalog,
            &self.recording,
            &branch,
            &self.repository,
        )?
        .issue() else {
            return Ok(None);
        };
        let unread = read_new_once(worktree, multica, &issue, &self.listing, items_read)?;
        Ok(Some(IssueComments {
            key: issue.key,
            unread,
        }))
    }
}

/// `comment` as a line naming it, its author, when it was written, the roadmap item's issue it was
/// written on when `on_item` names one, and what it replies to or the question it answers, followed
/// by its content indented.
pub(crate) fn describe_comment(
    text: &mut String,
    comment: &Comment,
    answering: Option<&Question>,
    on_item: Option<&IssueKey>,
) {
    let author = match &comment.author {
        Actor::Member {
            name: Some(name), ..
        } => name.as_str(),
        Actor::Member { name: None, .. } => "a member",
        Actor::Agent(_) => "an agent",
        Actor::System => "Multica",
        Actor::Other(kind) => kind.as_str(),
    };
    let _ = write!(
        text,
        "\n- {} by {author} at {}",
        comment.id, comment.created_at
    );
    if let Some(item) = on_item {
        let _ = write!(
            text,
            " on {item}, the issue of the roadmap item this work goes under"
        );
    }
    match (answering, &comment.parent) {
        (Some(question), _) => {
            let _ = write!(
                text,
                ", answering the question {} asked on {}",
                question.comment, question.key
            );
        }
        (None, Some(parent)) => {
            let _ = write!(text, ", replying to {parent}");
        }
        (None, None) => {}
    }
    text.push_str(":\n");
    for line in comment.content.trim().lines() {
        let _ = writeln!(text, "  {line}");
    }
}

/// Each of `heard`, as [`describe_comment`] says it, naming the question it answers.
pub(crate) fn describe_heard(text: &mut String, heard: &[Heard]) {
    for heard in heard {
        describe_comment(
            text,
            &heard.comment,
            heard.answering.as_ref(),
            heard.on_item.as_ref(),
        );
    }
}

/// Names the members who wrote `heard`, which a comment listing gives by their user id alone, from
/// the workspace's members, read only when one is unnamed. When they cannot be read, the comments
/// still show, their authors as members without names, since a comment marked read is not shown
/// again. Names rather than ids: the agent that reads the comments passes on and weighs what was
/// said by who said it.
fn name_members(multica: &Multica, heard: &mut [Heard]) {
    let unnamed = |heard: &Heard| matches!(heard.comment.author, Actor::Member { name: None, .. });
    if !heard.iter().any(unnamed) {
        return;
    }
    let Ok(members) = multica.members() else {
        return;
    };
    for heard in heard {
        if let Actor::Member { user, name } = &mut heard.comment.author
            && name.is_none()
        {
            *name = members
                .iter()
                .find(|member| member.id == *user)
                .map(|member| member.name.clone());
        }
    }
}

/// Whether `comment` is shown as new: one that says something to the people and sessions
/// following the work, rather than a deleted one or a record Coflight keeps.
fn shown(comment: &Comment) -> bool {
    !comment.deleted
        && !reports_work(comment)
        && !question::records_question(comment)
        && !note::records_note(comment)
}

/// Keeps where the checkout `git` begins to read `issue`, unless it keeps where it has read it up
/// to. A checkout does so before it first reports work on the issue, since [`start`] would take that
/// report to say that what stands before it was read.
pub(crate) fn begin(git: &Git, multica: &Multica, issue: &IssueId) -> Result<(), ReadError> {
    let held = Held::hold(git, issue, multica.deadline())?;
    if held.read()?.is_none() {
        held.write(&start(&multica.timeline(issue)?))?;
    }
    Ok(())
}

/// The position just after the latest report of the issue whose timeline is `timeline`, knowing
/// every question the issue asked.
fn start(timeline: &[TimelineEntry]) -> ReadPosition {
    let reported = comments_in(timeline)
        .filter(|comment| reports_work(comment))
        .map(|comment| comment.created_at)
        .max();
    let questions = comments_in(timeline)
        .filter_map(Question::recorded_in)
        .collect();
    match reported {
        Some(at) => ReadPosition {
            at,
            from: None,
            ids: comments_in(timeline)
                .filter(|comment| comment.created_at == at)
                .map(|comment| comment.id.to_string())
                .collect(),
            questions,
            threads: BTreeMap::new(),
            revisions: BTreeMap::new(),
        },
        None => ReadPosition {
            questions,
            ..ReadPosition::START
        },
    }
}

fn comments_in(timeline: &[TimelineEntry]) -> impl Iterator<Item = &Comment> {
    timeline.iter().filter_map(|entry| match entry {
        TimelineEntry::Comment(comment) => Some(comment),
        TimelineEntry::StatusChanged(_) => None,
    })
}

/// How often a read with a deadline looks again for the checkout's other reader of an issue to end.
const LOCK_POLL: Duration = Duration::from_millis(50);

/// The read position of one issue in one checkout, held against the checkout's other readers of it
/// until dropped.
#[derive(Debug)]
struct Held {
    issue: IssueId,
    path: PathBuf,
    _lock: File,
}

impl Held {
    /// Where the checkout `git` keeps its read positions.
    fn dir(git: &Git) -> Result<PathBuf, ReadError> {
        Ok(git.common_dir()?.join("coflight").join("new-comments"))
    }

    /// Whether the checkout `git` keeps a read position of `issue`, having read it before.
    fn keeps(git: &Git, issue: &IssueId) -> Result<bool, ReadError> {
        let path = Self::dir(git)?.join(issue.as_ref());
        path.try_exists().map_err(|cause| ReadError::Kept {
            issue: issue.clone(),
            path,
            cause,
        })
    }

    /// Waits for the checkout's other readers of `issue`, until `deadline` when one is given, then
    /// holds its read position.
    fn hold(git: &Git, issue: &IssueId, deadline: Option<Instant>) -> Result<Self, ReadError> {
        let dir = Self::dir(git)?;
        let kept = |path: &PathBuf, cause| ReadError::Kept {
            issue: issue.clone(),
            path: path.clone(),
            cause,
        };
        fs::create_dir_all(&dir).map_err(|cause| kept(&dir, cause))?;
        let lock_path = dir.join(format!("{issue}.lock"));
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(|cause| kept(&lock_path, cause))?;
        match deadline {
            None => lock.lock().map_err(|cause| kept(&lock_path, cause))?,
            Some(deadline) => loop {
                match lock.try_lock() {
                    Ok(()) => break,
                    Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                        std::thread::sleep(LOCK_POLL);
                    }
                    Err(TryLockError::WouldBlock) => {
                        return Err(ReadError::Busy {
                            issue: issue.clone(),
                        });
                    }
                    Err(TryLockError::Error(cause)) => return Err(kept(&lock_path, cause)),
                }
            },
        }
        Ok(Self {
            issue: issue.clone(),
            path: dir.join(issue.as_ref()),
            _lock: lock,
        })
    }

    fn kept(&self, cause: io::Error) -> ReadError {
        ReadError::Kept {
            issue: self.issue.clone(),
            path: self.path.clone(),
            cause,
        }
    }

    /// The position kept, or `None` when the checkout keeps none. One that cannot be read is
    /// refused rather than started over, which would show comments already read.
    fn read(&self) -> Result<Option<ReadPosition>, ReadError> {
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|error| self.kept(io::Error::new(io::ErrorKind::InvalidData, error))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(self.kept(error)),
        }
    }

    /// Keeps `position`, replacing the file whole so a reader never sees half of one.
    fn write(&self, position: &ReadPosition) -> Result<(), ReadError> {
        let json = serde_json::to_string(position).expect("a read position is plain data");
        let written = self.path.with_extension("new");
        fs::write(&written, json).map_err(|error| self.kept(error))?;
        fs::rename(&written, &self.path).map_err(|error| self.kept(error))
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::Command;

    use coflight_multica::{Actor, CommentId};

    use super::*;

    /// A `multica` that lists the issues recording a repository as `recording.json`, failing
    /// without it, the issues recording a branch as `branch-<branch, its / as ->.json` or none, an
    /// issue as `issue-<id>.json`, a timeline as `timeline-<id>.json` or none, the comments since a
    /// time as `since-<id>.json` or none, the members as Lee alone, and no project. Each call is
    /// appended to `calls`.
    pub(super) const FAKE_MULTICA: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
echo "$*" >> "$dir/calls"
case "$1 $2 $3" in
  "issue-status list "*) printf '%s' '[{"key": "todo", "category": "todo"}]' ;;
  "issue list "*)
    case "$*" in
      *coflight.repository=*) cat "$dir/recording.json" ;;
      *coflight.branch=*)
        branch="$(printf '%s' "$*" | sed 's/.*coflight\.branch=""\([^"]*\)"".*/\1/' | tr / -)"
        cat "$dir/branch-$branch.json" 2>/dev/null || printf '{"issues": [], "has_more": false}' ;;
    esac ;;
  "issue get "*) cat "$dir/issue-$3.json" ;;
  "issue timeline "*) cat "$dir/timeline-$3.json" 2>/dev/null || echo '[]' ;;
  "issue comment list") cat "$dir/since-$4.json" 2>/dev/null || echo '[]' ;;
  "workspace member list") printf '%s' '[{"user_id": "lee", "name": "Lee"}]' ;;
  "project list "*) echo '[]' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    pub(super) fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
    }

    /// A clone of a new remote at `root/work` with one commit, and two worktrees beside it on the
    /// branches of APP-1 and APP-2.
    pub(super) fn clone_with_two_issue_worktrees(root: &Path) -> PathBuf {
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
        git(
            &work,
            &[
                "-c",
                "user.name=Someone",
                "-c",
                "user.email=someone@example.com",
                "commit",
                "--quiet",
                "--allow-empty",
                "--message",
                "start",
            ],
        );
        git(
            &work,
            &[
                "worktree",
                "add",
                "--quiet",
                "-b",
                "coflight/APP-1",
                "../one",
            ],
        );
        git(
            &work,
            &[
                "worktree",
                "add",
                "--quiet",
                "-b",
                "coflight/APP-2",
                "../two",
            ],
        );
        work
    }

    /// Lists APP-1, at the revision `first`, and APP-2, at `second`, as the unfinished issues
    /// recording the repository, and each as the issue recording its branch.
    pub(super) fn list_recording(root: &Path, first: u64, second: u64) {
        let issue = |number: u32, revision: u64| {
            serde_json::json!({"id": format!("issue-{number}"), "identifier": format!("APP-{number}"), "number": number, "title": "", "description": null,
                "status": "todo", "project_id": null, "revision": revision,
                "metadata": {"coflight.branch": format!("coflight/APP-{number}")}})
        };
        let listed = |issues: &[serde_json::Value]| {
            serde_json::json!({"issues": issues, "has_more": false}).to_string()
        };
        fs::write(
            root.join("recording.json"),
            listed(&[issue(1, first), issue(2, second)]),
        )
        .unwrap();
        for (number, revision) in [(1, first), (2, second)] {
            fs::write(
                root.join(format!("branch-coflight-APP-{number}.json")),
                listed(&[issue(number, revision)]),
            )
            .unwrap();
        }
    }

    #[test]
    fn every_worktree_shows_each_new_comment_once_and_a_quiet_issue_is_not_asked() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let work = clone_with_two_issue_worktrees(root);
        list_recording(root, 2, 1);
        fs::write(
            root.join("since-issue-1.json"),
            serde_json::json!([{"id": "c1", "author_type": "member", "author_id": "lee", "parent_id": null, "content": "Keep the label.",
                "created_at": "2026-12-04T10:01:00Z", "updated_at": "2026-12-04T10:01:00Z", "revision": 1}])
            .to_string(),
        )
        .unwrap();
        let multica = root.join("multica");
        fs::write(&multica, FAKE_MULTICA).unwrap();
        fs::set_permissions(&multica, fs::Permissions::from_mode(0o755)).unwrap();
        let multica = Multica::new(multica);
        let checkout = Git::discover(&work).unwrap();

        let shown = "New comments on APP-1 that this checkout has not read, oldest first:\n\n- c1 by Lee at 2026-12-04T10:01:00Z:\n  Keep the label.\n";
        let unshown = of_worktrees(&checkout, &multica, true).unwrap();
        assert_eq!(unshown.to_string(), shown);
        drop(unshown);
        let first = of_worktrees(&checkout, &multica, true).unwrap();
        assert_eq!(
            first.to_string(),
            shown,
            "comments not marked read are read again"
        );
        first.mark_read().unwrap();
        let asked = |issue: &str| {
            fs::read_to_string(root.join("calls"))
                .unwrap()
                .matches(&format!("comment list {issue} "))
                .count()
        };
        assert_eq!((asked("issue-1"), asked("issue-2")), (2, 2));

        let again = of_worktrees(&checkout, &multica, true).unwrap();
        assert_eq!(again.to_string(), "");
        again.mark_read().unwrap();
        assert_eq!(
            (asked("issue-1"), asked("issue-2")),
            (2, 2),
            "an issue nothing was written on since the last read was asked for its comments"
        );
        let one =
            of_worktrees(&Git::discover(&root.join("one")).unwrap(), &multica, false).unwrap();
        assert_eq!(one.to_string(), "");
        one.mark_read().unwrap();

        list_recording(root, 3, 1);
        fs::write(
            root.join("since-issue-1.json"),
            serde_json::json!([{"id": "c1", "author_type": "member", "author_id": "lee", "parent_id": null, "content": "Keep the label.",
                "created_at": "2026-12-04T10:01:00Z", "updated_at": "2026-12-04T10:01:00Z", "revision": 1},
                {"id": "c2", "author_type": "member", "author_id": "lee", "parent_id": null, "content": "Drop it after all.",
                "created_at": "2026-12-04T10:02:00Z", "updated_at": "2026-12-04T10:02:00Z", "revision": 1}])
            .to_string(),
        )
        .unwrap();
        let after = of_worktrees(&checkout, &multica, true).unwrap();
        assert_eq!(
            after.to_string(),
            "New comments on APP-1 that this checkout has not read, oldest first:\n\n- c2 by Lee at 2026-12-04T10:02:00Z:\n  Drop it after all.\n"
        );
        assert_eq!((asked("issue-1"), asked("issue-2")), (3, 2));
    }

    #[test]
    fn a_comment_that_turns_up_dated_before_what_was_read_is_read_once_the_issue_s_revision_moves()
    {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        clone_with_two_issue_worktrees(root);
        let multica = root.join("multica");
        fs::write(&multica, FAKE_MULTICA).unwrap();
        fs::set_permissions(&multica, fs::Permissions::from_mode(0o755)).unwrap();
        let multica = Multica::new(multica);
        let one = Git::discover(&root.join("one")).unwrap();
        let comments = |comments: &[serde_json::Value]| {
            fs::write(
                root.join("since-issue-1.json"),
                serde_json::Value::from(comments).to_string(),
            )
            .unwrap();
        };
        let read = || {
            let read = of_worktrees(&one, &multica, false).unwrap();
            let shown = read.to_string();
            read.mark_read().unwrap();
            shown
        };
        let asked = || {
            fs::read_to_string(root.join("calls"))
                .unwrap()
                .matches("comment list issue-1 ")
                .count()
        };
        list_recording(root, 1, 1);
        comments(&[by_lee("c2", "2026-12-04T10:02:00Z")]);
        assert!(read().contains("- c2 by Lee"));

        // A write that began at 10:01:30 commits only now, after the read of c2.
        comments(&[
            by_lee("late", "2026-12-04T10:01:30Z"),
            by_lee("c2", "2026-12-04T10:02:00Z"),
        ]);
        assert_eq!(
            read(),
            "",
            "an issue at the revision last read is not asked"
        );
        assert_eq!(asked(), 1);
        list_recording(root, 2, 1);
        assert_eq!(
            read(),
            "New comments on APP-1 that this checkout has not read, oldest first:\n\n- late by Lee at 2026-12-04T10:01:30Z:\n  late\n"
        );
        list_recording(root, 3, 1);
        assert_eq!(read(), "");
        assert_eq!(asked(), 3);
    }

    #[test]
    fn worktrees_whose_issues_go_under_one_item_read_its_comments_once() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let work = clone_with_two_issue_worktrees(root);
        let issue = |number: u32, parent: Option<&str>, metadata: serde_json::Value| {
            serde_json::json!({"id": format!("issue-{number}"), "identifier": format!("APP-{number}"), "number": number, "title": "", "description": null,
                "status": "todo", "project_id": null, "parent_issue_id": parent, "revision": 1,
                "metadata": metadata})
        };
        let on_branch =
            |number: u32| serde_json::json!({"coflight.branch": format!("coflight/APP-{number}")});
        fs::write(
            root.join("recording.json"),
            serde_json::json!({"issues": [
                issue(1, Some("issue-30"), on_branch(1)),
                issue(2, Some("issue-30"), on_branch(2)),
                issue(30, None, serde_json::json!({"coflight.roadmap_item": "sign-in"}))
            ], "has_more": false})
            .to_string(),
        )
        .unwrap();
        fs::write(
            root.join("since-issue-30.json"),
            serde_json::json!([{"id": "c1", "author_type": "member", "author_id": "lee", "parent_id": null, "content": "Sign-in waits on the audit.",
                "created_at": "2026-12-04T10:01:00Z", "updated_at": "2026-12-04T10:01:00Z", "revision": 1}])
            .to_string(),
        )
        .unwrap();
        let multica = root.join("multica");
        fs::write(&multica, FAKE_MULTICA).unwrap();
        fs::set_permissions(&multica, fs::Permissions::from_mode(0o755)).unwrap();
        let multica = Multica::new(multica);

        let read = of_worktrees(&Git::discover(&work).unwrap(), &multica, true).unwrap();
        let shown = read.to_string();
        assert_eq!(
            shown.matches("Sign-in waits on the audit.").count(),
            1,
            "{shown}"
        );
        read.mark_read().unwrap();
    }

    #[test]
    fn reading_one_worktree_finds_its_issue_by_its_branch_without_listing_the_repository_s_issues()
    {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        clone_with_two_issue_worktrees(root);
        list_recording(root, 1, 1);
        // Listing the unfinished issues that record the repository fails from here on.
        fs::remove_file(root.join("recording.json")).unwrap();
        fs::write(
            root.join("since-issue-1.json"),
            serde_json::json!([by_lee("c1", "2026-12-04T10:01:00Z")]).to_string(),
        )
        .unwrap();
        let multica = root.join("multica");
        fs::write(&multica, FAKE_MULTICA).unwrap();
        fs::set_permissions(&multica, fs::Permissions::from_mode(0o755)).unwrap();
        let multica = Multica::new(multica);
        let one = Git::discover(&root.join("one")).unwrap();

        let checkout = of_checkout(&one, &multica)
            .unwrap()
            .expect("APP-1 records the branch");
        assert_eq!(
            (
                checkout.key.clone(),
                heard_ids(checkout.unread.heard().to_vec())
            ),
            (IssueKey::from("APP-1"), vec!["c1".to_owned()])
        );
        drop(checkout);
        let worktree = of_worktrees(&one, &multica, false).unwrap();
        let shown = worktree.to_string();
        worktree.mark_read().unwrap();
        assert_eq!(
            shown,
            "New comments on APP-1 that this checkout has not read, oldest first:\n\n- c1 by Lee at 2026-12-04T10:01:00Z:\n  c1\n"
        );
    }

    /// A checkout at `root/work` and a `multica` beside it, which give an issue's comments since a
    /// time, and a question's thread on `issue-9`, as `since-<id>.json` gives them.
    fn checkout_and_multica(root: &Path) -> (Git, Multica) {
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        git(&work, &["init", "--quiet", "--initial-branch=main"]);
        let multica = root.join("multica");
        fs::write(&multica, FAKE_MULTICA).unwrap();
        fs::set_permissions(&multica, fs::Permissions::from_mode(0o755)).unwrap();
        (Git::discover(&work).unwrap(), Multica::new(multica))
    }

    fn app_1() -> Issue {
        Issue {
            id: IssueId::from("issue-1"),
            key: IssueKey::from("APP-1"),
            number: coflight_multica::IssueNumber::from(1),
            title: String::new(),
            description: String::new(),
            status: coflight_multica::StatusKey::todo(),
            project: None,
            priority: coflight_multica::Priority::None,
            assignee: None,
            parent: None,
            stage: None,
            blockers: Vec::new(),
            dependents: None,
            last_activity_at: None,
            revision: None,
            labels: Vec::new(),
            metadata: BTreeMap::new(),
        }
    }

    fn asked_app_9() -> Question {
        Question {
            issue: "issue-9".to_owned(),
            key: "APP-9".to_owned(),
            comment: "q1".to_owned(),
        }
    }

    pub(super) fn by_lee(id: &str, at: &str) -> serde_json::Value {
        serde_json::json!({"id": id, "author_type": "member", "author_id": "lee", "parent_id": null,
            "content": id, "created_at": at, "updated_at": at, "revision": 1})
    }

    fn heard_ids(heard: Vec<Heard>) -> Vec<String> {
        heard
            .into_iter()
            .map(|heard| heard.comment.id.to_string())
            .collect()
    }

    #[test]
    fn a_sub_issue_reads_its_roadmap_item_s_issue_whose_comments_its_siblings_then_have_read() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let (checkout, multica) = checkout_and_multica(root);
        let issue = |number: u32, parent: Option<&str>| Issue {
            id: IssueId::from(format!("issue-{number}").as_str()),
            key: IssueKey::from(format!("APP-{number}").as_str()),
            parent: parent.map(IssueId::from),
            ..app_1()
        };
        let mut item = issue(5, None);
        item.metadata.insert(
            roadmap::ITEM_KEY.to_owned(),
            coflight_multica::MetadataValue::String("sign-in".to_owned()),
        );
        let (first, second) = (issue(1, Some("issue-5")), issue(2, Some("issue-5")));
        fs::write(
            root.join("since-issue-5.json"),
            serde_json::json!([by_lee("i1", "2026-12-04T10:00:00Z")]).to_string(),
        )
        .unwrap();
        fs::write(
            root.join("since-issue-1.json"),
            serde_json::json!([by_lee("c1", "2026-12-04T10:01:00Z")]).to_string(),
        )
        .unwrap();
        let listing = Listing::of([&item, &first, &second]);

        let heard = read_new_once(&checkout, &multica, &first, &listing, &mut BTreeSet::new())
            .unwrap()
            .mark_read()
            .unwrap();
        let mut text = String::new();
        describe_heard(&mut text, &heard);
        assert_eq!(
            text,
            "\n- i1 by Lee at 2026-12-04T10:00:00Z on APP-5, the issue of the roadmap item this work goes under:\n  i1\n\n- c1 by Lee at 2026-12-04T10:01:00Z:\n  c1\n"
        );
        let read = |issue: &Issue, listing: &Listing| {
            heard_ids(
                read_new_once(&checkout, &multica, issue, listing, &mut BTreeSet::new())
                    .unwrap()
                    .mark_read()
                    .unwrap(),
            )
        };
        assert_eq!(read(&second, &listing), Vec::<String>::new());

        // Without a listing, the parent is read to tell whether it keeps an item.
        fs::write(
            root.join("since-issue-5.json"),
            serde_json::json!([
                by_lee("i1", "2026-12-04T10:00:00Z"),
                by_lee("i2", "2026-12-04T10:02:00Z")
            ])
            .to_string(),
        )
        .unwrap();
        fs::write(
            root.join("issue-issue-5.json"),
            serde_json::json!({"id": "issue-5", "identifier": "APP-5", "number": 5, "title": "Sign-in",
                "description": null, "status": "todo", "project_id": null, "metadata": {roadmap::ITEM_KEY: "sign-in"}})
            .to_string(),
        )
        .unwrap();
        assert_eq!(read(&second, &Listing::default()), ["i2"]);
        let calls = fs::read_to_string(root.join("calls")).unwrap();
        assert_eq!(calls.matches("issue get issue-5").count(), 1, "{calls}");
    }

    #[test]
    fn a_sub_issue_goes_on_reading_its_item_s_issue_once_people_ended_it_and_no_parent_it_never_read()
     {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let (checkout, multica) = checkout_and_multica(root);
        let issue = |number: u32, parent: Option<&str>| Issue {
            id: IssueId::from(format!("issue-{number}").as_str()),
            key: IssueKey::from(format!("APP-{number}").as_str()),
            parent: parent.map(IssueId::from),
            ..app_1()
        };
        let mut item = issue(5, None);
        item.metadata.insert(
            roadmap::ITEM_KEY.to_owned(),
            coflight_multica::MetadataValue::String("sign-in".to_owned()),
        );
        let (first, other) = (issue(1, Some("issue-5")), issue(3, Some("issue-7")));
        fs::write(
            root.join("since-issue-5.json"),
            serde_json::json!([by_lee("i1", "2026-12-04T10:00:00Z")]).to_string(),
        )
        .unwrap();
        let read = |issue: &Issue, listing: &Listing| {
            heard_ids(
                read_new_once(&checkout, &multica, issue, listing, &mut BTreeSet::new())
                    .unwrap()
                    .mark_read()
                    .unwrap(),
            )
        };
        assert_eq!(read(&first, &Listing::of([&item, &first, &other])), ["i1"]);

        // People end the item's issue, so the listing of unfinished issues no longer holds it.
        fs::write(
            root.join("since-issue-5.json"),
            serde_json::json!([
                by_lee("i1", "2026-12-04T10:00:00Z"),
                by_lee("i2", "2026-12-04T10:02:00Z")
            ])
            .to_string(),
        )
        .unwrap();
        fs::write(
            root.join("issue-issue-5.json"),
            serde_json::json!({"id": "issue-5", "identifier": "APP-5", "number": 5, "title": "Sign-in",
                "description": null, "status": "done", "project_id": null,
                "revision": 1, "metadata": {roadmap::ITEM_KEY: "sign-in"}})
            .to_string(),
        )
        .unwrap();
        let ended = Listing::of([&first, &other]);
        assert_eq!(read(&first, &ended), ["i2"]);
        assert_eq!(read(&first, &ended), Vec::<String>::new());
        assert_eq!(read(&other, &ended), Vec::<String>::new());
        let calls = fs::read_to_string(root.join("calls")).unwrap();
        assert_eq!(
            [
                "issue get issue-5",
                "issue comment list issue-5",
                "issue get issue-7"
            ]
            .map(|call| calls.matches(call).count()),
            [2, 2, 0],
            "{calls}"
        );
    }

    #[test]
    fn a_comment_written_while_the_questions_are_read_is_read_the_next_time() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let (checkout, multica) = checkout_and_multica(root);
        Held::hold(&checkout, &app_1().id, None)
            .unwrap()
            .write(&ReadPosition {
                questions: BTreeSet::from([asked_app_9()]),
                ..ReadPosition::START
            })
            .unwrap();
        fs::write(
            root.join("since-issue-9.json"),
            serde_json::json!([
                by_lee("q1", "2026-12-04T10:00:00Z"),
                by_lee("r1", "2026-12-04T10:05:00Z")
            ])
            .to_string(),
        )
        .unwrap();
        let read = || {
            heard_ids(
                read_new_once(
                    &checkout,
                    &multica,
                    &app_1(),
                    &Listing::default(),
                    &mut BTreeSet::new(),
                )
                .unwrap()
                .mark_read()
                .unwrap(),
            )
        };

        assert_eq!(read(), ["r1"]);
        // c1 was written before r1, but after the issue's own comments were listed.
        fs::write(
            root.join("since-issue-1.json"),
            serde_json::json!([by_lee("c1", "2026-12-04T10:03:00Z")]).to_string(),
        )
        .unwrap();
        assert_eq!(read(), ["c1"]);
        assert_eq!(read(), Vec::<String>::new());
    }

    #[test]
    fn marking_the_oldest_read_leaves_the_rest_of_the_issue_and_of_its_threads_unread() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let (checkout, multica) = checkout_and_multica(root);
        Held::hold(&checkout, &app_1().id, None)
            .unwrap()
            .write(&ReadPosition {
                questions: BTreeSet::from([asked_app_9()]),
                ..ReadPosition::START
            })
            .unwrap();
        fs::write(
            root.join("since-issue-9.json"),
            serde_json::json!([
                by_lee("q1", "2026-12-04T10:00:00Z"),
                by_lee("r1", "2026-12-04T10:05:00Z"),
                by_lee("r2", "2026-12-04T10:07:00Z")
            ])
            .to_string(),
        )
        .unwrap();
        fs::write(
            root.join("since-issue-1.json"),
            serde_json::json!([
                by_lee("c1", "2026-12-04T10:06:00Z"),
                by_lee("c2", "2026-12-04T10:08:00Z")
            ])
            .to_string(),
        )
        .unwrap();
        let read = || {
            read_new_once(
                &checkout,
                &multica,
                &app_1(),
                &Listing::default(),
                &mut BTreeSet::new(),
            )
            .unwrap()
        };

        let unread = read();
        assert_eq!(heard_ids(unread.heard().to_vec()), ["r1", "c1", "r2", "c2"]);
        unread.mark_read_oldest(1).unwrap();
        let unread = read();
        assert_eq!(heard_ids(unread.heard().to_vec()), ["c1", "r2", "c2"]);
        unread.mark_read_oldest(2).unwrap();
        let unread = read();
        assert_eq!(heard_ids(unread.heard().to_vec()), ["c2"]);
        unread.mark_read_oldest(0).unwrap();
        assert_eq!(heard_ids(read().mark_read().unwrap()), ["c2"]);
        assert_eq!(heard_ids(read().mark_read().unwrap()), Vec::<String>::new());
    }

    #[test]
    fn a_thread_read_for_the_first_time_counts_the_replies_before_the_issue_s_position_as_read() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let (checkout, multica) = checkout_and_multica(root);
        let read = [comment("c1", 1_764_842_760)];
        let mut position = ReadPosition::START.past(&read, Some(&read));
        position.questions.insert(asked_app_9());
        Held::hold(&checkout, &app_1().id, None)
            .unwrap()
            .write(&position)
            .unwrap();
        fs::write(
            root.join("since-issue-9.json"),
            serde_json::json!([
                by_lee("q1", "2025-12-04T10:00:00Z"),
                by_lee("r1", "2025-12-04T10:05:00Z"),
                by_lee("r2", "2025-12-04T10:07:00Z")
            ])
            .to_string(),
        )
        .unwrap();

        assert_eq!(
            heard_ids(
                read_new_once(
                    &checkout,
                    &multica,
                    &app_1(),
                    &Listing::default(),
                    &mut BTreeSet::new()
                )
                .unwrap()
                .mark_read()
                .unwrap()
            ),
            ["r2"]
        );
    }

    #[test]
    fn a_question_learned_with_the_issue_s_comments_counts_only_the_replies_after_its_latest_report_unread()
     {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let (checkout, multica) = checkout_and_multica(root);
        let at = |minute: i64| 1_764_842_400 + minute * 60;
        let recorded = Comment {
            content: marker::block("asked", "version=0 issue=issue-9 key=APP-9 comment=q1"),
            ..comment("a1", at(0))
        };
        let reported = Comment {
            content: marker::block(work::KIND, "version=0"),
            ..comment("s1", at(6))
        };
        let timeline = [recorded, reported, comment("c1", at(10))].map(TimelineEntry::Comment);
        Held::hold(&checkout, &app_1().id, None)
            .unwrap()
            .write(&start(&timeline).past(
                comments_in(&timeline),
                Some(&comments_in(&timeline).cloned().collect::<Vec<_>>()),
            ))
            .unwrap();
        fs::write(
            root.join("since-issue-9.json"),
            serde_json::json!([
                by_lee("q1", "2025-12-04T10:00:00Z"),
                by_lee("r1", "2025-12-04T10:05:00Z"),
                by_lee("r2", "2025-12-04T10:07:00Z")
            ])
            .to_string(),
        )
        .unwrap();

        assert_eq!(
            heard_ids(
                read_new_once(
                    &checkout,
                    &multica,
                    &app_1(),
                    &Listing::default(),
                    &mut BTreeSet::new()
                )
                .unwrap()
                .mark_read()
                .unwrap()
            ),
            ["r2"]
        );
    }

    fn comment(id: &str, second: i64) -> Comment {
        let at = Timestamp::UNIX_EPOCH + jiff::SignedDuration::from_secs(second);
        Comment {
            id: CommentId::from(id),
            author: Actor::System,
            parent: None,
            content: String::new(),
            created_at: at,
            updated_at: at,
            deleted: false,
            resolved: false,
            revision: None,
        }
    }

    #[test]
    fn an_issue_is_quiet_only_while_its_revision_is_what_the_last_read_saw() {
        let seen = BTreeMap::from([("issue-1".to_owned(), 7)]);
        let listed = |revision| Listing {
            revisions: HashMap::from([("issue-1".to_owned(), revision)]),
            items: Some(HashMap::new()),
        };
        assert!(listed(7).quiet("issue-1", None, &seen));
        assert!(!listed(8).quiet("issue-1", None, &seen));
        assert!(!Listing::default().quiet("issue-1", None, &seen));
        assert!(Listing::default().quiet("issue-1", Some(7), &seen));
        assert!(!listed(7).quiet("issue-1", None, &BTreeMap::new()));
    }

    #[test]
    fn a_position_counts_a_comment_dated_before_its_latest_read_by_its_id_back_to_when_a_write_can_land_late()
     {
        let first = [comment("c1", 10_000), comment("c2", 10_000)];
        let position = ReadPosition::START.past(&first, Some(&first));
        assert!(!position.precedes(&comment("c1", 10_000)));
        assert!(position.precedes(&comment("c3", 10_000)));
        assert!(position.precedes(&comment("late", 9_500)));
        assert!(!position.precedes(&comment("old", 9_000)));
        assert!(position.precedes(&comment("c4", 10_100)));
        let listed = [
            comment("c1", 10_000),
            comment("c2", 10_000),
            comment("late", 9_500),
            comment("c4", 10_100),
        ];
        let later = position.past(&listed[2..], Some(&listed));
        assert_eq!(
            (
                later.at.as_second(),
                later.since().as_second(),
                later.ids.iter().map(String::as_str).collect::<Vec<_>>()
            ),
            (10_100, 9_500, vec!["c1", "c2", "c4", "late"])
        );
        let quiet = later.clone().past(&[], None);
        assert_eq!(quiet, later, "a read that did not ask keeps what was read");

        let kept = ReadPosition {
            at: comment("c1", 10_000).created_at,
            ids: BTreeSet::from(["c1".to_owned()]),
            ..ReadPosition::START
        };
        assert!(!kept.precedes(&comment("before", 9_999)));
        assert!(kept.precedes(&comment("c2", 10_000)));
    }
}
