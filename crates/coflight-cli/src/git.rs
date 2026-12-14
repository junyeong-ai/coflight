//! Every git call Coflight makes, each within a time limit.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output};
use std::time::{Duration, Instant};

use crate::output;
use coflight_contract::CommitSha;
use coflight_multica::RepositoryIdentity;
use coflight_process::{Captured, output_within};

/// The remote Coflight reads the default branch from and pushes to.
const REMOTE: &str = "origin";
/// Where `git clone` and `git remote set-head` record the remote's default branch.
const REMOTE_HEAD: &str = "refs/remotes/origin/HEAD";
/// How long one `git` call may run, a fetch over a slow network included. One that runs longer is
/// taken to hang and is stopped with everything it started.
const LIMIT: Duration = Duration::from_mins(30);

/// How a local branch stands to the remote's, as last fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// The local branch holds every commit the remote's does.
    UpToDate,
    /// The remote's holds commits the local branch lacks, and the local branch holds none it lacks.
    Behind,
    /// Each holds commits the other lacks.
    Diverged,
}

/// Why a `git` call gave no answer Coflight can use.
#[derive(Debug, thiserror::Error)]
pub(crate) enum GitError {
    #[error("cannot start `git`: {0}")]
    Spawn(std::io::Error),
    #[error("`git {command}` failed ({status}):\n{output}")]
    Failed {
        command: String,
        status: ExitStatus,
        output: String,
    },
    #[error("`git {command}` {reason}")]
    Output { command: String, reason: String },
    #[error("`git {command}` ran past {} minutes and was stopped", .limit.as_secs() / 60)]
    TimedOut { command: String, limit: Duration },
    /// It was still running at the deadline its caller set, and was stopped with everything it
    /// started, or was not started past it.
    #[error("`git {command}` was stopped at the deadline its caller set")]
    PastDeadline { command: String },
}

/// The repository a session works in, at the root of its checkout.
#[derive(Debug)]
pub(crate) struct Git {
    root: PathBuf,
    /// When every call must have ended, if [`Git::with_deadline`] set it.
    deadline: Option<Instant>,
}

impl Git {
    /// The repository `dir` is in.
    pub(crate) fn discover(dir: &Path) -> Result<Self, GitError> {
        let args = ["rev-parse", "--show-toplevel"];
        let output = call(dir, &args, None)?;
        if !output.status.success() {
            return Err(failed(&args, &output));
        }
        let root = text(&args, output)?;
        Ok(Self {
            root: PathBuf::from(root.trim_end_matches('\n')),
            deadline: None,
        })
    }

    /// This checkout with every git call ended by `deadline`: one still running then is stopped,
    /// and none starts after it, so a caller whose time is bounded, such as a git hook's publish,
    /// ends in its time.
    pub(crate) fn with_deadline(self, deadline: Instant) -> Self {
        Self {
            deadline: Some(deadline),
            ..self
        }
    }

    /// When every call must have ended, if [`Git::with_deadline`] set it, for what the caller waits
    /// on in the checkout beside git, such as its locks and the repository's commands.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The branch HEAD is on, or `None` when HEAD is detached.
    pub(crate) fn current_branch(&self) -> Result<Option<String>, GitError> {
        let args = ["symbolic-ref", "--quiet", "--short", "HEAD"];
        let output = self.call(&args, None)?;
        match output.status.code() {
            Some(0) => Ok(Some(text(&args, output)?.trim_end().to_owned())),
            Some(1) => Ok(None),
            _ => Err(failed(&args, &output)),
        }
    }

    /// The commit HEAD's branch started from on the remote's `base_branch`, as last fetched: their
    /// merge base.
    pub(crate) fn base_commit(&self, base_branch: &str) -> Result<CommitSha, GitError> {
        let reference = remote_ref(base_branch);
        let args = ["merge-base", "HEAD", &reference];
        let output = self.call(&args, None)?;
        match output.status.code() {
            Some(0) => sha(&args, output),
            Some(1) => Err(GitError::Output {
                command: args.join(" "),
                reason: format!("found no commit HEAD shares with {reference}"),
            }),
            _ => Err(failed(&args, &output)),
        }
    }

