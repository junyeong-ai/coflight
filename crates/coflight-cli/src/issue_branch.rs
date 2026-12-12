//! The issue's branch, where an issue's work goes. An issue records it in its metadata, with the
//! repository it is in, when its work starts, and every reader reads it there: a checkout finds its
//! issue by the branch it is on in its repository. A local session records the branch it is on; a
//! Multica run follows the branch its issue records, or the one Coflight names for the issue.

use coflight_multica::{
    Issue, IssueId, IssueKey, MetadataValue, Multica, MulticaError, RepositoryIdentity,
    StatusCatalog, StatusKey,
};

use crate::git::{Git, GitError, Standing};

/// The metadata key an issue records its branch under.
const BRANCH_KEY: &str = "coflight.branch";
/// The metadata key an issue records its branch's repository under.
const REPOSITORY_KEY: &str = "coflight.repository";

/// The branch Coflight names for the issue `key` when a run starts its work, since nobody named one.
pub(crate) fn default_name(key: &IssueKey) -> String {
    format!("coflight/{key}")
}

/// The branch `issue` records, or `None` when it records none yet.
pub(crate) fn recorded(issue: &Issue) -> Result<Option<&str>, BranchError> {
    recorded_text(issue, BRANCH_KEY)
}

/// Whether `issue` records a branch. A record that cannot be read counts as one: work holds the
/// issue, and nothing that only an issue with no branch takes is written over it.
pub(crate) fn records_one(issue: &Issue) -> bool {
    !matches!(recorded(issue), Ok(None))
}

/// The repository `issue` records its branch in, or `None` when it records none, as an issue linked
/// before repositories were recorded does.
pub(crate) fn recorded_repository(
    issue: &Issue,
) -> Result<Option<RepositoryIdentity>, BranchError> {
    Ok(recorded_text(issue, REPOSITORY_KEY)?.map(RepositoryIdentity::recorded))
}

fn recorded_text<'a>(
    issue: &'a Issue,
    metadata: &'static str,
) -> Result<Option<&'a str>, BranchError> {
    match issue.metadata.get(metadata) {
        None => Ok(None),
        Some(MetadataValue::String(text)) if !text.is_empty() => Ok(Some(text)),
        Some(_) => Err(BranchError::Unreadable {
            key: issue.key.clone(),
            metadata,
        }),
    }
}

/// The issues in one of `statuses` that record their branch in `repository`, in any project.
pub(crate) fn recording(
    multica: &Multica,
    repository: &RepositoryIdentity,
    statuses: &[StatusKey],
) -> Result<Vec<Issue>, MulticaError> {
    multica.issues_with_metadata(REPOSITORY_KEY, repository.as_str(), statuses)
}

/// Whether `issue`'s branch may be in `repository`: it records `repository`, or no repository or
/// one that cannot be read, so that its branch could be there.
fn may_be_in(issue: &Issue, repository: &RepositoryIdentity) -> bool {
    !matches!(recorded_repository(issue), Ok(Some(recorded)) if recorded != *repository)
}

/// Refuses to work on `issue` in a checkout of `repository` when it records its branch in another.
pub(crate) fn in_repository(
    issue: &Issue,
    repository: &RepositoryIdentity,
) -> Result<(), BranchError> {
    match recorded_repository(issue)? {
        Some(recorded) if recorded != *repository => Err(BranchError::OtherRepository {
            key: issue.key.clone(),
            recorded,
            here: repository.clone(),
        }),
        _ => Ok(()),
    }
}

