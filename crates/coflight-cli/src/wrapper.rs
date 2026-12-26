//! What a wrapper does before it becomes its agent CLI, whichever agent CLI that is: find the run's
//! issue and repository, check the repository out through the daemon as a clone of its own, put the
//! checkout on the issue's branch and record that branch on the issue, read the repository contract
//! at the base commit and run its setup commands. A run the wrapper cannot prepare is refused on its
//! issue rather than started with less than the contract asks.

pub(crate) mod claude;
pub(crate) mod codex;

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use coflight_contract::{ContractError, Language, RepoContract, Writable};
use coflight_multica::{IssueId, Multica, MulticaError, ProjectResource, Repository, RunIssue};

use crate::base_branch::{BaseBranch, BaseBranchError};
use crate::base_branch_head::BaseBranchHead;
use crate::base_commit::{Base, BaseError};
use crate::board_text::Text;
use crate::git::{Git, GitError};
use crate::issue_branch::{self, BranchError};
use crate::issue_comment;
use crate::setup::{self, SetupError};
use crate::timeout::Failed;
use coflight_contract::CommitSha;

/// The command beside the wrapper that the agent's commands and hooks run.
const COFLIGHT: &str = "coflight";

/// The command a run's agent CLI runs on its hook events, as a repository registers it for local
/// sessions, so that an agent CLI that runs the repository's registration too runs it once.
pub(crate) const NEW_COMMENTS_HOOK: &str = "coflight new-comments --hook";

/// What an agent CLI's next session in a checkout reads to run commands outside its sandbox, as
/// paths from the checkout's root: Claude Code's project settings, whose hooks run there, and
/// Codex's project folder. The issue branch carries a change to them from one runtime's run to
/// another's, so every wrapper keeps every agent CLI's from its agent.
pub(crate) const AGENT_CLI_SETTINGS: &[AgentCliSetting] = &[
    AgentCliSetting::File(".claude/settings.json"),
    AgentCliSetting::File(".claude/settings.local.json"),
    AgentCliSetting::Directory(".codex"),
];