    /// The file at `path` in `commit`, or `None` when the commit has none there.
    pub(crate) fn file_at(
        &self,
        commit: &CommitSha,
        path: &str,
    ) -> Result<Option<String>, GitError> {
        let listed = ["ls-tree", "--name-only", "-z", commit.as_ref(), "--", path];
        if self.success(&listed)?.stdout.is_empty() {
            return Ok(None);
        }
        let object = format!("{commit}:{path}");
        let args = ["cat-file", "blob", &object];
        text(&args, self.success(&args)?).map(Some)
    }

    /// The repository's common git directory, which every worktree of it shares.
    pub(crate) fn common_dir(&self) -> Result<PathBuf, GitError> {
        let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        let printed = text(&args, self.success(&args)?)?;
        Ok(PathBuf::from(printed.trim_end_matches('\n')))
    }

    /// The roots of the repository's worktrees that have a working tree, as `git worktree list`
    /// lists them, the main one first. A root whose directory was removed without telling git is
    /// listed until git prunes it.
    pub(crate) fn worktrees(&self) -> Result<Vec<PathBuf>, GitError> {
        let args = ["worktree", "list", "--porcelain", "-z"];
        let listed = text(&args, self.success(&args)?)?;
        Ok(listed
            .split("\0\0")
            .filter_map(|record| {
                let fields: Vec<&str> = record.split('\0').collect();
                let root = fields
                    .iter()
                    .find_map(|field| field.strip_prefix("worktree "))?;
                (!fields.contains(&"bare")).then(|| PathBuf::from(root))
            })
            .collect())
    }

    /// This checkout's own git directory: a worktree's, not the one its worktrees share.
    pub(crate) fn git_dir(&self) -> Result<PathBuf, GitError> {
        let args = ["rev-parse", "--path-format=absolute", "--git-dir"];
        Ok(PathBuf::from(text(&args, self.success(&args)?)?.trim()))
    }

    /// A copy of this checkout's index, or of HEAD's tree when the checkout has none yet, which
    /// git can refresh or change without taking the checkout's index lock. The copy keeps the
    /// index's modification time: git compares by content an entry no older than its index file,
    /// since a file rewritten at the same size within the same clock tick looks unchanged by its
    /// stat, and a copy as new as the moment it was made would let those entries be trusted. The
    /// time is read before the copy, so an index rewritten meanwhile errs towards comparing.
    fn index_copy(&self) -> Result<IndexCopy, GitError> {
        let dir = tempfile::tempdir().map_err(GitError::Spawn)?;
        let copy = IndexCopy {
            path: dir.path().join("index"),
            _dir: dir,
        };
        let own = self.git_dir()?.join("index");
        if own.exists() {
            let modified = std::fs::metadata(&own)
                .and_then(|metadata| metadata.modified())
                .map_err(GitError::Spawn)?;
            std::fs::read(&own)
                .and_then(|content| std::fs::write(copy.path(), content))
                .map_err(GitError::Spawn)?;
            std::fs::File::options()
                .write(true)
                .open(copy.path())
                .and_then(|file| file.set_modified(modified))
                .map_err(GitError::Spawn)?;
        } else {
            self.success_in(copy.path(), &["read-tree", "HEAD"])?;
        }
        Ok(copy)
    }

    /// The remote's default branch as the last fetch recorded it, such as `main`: the fetched
    /// branch `origin/HEAD` points to. `None` when `origin/HEAD` is missing, is a plain ref rather
    /// than a pointer, as in some checkouts a daemon prepares, or points to a branch no longer
    /// fetched.
    pub(crate) fn fetched_default_branch(&self) -> Result<Option<String>, GitError> {
        let args = ["symbolic-ref", "--quiet", REMOTE_HEAD];
        let output = self.call(&args, None)?;
        match output.status.code() {
            Some(0) => {}
            Some(1) => return Ok(None),
            _ => return Err(failed(&args, &output)),
        }
        let printed = text(&args, output)?;
        let target = printed.trim();
        let Some(branch) = target
            .strip_prefix(&remote_ref(""))
            .filter(|branch| !branch.is_empty())
        else {
            return Err(GitError::Output {
                command: args.join(" "),
                reason: format!("printed {target:?}, which is not a branch of {REMOTE}"),
            });
        };
        Ok(self.has_fetched_branch(branch)?.then(|| branch.to_owned()))
    }

