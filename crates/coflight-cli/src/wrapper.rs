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

use coflight_contract::{ContractError, RepoContract, Writable};
use coflight_multica::{IssueId, Multica, MulticaError, ProjectResource, Repository, RunIssue};

use crate::base_branch::{BaseBranch, BaseBranchError};
use crate::base_commit::{Base, BaseError};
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

/// Why a wrapper did not start its agent CLI. It is posted on the run's issue, in the words people
/// read there.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Refusal {
    #[error(
        "이 프로젝트에는 repository가 {0}개 있어, 어느 repository의 `coflight.toml`을 따를지 정할 수 없습니다. Coflight의 래퍼는 repository가 하나인 프로젝트의 이슈만 맡습니다."
    )]
    Repositories(usize),
    #[error(
        "이 프로젝트에는 로컬 폴더 자원이 있습니다. Coflight의 래퍼는 사람의 작업 폴더에서 그 자리로 도는 실행을 맡지 않습니다."
    )]
    LocalDirectory,
    #[error("base branch를 정하지 못했습니다.\n\n```\n{0}\n```")]
    BaseBranch(BaseBranchError),
    #[error("base commit이나 그 commit의 repository 계약을 읽지 못했습니다.\n\n```\n{0}\n```")]
    BaseCommit(GitError),
    #[error(
        "base commit {}의 `{file}`을 읽지 못했습니다. 이 이슈의 branch가 계약을 읽을 수 있는 base branch의 commit에서 시작할 때까지 실행은 시작되지 않습니다. base branch에서 계약을 고치고, 이 이슈의 branch가 이미 push되어 있으면 그 branch를 고친 commit 위로 rebase하거나 고친 commit을 merge합니다.\n\n```\n{cause}\n```",
        commit.short(),
        file = RepoContract::FILE
    )]
    Contract {
        commit: CommitSha,
        cause: ContractError,
    },
    #[error(
        "준비 명령이 {} 실행을 시작하지 않았습니다. 출력은 비밀을 담을 수 있어 이슈에 올리지 않고, 데몬이 도는 기계의 작업 폴더에 있는 `coflight-setup.log`에 남겼습니다.\n\n```\n{run}\n```",
        .failed.in_korean()
    )]
    Setup { run: String, failed: Failed },
    #[error("준비 명령을 돌리지 못했습니다: {0}")]
    SetupSpawn(io::Error),
    #[error(
        "Coflight의 래퍼는 아는 인자만 에이전트 CLI에 넘깁니다. 런타임 프로필이나 에이전트 설정의 `{0}` 인자는 그 목록에 없습니다."
    )]
    Argument(String),
    #[error(
        "`--settings`의 `{0}` 설정은 Coflight가 정하는 샌드박스를 넓히거나 샌드박스 밖에서 돌 수 있어 받지 않습니다."
    )]
    Setting(String),
    #[error("`{flag}` 인자로 받은 값을 읽지 못했습니다: {reason}")]
    Unreadable { flag: &'static str, reason: String },
    #[error(
        "`coflight`가 래퍼 옆에 없습니다(`{}`). 같은 release의 `coflight`, `coflight-claude`, `coflight-codex`를 한 폴더에 함께 설치합니다.",
        .0.display()
    )]
    CoflightMissing(PathBuf),
    #[error("{what}의 경로가 UTF-8이 아니어서 샌드박스 설정에 적을 수 없습니다: {}", path.display())]
    Path { what: &'static str, path: PathBuf },
    #[error(
        "Coflight는 Codex 0.175.0부터 샌드박스 설정, 리뷰어, 실행의 hook을 확인했습니다. 데몬이 도는 기계의 Codex를 올리면 이 실행을 맡습니다. 찾은 것: {0}"
    )]
    CodexVersion(String),
    #[error(
        "데몬이 실행마다 두는 `CODEX_HOME`이 없습니다. Coflight의 래퍼는 실행의 hook을 데몬 소유자의 Codex 설정에 쓰지 않으므로, 실행마다 `CODEX_HOME`을 두는 데몬에서만 Codex 실행을 맡습니다."
    )]
    CodexHome,
    #[error("실행의 `CODEX_HOME`에 hook을 두지 못했습니다: {0}")]
    CodexHooks(String),
    #[error(
        "이 branch의 `{0}`이 Claude Code의 샌드박스를 넓히는 항목(`sandbox`, `permissions.allow`, `permissions.additionalDirectories`)을 base commit과 다르게 둡니다. 실행은 샌드박스 밖 재실행을 열어 두므로 Claude Code가 이 항목을 적용하고, 그러면 branch의 변경이 샌드박스를 넓힙니다. 이 항목을 base commit과 같게 되돌리거나, base branch에서 바꾼 뒤 이 branch에 받아 다시 맡깁니다."
    )]
    ClaudeSandboxSettings(String),
    #[error(
        "checkout의 git 디렉터리가 checkout 밖(`{}`)에 있습니다. Coflight의 래퍼는 `.git`이 checkout 안에 있는 clone에서만 실행을 시작합니다. 다른 방식으로 만든 checkout이 이 작업 폴더에 남아 있으면 그 작업 폴더를 지운 뒤 다시 맡깁니다. 남은 checkout이 없다면 데몬 기계의 `multica`가 이런 clone을 만들지 않은 것이므로, `multica`와 Coflight를 모두 최신으로 올린 뒤 다시 맡깁니다.",
        .0.display()
    )]
    GitDirOutside(PathBuf),
    #[error("실행의 작업 폴더를 읽지 못했습니다: {0}")]
    Workdir(io::Error),
    #[error("래퍼 자신의 경로를 읽지 못했습니다: {0}")]
    WrapperPath(io::Error),
    #[error("Multica에서 실행의 이슈, 프로젝트나 checkout을 얻지 못했습니다.\n\n```\n{0}\n```")]
    Multica(MulticaError),
    #[error("checkout을 읽지 못했습니다.\n\n```\n{0}\n```")]
    Git(GitError),
    #[error("checkout을 이슈의 branch로 옮기지 못했습니다.\n\n```\n{0}\n```")]
    Branch(BranchError),
    #[error(
        "checkout을 `{branch}`로 옮겼지만 이슈에 그 branch를 기록하지 못했습니다. 기록하지 않은 branch의 일은 보드에 보이지 않으므로 실행을 시작하지 않았습니다.\n\n```\n{cause}\n```"
    )]
    BranchNotRecorded { branch: String, cause: MulticaError },
}

