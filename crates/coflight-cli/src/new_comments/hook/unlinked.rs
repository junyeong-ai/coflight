//! What the hook tells a session whose work no issue shows: its branch has commits the base branch
//! lacks and no issue records the branch, so nobody following the board sees the work. A session
//! that is not told learns of it only when a work verb finds no issue to move, after the work. It
//! is told once for a branch, since whether the work needs an issue is the repository's and the
//! person's to say, and nothing is held up by it. A repository whose contract at the base commit
//! says its own tooling links every branch ([`BranchLinking::Tooling`]) leaves the session nothing
//! to do, so it is not told.

use std::fs;
use std::io;
use std::path::PathBuf;

use coflight_contract::{BranchLinking, CommitSha};
use coflight_multica::Multica;

use super::{Held, HookError, keep};
use crate::base_branch::{self, BaseBranch, ProjectError};
use crate::base_commit::Base;
use crate::git::Git;
use crate::sha256;

/// The work on a branch no issue records, which its session has not been told of.
#[derive(Debug)]
pub(super) struct Unlinked {
    branch: String,
    /// The base branch, which lacks commits of `branch`.
    base: String,
    judged: Judged,
}

impl Unlinked {
    /// The work on `branch`, which the checkout `git` is on and no issue records, or `None` when
    /// there is nothing to tell of it: the session was told, the branch is the base branch or the
    /// remote's default one, where work lands rather than goes on, or has no commit of its own, or
    /// the repository's tooling links it.
    /// Which branch is the base is the project's to say, so telling takes several calls to Multica;
    /// a commit with nothing to tell is kept, so that a session that goes on at it, as one on the
    /// base branch does for long, makes them once.
    pub(super) fn of(
        git: &Git,
        multica: &Multica,
        branch: &str,
    ) -> Result<Option<Self>, HookError> {
        // A branch with no commit yet has nothing to show.
        let Some(head) = git.commit("HEAD")? else {
            return Ok(None);
        };
        if git.fetched_default_branch()?.as_deref() == Some(branch) {
            return Ok(None);
        }
        let judged = Judged::of(git, branch)?;
        match judged.read() {
            Some(Verdict::Told) => return Ok(None),
            Some(Verdict::NothingAt(commit)) if commit == head => return Ok(None),
            Some(Verdict::NothingAt(_)) | None => {}
        }
        let project = match base_branch::sole_project(multica, &git.repository()?) {
            Ok(project) => project,
            // `coflight work start` could not tell where to put the work either.
            Err(ProjectError::None | ProjectError::Several(_)) => {
                judged.write(&Verdict::NothingAt(head))?;
                return Ok(None);
            }
            Err(ProjectError::Multica(error)) => return Err(error.into()),
        };
        let base = Base::read(
            git,
            BaseBranch::of_project(multica, git, Some(&project.id))?,
        )?;
        // Where the repository's own tooling links every branch, the session has nothing to do.
        let linked_by_tooling = base
            .contract
            .as_ref()
            .is_some_and(|contract| contract.branch_linking == BranchLinking::Tooling);
        if branch == base.branch.name() || base.commit == head || linked_by_tooling {
            judged.write(&Verdict::NothingAt(head))?;
            return Ok(None);
        }
        Ok(Some(Self {
            branch: branch.to_owned(),
            base: base.branch.name().to_owned(),
            judged,
        }))
    }

    /// What tells the session of it, and how to show the work.
    pub(super) fn context(&self) -> String {
        format!(
            "No issue in Multica records the branch `{branch}`, which has commits `{base}` does \
             not, so nobody following the board sees this work. When it has an issue, link it with \
             `coflight work start --issue <key>`; otherwise create one with `coflight work start \
             --title <title>` and either `--parent <item>`, the roadmap item it goes under, or \
             `--no-parent`. The repository's instructions say which work needs an issue; where they \
             do not, ask the person you are working with. This is said once for the branch.\n",
            branch = self.branch,
            base = self.base,
        )
    }

    /// Keeps that the session was told, so it is not told again.
    pub(super) fn told(&self) -> Result<(), HookError> {
        self.judged.write(&Verdict::Told)
    }
}

/// What was found of a branch no issue records.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// The session was told of its work.
    Told,
    /// There was nothing to tell while HEAD was at this commit.
    NothingAt(CommitSha),
}

/// How [`Verdict::Told`] is kept, which no commit's hash is.
const TOLD: &str = "told";

/// Where a clone keeps what it last found of a branch no issue records: in the git common directory
/// beside when it last read Multica for the branch, by the digest of the branch's name.
#[derive(Debug)]
struct Judged {
    path: PathBuf,
}

impl Judged {
    fn of(git: &Git, branch: &str) -> Result<Self, HookError> {
        Ok(Self {
            path: Held::dir(git)?
                .join("hook")
                .join("unlinked")
                .join(sha256::hex(branch.as_bytes())),
        })
    }

    /// What was found last. A file that cannot be read says nothing was, so at worst the session is
    /// told again.
    fn read(&self) -> Option<Verdict> {
        let text = fs::read_to_string(&self.path).ok()?;
        match text.as_str() {
            TOLD => Some(Verdict::Told),
            commit => CommitSha::parse(commit).map(Verdict::NothingAt),
        }
    }