/// Records on `issue` what it lacks of `branch` and `repository`: both when it records no branch
/// yet, and the repository alone when it was linked before repositories were recorded. The
/// repository goes first, so an issue seen recording a branch records its repository too.
///
/// A branch recorded now is read again among the unfinished issues that record it in `repository`,
/// since two checkouts that claimed it at once both recorded it: Multica writes metadata without
/// conditions. The issue with the lowest number holds the branch. Of two such calls, the one that
/// reads last sees both records, so whichever it is removes the record that lost, its own or the
/// other's, and one record remains in either order. When `issue` lost, its record is removed and it
/// is refused as [`BranchError::Taken`]. A losing record without a repository is left, since its
/// branch may be another repository's. When the other's losing record cannot be removed, `issue`
/// withdraws its own, so the other's alone remains and keeps the branch; when neither can be, the
/// two records stay and [`sole`] refuses both until a person removes one.
pub(crate) fn record(
    multica: &Multica,
    issue: &Issue,
    branch: &str,
    repository: &RepositoryIdentity,
) -> Result<(), BranchError> {
    record_repository(multica, issue, repository)?;
    if issue.metadata.contains_key(BRANCH_KEY) {
        return Ok(());
    }
    multica.set_metadata(&issue.id, BRANCH_KEY, branch)?;
    let others: Vec<Issue> = multica
        .issues_with_metadata(BRANCH_KEY, branch, &multica.status_catalog()?.unfinished())?
        .into_iter()
        .filter(|other| other.id != issue.id && may_be_in(other, repository))
        .collect();
    if let Some(holder) = others
        .iter()
        .filter(|other| other.number < issue.number)
        .min_by_key(|other| other.number)
    {
        return Err(match multica.delete_metadata(&issue.id, BRANCH_KEY) {
            Ok(()) => BranchError::Taken {
                branch: branch.to_owned(),
                holder: holder.key.clone(),
            },
            Err(cause) => BranchError::Unsettled {
                branch: branch.to_owned(),
                keys: vec![holder.key.clone(), issue.key.clone()],
                cause: Box::new(cause),
            },
        });
    }
    for lost in others.iter().filter(
        |other| matches!(recorded_repository(other), Ok(Some(recorded)) if recorded == *repository),
    ) {
        if let Err(cause) = multica.delete_metadata(&lost.id, BRANCH_KEY) {
            return Err(match multica.delete_metadata(&issue.id, BRANCH_KEY) {
                Ok(()) => BranchError::Withdrawn {
                    branch: branch.to_owned(),
                    key: issue.key.clone(),
                    holder: lost.key.clone(),
                    cause: Box::new(cause),
                },
                Err(_) => BranchError::Unsettled {
                    branch: branch.to_owned(),
                    keys: vec![issue.key.clone(), lost.key.clone()],
                    cause: Box::new(cause),
                },
            });
        }
    }
    Ok(())
}

/// Records `repository` on `issue` when it records none, so that the issue is read among those of
/// the repository ([`recording`]).
pub(crate) fn record_repository(
    multica: &Multica,
    issue: &Issue,
    repository: &RepositoryIdentity,
) -> Result<(), MulticaError> {
    if issue.metadata.contains_key(REPOSITORY_KEY) {
        return Ok(());
    }
    multica.set_metadata(&issue.id, REPOSITORY_KEY, repository.as_str())
}

/// Moves `issue`'s record from the branch it records to `branch`, as [`record`] records a first
/// one: an issue that recorded `branch` at the same moment with a lower number keeps it, and `issue`
/// is then left recording no branch.
pub(crate) fn rebind(
    multica: &Multica,
    issue: &Issue,
    branch: &str,
    repository: &RepositoryIdentity,
) -> Result<(), BranchError> {
    multica.delete_metadata(&issue.id, BRANCH_KEY)?;
    let mut unbound = issue.clone();
    unbound.metadata.remove(BRANCH_KEY);
    record(multica, &unbound, branch, repository)
}

/// Refuses `issue`'s record of `branch` while another of `recording`, the unfinished issues that
/// record the repository, records it too. Two such records are left by claims made at one moment
/// whose losing record could not be removed, or by a finished issue opened again after another
/// took its branch. Nothing tells the two apart, so neither issue is guessed to hold the branch: a
/// person removes one record.
pub(crate) fn sole(issue: &Issue, branch: &str, recording: &[Issue]) -> Result<(), BranchError> {
    let mut keys: Vec<IssueKey> = recording
        .iter()
        .filter(|other| {
            other.id != issue.id
                && matches!(recorded(other), Ok(Some(recorded)) if recorded == branch)
        })
        .map(|other| other.key.clone())
        .collect();
    if keys.is_empty() {
        return Ok(());
    }
    keys.insert(0, issue.key.clone());
    Err(BranchError::Shared {
        branch: branch.to_owned(),
        keys,
    })
}

