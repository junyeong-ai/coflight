//! The issues whose branch a run of `coflight branches` found gone, kept in the clone for the agent
//! session that last published each. That session most likely removed the branch and still knows
//! whether the work landed in other commits or was given up, which a person reading the board has to
//! trace in git. The hook asks it once ([`GoneBranch::of_session`]); the work in flight asks a person
//! until the issue is settled, so nothing is lost where no session hears of it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use coflight_multica::{Issue, IssueId, IssueKey, Multica, MulticaError};

use crate::agent_cli::Sessions;
use crate::branches::Absent;
use crate::git::{Git, GitError};
use crate::snapshot::Published;

/// Why the issues kept for a session could not be read or kept.
#[derive(Debug, thiserror::Error)]
pub(crate) enum GoneBranchError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Multica(#[from] MulticaError),
    #[error("cannot keep which issues lost their branch, in {}: {cause}", path.display())]
    Kept { path: PathBuf, cause: io::Error },
}

/// Where a clone keeps the issues no session was asked about yet: a file for each, named by its id
/// and holding the sessions that last published it, in the git common directory, which the clone's
/// worktrees share.
#[derive(Debug)]
pub(crate) struct GoneBranches {
    dir: PathBuf,
}

impl GoneBranches {
    pub(crate) fn of(git: &Git) -> Result<Self, GoneBranchError> {
        Ok(Self {
            dir: git.common_dir()?.join("coflight").join("gone-branches"),
        })
    }

    /// Keeps `issue`, whose branch is gone, for the sessions its snapshot names, if it names any.
    pub(crate) fn keep(&self, issue: &Issue) -> Result<(), GoneBranchError> {
        let published = Published::of(issue);
        let Some(snapshot) = published
            .snapshot()
            .filter(|snapshot| !snapshot.sessions.is_empty())
        else {
            return Ok(());
        };
        let path = self.dir.join(issue.id.as_ref());
        let sessions = serde_json::to_string(&snapshot.sessions).expect("sessions are plain data");
        fs::create_dir_all(&self.dir)
            .and_then(|()| fs::write(&path, sessions))
            .map_err(|cause| GoneBranchError::Kept { path, cause })
    }

    /// Drops each issue that is not `still_gone`: one settled, or whose branch is held again, before
    /// its session was asked.
    pub(crate) fn retain(
        &self,
        still_gone: impl Fn(&IssueId) -> bool,
    ) -> Result<(), GoneBranchError> {
        for path in self.files()? {
            if !issue_at(&path).is_some_and(|issue| still_gone(&issue)) {
                remove(&path)?;
            }
        }
        Ok(())
    }

    /// Takes an issue kept for `session`, so that of the hooks a session runs at once only the one
    /// that took it asks.
    fn take(&self, session: &str) -> Result<Option<IssueId>, GoneBranchError> {
        for path in self.files()? {
            // One half written names no session yet; the session's next event reads it whole.
            let is_its = fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<Sessions>(&text).ok())
                .is_some_and(|sessions| sessions.names(session));
            if is_its && remove(&path)? {
                return Ok(issue_at(&path));
            }
        }
        Ok(None)
    }

    fn files(&self) -> Result<Vec<PathBuf>, GoneBranchError> {
        let listed: io::Result<Vec<PathBuf>> = fs::read_dir(&self.dir)
            .and_then(|entries| entries.map(|entry| Ok(entry?.path())).collect());
        match listed {
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            listed => listed.map_err(|cause| GoneBranchError::Kept {
                path: self.dir.clone(),
                cause,
            }),
        }
    }
}

/// The issue the file at `path` is kept for.
fn issue_at(path: &Path) -> Option<IssueId> {
    path.file_name()?.to_str().map(IssueId::from)
}

/// Removes the file at `path`, and says whether it was there to remove.
fn remove(path: &Path) -> Result<bool, GoneBranchError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(cause) => Err(GoneBranchError::Kept {
            path: path.to_owned(),
            cause,
        }),
    }
}

/// An unfinished issue whose branch is gone, which its session is asked about.
#[derive(Debug)]
pub(crate) struct GoneBranch {
    key: IssueKey,
    absent: Absent,
}

