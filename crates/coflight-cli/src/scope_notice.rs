//! Scope notices: each publish compares the scopes of its issue's snapshot with those of the other
//! unfinished issues it is compared with, and tells each of them, on that issue, of the scopes the
//! two share. A publish posts only on the other issue, so the two publishes of a pair never post
//! the same notice twice, and a person is notified of what the other issue's work does rather than
//! of their own. A notice states when each issue first named each scope and claims nothing for
//! either. It opens with `/note`, so it starts no agent's run. A pair keeps one notice: only a scope
//! it has not told yet takes a new comment, a reply in its thread; when the two share none, or share
//! again, its author edits it to say so, which notifies nobody, and folds or reopens its thread. A
//! publisher who did not write it, and so cannot edit it, replies to withdraw it and posts a new one
//! to tell it again.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::sync::Arc;

use coflight_contract as contract;
use coflight_multica::{
    Comment, CommentId, Issue, IssueId, IssueKey, Multica, MulticaError, TimelineEntry, Writer,
};
use jiff::Timestamp;

use crate::board_text::{Text, Voice};
use crate::in_zone::{self, InZone};
use crate::issue_comment;
use crate::marker;
use crate::planned_scopes::Planned;
use crate::sha256;
use crate::snapshot::{Notice, Oversized, Published, Scope, Snapshot};

/// The marker kind that ends a scope notice.
const KIND: &str = "scope-notice";
/// The version of a scope notice marker's fields.
const VERSION: u32 = 0;
/// The `state` of a notice that tells the scopes two issues share.
const LIVE: &str = "live";
/// The `state` of a notice its author edited to say the two share none.
const WITHDRAWN: &str = "withdrawn";

/// How an issue names a scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Naming {
    /// Its checkout's work changed what the scope names, as its snapshot says.
    Changed,
    /// It declared the scope planned, before changing it.
    Planned,
}

/// When an issue first named a scope, and how it names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) at: Timestamp,
    pub(crate) how: Naming,
}

impl From<Naming> for contract::ScopeKind {
    fn from(naming: Naming) -> Self {
        match naming {
            Naming::Changed => Self::Changed,
            Naming::Planned => Self::Planned,
        }
    }
}

/// Its time, and that it is planned when it is.
impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.how {
            Naming::Changed => write!(f, "{}", self.at),
            Naming::Planned => write!(f, "{} as planned", self.at),
        }
    }
}

impl Named {
    /// As a publish says it after "first named here" or "there": its time in `zone`, and that it
    /// is planned when it is.
    pub(crate) fn said(self, zone: &jiff::tz::TimeZone) -> String {
        match self.how {
            Naming::Changed => in_zone::time(self.at, zone),
            Naming::Planned => format!("{} as planned", in_zone::time(self.at, zone)),
        }
    }

    /// How a person reads it in a notice's table: its time, and that it is planned when it is.
    fn cell(self, text: &Text) -> String {
        match self.how {
            Naming::Changed => time(self.at),
            Naming::Planned => text.notice_planned(time(self.at)),
        }
    }
}

/// The scopes an issue names: those its `snapshot` names, as changed, and its `planned` scopes
/// besides. A scope it both changed and planned is changed.
pub(crate) fn named(
    snapshot: Option<&Snapshot>,
    planned: Option<&BTreeMap<Scope, Timestamp>>,
) -> BTreeMap<Scope, Named> {
    let mut named: BTreeMap<Scope, Named> = planned
        .into_iter()
        .flatten()
        .map(|(scope, at)| {
            let how = Naming::Planned;
            (scope.clone(), Named { at: *at, how })
        })
        .collect();
    for (scope, at) in snapshot.into_iter().flat_map(|snapshot| &snapshot.scopes) {
        let how = Naming::Changed;
        named.insert(scope.clone(), Named { at: *at, how });
    }
    named
}

/// Whether `other` is compared with `issue` for the scopes they share: it is neither `issue` nor
/// its parent or one of its sub-issues, which break one piece of work down, such as a roadmap item
/// and the branches that carry it out.
pub(crate) fn compared(issue: &Issue, other: &Issue) -> bool {
    other.id != issue.id
        && other.parent.as_ref() != Some(&issue.id)
        && issue.parent.as_ref() != Some(&other.id)
}

/// The scopes `other` names, or `None` when they are not known: its snapshot or its planned
/// scopes cannot be read.
pub(crate) fn named_by(other: &Issue) -> Option<BTreeMap<Scope, Named>> {
    let snapshot = match Published::of(other) {
        Published::Snapshot(snapshot) => Some(snapshot),
        Published::None => None,
        Published::Unreadable(_) => return None,
    };
    let planned = match Planned::of(other) {
        Planned::Declared(planned) => Some(planned.scopes),
        Planned::None => None,
        Planned::Unreadable(_) => return None,
    };
    Some(named(snapshot.as_ref(), planned.as_ref()))
}

/// A scope two issues both name, with when and how each first named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SharedScope {
    pub(crate) scope: Scope,
    /// How this issue names it.
    pub(crate) here: Named,
    /// How the other issue names it.
    pub(crate) there: Named,
}

/// Another unfinished issue that names scopes this issue names too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sharing {
    pub(crate) key: IssueKey,
    pub(crate) scopes: Vec<SharedScope>,
}

/// What a publish did about its notice on another issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Act {
    /// Posted a notice of the scopes the two share.
    Told,
    /// Found a notice an earlier publish posted without recording it, and recorded it.
    Found,
    /// Replied in the notice's thread with the scopes the two newly share.
    Replied(BTreeSet<Scope>),
    /// Withdrew the notice, with any other this issue left live on that one, since the two share no
    /// scope now: edited it to say so, or replied so in its thread where it could not edit it, and
    /// resolved the thread.
    Withdrew,
    /// Brought back the notice it had withdrawn, edited to the scopes the two share again, and
    /// reopened its thread, replying there with those of them it had never told.
    Renewed(BTreeSet<Scope>),
    /// Stopped following a notice that is gone, or is on an issue no longer compared, or, withdrawn,
    /// to keep the snapshot within its limit ([`fitted`]).
    Forgot,
    /// Stopped following the notice on an issue no longer compared, and replied under that issue's
    /// live notice on this one that it holds no more and resolved its thread, since its publishes,
    /// which would withdraw it, have stopped.
    Ended,
}

/// Why a notice could not be posted, replied to or resolved this time; the next publish tries again.
#[derive(Debug, thiserror::Error)]
pub(crate) enum NoticeError {
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error("this issue's timeline, where its notice is, could not be read: {0}")]
    OwnTimeline(Arc<MulticaError>),
}

/// What a publish found and did about the scopes its issue shares with others.
#[derive(Debug, Default)]
pub(crate) struct Notices {
    pub(crate) sharing: Vec<Sharing>,
    pub(crate) done: Vec<(IssueKey, Act)>,
    pub(crate) failed: Vec<(IssueKey, NoticeError)>,
}

impl Notices {
    /// As the publish report tells them.
    pub(crate) fn reported(&self) -> contract::NoticeReport {
        contract::NoticeReport {
            sharing: self
                .sharing
                .iter()
                .map(|sharing| contract::Sharing {
                    issue: sharing.key.to_string(),
                    scopes: sharing
                        .scopes
                        .iter()
                        .map(|shared| contract::SharedScope {
                            scope: shared.scope.to_string(),
                            here: shared.here.at,
                            here_kind: shared.here.how.into(),
                            there: shared.there.at,
                            there_kind: shared.there.how.into(),
                        })
                        .collect(),
                })
                .collect(),
            done: self
                .done
                .iter()
                .map(|(key, act)| contract::NoticeDone {
                    issue: key.to_string(),
                    act: match act {
                        Act::Told => contract::NoticeAct::Told,
                        Act::Found => contract::NoticeAct::Found,
                        Act::Replied(scopes) => contract::NoticeAct::Replied {
                            scopes: scopes.iter().map(ToString::to_string).collect(),
                        },
                        Act::Withdrew => contract::NoticeAct::Withdrew,
                        Act::Renewed(scopes) => contract::NoticeAct::Renewed {
                            scopes: scopes.iter().map(ToString::to_string).collect(),
                        },
                        Act::Forgot => contract::NoticeAct::Forgot,
                        Act::Ended => contract::NoticeAct::Ended,
                    },
                })
                .collect(),
            failed: self
                .failed
                .iter()
                .map(|(key, error)| contract::NoticeFailed {
                    issue: key.to_string(),
                    error: error.to_string(),
                })
                .collect(),
        }
    }
}