    /// The repository the remote is, as Multica tells repositories apart, from its URL with git's
    /// `insteadOf` rewrites applied.
    pub(crate) fn repository(&self) -> Result<RepositoryIdentity, GitError> {
        let args = ["remote", "get-url", REMOTE];
        Ok(RepositoryIdentity::of_url(&text(
            &args,
            self.success(&args)?,
        )?))
    }

    /// The remote's default branch as the remote names it now, or `None` when it names none, as an
    /// empty repository does.
    pub(crate) fn remote_default_branch(&self) -> Result<Option<String>, GitError> {
        let args = ["ls-remote", "--symref", REMOTE, "HEAD"];
        let listed = text(&args, self.success(&args)?)?;
        Ok(listed
            .lines()
            .find_map(|line| {
                line.strip_prefix("ref: refs/heads/")?
                    .strip_suffix("\tHEAD")
            })
            .map(str::to_owned))
    }

    /// The commit `revision` names in this repository, such as `HEAD`, a branch or a shortened hash,
    /// or `None` when it names none or more than one.
    pub(crate) fn commit(&self, revision: &str) -> Result<Option<CommitSha>, GitError> {
        let reference = format!("{revision}^{{commit}}");
        let args = [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            reference.as_str(),
        ];
        let output = self.call(&args, None)?;
        match output.status.code() {
            Some(0) => sha(&args, output).map(Some),
            Some(1) => Ok(None),
            _ => Err(failed(&args, &output)),
        }
    }

    /// The commit the remote's `branch` is at, as last fetched.
    pub(crate) fn fetched_head(&self, branch: &str) -> Result<CommitSha, GitError> {
        let reference = format!("{}^{{commit}}", remote_ref(branch));
        let args = ["rev-parse", "--verify", reference.as_str()];
        sha(&args, self.success(&args)?)
    }

    /// Whether the repository has a local `branch`.
    pub(crate) fn has_local_branch(&self, branch: &str) -> Result<bool, GitError> {
        self.has_ref(&format!("refs/heads/{branch}"))
    }