/// Refuses `branch` as the branch an issue is to record in `repository`: the base branch
/// `base_branch`, where the work would land on what every issue starts from, or a branch an
/// unfinished issue other than `issue` records there, since a branch holds the work of one issue.
/// `issue` is `None` for an issue not created yet.
pub(crate) fn claim(
    multica: &Multica,
    catalog: &StatusCatalog,
    issue: Option<&IssueId>,
    branch: &str,
    base_branch: &str,
    repository: &RepositoryIdentity,
) -> Result<(), BranchError> {
    if branch == base_branch {
        return Err(BranchError::BaseBranch {
            branch: branch.to_owned(),
        });
    }
    let holder = multica
        .issues_with_metadata(BRANCH_KEY, branch, &catalog.unfinished())?
        .into_iter()
        .find(|other| Some(&other.id) != issue && may_be_in(other, repository));
    match holder {
        Some(holder) => Err(BranchError::Taken {
            branch: branch.to_owned(),
            holder: holder.key,
        }),
        None => Ok(()),
    }
}

/// The issues that record a branch in a repository, told apart by whether one of them is the
/// issue of the work on it.
#[derive(Debug)]
pub(crate) enum OnBranch {
    /// None records it.
    Nothing,
    /// The one unfinished issue that records it, whose work the branch holds.
    Unfinished(Issue),
    /// The one issue that records it, finished: the branch held its work last.
    Finished(Issue),
    /// Several issues record it and all are finished, as when the branch was used again after
    /// each ended. Multica does not say which recorded it last, and an issue the roadmap made
    /// early can record it after one made later, so none of them is the branch's.
    SeveralFinished(Vec<Issue>),
}

impl OnBranch {
    /// The issue of the work on the branch: the unfinished one, or else the one finished issue.
    pub(crate) fn issue(self) -> Option<Issue> {
        match self {
            Self::Unfinished(issue) | Self::Finished(issue) => Some(issue),
            Self::Nothing | Self::SeveralFinished(_) => None,
        }
    }
}

/// The issue whose work is on the branch the checkout `git` is on, as [`OnBranch::issue`] tells
/// it, or `None` when the checkout is on no branch or no issue records it.
pub(crate) fn of_checkout(git: &Git, multica: &Multica) -> Result<Option<Issue>, BranchError> {
    let Some(branch) = git.current_branch()? else {
        return Ok(None);
    };
    Ok(issue_on(
        multica,
        &multica.status_catalog()?,
        &branch,
        &git.repository()?,
    )?
    .issue())
}

/// The issues that record `branch` in `repository`, as Multica lists them. Several unfinished are
/// refused rather than guessed between.
pub(crate) fn issue_on(
    multica: &Multica,
    catalog: &StatusCatalog,
    branch: &str,
    repository: &RepositoryIdentity,
) -> Result<OnBranch, BranchError> {
    let unfinished = catalog.unfinished();
    let (mut open, finished): (Vec<Issue>, Vec<Issue>) = multica
        .issues_with_metadata(BRANCH_KEY, branch, &catalog.all())?
        .into_iter()
        .filter(|issue| may_be_in(issue, repository))
        .partition(|issue| unfinished.contains(&issue.status));
    if open.len() > 1 {
        return Err(BranchError::Several {
            branch: branch.to_owned(),
            keys: open.into_iter().map(|issue| issue.key).collect(),
        });
    }
    Ok(match (open.pop(), <[Issue; 1]>::try_from(finished)) {
        (Some(issue), _) => OnBranch::Unfinished(issue),
        (None, Ok([issue])) => OnBranch::Finished(issue),
        (None, Err(finished)) if finished.is_empty() => OnBranch::Nothing,
        (None, Err(finished)) => OnBranch::SeveralFinished(finished),
    })
}