/// As a publish says it after what it published: a line for each issue that shares scopes and
/// for each notice it touched, each beginning with a line break.
impl fmt::Display for InZone<'_, Notices> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for Sharing { key, scopes } in &self.what.sharing {
            let scopes: Vec<String> = scopes
                .iter()
                .map(|shared| {
                    format!(
                        "`{}` (first named here {}, there {})",
                        shared.scope,
                        shared.here.said(self.zone),
                        shared.there.said(self.zone)
                    )
                })
                .collect();
            write!(f, "\nShares scopes with {key}: {}.", scopes.join(", "))?;
        }
        for (key, act) in &self.what.done {
            match act {
                Act::Told => write!(
                    f,
                    "\nTold {key} on its issue of the scopes it shares with this one."
                ),
                Act::Found => write!(
                    f,
                    "\nFound the notice an earlier publish left on {key} and recorded it."
                ),
                Act::Replied(scopes) => {
                    let scopes: Vec<String> =
                        scopes.iter().map(|scope| format!("`{scope}`")).collect();
                    write!(
                        f,
                        "\nReplied under the notice on {key} with the scopes it newly shares: {}.",
                        scopes.join(", ")
                    )
                }
                Act::Withdrew => write!(
                    f,
                    "\nWithdrew the notice on {key}: the two share no scope now."
                ),
                Act::Renewed(scopes) => {
                    write!(
                        f,
                        "\nBrought back the notice on {key}: the two share scopes again."
                    )?;
                    if scopes.is_empty() {
                        Ok(())
                    } else {
                        let scopes: Vec<String> =
                            scopes.iter().map(|scope| format!("`{scope}`")).collect();
                        write!(
                            f,
                            " Replied under it with those it had never told: {}.",
                            scopes.join(", ")
                        )
                    }
                }
                Act::Forgot => write!(
                    f,
                    "\nStopped following the notice on {key}, which is gone or on an issue no longer compared."
                ),
                Act::Ended => write!(
                    f,
                    "\nStopped following the notice on {key}, an issue no longer compared, and replied under its notice here that it holds no more."
                ),
            }?;
        }
        for (key, error) in &self.what.failed {
            write!(
                f,
                "\nCould not bring the notice on {key} up to date, which the next publish tries again: {error}"
            )?;
        }
        Ok(())
    }
}

/// Writes into `snapshot`'s `telling` each of `others` that [`compare`] may post a new notice on:
/// one that names scopes `issue` names, by `snapshot` or its planned scopes, and that `snapshot`
/// records neither a live notice on nor an intent to tell. A pair whose notice was withdrawn is
/// among them, since a publisher that cannot edit that notice posts a new one. Returns whether it wrote any, in
/// which case the publish writes the snapshot before comparing, so that a notice posted and then
/// not recorded is still looked for.
pub(crate) fn intend(issue: &Issue, snapshot: &mut Snapshot, others: &[Issue]) -> bool {
    let ours = named(Some(snapshot), Planned::of(issue).scopes());
    let mut intended = false;
    for other in others {
        let id = other.id.as_ref();
        if snapshot.told.contains_key(id) || snapshot.telling.contains_key(id) {
            continue;
        }
        if let Some(theirs) = named_by(other)
            && !shared(&ours, &theirs).is_empty()
        {
            snapshot
                .telling
                .insert(id.to_owned(), other.key.to_string());
            intended = true;
        }
    }
    intended
}

/// What a snapshot records of the notice its issue keeps on another issue.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Record {
    Nothing,
    /// A notice telling the scopes the two share.
    Live(Notice),
    /// A notice withdrawn, which is brought back when the two share scopes again.
    Withdrawn(Notice),
}

impl Record {
    /// What `snapshot` records of its notice on the issue `id`.
    fn of(snapshot: &Snapshot, id: &str) -> Self {
        match (snapshot.told.get(id), snapshot.withdrawn.get(id)) {
            (Some(told), _) => Self::Live(told.clone()),
            (None, Some(withdrawn)) => Self::Withdrawn(withdrawn.clone()),
            (None, None) => Self::Nothing,
        }
    }

    fn notice(&self) -> Option<&Notice> {
        match self {
            Self::Nothing => None,
            Self::Live(notice) | Self::Withdrawn(notice) => Some(notice),
        }
    }

    /// Writes itself into `snapshot` as what it records of its notice on the issue `id`.
    fn kept(self, snapshot: &mut Snapshot, id: &str) {
        snapshot.told.remove(id);
        snapshot.withdrawn.remove(id);
        match self {
            Self::Nothing => {}
            Self::Live(notice) => {
                snapshot.told.insert(id.to_owned(), notice);
            }
            Self::Withdrawn(notice) => {
                snapshot.withdrawn.insert(id.to_owned(), notice);
            }
        }
    }
}

/// Who a publish writes as, read once, when a notice is to be edited: only its author edits it.
struct Writing<'a> {
    multica: &'a Multica,
    writer: OnceCell<Writer>,
}

impl<'a> Writing<'a> {
    fn new(multica: &'a Multica) -> Self {
        Self {
            multica,
            writer: OnceCell::new(),
        }
    }

    /// Whether this publish can edit `notice`: it wrote it, and the timeline gives its revision,
    /// which an edit names.
    fn can_edit(&self, notice: &Comment) -> Result<bool, MulticaError> {
        if notice.revision.is_none() {
            return Ok(false);
        }
        let writer = if let Some(writer) = self.writer.get() {
            writer
        } else {
            let writer = self.multica.writer()?;
            self.writer.get_or_init(|| writer)
        };
        Ok(writer.is(&notice.author))
    }
}

/// Compares the scopes `issue` names, by `snapshot`, which this publish writes for it, and by its
/// planned scopes, with those `others` name, the unfinished issues `issue` is compared with, and
/// tells each of them on its issue what they share, in `voice`, recording in `snapshot` the notice
/// of each pair, live or withdrawn: a notice when there is none, a reply in its thread when they
/// share scopes it did not tell, the notice withdrawn when they share none and brought back when
/// they share scopes again ([`settle`]). Sharing fewer scopes is not told, and nor is a scope one of them planned that it now changed. An issue whose snapshot or
/// planned scopes cannot be read is left alone, since what it names is not known. A notice on an
/// issue no longer among `others` is forgotten unedited: that issue finished, was deleted or is no
/// longer compared, and an edit would bring it back to its people for nothing. Its own notice on
/// `issue` then holds no more, and nothing of its publishes will withdraw it, so a reply under it
/// says so. An issue `snapshot.telling` names has its thread read for a notice this issue left
/// unrecorded, which is recorded while they share scopes and withdrawn once they share none.
pub(crate) fn compare(
    multica: &Multica,
    issue: &Issue,
    snapshot: &mut Snapshot,
    others: &[Issue],
    voice: &Voice,
) -> Notices {
    let mut notices = Notices::default();
    let writing = Writing::new(multica);
    let ours = named(Some(snapshot), Planned::of(issue).scopes());
    for other in others.iter().filter(|other| other.id != issue.id) {
        let Some(theirs) = named_by(other) else {
            continue;
        };
        let shared = shared(&ours, &theirs);
        if !shared.is_empty() {
            notices.sharing.push(Sharing {
                key: other.key.clone(),
                scopes: shared.clone(),
            });
        }
        let id = other.id.as_ref();
        let recorded = Record::of(snapshot, id);
        let due = snapshot.telling.contains_key(id)
            || match &recorded {
                Record::Live(told) => {
                    shared.is_empty()
                        || shared
                            .iter()
                            .any(|shared| !told.scopes.contains(&shared.scope))
                }
                Record::Withdrawn(_) | Record::Nothing => !shared.is_empty(),
            };
        if !due {
            continue;
        }
        match settle(multica, &writing, issue, other, &recorded, &shared, voice) {
            Ok((record, act)) => {
                record.kept(snapshot, id);
                snapshot.telling.remove(id);
                if let Some(act) = act {
                    notices.done.push((other.key.clone(), act));
                }
            }
            Err(error) => notices.failed.push((other.key.clone(), error)),
        }
    }
    end_uncompared(multica, issue, snapshot, others, voice, &mut notices);
    notices
}