    /// Whether the repository has the tag `name`.
    pub(crate) fn has_tag(&self, name: &str) -> Result<bool, GitError> {
        self.has_ref(&format!("refs/tags/{name}"))
    }

    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool, GitError> {
        let args = ["merge-base", "--is-ancestor", ancestor, descendant];
        let output = self.call(&args, None)?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(failed(&args, &output)),
        }
    }

    fn has_ref(&self, reference: &str) -> Result<bool, GitError> {
        let args = ["show-ref", "--verify", "--quiet", reference];
        let output = self.call(&args, None)?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(failed(&args, &output)),
        }
    }

    /// Whether the remote has `branch`, asking the remote rather than the last fetch.
    pub(crate) fn has_remote_branch(&self, branch: &str) -> Result<bool, GitError> {
        let reference = format!("refs/heads/{branch}");
        let args = ["ls-remote", "--exit-code", "--heads", REMOTE, &reference];
        let output = self.call(&args, None)?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(2) => Ok(false),
            _ => Err(failed(&args, &output)),
        }
    }

    /// The branches the remote has now, asking the remote rather than the last fetch.
    pub(crate) fn remote_branches(&self) -> Result<BTreeSet<String>, GitError> {
        let args = ["ls-remote", "--heads", REMOTE];
        let output = self.success(&args)?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .filter_map(|(_, reference)| reference.strip_prefix("refs/heads/"))
            .map(ToOwned::to_owned)
            .collect())
    }

    /// Whether the last fetch saw `branch` on the remote.
    pub(crate) fn has_fetched_branch(&self, branch: &str) -> Result<bool, GitError> {
        let reference = format!("refs/remotes/{REMOTE}/{branch}^{{commit}}");
        let args = ["rev-parse", "--verify", "--quiet", &reference];
        let output = self.call(&args, None)?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(failed(&args, &output)),
        }
    }

    /// Fetches the remote's `branch` into its remote-tracking ref.
    pub(crate) fn fetch_branch(&self, branch: &str) -> Result<(), GitError> {
        let refspec = format!("+refs/heads/{branch}:{}", remote_ref(branch));
        self.success(&["fetch", "--quiet", REMOTE, &refspec])
            .map(drop)
    }

    /// Moves HEAD to the local `branch`, carrying uncommitted changes as `git switch` does.
    pub(crate) fn switch(&self, branch: &str) -> Result<(), GitError> {
        self.success(&["switch", "--quiet", branch]).map(drop)
    }

    /// Creates `branch` at HEAD and moves to it.
    pub(crate) fn switch_new(&self, branch: &str) -> Result<(), GitError> {
        self.success(&["switch", "--quiet", "--create", branch])
            .map(drop)
    }

    /// Creates a local `branch` that tracks the remote's, as last fetched, and moves to it.
    pub(crate) fn switch_tracking(&self, branch: &str) -> Result<(), GitError> {
        let upstream = format!("{REMOTE}/{branch}");
        self.success(&[
            "switch", "--quiet", "--create", branch, "--track", &upstream,
        ])
        .map(drop)
    }

    /// How the local `branch` stands to the remote's, as last fetched.
    pub(crate) fn standing(&self, branch: &str) -> Result<Standing, GitError> {
        let local = format!("refs/heads/{branch}");
        let remote = remote_ref(branch);
        if self.is_ancestor(&remote, &local)? {
            Ok(Standing::UpToDate)
        } else if self.is_ancestor(&local, &remote)? {
            Ok(Standing::Behind)
        } else {
            Ok(Standing::Diverged)
        }
    }

    /// Moves the current branch forward to the remote's `branch`, as last fetched, carrying
    /// uncommitted changes; git refuses when they would be overwritten.
    pub(crate) fn fast_forward(&self, branch: &str) -> Result<(), GitError> {
        self.success(&["merge", "--quiet", "--ff-only", &remote_ref(branch)])
            .map(drop)
    }

    /// Fetches the remote's `branches` into their remote-tracking refs, in one fetch.
    pub(crate) fn fetch_branches(&self, branches: &[&str]) -> Result<(), GitError> {
        let refspecs: Vec<String> = branches
            .iter()
            .map(|branch| format!("+refs/heads/{branch}:{}", remote_ref(branch)))
            .collect();
        let mut args = vec!["fetch", "--quiet", REMOTE];
        args.extend(refspecs.iter().map(String::as_str));
        self.success(&args).map(drop)
    }

    /// The paths this checkout changed since `base`: in commits, in uncommitted changes, and in
    /// files git does not track yet. A renamed file counts at both of its paths. It is read through
    /// a copy of the index: comparing the files with `base` refreshes what the index knows of them,
    /// which in the checkout's own index would take its lock and fail a commit made there meanwhile.
    pub(crate) fn changed_since(&self, base: &CommitSha) -> Result<Vec<String>, GitError> {
        let index = self.index_copy()?;
        let mut paths = listed_paths(&self.success_in(
            index.path(),
            &["diff", "--name-only", "--no-renames", "-z", base.as_ref()],
        )?);
        paths.extend(listed_paths(&self.success_in(
            index.path(),
            &["ls-files", "--others", "--exclude-standard", "-z"],
        )?));
        paths.sort_unstable();
        paths.dedup();
        Ok(paths)
    }

    fn call(&self, args: &[&str], input: Option<&str>) -> Result<Output, GitError> {
        call_within(&self.root, args, input, None, LIMIT, self.deadline)
    }

    fn success(&self, args: &[&str]) -> Result<Output, GitError> {
        let output = self.call(args, None)?;
        if output.status.success() {
            Ok(output)
        } else {
            Err(failed(args, &output))
        }
    }

    /// Runs `git` with `index` as its index in place of the checkout's.
    fn success_in(&self, index: &Path, args: &[&str]) -> Result<Output, GitError> {
        let output = call_within(&self.root, args, None, Some(index), LIMIT, self.deadline)?;
        if output.status.success() {
            Ok(output)
        } else {
            Err(failed(args, &output))
        }
    }
}