impl GoneBranch {
    /// One of the issues the clone of `git` keeps for `session`, or `None` when there is none to ask
    /// about. Each is taken before Multica is read, so a Multica that does not answer holds one of
    /// the session's events, not each, and one settled since it was kept is passed over.
    pub(crate) fn of_session(
        git: &Git,
        multica: &Multica,
        session: &str,
    ) -> Result<Option<Self>, GoneBranchError> {
        let kept = GoneBranches::of(git)?;
        while let Some(id) = kept.take(session)? {
            let Some(issue) = multica.issue_seen(&id)? else {
                continue;
            };
            if let Some(absent) = Absent::of(&issue)
                && multica
                    .status_catalog()?
                    .unfinished()
                    .contains(&issue.status)
            {
                return Ok(Some(Self {
                    key: issue.key,
                    absent,
                }));
            }
        }
        Ok(None)
    }

    /// What asks the session how the work ended, and says how to settle the issue.
    pub(crate) fn context(&self) -> String {
        let Self {
            key,
            absent: Absent { branch, .. },
        } = self;
        format!(
            "{key} in Multica records the branch `{branch}`, which neither this clone nor the \
             remote holds any more, and this session was the last to publish its work. The \
             repository cannot tell how the work ended, so the board shows it as unfinished. If you \
             know, settle the issue, by the repository's own instructions where they say how: \
             `multica issue status {key} done` when the work landed in other commits, `multica issue \
             status {key} cancelled` when it was given up, or `coflight work start --issue {key} \
             --rebind` on the branch it goes on on. If you do not know, ask the person you are \
             working with. This is said once for the branch.\n"
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::agent_cli::tests::{CLAUDE_ID, CODEX_ID};
    use crate::new_comments::hook::tests::{context_of, prompted_in};
    use crate::work::tests::{Board, git};

    /// Adds `APP-<number>`, which `session` last published, with its branch recorded as gone and kept
    /// for that session.
    fn gone(board: &Board, number: u32, status: &str, session: &str) {
        let branch = format!("feature/gone-{number}");
        board.issue(number, status, Some(&branch));
        let absent = serde_json::json!({"branch": branch, "since": "2026-12-06T09:00:00Z"});
        let issue = board.root.path().join(format!("issues/issue-{number}"));
        fs::write(
            issue.join("meta-coflight.branch_absent"),
            absent.to_string(),
        )
        .unwrap();
        let kept = board.work.join(".git/coflight/gone-branches");
        fs::create_dir_all(&kept).unwrap();
        let sessions = serde_json::json!({"claude_code": {"id": session}});
        fs::write(kept.join(format!("issue-{number}")), sessions.to_string()).unwrap();
    }

    #[test]
    fn the_session_that_last_published_a_gone_branch_is_asked_once_how_its_work_ended() {
        let board = Board::new();
        gone(&board, 11, "in_progress", CLAUDE_ID);
        git(&board.work, &["switch", "--quiet", "--detach"]);

        assert_eq!(prompted_in(&board, CODEX_ID).0, "", "another session's");
        let (out, report) = prompted_in(&board, CLAUDE_ID);
        assert_eq!(report, "");
        let context = context_of(&out, "UserPromptSubmit");
        assert!(
            context.starts_with("APP-11 in Multica records the branch `feature/gone-11`")
                && [
                    "`multica issue status APP-11 done`",
                    "`multica issue status APP-11 cancelled`",
                    "`coflight work start --issue APP-11 --rebind`",
                ]
                .iter()
                .all(|named| context.contains(named)),
            "{context}"
        );
        assert_eq!(prompted_in(&board, CLAUDE_ID).0, "", "it was asked");
        assert_eq!(board.writes(), "");
    }

    #[test]
    fn an_issue_settled_or_found_again_before_its_session_was_asked_is_passed_over() {
        let board = Board::new();
        gone(&board, 11, "done", CLAUDE_ID);
        gone(&board, 12, "in_progress", CLAUDE_ID);
        let held_again = "issues/issue-12/meta-coflight.branch_absent";
        fs::remove_file(board.root.path().join(held_again)).unwrap();
        gone(&board, 13, "in_progress", CLAUDE_ID);

        let (out, _) = prompted_in(&board, CLAUDE_ID);
        let context = context_of(&out, "UserPromptSubmit");
        assert!(context.starts_with("APP-13 "), "{context}");
        assert_eq!(prompted_in(&board, CLAUDE_ID).0, "");
    }
}