/// Forgets the notices `snapshot` records on issues that are not among `others`, replying first
/// under each such issue's live notice on `issue` that it holds no more. A notice whose reply could
/// not be posted stays recorded, so the next publish tries again.
fn end_uncompared(
    multica: &Multica,
    issue: &Issue,
    snapshot: &mut Snapshot,
    others: &[Issue],
    voice: &Voice,
    notices: &mut Notices,
) {
    let gone = uncompared(
        [&snapshot.told, &snapshot.withdrawn],
        &snapshot.telling,
        others,
    );
    if gone.is_empty() {
        return;
    }
    let timeline = match multica.timeline(&issue.id) {
        Ok(timeline) => timeline,
        Err(error) => {
            let error = Arc::new(error);
            for (_, key) in gone {
                notices
                    .failed
                    .push((key, NoticeError::OwnTimeline(Arc::clone(&error))));
            }
            return;
        }
    };
    for (id, key) in gone {
        let theirs = live_notices(&timeline, &IssueId::from(id.as_str()));
        let ending = theirs.iter().try_for_each(|theirs| {
            multica.comment_once(
                &issue.id,
                Some(&theirs.id),
                &ended(&key, voice),
                &ended_key(theirs),
            )?;
            multica.resolve_comment(&theirs.id)
        });
        if let Err(error) = ending {
            notices.failed.push((key, error.into()));
            continue;
        }
        Record::Nothing.kept(snapshot, &id);
        snapshot.telling.remove(&id);
        let act = if theirs.is_empty() {
            Act::Forgot
        } else {
            Act::Ended
        };
        notices.done.push((key, act));
    }
}

/// The issues that `recorded` records a notice on or `telling` names and that are not among
/// `others`: each issue's id and key.
fn uncompared<const N: usize>(
    recorded: [&BTreeMap<String, Notice>; N],
    telling: &BTreeMap<String, String>,
    others: &[Issue],
) -> Vec<(String, IssueKey)> {
    let compared: BTreeSet<&str> = others.iter().map(|other| other.id.as_ref()).collect();
    let mut named: BTreeMap<&str, &str> = telling
        .iter()
        .map(|(id, key)| (id.as_str(), key.as_str()))
        .collect();
    for notices in recorded {
        named.extend(
            notices
                .iter()
                .map(|(id, notice)| (id.as_str(), notice.key.as_str())),
        );
    }
    named
        .into_iter()
        .filter(|(id, _)| !compared.contains(id))
        .map(|(id, key)| (id.to_owned(), IssueKey::from(key)))
        .collect()
}

/// Withdraws every notice `issue` keeps live on one of `others`, the unfinished issues it is
/// compared with, as its snapshot is about to be removed: each one's thread is read, so a notice
/// `told` does not record is withdrawn too. Those `told` and `telling` name on other issues are
/// forgotten unedited, as [`compare`] forgets them. An issue whose notices could not be withdrawn
/// stays in `told`, or else in `telling`, for the next clear or publish to try again. The
/// withdrawals are written in `voice`.
pub(crate) fn withdraw_all(
    multica: &Multica,
    issue: &Issue,
    told: &mut BTreeMap<String, Notice>,
    telling: &mut BTreeMap<String, String>,
    others: &[Issue],
    voice: &Voice,
) -> Notices {
    let mut notices = Notices::default();
    let writing = Writing::new(multica);
    for other in others.iter().filter(|other| other.id != issue.id) {
        let id = other.id.as_ref();
        let recorded = told.get(id).cloned().map_or(Record::Nothing, Record::Live);
        let named = recorded != Record::Nothing || telling.contains_key(id);
        match settle(multica, &writing, issue, other, &recorded, &[], voice) {
            Ok((_, act)) => {
                told.remove(id);
                telling.remove(id);
                if let Some(act) = act
                    && (named || act != Act::Forgot)
                {
                    notices.done.push((other.key.clone(), act));
                }
            }
            Err(error) => {
                if !told.contains_key(id) {
                    telling.insert(id.to_owned(), other.key.to_string());
                }
                notices.failed.push((other.key.clone(), error));
            }
        }
    }
    for (id, key) in uncompared([&*told], telling, others) {
        told.remove(&id);
        telling.remove(&id);
        notices.done.push((key, Act::Forgot));
    }
    notices
}

/// `snapshot` as Multica keeps it, forgetting its withdrawn notices first when it does not fit
/// otherwise, each as [`Act::Forgot`] in `notices`: a withdrawn record only saves telling a pair the
/// scopes it told before, so a pair forgotten so that shares scopes again is brought back as found
/// and told all it shares.
///
/// # Errors
///
/// Returns the size of what still does not fit.
pub(crate) fn fitted(snapshot: &mut Snapshot, notices: &mut Notices) -> Result<String, Oversized> {
    match snapshot.written() {
        Err(_) if !snapshot.withdrawn.is_empty() => {
            for (_, notice) in std::mem::take(&mut snapshot.withdrawn) {
                notices
                    .done
                    .push((IssueKey::from(notice.key.as_str()), Act::Forgot));
            }
            snapshot.written()
        }
        written => written,
    }
}

/// The scopes `ours` and `theirs` both name, in order.
pub(crate) fn shared(
    ours: &BTreeMap<Scope, Named>,
    theirs: &BTreeMap<Scope, Named>,
) -> Vec<SharedScope> {
    ours.iter()
        .filter_map(|(scope, here)| {
            theirs.get(scope).map(|there| SharedScope {
                scope: scope.clone(),
                here: *here,
                there: *there,
            })
        })
        .collect()
}

/// Brings the notice `issue` keeps on `other` in line with the scopes they now share, reading
/// `other`'s timeline once: what the snapshot records of it after, and what was done, if anything.
/// `recorded` is what it records before. The pair's notice is the one recorded while it is there,
/// else the latest `issue` left there, whose scopes told are not known.
///
/// - Sharing none withdraws it, with any other of `issue`'s notices there not folded yet, which two
///   publishes posting at once before either recorded its own leave behind ([`withdraw`]).
/// - Sharing scopes posts a notice where there is none, records one found unrecorded, and replies
///   in a live notice's thread with the scopes it has not told.
/// - Sharing scopes again brings a withdrawn notice back: its author edits it to the scopes shared
///   now and reopens its thread, then replies with those it never told. A publisher who did not
///   write it, and so cannot edit it, posts a new one, which is the pair's notice from then on,
///   unless an earlier publish posted one it could not record, which is found and recorded.
///
/// What it posts is written in `voice`.
fn settle(
    multica: &Multica,
    writing: &Writing<'_>,
    issue: &Issue,
    other: &Issue,
    recorded: &Record,
    shared: &[SharedScope],
    voice: &Voice,
) -> Result<(Record, Option<Act>), NoticeError> {
    let timeline = multica.timeline(&other.id)?;
    let record = |comment: &CommentId, scopes: BTreeSet<Scope>| Notice {
        key: other.key.to_string(),
        comment: comment.to_string(),
        scopes,
    };
    let all: BTreeSet<Scope> = shared.iter().map(|shared| shared.scope.clone()).collect();
    let (notice, told, was_recorded) = match recorded.notice().and_then(|recorded| {
        comment_in(&timeline, &recorded.comment)
            .filter(|comment| !comment.deleted)
            .map(|comment| (comment, recorded.scopes.clone()))
    }) {
        Some((comment, told)) => (Some(comment), told, true),
        None => (latest_notice(&timeline, &issue.id), BTreeSet::new(), false),
    };
    if shared.is_empty() {
        let unfolded = unfolded_notices(&timeline, &issue.id);
        for comment in &unfolded {
            withdraw(multica, writing, issue, other, comment, voice)?;
        }
        return Ok(
            match (notice.or(unfolded.first().copied()), unfolded.is_empty()) {
                (None, _) => (Record::Nothing, Some(Act::Forgot)),
                (Some(notice), true) => (Record::Withdrawn(record(&notice.id, told)), None),
                (Some(notice), false) => (
                    Record::Withdrawn(record(&notice.id, told)),
                    Some(Act::Withdrew),
                ),
            },
        );
    }
    let Some(notice) = notice else {
        let posted = multica.comment(&other.id, None, &told_of(issue, shared, voice))?;
        return Ok((Record::Live(record(&posted.id, all)), Some(Act::Told)));
    };
    let new: Vec<SharedScope> = shared
        .iter()
        .filter(|shared| !told.contains(&shared.scope))
        .cloned()
        .collect();
    let scopes: BTreeSet<Scope> = new.iter().map(|new| new.scope.clone()).collect();
    // A notice is withdrawn when its author's edit says so, or when its thread is resolved while
    // the snapshot does not record it live: a reply withdrew it. One recorded live whose thread a
    // person resolved still tells; a reply under it reopens the thread.
    let recorded_live = was_recorded && matches!(recorded, Record::Live(_));
    let withdrawn = state(notice) == Some(WITHDRAWN) || (notice.resolved && !recorded_live);
    if !withdrawn {
        if !was_recorded {
            return Ok((Record::Live(record(&notice.id, all)), Some(Act::Found)));
        }
        if new.is_empty() {
            return Ok((Record::Live(record(&notice.id, told)), None));
        }
        multica.comment_once(
            &other.id,
            Some(&notice.id),
            &grown(issue, &new, voice),
            &reply_key(&notice.id, &scopes),
        )?;
        let told = told.union(&scopes).cloned().collect();
        return Ok((
            Record::Live(record(&notice.id, told)),
            Some(Act::Replied(scopes)),
        ));
    }
    if let Some(found) = live_notices(&timeline, &issue.id)
        .into_iter()
        .find(|live| live.id != notice.id)
    {
        return Ok((Record::Live(record(&found.id, all)), Some(Act::Found)));
    }
    if !writing.can_edit(notice)? {
        let posted = multica.comment(&other.id, None, &told_of(issue, shared, voice))?;
        return Ok((Record::Live(record(&posted.id, all)), Some(Act::Told)));
    }
    // A reply in a resolved thread reopens it and moves the notice's revision on, so the edit,
    // which names the revision read, goes first.
    let revision = notice
        .revision
        .expect("a notice this publish can edit has its revision");
    multica.update_comment(&notice.id, revision, &told_of(issue, shared, voice))?;
    if notice.resolved {
        multica.unresolve_comment(&notice.id)?;
    }
    if !new.is_empty() {
        multica.comment_once(
            &other.id,
            Some(&notice.id),
            &grown(issue, &new, voice),
            &reply_key(&notice.id, &scopes),
        )?;
    }
    let told = told.union(&all).cloned().collect();
    Ok((
        Record::Live(record(&notice.id, told)),
        Some(Act::Renewed(scopes)),
    ))
}