/// A copy of a checkout's index in a folder of its own, removed when dropped.
struct IndexCopy {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl IndexCopy {
    fn path(&self) -> &Path {
        &self.path
    }
}

/// The paths a command printed, each ended by NUL.
fn listed_paths(output: &Output) -> Vec<String> {
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect()
}

/// Where a fetch of the remote's `branch` is kept.
fn remote_ref(branch: &str) -> String {
    format!("refs/remotes/{REMOTE}/{branch}")
}

/// Runs `git` in `dir` within [`LIMIT`], as [`call_within`] does.
fn call(dir: &Path, args: &[&str], input: Option<&str>) -> Result<Output, GitError> {
    call_within(dir, args, input, None, LIMIT, None)
}

/// Runs `git` in `dir`, stopping it and everything it started once it runs past `limit`, or past
/// `deadline` when that comes first. It runs no hook: what a checkout's hooks do is for the
/// repository's own tooling and its sessions to start, and in a run they may have been written by
/// an agent whose sandbox Coflight's git calls are outside of. Its stdin is `input` or nothing, and
/// its output is captured, so it never writes into what a hook prints for its agent CLI. It uses
/// `index` in place of the checkout's index when given. It never prompts for credentials, which
/// would wait on a terminal nobody watches, and takes no optional lock, such as the index lock
/// `git status` takes to refresh the index, which would fail a commit made in the checkout at that
/// moment; a command whose own work needs a lock still takes it.
fn call_within(
    dir: &Path,
    args: &[&str],
    input: Option<&str>,
    index: Option<&Path>,
    limit: Duration,
    deadline: Option<Instant>,
) -> Result<Output, GitError> {
    let left = deadline
        .map(|deadline| deadline.saturating_duration_since(Instant::now()))
        .filter(|left| *left < limit);
    let past_deadline = || GitError::PastDeadline {
        command: args.join(" "),
    };
    if left.is_some_and(|left| left.is_zero()) {
        return Err(past_deadline());
    }
    let mut command = Command::new("git");
    command
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    let bound = left.unwrap_or(limit);
    match output_within(&mut command, input.map(str::as_bytes), bound).map_err(GitError::Spawn)? {
        Captured::TimedOut if left.is_some() => Err(past_deadline()),
        Captured::TimedOut => Err(GitError::TimedOut {
            command: args.join(" "),
            limit,
        }),
        Captured::Exited(output) => Ok(output),
    }
}

fn failed(args: &[&str], output: &Output) -> GitError {
    let mut both = output.stdout.clone();
    both.extend_from_slice(&output.stderr);
    GitError::Failed {
        command: args.join(" "),
        status: output.status,
        output: output::tail(&both).trim_end().to_owned(),
    }
}

fn text(args: &[&str], output: Output) -> Result<String, GitError> {
    String::from_utf8(output.stdout).map_err(|_| GitError::Output {
        command: args.join(" "),
        reason: "printed what is not UTF-8".to_owned(),
    })
}

fn sha(args: &[&str], output: Output) -> Result<CommitSha, GitError> {
    let printed = text(args, output)?;
    CommitSha::parse(printed.trim()).ok_or_else(|| GitError::Output {
        command: args.join(" "),
        reason: format!("printed {printed:?}, which is not a full commit hash"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
    }

    #[test]
    fn a_bare_clone_lists_only_the_worktrees_that_have_a_working_tree() {
        let root = tempfile::tempdir().unwrap();
        git(
            root.path(),
            &[
                "init",
                "--quiet",
                "--bare",
                "--initial-branch=main",
                "bare.git",
            ],
        );
        git(
            &root.path().join("bare.git"),
            &[
                "worktree", "add", "--quiet", "--orphan", "-b", "work", "../work",
            ],
        );
        let roots = Git::discover(&root.path().join("work"))
            .unwrap()
            .worktrees()
            .unwrap();
        assert_eq!(roots, [root.path().join("work").canonicalize().unwrap()]);
    }

    #[test]
    fn a_revision_resolves_to_its_commit_s_full_hash_and_one_naming_no_commit_to_none() {
        let root = tempfile::tempdir().unwrap();
        git(root.path(), &["init", "--quiet", "--initial-branch=main"]);
        git(
            root.path(),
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
        let repository = Git::discover(root.path()).unwrap();
        let start = head(root.path());

        for revision in ["HEAD", "main", start.short()] {
            assert_eq!(repository.commit(revision).unwrap(), Some(start.clone()));
        }
        for revision in ["no-such-branch", "HEAD~1", "-x"] {
            assert_eq!(repository.commit(revision).unwrap(), None, "{revision}");
        }
    }

    #[test]
    fn a_renamed_file_counts_as_changed_at_both_of_its_paths() {
        let root = tempfile::tempdir().unwrap();
        let commit = |message: &str| {
            git(
                root.path(),
                &[
                    "-c",
                    "user.name=Someone",
                    "-c",
                    "user.email=someone@example.com",
                    "commit",
                    "--quiet",
                    "--message",
                    message,
                ],
            );
        };
        git(root.path(), &["init", "--quiet", "--initial-branch=main"]);
        git(root.path(), &["config", "diff.renames", "true"]);
        std::fs::write(root.path().join("old.txt"), "the same lines\n".repeat(20)).unwrap();
        git(root.path(), &["add", "old.txt"]);
        commit("start");
        let repository = Git::discover(root.path()).unwrap();
        let start = head(root.path());
        git(root.path(), &["mv", "old.txt", "new.txt"]);
        commit("rename");

        assert_eq!(
            repository.changed_since(&start).unwrap(),
            ["new.txt".to_owned(), "old.txt".to_owned()]
        );
    }

    #[test]
    fn a_copy_of_the_index_keeps_the_time_git_tells_racy_entries_by() {
        let root = tempfile::tempdir().unwrap();
        git(root.path(), &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(root.path().join("a.txt"), "one\n").unwrap();
        git(root.path(), &["add", "a.txt"]);
        let index = root.path().join(".git/index");
        let then = std::time::SystemTime::UNIX_EPOCH + Duration::from_hours(24);
        std::fs::File::options()
            .write(true)
            .open(&index)
            .unwrap()
            .set_modified(then)
            .unwrap();

        let copy = Git::discover(root.path()).unwrap().index_copy().unwrap();
        let copied = std::fs::metadata(copy.path()).unwrap();
        assert_eq!(copied.modified().unwrap(), then);
        assert_eq!(
            std::fs::read(copy.path()).unwrap(),
            std::fs::read(&index).unwrap()
        );
    }

    #[test]
    fn reading_a_checkout_leaves_its_index_as_it_was() {
        let root = tempfile::tempdir().unwrap();
        git(root.path(), &["init", "--quiet", "--initial-branch=main"]);
        git(root.path(), &["config", "user.name", "Someone"]);
        git(
            root.path(),
            &["config", "user.email", "someone@example.com"],
        );
        std::fs::write(root.path().join("a.txt"), "one\n").unwrap();
        std::fs::write(root.path().join("b.txt"), "one\n").unwrap();
        git(root.path(), &["add", "a.txt", "b.txt"]);
        git(root.path(), &["commit", "--quiet", "--message", "start"]);
        std::fs::write(root.path().join("b.txt"), "two\n").unwrap();
        std::fs::write(root.path().join("c.txt"), "new\n").unwrap();
        // a.txt holds what was committed but no longer looks as the index saw it, which a read
        // that refreshes the index writes there.
        std::fs::File::options()
            .write(true)
            .open(root.path().join("a.txt"))
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH + Duration::from_hours(24))
            .unwrap();
        let index = root.path().join(".git/index");
        let before = std::fs::read(&index).unwrap();
        let repository = Git::discover(root.path()).unwrap();
        let base = head(root.path());

        assert_eq!(repository.changed_since(&base).unwrap(), ["b.txt", "c.txt"]);
        assert_eq!(std::fs::read(&index).unwrap(), before);
    }

    /// The commit `dir`'s checkout is at.
    fn head(dir: &Path) -> CommitSha {
        CommitSha::parse(git_output(dir, &["rev-parse", "HEAD"]).trim())
            .expect("git prints HEAD's full hash")
    }

    fn git_output(dir: &Path, args: &[&str]) -> String {
        String::from_utf8(
            Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
    }

    #[test]
    fn a_git_call_past_its_limit_or_its_caller_s_deadline_is_stopped() {
        let root = tempfile::tempdir().unwrap();
        git(root.path(), &["init", "--quiet"]);
        let wait = ["-c", "alias.wait=!sleep 30", "wait"];
        let started = std::time::Instant::now();
        assert!(matches!(
            call_within(
                root.path(),
                &wait,
                None,
                None,
                Duration::from_millis(500),
                None,
            ),
            Err(GitError::TimedOut { .. })
        ));
        assert!(started.elapsed() < Duration::from_secs(10));

        let started = std::time::Instant::now();
        let bounded = Git::discover(root.path())
            .unwrap()
            .with_deadline(started + Duration::from_millis(500));
        assert!(matches!(
            bounded.call(&wait, None),
            Err(GitError::PastDeadline { .. })
        ));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(matches!(
            bounded.current_branch(),
            Err(GitError::PastDeadline { .. })
        ));
    }

    #[test]
    fn a_folder_outside_any_repository_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            Git::discover(dir.path()),
            Err(GitError::Failed { .. })
        ));
    }
}