    fn write(&self, verdict: &Verdict) -> Result<(), HookError> {
        let text = match verdict {
            Verdict::Told => TOLD,
            Verdict::NothingAt(commit) => commit.as_ref(),
        };
        keep(&self.path, text).map_err(|cause: io::Error| HookError::Judged {
            path: self.path.clone(),
            cause,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use coflight_contract::RepoContract;

    use super::super::tests::{answered_by, context_of};
    use super::super::{Run, TIME_TO_READ};
    use crate::work::tests::{BRANCH, Board, git, now};

    /// What the hook prints on stdout and on stderr for a prompt in the checkout of `board`.
    fn prompted(board: &Board, run: Run) -> (String, String) {
        answered_by(
            &board.root.path().join("multica"),
            TIME_TO_READ,
            "UserPromptSubmit",
            &board.work,
            now(),
            run,
        )
    }

    fn commit(board: &Board) {
        git(
            &board.work,
            &[
                "-c",
                "user.name=Someone",
                "-c",
                "user.email=someone@example.com",
                "commit",
                "--quiet",
                "--allow-empty",
                "--message",
                "work",
            ],
        );
    }

    /// How many times the projects were listed, which finding the base branch begins with.
    fn projects_listed(board: &Board) -> usize {
        board.calls().matches("project list").count()
    }

    fn said_nothing(board: &Board, why: &str) {
        let (out, report) = prompted(board, Run::Outside);
        assert_eq!(out, "", "{why}");
        assert!(report.contains("no issue records the branch"), "{report}");
    }

    #[test]
    fn a_session_is_told_once_that_no_issue_shows_the_commits_of_its_branch() {
        let board = Board::new();
        said_nothing(&board, "the branch has no commit of its own");
        said_nothing(&board, "the branch has no commit of its own");
        assert_eq!(projects_listed(&board), 1, "a commit was judged twice");

        commit(&board);
        let (out, report) = prompted(&board, Run::Outside);
        assert_eq!(report, "");
        let context = context_of(&out, "UserPromptSubmit");
        assert!(
            context.starts_with(&format!(
                "No issue in Multica records the branch `{BRANCH}`, which has commits `main` does not"
            )) && ["--issue <key>", "--parent <item>", "--no-parent"]
                .iter()
                .all(|named| context.contains(named)),
            "{context}"
        );
        let listed = projects_listed(&board);
        commit(&board);
        said_nothing(&board, "the session was told");
        assert_eq!(projects_listed(&board), listed);
        assert_eq!(board.writes(), "");
    }

    #[test]
    fn nothing_is_told_where_an_issue_records_the_branch_or_in_a_run() {
        let board = Board::new();
        commit(&board);
        let (out, report) = prompted(&board, Run::In);
        assert_eq!(out, "");
        assert!(report.contains("no issue records the branch"), "{report}");
        assert_eq!(projects_listed(&board), 0);

        for number in [3, 4] {
            board.issue(number, "done", Some(BRANCH));
        }
        let (out, report) = prompted(&board, Run::Outside);
        assert_eq!(out, "");
        assert!(report.contains("several finished issues"), "{report}");
        board.issue(5, "in_progress", Some(BRANCH));
        assert_eq!(prompted(&board, Run::Outside).0, "");
        assert_eq!(projects_listed(&board), 0);
    }

    #[test]
    fn nothing_is_told_on_the_base_branch_or_the_default_one_or_where_no_project_lists_the_repository()
     {
        let board = Board::new();
        let url = git(&board.work, &["remote", "get-url", "origin"]);
        let resources = board.root.path().join("resources-project-3");
        fs::write(
            &resources,
            serde_json::json!([{"resource_type": "github_repo", "resource_ref": {"url": url, "ref": "develop"}}])
                .to_string(),
        )
        .unwrap();
        git(&board.work, &["switch", "--quiet", "--create", "develop"]);
        git(&board.work, &["push", "--quiet", "origin", "develop"]);
        commit(&board);
        said_nothing(&board, "the project pins the branch as its base");
        git(&board.work, &["switch", "--quiet", "main"]);
        commit(&board);
        said_nothing(&board, "the branch is the remote's default");

        fs::write(&resources, "[]").unwrap();
        git(&board.work, &["switch", "--quiet", BRANCH]);
        commit(&board);
        said_nothing(&board, "no project lists the repository");
    }

    #[test]
    fn nothing_is_told_where_the_contract_at_the_base_commit_says_tooling_links_every_branch() {
        let board = Board::new();
        git(&board.work, &["switch", "--quiet", "main"]);
        fs::write(
            board.work.join(RepoContract::FILE),
            "version = 0\nbranch_linking = \"tooling\"\n",
        )
        .unwrap();
        git(&board.work, &["add", "--all"]);
        commit(&board);
        git(&board.work, &["push", "--quiet", "origin", "main"]);
        git(&board.work, &["switch", "--quiet", BRANCH]);
        git(&board.work, &["rebase", "--quiet", "main"]);
        commit(&board);
        said_nothing(&board, "the repository's tooling links the branch");
    }
}