/// A path of [`AGENT_CLI_SETTINGS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentCliSetting {
    File(&'static str),
    Directory(&'static str),
}

/// What in a checkout's git directory git reads to run commands of its own: the configuration,
/// which names hooks, filters, an fsmonitor and an ssh command, and the hooks. Git outside the
/// sandbox runs what is written there, as the daemon's checkout of the issue's next run does, so the
/// agent's commands write neither; the rest of the git directory they write, to commit.
pub(crate) const GIT_COMMANDS: &[&str] = &["config", "hooks"];

/// The file in the workdir that keeps what the last run's setup commands printed. Their output may
/// hold secrets, and the daemon posts the end of a failed run's stderr on its issue.
const SETUP_LOG: &str = "coflight-setup.log";

/// A run made ready for its agent CLI.
#[derive(Debug)]
pub(crate) struct Prepared {
    /// The folder the daemon prepared for the run, where it started the wrapper.
    pub(crate) workdir: PathBuf,
    /// The run's repository, checked out, when its project lists one.
    pub(crate) checkout: Option<Checkout>,
}

#[derive(Debug)]
pub(crate) struct Checkout {
    pub(crate) root: PathBuf,
    /// Where git keeps the checkout's history: `.git` at its root, since the daemon checks it out
    /// as a clone of its own.
    pub(crate) git_dir: PathBuf,
    pub(crate) base: Base,
}

impl Prepared {
    /// Where the agent CLI starts: the checkout's root, so the repository's instructions, rules,
    /// skills and hooks apply as in a local session; or the workdir when there is no repository.
    pub(crate) fn start(&self) -> &Path {
        self.checkout
            .as_ref()
            .map_or(&self.workdir, |checkout| &checkout.root)
    }

    /// The writable paths the contract at the base commit declares.
    pub(crate) fn writable(&self) -> &[Writable] {
        self.checkout
            .as_ref()
            .and_then(|checkout| checkout.base.contract.as_ref())
            .map_or(&[], |contract| &contract.writable)
    }

    /// The paths of [`GIT_COMMANDS`] in the checkout's git directory, when there is a checkout.
    pub(crate) fn git_commands(&self) -> Vec<PathBuf> {
        self.checkout
            .iter()
            .flat_map(|checkout| GIT_COMMANDS.iter().map(|path| checkout.git_dir.join(path)))
            .collect()
    }
}

/// Why a wrapper did not start its agent CLI.
#[derive(Debug)]
pub(crate) enum Refusal {
    /// The project lists this many repositories.
    Repositories(usize),
    LocalDirectory,
    BaseBranch(BaseBranchError),
    BaseCommit(GitError),
    Contract {
        commit: CommitSha,
        cause: ContractError,
    },
    Setup {
        run: String,
        failed: Failed,
    },
    SetupSpawn(io::Error),
    Argument(String),
    Setting(String),
    Unreadable {
        flag: &'static str,
        reason: String,
    },
    CoflightMissing(PathBuf),
    /// A path the agent CLI's settings or its `PATH` cannot hold.
    Path(PathBuf),
    /// What was found in place of a Codex Coflight has checked.
    CodexVersion(String),
    CodexHome,
    CodexHooks(String),
    ClaudeSandboxSettings(String),
    GitDirOutside(PathBuf),
    Workdir(io::Error),
    WrapperPath(io::Error),
    Multica(MulticaError),
    Git(GitError),
    Branch(BranchError),
    BranchNotRecorded {
        branch: String,
        cause: MulticaError,
    },
}

impl Refusal {
    /// Why, and what to do about it, in the words of `text`, with what a tool said of it quoted.
    fn told(&self, text: &Text) -> String {
        match self {
            Self::Repositories(count) => text.refused_repositories(*count),
            Self::LocalDirectory => text.refused_local_directory(),
            Self::BaseBranch(cause) => quoting(&text.refused_base_branch(), cause),
            Self::BaseCommit(cause) => quoting(&text.refused_base_commit(), cause),
            Self::Contract { commit, cause } => quoting(
                &text.refused_contract(commit.short(), RepoContract::FILE),
                cause,
            ),
            Self::Setup { run, failed } => {
                let why = match failed {
                    Failed::Exited(status) => match status.code() {
                        Some(code) => text.refused_setup_exited(code),
                        None => text.refused_setup_signalled(),
                    },
                    Failed::TimedOut(timeout) => {
                        text.refused_setup_timed_out(format!("{:#}", timeout.duration()))
                    }
                };
                quoting(
                    &format!("{why} {}", text.refused_setup_output(SETUP_LOG)),
                    run,
                )
            }
            Self::SetupSpawn(cause) => text.refused_setup_not_run(cause.to_string()),
            Self::Argument(argument) => text.refused_argument(argument.as_str()),
            Self::Setting(setting) => text.refused_setting(setting.as_str()),
            Self::Unreadable { flag, reason } => {
                text.refused_unreadable_argument(*flag, reason.as_str())
            }
            Self::CoflightMissing(path) => text.refused_coflight_missing(path.to_string_lossy()),
            Self::Path(path) => text.refused_path(path.to_string_lossy()),
            Self::CodexVersion(found) => text.refused_codex_version(found.as_str()),
            Self::CodexHome => text.refused_codex_home(),
            Self::CodexHooks(reason) => text.refused_codex_hooks(reason.as_str()),
            Self::ClaudeSandboxSettings(file) => text.refused_claude_settings(file.as_str()),
            Self::GitDirOutside(path) => text.refused_git_directory(path.to_string_lossy()),
            Self::Workdir(cause) => text.refused_workdir(cause.to_string()),
            Self::WrapperPath(cause) => text.refused_wrapper_path(cause.to_string()),
            Self::Multica(cause) => quoting(&text.refused_multica(), cause),
            Self::Git(cause) => quoting(&text.refused_checkout(), cause),
            Self::Branch(cause) => quoting(&text.refused_branch(), cause),
            Self::BranchNotRecorded { branch, cause } => {
                quoting(&text.refused_branch_record(branch.as_str()), cause)
            }
        }
    }
}

/// `why`, then `said`, what a tool printed or a command line, as it is.
fn quoting(why: &str, said: &dyn std::fmt::Display) -> String {
    format!("{why}\n\n```\n{said}\n```")
}

/// Prepares the run of `issue` for its agent CLI, in `workdir`. A run without an issue, such as a
/// chat, has no repository. Once the checkout can tell the language its repository declares,
/// `language` is that one, in which a refusal from then on is told on the issue.
pub(crate) fn prepare(
    multica: &Multica,
    issue: Option<&IssueId>,
    workdir: PathBuf,
    language: &mut Language,
) -> Result<Prepared, Refusal> {
    let repository = match issue {
        None => None,
        Some(issue) => {
            let issue = multica.issue(issue.as_ref())?;
            match &issue.project {
                None => None,
                Some(project) => only_repository(multica.project_resources(project)?)?
                    .map(|repository| (issue, repository)),
            }
        }
    };
    let Some((issue, repository)) = repository else {
        return Ok(Prepared {
            workdir,
            checkout: None,
        });
    };
    let git = Git::discover(&multica.checkout(&workdir, &repository)?)?;
    let git_dir = own_git_dir(&git)?;
    let base_branch = BaseBranch::of(&git, std::slice::from_ref(&repository))?;
    match BaseBranchHead::read(&git, &base_branch) {
        Ok(head) => *language = head.language(),
        Err(error) => eprintln!(
            "coflight: the language of the issue is unknown, so a refusal is told in `{}`: {error}",
            language.tag()
        ),
    }
    let identity = git.repository()?;
    issue_branch::in_repository(&issue, &identity)?;
    let catalog = multica.status_catalog()?;
    let branch = if let Some(branch) = issue_branch::recorded(&issue)?.map(str::to_owned) {
        issue_branch::sole(
            &issue,
            &branch,
            &issue_branch::recording(multica, &identity, &catalog.unfinished())?,
        )?;
        branch
    } else {
        let branch = issue_branch::default_name(&issue.key);
        issue_branch::claim(
            multica,
            &catalog,
            Some(&issue.id),
            &branch,
            base_branch.name(),
            &identity,
        )?;
        branch
    };
    let followed = issue_branch::follow(&git, &branch)?;
    issue_branch::record(multica, &issue, &branch, &identity).map_err(|error| match error {
        BranchError::Multica(cause) => Refusal::BranchNotRecorded {
            branch: branch.clone(),
            cause,
        },
        refused => Refusal::Branch(refused),
    })?;
    eprintln!(
        "coflight: the run works on `{branch}`, {}. {}",
        followed.how(),
        base_branch.describe()
    );
    let base = Base::read(&git, base_branch)?;
    match &base.contract {
        None => eprintln!(
            "coflight: the base commit {} has no coflight.toml, so the run declares no setup commands or writable paths",
            base.commit.short()
        ),
        Some(contract) => setup::run(git.root(), &workdir.join(SETUP_LOG), &contract.setup)?,
    }
    Ok(Prepared {
        workdir,
        checkout: Some(Checkout {
            root: git.root().to_owned(),
            git_dir,
            base,
        }),
    })
}

/// The checkout's git directory, refused unless it is the one at its root that no other checkout
/// shares: the sandbox opens the checkout to the agent's commands, and git directories elsewhere
/// would have to be opened apart from it.
fn own_git_dir(git: &Git) -> Result<PathBuf, Refusal> {
    let git_dir = git.git_dir()?;
    let at_root = git.root().join(".git");
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if same(&git_dir, &at_root) && same(&git.common_dir()?, &at_root) {
        Ok(at_root)
    } else {
        Err(Refusal::GitDirOutside(git_dir))
    }
}

/// The one repository a project lists, or `None` when it lists none.
fn only_repository(resources: Vec<ProjectResource>) -> Result<Option<Repository>, Refusal> {
    if resources
        .iter()
        .any(|resource| matches!(resource, ProjectResource::LocalDirectory))
    {
        return Err(Refusal::LocalDirectory);
    }
    let mut repositories: Vec<Repository> = resources
        .into_iter()
        .filter_map(|resource| match resource {
            ProjectResource::Repository(repository) => Some(repository),
            ProjectResource::LocalDirectory | ProjectResource::Other(_) => None,
        })
        .collect();
    match repositories.len() {
        0 | 1 => Ok(repositories.pop()),
        count => Err(Refusal::Repositories(count)),
    }
}

/// `path` as the text an agent CLI's settings hold, refused when it is not UTF-8.
fn utf8(path: &Path) -> Result<&str, Refusal> {
    path.to_str()
        .ok_or_else(|| Refusal::Path(PathBuf::from(path)))
}

/// The `PATH` an agent CLI runs with: the folder of the running wrapper first, so that the agent's
/// commands and hooks run the `coflight` installed with it, which is refused when it is missing.
pub(crate) fn path_with_coflight() -> Result<OsString, Refusal> {
    let wrapper = std::env::current_exe().map_err(Refusal::WrapperPath)?;
    let coflight = wrapper.with_file_name(COFLIGHT);
    if !coflight.is_file() {
        return Err(Refusal::CoflightMissing(coflight));
    }
    let folder = wrapper
        .parent()
        .expect("an executable's path names a file in a folder");
    let rest = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(folder.to_owned()).chain(std::env::split_paths(&rest)))
        .map_err(|_| Refusal::Path(folder.to_owned()))
}

