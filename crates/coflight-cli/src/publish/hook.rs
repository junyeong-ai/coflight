//! `coflight publish --hook`: the publish a git hook runs when the branch changes, from
//! `post-commit`, `post-merge` or `post-rewrite`, so a repository places one command in its hooks.
//! git waits for the hook and does nothing with its exit status, so the publish ends within one
//! deadline and never fails: it ends with success whatever happens, prints nothing on stdout, and
//! says on stderr, in one line, what failed. A branch no issue records, a detached HEAD or the base
//! branch is no failure, and nothing is said of it.

use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use coflight_multica::{IssueKey, Multica};
use jiff::Timestamp;

use super::{PublishError, Publishing};
use crate::agent_cli::RanIn;
use crate::git::{Git, GitError};
use crate::scope_notice::NoticeError;

/// How long the hook may take in all: its calls to Multica and git, its wait for the worktree's
/// other publish or work call, and the repository's scopes command. git returns from a commit only
/// once its `post-commit` hook ends, and an agent's commit is a tool call, so this bounds how long a
/// Multica that does not answer, or a scopes command that hangs, holds a person's or an agent's
/// commit. It is the limit `coflight new-comments --hook` keeps to, so neither of Coflight's hooks
/// holds a session longer.
pub(crate) const TIME_TO_PUBLISH: Duration = Duration::from_secs(15);

/// What a hook's publish is given.
pub(crate) struct Called {
    /// Multica, whose calls the hook ends by its deadline.
    pub(crate) multica: Multica,
    /// The process's current directory: the checkout a git hook runs in.
    pub(crate) directory: io::Result<PathBuf>,
    /// The branch the checkout must be on for anything to be written, when one is named.
    pub(crate) expected_branch: Option<String>,
    /// When everything the hook does must have ended, [`TIME_TO_PUBLISH`] from its start.
    pub(crate) deadline: Instant,
    pub(crate) ran_in: RanIn,
    pub(crate) now: Timestamp,
}

/// Why a hook's publish did not publish, or did but left a scope notice out of date.
#[derive(Debug, thiserror::Error)]
enum HookError {
    #[error("cannot read the current directory: {cause}")]
    Directory { cause: io::Error },
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Publish(#[from] PublishError),
    /// It published, but these scope notices are out of date, each said with why.
    #[error(
        "published, but could not bring these scope notices up to date, which the next publish tries again: {0}"
    )]
    Notices(String),
}