/// The issues that record `branch` in `repository`: the unfinished one among `recording`, the
/// unfinished issues that record `repository` as just listed, or else as Multica tells them
/// ([`issue_on`]). Several among `recording` are refused.
pub(crate) fn issue_on_listed(
    multica: &Multica,
    catalog: &StatusCatalog,
    recording: &[Issue],
    branch: &str,
    repository: &RepositoryIdentity,
) -> Result<OnBranch, BranchError> {
    let listed: Vec<&Issue> = recording
        .iter()
        .filter(|issue| matches!(recorded(issue), Ok(Some(recorded)) if recorded == branch))
        .collect();
    match listed[..] {
        [] => issue_on(multica, catalog, branch, repository),
        [issue] => Ok(OnBranch::Unfinished(issue.clone())),
        _ => Err(BranchError::Several {
            branch: branch.to_owned(),
            keys: listed.iter().map(|issue| issue.key.clone()).collect(),
        }),
    }
}

/// How a run's checkout came to be on its issue's branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Followed {
    /// It was on the branch, and the remote's held nothing more.
    Stayed,
    /// It moved to the local branch an earlier run left, and the remote's held nothing more.
    Switched,
    /// It is on the local branch, brought forward to the remote's, which held commits pushed from
    /// elsewhere.
    CaughtUp,
    /// It moved to a new local branch made from the remote's, where someone pushed it.
    TrackedRemote,
    /// It moved to a branch made now where the daemon checked it out, since nobody pushed one.
    Created,
}

impl Followed {
    /// How the checkout came onto the branch, as a phrase after the branch's name.
    pub(crate) fn how(self) -> &'static str {
        match self {
            Self::Stayed => "where the checkout already was",
            Self::Switched => "the local branch an earlier run left",
            Self::CaughtUp => "the local branch, brought forward to what was pushed from elsewhere",
            Self::TrackedRemote => "made from the remote's, where someone pushed it",
            Self::Created => "made now where the daemon checked out, since nobody has pushed it",
        }
    }
}

/// Moves a run's checkout to `branch`: the remote's when someone pushed it, brought into the local
/// branch an earlier run on the issue left, or else that local branch, or else a new one at HEAD.
/// Uncommitted changes an earlier run left come along as `git switch` and a fast-forward carry
/// them. A local branch holding commits the remote's lacks while the remote's holds commits it
/// lacks is refused: which work goes on is for a person to settle.
pub(crate) fn follow(git: &Git, branch: &str) -> Result<Followed, BranchError> {
    let on_it = git.current_branch()?.as_deref() == Some(branch);
    let local = on_it || git.has_local_branch(branch)?;
    if git.has_remote_branch(branch)? {
        git.fetch_branch(branch)?;
        if !local {
            git.switch_tracking(branch)?;
            return Ok(Followed::TrackedRemote);
        }
        let standing = git.standing(branch)?;
        if standing == Standing::Diverged {
            return Err(BranchError::Diverged {
                branch: branch.to_owned(),
            });
        }
        if !on_it {
            git.switch(branch)?;
        }
        return Ok(match standing {
            Standing::Behind => {
                git.fast_forward(branch)?;
                Followed::CaughtUp
            }
            _ if on_it => Followed::Stayed,
            _ => Followed::Switched,
        });
    }
    if on_it {
        return Ok(Followed::Stayed);
    }
    if local {
        git.switch(branch)?;
        return Ok(Followed::Switched);
    }
    git.switch_new(branch)?;
    Ok(Followed::Created)
}