impl From<BaseError> for Refusal {
    fn from(error: BaseError) -> Self {
        match error {
            BaseError::Contract { commit, cause } => Self::Contract { commit, cause },
            BaseError::Git(error) => Self::BaseCommit(error),
        }
    }
}

impl From<SetupError> for Refusal {
    fn from(error: SetupError) -> Self {
        match error {
            SetupError::Failed { run, failed } => Self::Setup { run, failed },
            SetupError::Io(error) => Self::SetupSpawn(error),
        }
    }
}

impl From<BaseBranchError> for Refusal {
    fn from(error: BaseBranchError) -> Self {
        Self::BaseBranch(error)
    }
}

impl From<MulticaError> for Refusal {
    fn from(error: MulticaError) -> Self {
        Self::Multica(error)
    }
}

impl From<GitError> for Refusal {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}

impl From<BranchError> for Refusal {
    fn from(error: BranchError) -> Self {
        Self::Branch(error)
    }
}

/// Tells why the run did not start, on its issue in `language` when it has one, and fails.
pub(crate) fn refuse(
    multica: &Multica,
    issue: Option<&RunIssue>,
    refusal: &Refusal,
    language: Language,
) -> ExitCode {
    eprintln!(
        "coflight: the run was not started: {}",
        refusal.told(Text::of(Language::English))
    );
    if let Some(issue) = issue {
        let text = Text::of(language);
        let comment = format!(
            "{}{}",
            issue_comment::opening(&text.refused(), &[]),
            refusal.told(text)
        );
        if let Err(error) = multica.comment(&issue.issue, issue.trigger_comment.as_ref(), &comment)
        {
            eprintln!("coflight: the refusal could not be posted on the issue: {error}");
        }
    }
    ExitCode::FAILURE
}