/// Withdraws `notice`, which `issue` left on `other` and whose thread is not folded yet: its author
/// edits it to say the two share no scope, unless it already says so, and anyone else replies so in
/// its thread, once; then the thread is resolved. A withdrawal that edited the notice and could not
/// resolve its thread leaves it unfolded, so the next one resolves it without editing it again.
fn withdraw(
    multica: &Multica,
    writing: &Writing<'_>,
    issue: &Issue,
    other: &Issue,
    notice: &Comment,
    voice: &Voice,
) -> Result<(), NoticeError> {
    if state(notice) != Some(WITHDRAWN) {
        if writing.can_edit(notice)? {
            let revision = notice
                .revision
                .expect("a notice this publish can edit has its revision");
            multica.update_comment(&notice.id, revision, &withdrawn_notice(issue, voice))?;
        } else {
            multica.comment_once(
                &other.id,
                Some(&notice.id),
                &withdrawal(issue, voice),
                &withdrawal_key(notice),
            )?;
        }
    }
    multica.resolve_comment(&notice.id)?;
    Ok(())
}

/// The comment `id` among `timeline`'s.
fn comment_in<'a>(timeline: &'a [TimelineEntry], id: &str) -> Option<&'a Comment> {
    timeline.iter().find_map(|entry| match entry {
        TimelineEntry::Comment(comment) if comment.id.as_ref() == id => Some(comment),
        _ => None,
    })
}

/// Whether `comment` is a scope notice, whose thread tells of another issue's work rather than of
/// the work of the issue it is on.
pub(crate) fn is_notice(comment: &Comment) -> bool {
    marker::last(&comment.content, KIND).is_some()
}

/// The `state` its marker gives `notice`, if it is a scope notice.
fn state(notice: &Comment) -> Option<&str> {
    marker::last(&notice.content, KIND).and_then(|found| marker::field(found.fields, "state"))
}

/// Whether `notice` tells scopes two issues share now: its thread is not folded and it says so.
fn is_live(notice: &Comment) -> bool {
    !notice.resolved && state(notice) == Some(LIVE)
}

/// The scope notices `issue` left in `timeline`, not deleted, latest first.
fn notices_of<'a>(
    timeline: &'a [TimelineEntry],
    issue: &IssueId,
) -> impl Iterator<Item = &'a Comment> {
    let issue = issue.to_string();
    timeline
        .iter()
        .rev()
        .filter_map(|entry| match entry {
            TimelineEntry::Comment(comment) if !comment.deleted => Some(comment),
            _ => None,
        })
        .filter(move |comment| {
            marker::last(&comment.content, KIND)
                .is_some_and(|found| marker::field(found.fields, "issue") == Some(issue.as_str()))
        })
}

/// The latest scope notice `issue` left in `timeline`, live or withdrawn.
fn latest_notice<'a>(timeline: &'a [TimelineEntry], issue: &IssueId) -> Option<&'a Comment> {
    notices_of(timeline, issue).next()
}

/// The notices `issue` keeps live in `timeline`, latest first. One a publish posted and then could
/// not record is found here, and so are two that publishes posting at once left.
fn live_notices<'a>(timeline: &'a [TimelineEntry], issue: &IssueId) -> Vec<&'a Comment> {
    notices_of(timeline, issue)
        .filter(|notice| is_live(notice))
        .collect()
}

/// The notices `issue` left in `timeline` whose thread is not folded, latest first: the live ones,
/// and any a withdrawal edited and could not resolve.
fn unfolded_notices<'a>(timeline: &'a [TimelineEntry], issue: &IssueId) -> Vec<&'a Comment> {
    notices_of(timeline, issue)
        .filter(|notice| !notice.resolved)
        .collect()
}

/// The idempotency key of the reply under `notice` that tells `scopes`, so a publish that posted
/// it and could not record it does not post it again.
fn reply_key(notice: &CommentId, scopes: &BTreeSet<Scope>) -> String {
    let mut text = format!("{KIND} reply {notice}");
    for scope in scopes {
        let _ = write!(text, "\n{scope}");
    }
    sha256::hex(text.as_bytes())
}

/// The idempotency key of the reply that withdraws `notice`, at the revision it is at: a publish
/// that posted it and could not resolve the thread does not post it again, since a reply in an open
/// thread leaves the notice's revision as it is, and a notice brought back and withdrawn again,
/// which its edit and its thread's resolution moved on, gets a reply again.
fn withdrawal_key(notice: &Comment) -> String {
    sha256::hex(format!("{KIND} withdrawal {} {}", notice.id, revision(notice)).as_bytes())
}

/// The reply under `other`'s live notice on this issue, saying it holds no more.
fn ended(other: &IssueKey, voice: &Voice) -> String {
    let text = format!(
        "{}{}\n",
        issue_comment::opening(
            &issue_comment::note(&voice.text.notice_ended(other.as_ref())),
            &[]
        ),
        voice.text.notice_ended_why(),
    );
    with_fact(text, voice)
}

/// The idempotency key of the reply that says the notice `notice` holds no more, at the revision it
/// is at, as [`withdrawal_key`] is.
fn ended_key(notice: &Comment) -> String {
    sha256::hex(format!("{KIND} ended {} {}", notice.id, revision(notice)).as_bytes())
}

/// The revision of `notice` as a key holds it, empty when the timeline gives none.
fn revision(notice: &Comment) -> String {
    notice
        .revision
        .map_or_else(String::new, |revision| revision.to_string())
}

/// The notice telling another issue the scopes it shares with `issue`.
fn told_of(issue: &Issue, shared: &[SharedScope], voice: &Voice) -> String {
    format!(
        "{}{}\n{}\n\n{}{}",
        issue_comment::opening(
            &issue_comment::note(&voice.text.notice_shares(issue.key.as_ref(), shared.len())),
            &[]
        ),
        table(issue, shared, voice.text),
        voice.text.notice_shares_how(),
        voice
            .fact()
            .map_or_else(String::new, |fact| format!("- {fact}\n\n")),
        marker::block(
            KIND,
            &format!(
                "version={VERSION} issue={} state={LIVE}{}",
                issue.id,
                voice.marker_fields()
            )
        ),
    )
}

/// The reply telling the scopes another issue newly shares with `issue`.
fn grown(issue: &Issue, new: &[SharedScope], voice: &Voice) -> String {
    let text = format!(
        "{}{}",
        issue_comment::opening(
            &issue_comment::note(&voice.text.notice_grew(issue.key.as_ref(), new.len())),
            &[]
        ),
        table(issue, new, voice.text),
    );
    with_fact(text, voice)
}