/// Why an issue's branch cannot be told, chosen or followed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum BranchError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error(
        "this checkout's `{branch}` and the remote's each hold commits the other lacks; a person must bring them together and push before a run continues the work"
    )]
    Diverged { branch: String },
    #[error(
        "{key} records something other than text under the metadata key `{metadata}`; a person must correct or remove it on the issue"
    )]
    Unreadable {
        key: IssueKey,
        metadata: &'static str,
    },
    #[error(
        "{key} records its branch in the repository `{recorded}`, and this checkout is of `{here}`; work on it in a checkout of that repository"
    )]
    OtherRepository {
        key: IssueKey,
        recorded: RepositoryIdentity,
        here: RepositoryIdentity,
    },
    #[error(
        "`{branch}` is the base branch, which every issue's work starts from; name a branch of the issue's own"
    )]
    BaseBranch { branch: String },
    #[error(
        "`{branch}` is the branch of {holder}, which is not finished, and a branch holds the work of one issue; name another branch"
    )]
    Taken { branch: String, holder: IssueKey },
    #[error("the issues {} all record `{branch}` as their branch, so which one this checkout works on cannot be told; remove `coflight.branch` from all but one with `multica issue metadata delete <key> --key coflight.branch`", keys.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))]
    Several { branch: String, keys: Vec<IssueKey> },
    #[error(
        "`{branch}` was recorded for {key} at the same moment as for {holder}, whose record could not be removed ({cause}), so {key}'s was withdrawn and {holder} keeps the branch; name another branch for {key}"
    )]
    Withdrawn {
        branch: String,
        key: IssueKey,
        holder: IssueKey,
        cause: Box<MulticaError>,
    },
    #[error(
        "{} recorded `{branch}` at the same moment, and the record that lost could not be removed ({cause}); remove `coflight.branch` from all but one with `multica issue metadata delete <key> --key coflight.branch`",
        keys.iter().map(ToString::to_string).collect::<Vec<_>>().join(" and ")
    )]
    Unsettled {
        branch: String,
        keys: Vec<IssueKey>,
        cause: Box<MulticaError>,
    },
    #[error(
        "the unfinished issues {} all record `{branch}` in this repository, and a branch holds the work of one issue; which holds it cannot be told, so remove `coflight.branch` from all but one with `multica issue metadata delete <key> --key coflight.branch`",
        keys.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
    )]
    Shared { branch: String, keys: Vec<IssueKey> },
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `multica` that lists `listed.json` beside it as the issues recording a branch and appends
    /// each metadata write to `writes` as its verb, issue and key, refusing to delete from an
    /// issue while `refuse-delete-<id>` is beside it.
    const FAKE_MULTICA: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