/// Prepares the run of `issue` for its agent CLI, in `workdir`. A run without an issue, such as a
/// chat, has no repository.
pub(crate) fn prepare(
    multica: &Multica,
    issue: Option<&IssueId>,
    workdir: PathBuf,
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
fn utf8<'a>(what: &'static str, path: &'a Path) -> Result<&'a str, Refusal> {
    path.to_str().ok_or_else(|| Refusal::Path {
        what,
        path: PathBuf::from(path),
    })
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
        .map_err(|_| Refusal::Path {
            what: "the wrapper's folder",
            path: folder.to_owned(),
        })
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

/// Tells why the run did not start, on its issue when it has one, and fails.
pub(crate) fn refuse(multica: &Multica, issue: Option<&RunIssue>, refusal: &Refusal) -> ExitCode {
    eprintln!("coflight: the run was not started: {refusal}");
    if let Some(issue) = issue {
        let comment = format!(
            "{}{refusal}",
            issue_comment::opening("Coflight가 이 실행을 시작하지 않았습니다.", &[])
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
        let told = Refusal::from(BaseError::Contract { commit, cause }).to_string();
        assert!(
            told.starts_with("base commit 0123456789ab의 `coflight.toml`을 읽지 못했습니다. ")
                && told.contains("rebase하거나 고친 commit을 merge합니다.")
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