/// What the notice from `issue` says once its author edited it to say the two share no scope.
fn withdrawn_notice(issue: &Issue, voice: &Voice) -> String {
    format!(
        "{}{}\n\n{}{}",
        issue_comment::opening(
            &issue_comment::note(&voice.text.notice_shares_none(issue.key.as_ref())),
            &[]
        ),
        voice.text.notice_shares_none_how(),
        voice
            .fact()
            .map_or_else(String::new, |fact| format!("- {fact}\n\n")),
        marker::block(
            KIND,
            &format!(
                "version={VERSION} issue={} state={WITHDRAWN}{}",
                issue.id,
                voice.marker_fields()
            )
        ),
    )
}

/// What withdrawing the notice from `issue` says in the notice's thread before resolving it, where
/// the publish cannot edit the notice: a reply, which reaches the sessions that already read the
/// notice and the people following it.
fn withdrawal(issue: &Issue, voice: &Voice) -> String {
    let text = format!(
        "{}{}\n",
        issue_comment::opening(
            &issue_comment::note(&voice.text.notice_withdrawn(issue.key.as_ref())),
            &[]
        ),
        voice.text.notice_withdrawn_why(),
    );
    with_fact(text, voice)
}

/// `text`, which ends with a line break, and then where it was posted from, as a paragraph of its
/// own.
fn with_fact(mut text: String, voice: &Voice) -> String {
    if let Some(fact) = voice.fact() {
        let _ = write!(text, "\n- {fact}\n");
    }
    text
}

/// The shared scopes as a table, with when `issue` and the issue it is posted on first named each.
fn table(issue: &Issue, shared: &[SharedScope], text: &Text) -> String {
    let mut table = format!(
        "| {} | {} | {} |\n|---|---|---|\n",
        text.notice_scope(),
        text.notice_named_there(issue_comment::mention(&issue.key, &issue.id)),
        text.notice_named_here(),
    );
    for shared in shared {
        let _ = writeln!(
            table,
            "| `{}` | {} | {} |",
            shared.scope.to_string().replace('|', "\\|"),
            shared.here.cell(text),
            shared.there.cell(text)
        );
    }
    table
}