case "$1 $2" in
  "issue list") printf '{"issues": %s, "has_more": false}' "$(cat "$dir/listed.json")" ;;
  "issue-status list") printf '%s' '[{"key": "todo", "category": "todo"}, {"key": "done", "category": "done"}]' ;;
  "issue metadata")
    [ "$3" = delete ] && [ -f "$dir/refuse-delete-$4" ] && { echo "refused" >&2; exit 1; }
    echo "$3 $4 $6" >> "$dir/writes" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    const REPOSITORY: &str = "example.com/acme/app";

    /// APP-`number`, which records `metadata`, as Multica lists it.
    fn listed(number: u32, metadata: &serde_json::Value) -> serde_json::Value {
        serde_json::json!({"id": format!("issue-{number}"), "identifier": format!("APP-{number}"),
            "number": number, "title": "", "status": "todo", "metadata": metadata})
    }

    /// Records `coflight/shared` for APP-`number`, which records nothing yet, while `others` record
    /// it too and the issues `refusing` numbers refuse deletes, and returns what that did and the
    /// metadata it wrote.
    fn record_racing(
        number: u32,
        others: &[serde_json::Value],
        refusing: &[u32],
    ) -> (Result<(), BranchError>, String) {
        let root = tempfile::tempdir().unwrap();
        for refusing in refusing {
            std::fs::write(
                root.path().join(format!("refuse-delete-issue-{refusing}")),
                "",
            )
            .unwrap();
        }
        let multica = root.path().join("multica");
        std::fs::write(&multica, FAKE_MULTICA).unwrap();
        std::fs::set_permissions(
            &multica,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let recorded = serde_json::json!({"coflight.branch": "coflight/shared", "coflight.repository": REPOSITORY});
        let mut all = vec![listed(number, &recorded)];
        all.extend_from_slice(others);
        std::fs::write(
            root.path().join("listed.json"),
            serde_json::Value::from(all).to_string(),
        )
        .unwrap();
        let issue = Multica::new(multica.clone())
            .issues_with_metadata(BRANCH_KEY, "coflight/shared", &[StatusKey::todo()])
            .unwrap()
            .into_iter()
            .map(|mut issue| {
                issue.metadata.clear();
                issue
            })
            .next()
            .unwrap();
        let recorded = record(
            &Multica::new(multica),
            &issue,
            "coflight/shared",
            &RepositoryIdentity::recorded(REPOSITORY),
        );
        let writes = std::fs::read_to_string(root.path().join("writes")).unwrap_or_default();
        (recorded, writes)
    }

    #[test]
    fn of_two_issues_recording_one_branch_at_once_the_lower_number_holds_it_whichever_reads_last() {
        let here = serde_json::json!({"coflight.branch": "coflight/shared", "coflight.repository": REPOSITORY});
        let (lost, writes) = record_racing(13, &[listed(12, &here)], &[]);
        let Err(BranchError::Taken { holder, .. }) = lost else {
            panic!("the later issue kept the branch: {lost:?}");
        };
        assert_eq!(holder.as_ref(), "APP-12");
        assert_eq!(
            writes,
            "set issue-13 coflight.repository\nset issue-13 coflight.branch\ndelete issue-13 coflight.branch\n"
        );

        let elsewhere = serde_json::json!({"coflight.branch": "coflight/shared", "coflight.repository": "example.com/acme/other"});
        let unknown = serde_json::json!({"coflight.branch": "coflight/shared"});
        let (held, writes) = record_racing(
            12,
            &[
                listed(13, &here),
                listed(14, &elsewhere),
                listed(15, &unknown),
            ],
            &[],
        );
        held.unwrap();
        assert_eq!(
            writes,
            "set issue-12 coflight.repository\nset issue-12 coflight.branch\ndelete issue-13 coflight.branch\n"
        );

        let (lost, _) = record_racing(13, &[listed(12, &unknown)], &[]);
        assert!(matches!(lost, Err(BranchError::Taken { .. })));
    }

    #[test]
    fn a_losing_record_that_cannot_be_removed_leaves_one_record_or_refuses_both() {
        let here = serde_json::json!({"coflight.branch": "coflight/shared", "coflight.repository": REPOSITORY});
        let (withdrawn, writes) = record_racing(12, &[listed(13, &here)], &[13]);
        let Err(BranchError::Withdrawn { key, holder, .. }) = withdrawn else {
            panic!("the winner kept its record beside one it could not remove: {withdrawn:?}");
        };
        assert_eq!((key.as_ref(), holder.as_ref()), ("APP-12", "APP-13"));
        assert_eq!(
            writes,
            "set issue-12 coflight.repository\nset issue-12 coflight.branch\ndelete issue-12 coflight.branch\n"
        );
        let (stuck, _) = record_racing(12, &[listed(13, &here)], &[12, 13]);
        assert!(
            matches!(stuck, Err(BranchError::Unsettled { .. })),
            "{stuck:?}"
        );
        let (stuck, _) = record_racing(13, &[listed(12, &here)], &[13]);
        assert!(
            matches!(stuck, Err(BranchError::Unsettled { .. })),
            "{stuck:?}"
        );
    }

    #[test]
    fn a_branch_two_unfinished_issues_record_is_taken_as_neither_s() {
        let root = tempfile::tempdir().unwrap();
        let multica = root.path().join("multica");
        std::fs::write(&multica, FAKE_MULTICA).unwrap();
        std::fs::set_permissions(
            &multica,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let recording = |number: u32, branch: &str| {
            listed(
                number,
                &serde_json::json!({"coflight.branch": branch, "coflight.repository": REPOSITORY}),
            )
        };
        let all = vec![
            recording(5, "coflight/shared"),
            recording(9, "coflight/shared"),
            recording(7, "other"),
        ];
        std::fs::write(
            root.path().join("listed.json"),
            serde_json::Value::from(all).to_string(),
        )
        .unwrap();
        let listed = Multica::new(multica)
            .issues_with_metadata(BRANCH_KEY, "coflight/shared", &[StatusKey::todo()])
            .unwrap();
        let Err(BranchError::Shared { keys, .. }) = sole(&listed[1], "coflight/shared", &listed)
        else {
            panic!("a branch two unfinished issues record was taken as one's");
        };
        let keys: Vec<&str> = keys.iter().map(AsRef::as_ref).collect();
        assert_eq!(keys, ["APP-9", "APP-5"]);
        assert!(sole(&listed[2], "other", &listed).is_ok());
    }
}