/// Fails before the run's issue is known, so only the wrapper's stderr can say why.
pub(crate) fn fail(error: &dyn std::error::Error) -> ExitCode {
    eprintln!("coflight: {error}");
    ExitCode::FAILURE
}

/// Replaces this process with `command`, which keeps the daemon's stdin and stdout.
pub(crate) fn exec(mut command: Command) -> ExitCode {
    let error = command.exec();
    eprintln!(
        "coflight: cannot start `{}`: {error}",
        command.get_program().to_string_lossy()
    );
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(url: &str) -> ProjectResource {
        ProjectResource::Repository(Repository {
            url: url.to_owned(),
            pinned_ref: None,
        })
    }

    #[test]
    fn an_unreadable_contract_at_the_base_commit_says_how_a_run_gets_past_it() {
        let commit = CommitSha::parse("0123456789abcdef0123456789abcdef01234567").unwrap();
        let cause = RepoContract::parse("version = 0\nunknown = 1\n").unwrap_err();
        let told =
            Refusal::from(BaseError::Contract { commit, cause }).told(Text::of(Language::English));
        assert!(
            told.starts_with(
                "At the base commit 0123456789ab, `coflight.toml` could not be read. "
            ) && told.contains("rebase it onto the fixed commit or merge that commit into it.")
                && told.contains("unknown"),
            "{told}"
        );
    }

    #[test]
    fn a_checkout_whose_git_directory_is_outside_it_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(root.path())
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "--quiet", "--initial-branch=main", "clone"]);
        git(&[
            "-C",
            "clone",
            "-c",
            "user.name=Someone",
            "-c",
            "user.email=someone@example.com",
            "commit",
            "--quiet",
            "--allow-empty",
            "--message",
            "start",
        ]);
        git(&["-C", "clone", "worktree", "add", "--quiet", "../linked"]);
        let clone = Git::discover(&root.path().join("clone")).unwrap();
        assert_eq!(own_git_dir(&clone).unwrap(), clone.root().join(".git"));
        let linked = Git::discover(&root.path().join("linked")).unwrap();
        assert!(matches!(
            own_git_dir(&linked),
            Err(Refusal::GitDirOutside(dir)) if dir.starts_with(clone.root())
        ));
    }

    #[test]
    fn a_run_takes_the_one_repository_its_project_lists() {
        assert!(matches!(only_repository(vec![]), Ok(None)));
        assert!(matches!(
            only_repository(vec![ProjectResource::Other("notion_page".to_owned()), repository("a")]),
            Ok(Some(Repository { url, .. })) if url == "a"
        ));
        assert!(matches!(
            only_repository(vec![repository("a"), repository("b")]),
            Err(Refusal::Repositories(2))
        ));
        assert!(matches!(
            only_repository(vec![repository("a"), ProjectResource::LocalDirectory]),
            Err(Refusal::LocalDirectory)
        ));
    }
}