fn time(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M UTC").to_string()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use coflight_multica::{MetadataValue, Priority, StatusKey};
    use serde_json::json;

    use super::*;
    use crate::agent_cli::tests::{CLAUDE_ID, in_claude_code, in_codex, outside};
    use crate::agent_cli::{RanIn, Sessions};
    use crate::board_text::tests::english;
    use crate::snapshot::{KEY, ScopesFrom};
    use coflight_contract::CommitSha;

    /// A `multica` signed in as the member whose id `me` holds, else `u1`, that answers `issue
    /// timeline <id>` with `timeline-<id>.json`, or none, unless `unreadable-<id>` is there, posts a
    /// comment by saving its content in `posted-<n>`, edits one by saving its content in
    /// `edited-<n>`, and resolves and reopens one. It refuses anything else. Each call is appended
    /// to `calls`.
    const FAKE_MULTICA: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
echo "$*" >> "$dir/calls"
case "$1 $2 $3" in
  "user profile get") printf '{"id": "%s", "name": "Kim"}' "$(cat "$dir/me" 2>/dev/null || echo u1)" ;;
  "issue timeline "*)
    [ -f "$dir/unreadable-$3" ] && { echo "unreadable" >&2; exit 1; }
    cat "$dir/timeline-$3.json" 2>/dev/null || echo '[]' ;;
  "issue comment add")
    n=$(( $(ls "$dir" | grep -c '^posted-') + 1 ))
    cat > "$dir/posted-$n"
    printf '{"id": "c-%s", "revision": 1}' "$n" ;;
  "issue comment update")
    n=$(( $(ls "$dir" | grep -c '^edited-') + 1 ))
    cat > "$dir/edited-$n"
    printf '{"id": "%s", "revision": 2}' "$4" ;;
  "issue comment resolve"|"issue comment unresolve") printf '{"id": "%s"}' "$4" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    fn fake(root: &Path) -> Multica {
        let path = root.join("multica");
        fs::write(&path, FAKE_MULTICA).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        Multica::new(path)
    }

    fn at(minute: i64) -> Timestamp {
        "2026-12-04T10:00:00Z".parse::<Timestamp>().unwrap()
            + jiff::SignedDuration::from_mins(minute)
    }

    fn scope(name: &str) -> Scope {
        Scope::of_line(name).unwrap().unwrap()
    }

    /// A snapshot that named `scopes` first at the minutes given.
    fn snapshot(scopes: &[(&str, i64)]) -> Snapshot {
        Snapshot {
            published_at: at(0),
            base: CommitSha::parse(&"a".repeat(40)).expect("a full hash"),
            scopes: scopes
                .iter()
                .map(|(name, minute)| (scope(name), at(*minute)))
                .collect(),
            scopes_from: ScopesFrom::Command,
            sessions: Sessions::default(),
            told: BTreeMap::new(),
            withdrawn: BTreeMap::new(),
            telling: BTreeMap::new(),
        }
    }

    fn issue(number: u32, published: Option<&Snapshot>) -> Issue {
        Issue {
            id: IssueId::from(format!("issue-{number}").as_str()),
            key: IssueKey::from(format!("APP-{number}").as_str()),
            number: coflight_multica::IssueNumber::from(number),
            title: String::new(),
            description: String::new(),
            status: StatusKey::from("todo"),
            project: None,
            priority: Priority::None,
            assignee: None,
            parent: None,
            stage: None,
            blockers: Vec::new(),
            dependents: None,
            last_activity_at: None,
            revision: None,
            labels: Vec::new(),
            metadata: published
                .map(|published| {
                    (
                        KEY.to_owned(),
                        MetadataValue::String(serde_json::to_string(published).unwrap()),
                    )
                })
                .into_iter()
                .collect(),
        }
    }

    fn calls(root: &Path) -> String {
        fs::read_to_string(root.join("calls")).unwrap_or_default()
    }

    /// `issue-3`'s timeline holding `comments`: id, content and whether its thread is resolved on
    /// it.
    fn timeline(root: &Path, comments: &[(&str, &str, bool)]) {
        let entries: Vec<_> = comments
            .iter()
            .map(|(id, content, resolved)| {
                json!({"type": "comment", "id": id, "actor_type": "member", "actor_id": "u1",
                    "created_at": "2026-12-04T10:00:00Z", "updated_at": "2026-12-04T10:00:00Z",
                    "content": content, "revision": 1,
                    "resolved_at": resolved.then_some("2026-12-04T10:30:00Z")})
            })
            .collect();
        fs::write(
            root.join("timeline-issue-3.json"),
            serde_json::to_string(&entries).unwrap(),
        )
        .unwrap();
    }

    /// Asserts that `made`, calls in order, withdrew the notice `notice` from `APP-1` by editing
    /// it to say the two share none and then resolving its thread, and posted nothing.
    fn assert_withdrawn(made: &str, notice: &str) {
        let edit = made
            .lines()
            .position(|call| {
                call.starts_with(&format!(
                    "issue comment update {notice} --expected-revision "
                ))
            })
            .unwrap_or_else(|| panic!("no edit of {notice}: {made}"));
        assert_eq!(
            made.lines().nth(edit + 1),
            Some(format!("issue comment resolve {notice} --output json").as_str()),
            "{notice} was not resolved after its edit: {made}"
        );
        assert!(
            !made.contains("issue comment add"),
            "a comment was posted: {made}"
        );
    }

    /// Asserts that `made`, calls in order, withdrew the notice `notice` from `APP-1` by a reply
    /// in its thread, which carries no marker, and then its thread resolved, and edited nothing.
    fn assert_withdrawn_by_reply(root: &Path, made: &str, notice: &str) {
        let reply = made
            .lines()
            .position(|call| {
                let words: Vec<&str> = call.split(' ').collect();
                call.starts_with("issue comment add issue-3 ")
                    && words.windows(2).any(|pair| pair == ["--parent", notice])
                    && words.contains(&"--idempotency-key")
            })
            .unwrap_or_else(|| panic!("no reply under {notice}: {made}"));
        assert_eq!(
            made.lines().nth(reply + 1),
            Some(format!("issue comment resolve {notice} --output json").as_str()),
            "{notice} was not resolved after its reply: {made}"
        );
        assert!(
            !made.contains("comment update"),
            "a notice was edited: {made}"
        );
        let replies = fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("posted-")
            })
            .max()
            .unwrap();
        let reply = fs::read_to_string(replies).unwrap();
        assert!(
            reply.starts_with("/note This withdraws the notice that the work on APP-1 shares scopes with this issue.\n")
                && !reply.contains("```coflight"),
            "{reply}"
        );
    }

    #[test]
    fn a_pair_is_told_once_replied_to_as_it_shares_more_and_withdrawn_when_it_shares_none() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0), ("db:orders", 1), ("web:cart", 2)]);
        let theirs = |scopes: &[(&str, i64)]| [issue(3, Some(&snapshot(scopes)))];

        let notices = compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5)]),
            &english(RanIn::Run),
        );
        assert_eq!(notices.done, [(IssueKey::from("APP-3"), Act::Told)]);
        assert_eq!(notices.sharing[0].scopes[0].there.at, at(5));
        let posted = fs::read_to_string(root.join("posted-1")).unwrap();
        assert!(
            posted.starts_with("/note The work on APP-1 touches 1 scope this issue touches too.\n\n| Scope | First named on [APP-1](mention://issue/issue-1) | First named on this issue |\n|---|---|---|\n| `api:orders` | 2026-12-04 10:00 UTC | 2026-12-04 10:05 UTC |\n")
                && posted.ends_with("scope-notice version=0 issue=issue-1 state=live\n```\n"),
            "{posted}"
        );
        assert!(
            posted.contains("one they no longer share is not."),
            "{posted}"
        );
        assert_eq!(ours.told["issue-3"].comment, "c-1");
        timeline(root, &[("c-1", &posted, false)]);

        let before = calls(root);
        compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5)]),
            &english(RanIn::Run),
        );
        assert_eq!(calls(root), before, "an unchanged pair asked Multica");

        let both = theirs(&[("api:orders", 5), ("db:orders", 8)]);
        let notices = compare(&multica, &this, &mut ours, &both, &english(RanIn::Run));
        assert_eq!(
            notices.done,
            [(
                IssueKey::from("APP-3"),
                Act::Replied([scope("db:orders")].into())
            )]
        );
        let reply = calls(root).lines().last().unwrap().to_owned();
        assert!(
            reply.contains("--parent c-1") && reply.contains("--idempotency-key "),
            "{reply}"
        );
        assert!(
            fs::read_to_string(root.join("posted-2"))
                .unwrap()
                .starts_with("/note This issue shares 1 more scope with the work on APP-1.\n"),
        );

        let before = calls(root);
        compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5)]),
            &english(RanIn::Run),
        );
        assert_eq!(calls(root), before, "sharing fewer scopes was told");

        let before = calls(root);
        let notices = compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("ui:cart", 5)]),
            &english(RanIn::Run),
        );
        assert_eq!(notices.done, [(IssueKey::from("APP-3"), Act::Withdrew)]);
        let made = &calls(root)[before.len()..];
        assert!(
            made.contains("issue comment update c-1 --expected-revision 1 --content-stdin")
                && made.ends_with("issue comment resolve c-1 --output json\n")
                && !made.contains("issue comment add"),
            "{made}"
        );
        let withdrawn = fs::read_to_string(root.join("edited-1")).unwrap();
        assert!(
            withdrawn.starts_with("/note The work on APP-1 shares no scope with this issue now.\n")
                && withdrawn
                    .ends_with("scope-notice version=0 issue=issue-1 state=withdrawn\n```\n"),
            "{withdrawn}"
        );
        assert!(ours.told.is_empty());
        assert_eq!(ours.withdrawn["issue-3"].comment, "c-1");
    }

    #[test]
    fn a_withdrawn_notice_is_brought_back_by_its_author_and_tells_only_scopes_never_told() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0), ("db:orders", 1), ("web:cart", 2)]);
        let theirs = |scopes: &[(&str, i64)]| [issue(3, Some(&snapshot(scopes)))];
        ours.withdrawn.insert(
            "issue-3".to_owned(),
            Notice {
                key: "APP-3".to_owned(),
                comment: "c-1".to_owned(),
                scopes: [scope("api:orders"), scope("db:orders")].into(),
            },
        );
        let withdrawn = format!(
            "/note …\n```coflight\nscope-notice version=0 issue=issue-1 state={WITHDRAWN}\n```\n"
        );
        timeline(root, &[("c-1", &withdrawn, true)]);

        let before = calls(root);
        compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("ui:cart", 5)]),
            &english(RanIn::Run),
        );
        assert_eq!(
            calls(root),
            before,
            "a withdrawn pair sharing none asked Multica"
        );

        let before = calls(root);
        let notices = compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5), ("web:cart", 9)]),
            &english(RanIn::Run),
        );
        assert_eq!(
            notices.done,
            [(
                IssueKey::from("APP-3"),
                Act::Renewed([scope("web:cart")].into())
            )]
        );
        let made = &calls(root)[before.len()..];
        let (replied, edited, reopened) = (
            made.find("issue comment add issue-3 ").unwrap(),
            made.find("issue comment update c-1 ").unwrap(),
            made.find("issue comment unresolve c-1 ").unwrap(),
        );
        assert!(edited < reopened && reopened < replied, "{made}");
        assert!(
            fs::read_to_string(root.join("posted-1"))
                .unwrap()
                .starts_with("/note This issue shares 1 more scope with the work on APP-1.\n"),
        );
        let renewed = fs::read_to_string(root.join("edited-1")).unwrap();
        assert!(
            renewed
                .starts_with("/note The work on APP-1 touches 2 scopes this issue touches too.\n")
                && renewed.ends_with("state=live\n```\n"),
            "{renewed}"
        );
        assert_eq!(ours.told["issue-3"].comment, "c-1");
        assert!(ours.withdrawn.is_empty());
        timeline(root, &[("c-1", &renewed, false)]);

        let before = calls(root);
        compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5), ("db:orders", 8)]),
            &english(RanIn::Run),
        );
        assert_eq!(calls(root), before, "a scope told before was told again");
    }

    #[test]
    fn a_notice_recorded_withdrawn_and_found_live_is_kept_without_a_word_when_it_told_every_scope()
    {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0)]);
        ours.withdrawn.insert(
            "issue-3".to_owned(),
            Notice {
                key: "APP-3".to_owned(),
                comment: "c-1".to_owned(),
                scopes: [scope("api:orders")].into(),
            },
        );
        let reopened =
            "/note …\n```coflight\nscope-notice version=0 issue=issue-1 state=live\n```\n";
        timeline(root, &[("c-1", reopened, false)]);

        let notices = compare(
            &multica,
            &this,
            &mut ours,
            &[issue(3, Some(&snapshot(&[("api:orders", 5)])))],
            &english(RanIn::Run),
        );
        assert!(notices.done.is_empty() && notices.failed.is_empty());
        assert!(!calls(root).contains("issue comment"), "{}", calls(root));
        assert_eq!(ours.told["issue-3"].comment, "c-1");
        assert!(ours.withdrawn.is_empty());
    }

    #[test]
    fn a_publisher_that_cannot_edit_records_a_notice_an_earlier_one_posted_and_could_not_record() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        fs::write(root.join("me"), "u2").unwrap();
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0)]);
        let withdrawn = Notice {
            key: "APP-3".to_owned(),
            comment: "c-1".to_owned(),
            scopes: [scope("api:orders")].into(),
        };
        ours.withdrawn.insert("issue-3".to_owned(), withdrawn);
        let theirs = [issue(3, Some(&snapshot(&[("api:orders", 5)])))];
        assert!(intend(&this, &mut ours, &theirs));
        assert!(ours.telling.contains_key("issue-3"));
        let live = "/note …\n```coflight\nscope-notice version=0 issue=issue-1 state=live\n```\n";
        timeline(root, &[("c-1", live, true), ("c-5", live, false)]);

        let notices = compare(&multica, &this, &mut ours, &theirs, &english(RanIn::Run));
        assert_eq!(notices.done, [(IssueKey::from("APP-3"), Act::Found)]);
        assert_eq!(ours.told["issue-3"].comment, "c-5");
        assert!(ours.telling.is_empty() && !calls(root).contains("issue comment"));
    }

    #[test]
    fn a_live_notice_a_person_resolved_takes_a_reply_for_a_new_scope_and_is_not_edited() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0), ("db:orders", 1)]);
        let told = Notice {
            key: "APP-3".to_owned(),
            comment: "c-1".to_owned(),
            scopes: [scope("api:orders")].into(),
        };
        ours.told.insert("issue-3".to_owned(), told);
        let live = "/note …\n```coflight\nscope-notice version=0 issue=issue-1 state=live\n```\n";
        timeline(root, &[("c-1", live, true)]);

        let theirs = [issue(
            3,
            Some(&snapshot(&[("api:orders", 5), ("db:orders", 6)])),
        )];
        let notices = compare(&multica, &this, &mut ours, &theirs, &english(RanIn::Run));
        assert_eq!(
            notices.done,
            [(
                IssueKey::from("APP-3"),
                Act::Replied([scope("db:orders")].into())
            )]
        );
        let made = calls(root);
        assert!(
            made.contains("issue comment add issue-3 ")
                && !made.contains("comment update")
                && !made.contains("unresolve"),
            "{made}"
        );
    }

    #[test]
    fn a_withdrawal_reply_is_keyed_by_the_notice_s_revision() {
        let notice = |revision| Comment {
            id: CommentId::from("c-1"),
            author: coflight_multica::Actor::System,
            parent: None,
            content: String::new(),
            created_at: at(0),
            updated_at: at(0),
            deleted: false,
            resolved: false,
            revision: Some(revision),
        };
        assert_eq!(withdrawal_key(&notice(1)), withdrawal_key(&notice(1)));
        assert_ne!(withdrawal_key(&notice(1)), withdrawal_key(&notice(3)));
        assert_ne!(ended_key(&notice(1)), ended_key(&notice(3)));
    }

    #[test]
    fn a_snapshot_too_large_forgets_its_withdrawn_notices_and_says_so() {
        let mut ours = snapshot(&[("api:orders", 0)]);
        for number in 0..40 {
            let scopes = (0..3)
                .map(|n| {
                    scope(&format!(
                        "migration:chain-of-the-orders-service-{number}-{n}"
                    ))
                })
                .collect();
            let notice = Notice {
                key: format!("APP-{number}"),
                comment: format!("comment-{number:036}"),
                scopes,
            };
            ours.withdrawn.insert(format!("issue-{number:036}"), notice);
        }
        assert!(ours.written().is_err());
        let mut notices = Notices::default();
        assert!(fitted(&mut ours, &mut notices).is_ok());
        assert!(ours.withdrawn.is_empty());
        assert_eq!(notices.done.len(), 40);
        assert!(notices.done.iter().all(|(_, act)| *act == Act::Forgot));
    }

    #[test]
    fn a_notice_another_wrote_is_withdrawn_by_a_reply_and_told_again_in_a_new_one() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        fs::write(root.join("me"), "u2").unwrap();
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0)]);
        let theirs = |scopes: &[(&str, i64)]| [issue(3, Some(&snapshot(scopes)))];
        compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5)]),
            &english(RanIn::Run),
        );
        let posted = fs::read_to_string(root.join("posted-1")).unwrap();
        timeline(root, &[("c-1", &posted, false)]);

        let before = calls(root);
        compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[]),
            &english(RanIn::Run),
        );
        assert_withdrawn_by_reply(root, &calls(root)[before.len()..], "c-1");
        assert_eq!(ours.withdrawn["issue-3"].comment, "c-1");

        timeline(root, &[("c-1", &posted, true)]);
        let notices = compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5)]),
            &english(RanIn::Run),
        );
        assert_eq!(notices.done, [(IssueKey::from("APP-3"), Act::Told)]);
        assert_eq!(ours.told["issue-3"].comment, "c-3");
        assert!(ours.withdrawn.is_empty() && !calls(root).contains("comment update"));
    }

    #[test]
    fn a_notice_and_its_replies_say_which_agent_session_each_was_posted_from() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0), ("db:orders", 1)]);
        let theirs = |scopes: &[(&str, i64)]| [issue(3, Some(&snapshot(scopes)))];
        let posted = |n: u32| fs::read_to_string(root.join(format!("posted-{n}"))).unwrap();

        compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5)]),
            &english(in_claude_code()),
        );
        let notice = posted(1);
        assert!(
            notice.ends_with(&format!(
                "this notice says so.\n\n- Session: Claude Code `1a5b3c47`\n\n```coflight\nscope-notice version=0 issue=issue-1 state=live claude_code={CLAUDE_ID}\n```\n"
            )),
            "{notice}"
        );
        timeline(root, &[("c-1", &notice, false)]);

        let both = theirs(&[("api:orders", 5), ("db:orders", 8)]);
        compare(&multica, &this, &mut ours, &both, &english(in_codex()));
        assert!(
            posted(2).ends_with(" |\n\n- Session: Codex `3a4b5c6d`\n"),
            "{}",
            posted(2)
        );
        let none = theirs(&[("ui:cart", 5)]);
        compare(&multica, &this, &mut ours, &none, &english(in_codex()));
        let edited = fs::read_to_string(root.join("edited-1")).unwrap();
        assert!(
            edited.contains(
                "shows them again.\n\n- Session: Codex `3a4b5c6d`\n\n```coflight\nscope-notice version=0 issue=issue-1 state=withdrawn "
            ),
            "{edited}"
        );
        fs::write(root.join("me"), "u2").unwrap();
        timeline(root, &[("c-1", &notice, false)]);
        let mut ours = snapshot(&[("api:orders", 0)]);
        compare(
            &multica,
            &this,
            &mut ours,
            &theirs(&[("api:orders", 5)]),
            &english(outside()),
        );
        compare(&multica, &this, &mut ours, &none, &english(outside()));
        assert!(
            posted(3).ends_with("share no scope now.\n"),
            "{}",
            posted(3)
        );
    }

    #[test]
    fn an_unreadable_snapshot_is_left_alone_a_removed_one_withdraws_and_a_notice_left_unrecorded_is_found()
     {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0)]);
        timeline(
            root,
            &[(
                "c-9",
                "/note APP-1 …\n```coflight\nscope-notice version=0 issue=issue-1 state=live\n```\n",
                false,
            )],
        );

        let found = compare(
            &multica,
            &this,
            &mut ours,
            &[issue(3, Some(&snapshot(&[("api:orders", 5)])))],
            &english(RanIn::Run),
        );
        assert_eq!(found.done, [(IssueKey::from("APP-3"), Act::Found)]);
        assert_eq!(ours.told["issue-3"].comment, "c-9");
        assert!(!root.join("posted-1").exists());

        let mut unreadable = issue(3, None);
        unreadable
            .metadata
            .insert(KEY.to_owned(), MetadataValue::String("{}".to_owned()));
        let before = calls(root);
        compare(
            &multica,
            &this,
            &mut ours,
            &[unreadable],
            &english(RanIn::Run),
        );
        assert_eq!(calls(root), before, "an unreadable snapshot was compared");
        assert!(ours.told.contains_key("issue-3"));

        let before = calls(root);
        let removed = compare(
            &multica,
            &this,
            &mut ours,
            &[issue(3, None)],
            &english(RanIn::Run),
        );
        assert_eq!(removed.done, [(IssueKey::from("APP-3"), Act::Withdrew)]);
        assert_withdrawn(&calls(root)[before.len()..], "c-9");
    }

    #[test]
    fn a_notice_set_out_to_be_posted_is_looked_for_and_clear_withdraws_notices_nothing_records() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let live = "/note …\n```coflight\nscope-notice version=0 issue=issue-1 state=live\n```\n";
        let mut ours = snapshot(&[("api:orders", 0)]);
        let sharing = issue(3, Some(&snapshot(&[("api:orders", 5)])));
        let telling_3 = BTreeMap::from([("issue-3".to_owned(), "APP-3".to_owned())]);

        assert!(intend(&this, &mut ours, std::slice::from_ref(&sharing)));
        assert_eq!(ours.telling, telling_3);
        assert!(!intend(&this, &mut ours, std::slice::from_ref(&sharing)));

        // The notice was posted and the snapshot recording it was not written; then the two parted.
        timeline(root, &[("c-9", live, false)]);
        let before = calls(root);
        let parted = compare(
            &multica,
            &this,
            &mut ours,
            &[issue(3, Some(&snapshot(&[("ui:cart", 5)])))],
            &english(RanIn::Run),
        );
        assert_eq!(parted.done, [(IssueKey::from("APP-3"), Act::Withdrew)]);
        assert_withdrawn(&calls(root)[before.len()..], "c-9");
        assert!(ours.telling.is_empty() && ours.told.is_empty());

        timeline(root, &[("c-10", live, false)]);
        let (mut told, mut telling) = (BTreeMap::new(), BTreeMap::new());
        let before = calls(root);
        let cleared = withdraw_all(
            &multica,
            &this,
            &mut told,
            &mut telling,
            &[sharing.clone(), issue(4, None)],
            &english(RanIn::Run),
        );
        assert_eq!(cleared.done, [(IssueKey::from("APP-3"), Act::Withdrew)]);
        assert_withdrawn(&calls(root)[before.len()..], "c-10");

        fs::write(root.join("unreadable-issue-3"), "").unwrap();
        let unread = withdraw_all(
            &multica,
            &this,
            &mut told,
            &mut telling,
            &[sharing],
            &english(RanIn::Run),
        );
        assert_eq!(unread.failed.len(), 1);
        assert_eq!(telling, telling_3);
    }

    /// `issue` declaring `scopes` planned, each first at the minute given.
    fn planning(mut issue: Issue, scopes: &[(&str, i64)]) -> Issue {
        let planned = crate::planned_scopes::PlannedScopes {
            scopes: scopes
                .iter()
                .map(|(name, minute)| (scope(name), at(*minute)))
                .collect(),
        };
        issue.metadata.insert(
            crate::planned_scopes::KEY.to_owned(),
            MetadataValue::String(serde_json::to_string(&planned).unwrap()),
        );
        issue
    }

    #[test]
    fn an_issue_that_only_plans_a_scope_is_told_and_a_planned_scope_it_starts_changing_is_not_told_again()
     {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0)]);

        let told = compare(
            &multica,
            &this,
            &mut ours,
            &[planning(issue(3, None), &[("api:orders", 2)])],
            &english(RanIn::Run),
        );
        assert_eq!(told.done, [(IssueKey::from("APP-3"), Act::Told)]);
        let shared = &told.sharing[0].scopes[0];
        assert_eq!(
            (shared.here.how, shared.there),
            (
                Naming::Changed,
                Named {
                    at: at(2),
                    how: Naming::Planned
                }
            )
        );
        let notice = fs::read_to_string(root.join("posted-1")).unwrap();
        assert!(
            notice.contains(
                "| `api:orders` | 2026-12-04 10:00 UTC | 2026-12-04 10:02 UTC (planned) |"
            ),
            "{notice}"
        );

        let before = calls(root);
        let changing = planning(
            issue(3, Some(&snapshot(&[("api:orders", 7)]))),
            &[("api:orders", 2)],
        );
        let moved = compare(
            &multica,
            &this,
            &mut ours,
            &[changing],
            &english(RanIn::Run),
        );
        assert!(moved.done.is_empty(), "{:?}", moved.done);
        assert_eq!(moved.sharing[0].scopes[0].there.how, Naming::Changed);
        assert_eq!(
            calls(root),
            before,
            "a planned scope it started changing was told again"
        );

        timeline(
            root,
            &[(
                "c-1",
                "/note …\n```coflight\nscope-notice version=0 issue=issue-1 state=live\n```\n",
                false,
            )],
        );
        let dropped = compare(
            &multica,
            &this,
            &mut ours,
            &[planning(issue(3, None), &[])],
            &english(RanIn::Run),
        );
        assert_eq!(dropped.done, [(IssueKey::from("APP-3"), Act::Withdrew)]);

        let mut ours = snapshot(&[]);
        let planner = planning(issue(1, None), &[("ui:cart", 1)]);
        let planned_here = compare(
            &multica,
            &planner,
            &mut ours,
            &[issue(4, Some(&snapshot(&[("ui:cart", 5)])))],
            &english(RanIn::Run),
        );
        assert_eq!(planned_here.sharing[0].scopes[0].here.how, Naming::Planned);
    }

    #[test]
    fn sharing_nothing_withdraws_every_notice_left_live_and_a_resolved_one_is_not_found_live() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0)]);
        let live = |issue: &str| {
            format!("/note …\n```coflight\nscope-notice version=0 issue={issue} state=live\n```\n")
        };
        ours.told.insert(
            "issue-3".to_owned(),
            Notice {
                key: "APP-3".to_owned(),
                comment: "c-1".to_owned(),
                scopes: [scope("api:orders")].into(),
            },
        );
        // c-2 is the notice a second publish of APP-1 posted at once with c-1, before either was
        // recorded; c-3 is one a person resolved, and c-4 is another issue's.
        timeline(
            root,
            &[
                ("c-1", &live("issue-1"), false),
                ("c-2", &live("issue-1"), false),
                ("c-3", &live("issue-1"), true),
                ("c-4", &live("issue-5"), false),
            ],
        );

        let withdrawn = compare(
            &multica,
            &this,
            &mut ours,
            &[issue(3, Some(&snapshot(&[("ui:cart", 5)])))],
            &english(RanIn::Run),
        );
        assert_eq!(withdrawn.done, [(IssueKey::from("APP-3"), Act::Withdrew)]);
        let made = calls(root);
        assert_withdrawn(&made, "c-1");
        assert_withdrawn(&made, "c-2");
        assert!(
            !made.contains("c-3") && !made.contains("c-4"),
            "a notice that was not live, or not this issue's, was withdrawn: {made}"
        );
        assert!(ours.told.is_empty());
        assert_eq!(ours.withdrawn["issue-3"].comment, "c-1");

        timeline(
            root,
            &[
                ("c-1", &live("issue-1"), true),
                ("c-3", &live("issue-1"), true),
            ],
        );
        let before = calls(root);
        let told = compare(
            &multica,
            &this,
            &mut ours,
            &[issue(3, Some(&snapshot(&[("api:orders", 5)])))],
            &english(RanIn::Run),
        );
        assert_eq!(
            told.done,
            [(IssueKey::from("APP-3"), Act::Renewed(BTreeSet::new()))]
        );
        let made = &calls(root)[before.len()..];
        assert!(
            made.contains("issue comment update c-1 ")
                && made.contains("issue comment unresolve c-1 ")
                && !made.contains("issue comment add"),
            "{made}"
        );
        assert_eq!(ours.told["issue-3"].comment, "c-1");
    }

    #[test]
    fn a_notice_on_an_issue_no_longer_compared_is_forgotten_unedited_its_own_notice_here_is_answered_and_a_deleted_one_is_told_again()
     {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let multica = fake(root);
        let this = issue(1, None);
        let mut ours = snapshot(&[("api:orders", 0), ("db:orders", 0)]);
        let notice = |comment: &str| Notice {
            key: "APP-3".to_owned(),
            comment: comment.to_owned(),
            scopes: [scope("api:orders")].into(),
        };
        ours.told.insert("issue-3".to_owned(), notice("c-gone"));

        let again = compare(
            &multica,
            &this,
            &mut ours,
            &[issue(
                3,
                Some(&snapshot(&[("api:orders", 5), ("db:orders", 5)])),
            )],
            &english(RanIn::Run),
        );
        assert_eq!(again.done, [(IssueKey::from("APP-3"), Act::Told)]);
        assert!(
            fs::read_to_string(root.join("posted-1"))
                .unwrap()
                .contains("touches 2 scopes"),
        );

        ours.told.insert(
            "issue-8".to_owned(),
            Notice {
                key: "APP-8".to_owned(),
                ..notice("c-7")
            },
        );
        fs::write(root.join("timeline-issue-1.json"), "not a timeline").unwrap();
        let unread = compare(&multica, &this, &mut ours, &[], &english(RanIn::Run));
        assert_eq!(unread.done, []);
        assert_eq!(unread.failed.len(), 2, "{unread:?}");
        assert_eq!(
            ours.told.len(),
            2,
            "a notice whose issue's reply was not posted is kept for the next publish"
        );

        // APP-8's own notice on this issue, which its publishes no longer withdraw.
        fs::write(
            root.join("timeline-issue-1.json"),
            json!([{"type": "comment", "id": "c-8", "actor_type": "member", "actor_id": "u2",
                "created_at": "2026-12-04T10:00:00Z", "updated_at": "2026-12-04T10:00:00Z",
                "content": "/note APP-8 …\n```coflight\nscope-notice version=0 issue=issue-8 state=live\n```\n",
                "revision": 1}])
            .to_string(),
        )
        .unwrap();
        let before = calls(root);
        let forgotten = compare(&multica, &this, &mut ours, &[], &english(RanIn::Run));
        assert_eq!(
            forgotten.done,
            [
                (IssueKey::from("APP-3"), Act::Forgot),
                (IssueKey::from("APP-8"), Act::Ended)
            ]
        );
        assert!(ours.told.is_empty());
        let made = calls(root)[before.len()..].to_owned();
        assert!(
            !made.contains("comment update"),
            "a notice no longer compared was edited: {made}"
        );
        assert_eq!(made.matches("issue comment add").count(), 1, "{made}");
        assert!(made.contains("issue comment add issue-1 ") && made.contains("--parent c-8"));
        assert!(
            made.ends_with("issue comment resolve c-8 --output json\n"),
            "{made}"
        );
        assert!(
            fs::read_to_string(root.join("posted-2"))
                .unwrap()
                .starts_with("/note The scope notice from APP-8 no longer holds.")
        );
    }
}