/// The scope notices on the issues in `failed`, with why each is out of date.
fn out_of_date(failed: &[(IssueKey, NoticeError)]) -> String {
    failed
        .iter()
        .map(|(key, error)| format!("the notice on {key}: {error}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Publishes the checkout `called.directory` is in, writing nothing but what failed, in one line,
/// on `report`.
pub(crate) fn publish(called: Called, report: &mut dyn Write) {
    if let Err(error) = publish_or_say_why(called) {
        // A cause such as git's own message or a scopes command's output runs over several lines.
        let said = error.to_string();
        let said: Vec<&str> = said
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        let _ = writeln!(report, "coflight publish --hook: {}", said.join(" "));
    }
}

fn publish_or_say_why(called: Called) -> Result<(), HookError> {
    let directory = called
        .directory
        .map_err(|cause| HookError::Directory { cause })?;
    let git = Git::discover(&directory)?.with_deadline(called.deadline);
    let multica = called.multica.with_deadline(called.deadline);
    let outcome = super::publish(
        &git,
        &multica,
        &Publishing::Work { issue: None },
        called.expected_branch.as_deref(),
        called.ran_in,
        called.now,
    )?;
    match outcome.failed_notices() {
        [] => Ok(()),
        failed => Err(HookError::Notices(out_of_date(failed))),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::Command;

    use super::*;
    use crate::publish::hold;
    use crate::publish::tests::{CONTRACT, at, checkout, published, writes};

    /// What the hook says on stderr when publishing the checkout `work` with the `multica` at
    /// `program`, everything it does ended `within` from now.
    fn hooked(program: &Path, work: &Path, within: Duration) -> String {
        let mut report = Vec::new();
        publish(
            Called {
                multica: Multica::new(program),
                directory: Ok(work.to_path_buf()),
                expected_branch: None,
                deadline: Instant::now() + within,
                ran_in: RanIn::Run,
                now: at(0),
            },
            &mut report,
        );
        String::from_utf8(report).unwrap()
    }

    /// A `multica` that does `before` when it is asked for the status catalog, and is otherwise the
    /// fake `multica` beside it.
    fn wrapping(root: &Path, name: &str, before: &str) -> std::path::PathBuf {
        let path = root.join(name);
        fs::write(
            &path,
            format!(
                "#!/bin/sh\ncase \"$*\" in *\"issue-status list\"*) {before} ;; esac\nexec \"$(dirname \"$0\")/multica\" \"$@\"\n"
            ),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn a_hook_publishes_its_checkout_and_says_nothing_nor_writes_anything_where_no_issue_records_the_branch()
     {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, _checkout, _multica) = checkout(root.path(), CONTRACT);
        let program = root.path().join("multica");
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();

        assert_eq!(hooked(&program, &work_tree, TIME_TO_PUBLISH), "");
        assert_eq!(writes(root.path()), "set coflight.snapshot\n");
        assert_eq!(
            published(root.path())
                .scopes
                .keys()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["area:orders"]
        );

        // Before any issue records the branch, nothing is written to Multica, to the clone's
        // configuration or under the git common directory's `coflight/`.
        let git = |args: &[&str]| {
            let output = Command::new("git")
                .args(args)
                .current_dir(&work_tree)
                .output()
                .unwrap();
            String::from_utf8(output.stdout).unwrap()
        };
        git(&["switch", "--quiet", "--create", "plan/unrecorded"]);
        let calls = fs::read_to_string(root.path().join("calls")).unwrap();
        assert_eq!(hooked(&program, &work_tree, TIME_TO_PUBLISH), "");
        assert_eq!(writes(root.path()), "set coflight.snapshot\n");
        let more = fs::read_to_string(root.path().join("calls")).unwrap();
        assert!(
            more[calls.len()..]
                .lines()
                .all(|call| call.starts_with("issue-status list") || call.starts_with("issue list")),
            "{more}"
        );
        assert!(!git(&["config", "--local", "--list"]).contains("coflight"));
        let common = work_tree.join(git(&["rev-parse", "--git-common-dir"]).trim());
        assert!(!common.join("coflight").exists());
    }

    #[test]
    fn a_hook_on_a_detached_head_asks_multica_nothing_and_runs_no_scopes_command() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, _checkout, _multica) = checkout(
            root.path(),
            "version = 0\n[scopes]\nrun = \"touch scoped; echo area:orders\"\n",
        );
        // As each commit a rebase replays is.
        let switched = Command::new("git")
            .args(["switch", "--quiet", "--detach"])
            .current_dir(&work_tree)
            .status()
            .unwrap();
        assert!(switched.success());
        // A `multica` that fails, saying so, whatever it is asked.
        let refusing = root.path().join("refusing");
        fs::write(
            &refusing,
            "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/refused\"\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&refusing, fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(hooked(&refusing, &work_tree, TIME_TO_PUBLISH), "");
        assert!(!root.path().join("refused").exists());
        assert!(!work_tree.join("scoped").exists());
    }

    #[test]
    fn an_amended_commit_s_second_hook_writes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, _checkout, _multica) = checkout(root.path(), CONTRACT);
        let program = root.path().join("multica");
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        // `commit --amend` runs `post-commit` and then `post-rewrite`.
        assert_eq!(hooked(&program, &work_tree, TIME_TO_PUBLISH), "");
        assert_eq!(hooked(&program, &work_tree, TIME_TO_PUBLISH), "");
        assert_eq!(writes(root.path()), "set coflight.snapshot\n");
    }

    #[test]
    fn a_hook_that_fails_or_reaches_its_deadline_says_what_failed_in_one_line_and_writes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, checkout, _multica) = checkout(root.path(), CONTRACT);
        fs::create_dir_all(work_tree.join("src/orders")).unwrap();
        fs::write(work_tree.join("src/orders/create.rs"), "fn create() {}").unwrap();
        let one_line = |report: &str, says: &str| {
            assert!(
                report.starts_with("coflight publish --hook: ")
                    && report.contains(says)
                    && report.ends_with('\n')
                    && report.lines().count() == 1,
                "{report}"
            );
        };

        let failing = wrapping(root.path(), "failing", "echo 'unreachable' >&2; exit 1");
        one_line(
            &hooked(&failing, &work_tree, TIME_TO_PUBLISH),
            "unreachable",
        );

        let hanging = wrapping(root.path(), "hanging", "sleep 30");
        let started = Instant::now();
        one_line(
            &hooked(&hanging, &work_tree, Duration::from_secs(1)),
            "was stopped at the deadline",
        );
        assert!(started.elapsed() < Duration::from_secs(5));

        // Another publish or work call in the worktree holds it past the deadline.
        let held = hold(&checkout).unwrap();
        let started = Instant::now();
        one_line(
            &hooked(
                &root.path().join("multica"),
                &work_tree,
                Duration::from_secs(5),
            ),
            "still under way at the deadline",
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        drop(held);
        assert_eq!(writes(root.path()), "");
    }

    #[test]
    fn a_hook_stops_a_scopes_command_at_its_deadline_and_says_so_when_it_fails() {
        let root = tempfile::tempdir().unwrap();
        let (work_tree, _checkout, _multica) = checkout(
            root.path(),
            "version = 0\n[scopes]\nrun = \"sleep 30\"\ntimeout = \"10m\"\n",
        );
        let program = root.path().join("multica");
        let started = Instant::now();
        let report = hooked(&program, &work_tree, Duration::from_secs(6));
        assert!(started.elapsed() < Duration::from_secs(11));
        assert_eq!(
            report,
            "coflight publish --hook: the scopes command was still running at the deadline its caller set and was stopped\n"
        );

        let root = tempfile::tempdir().unwrap();
        let (work_tree, _checkout, _multica) = checkout(
            root.path(),
            "version = 0\n[scopes]\nrun = \"echo broken >&2; exit 3\"\n",
        );
        let report = hooked(&root.path().join("multica"), &work_tree, TIME_TO_PUBLISH);
        assert!(
            report.starts_with("coflight publish --hook: the scopes command failed (exit status: 3). Its output: broken")
                && report.lines().count() == 1,
            "{report}"
        );
        assert_eq!(writes(root.path()), "");
    }
}
