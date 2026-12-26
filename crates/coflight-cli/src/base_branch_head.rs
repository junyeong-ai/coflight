//! The base branch as the remote had it when it was last fetched, and the repository contract there.

use coflight_contract::{CommitSha, ContractError, Language, RepoContract};

use crate::base_branch::BaseBranch;
use crate::git::{Git, GitError};

/// The commit the base branch was last fetched at, and the repository contract there. What does not
/// turn on where one branch started, such as the language of the board, is read here, so that it
/// holds for every branch at once.
#[derive(Debug)]
pub(crate) struct BaseBranchHead {
    pub(crate) commit: CommitSha,
    /// `None` when the commit has no `coflight.toml`.
    pub(crate) contract: Option<RepoContract>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum BaseBranchHeadError {
    #[error(
        "`{file}` on the base branch `{branch}` at {commit} cannot be read: {cause}",
        file = RepoContract::FILE
    )]
    Contract {
        branch: String,
        commit: CommitSha,
        cause: ContractError,
    },
    #[error(transparent)]
    Git(#[from] GitError),
}

impl BaseBranchHead {
    pub(crate) fn read(git: &Git, branch: &BaseBranch) -> Result<Self, BaseBranchHeadError> {
        let commit = git.fetched_head(branch.name())?;
        let contract = git
            .file_at(&commit, RepoContract::FILE)?
            .map(|text| RepoContract::parse(&text))
            .transpose()
            .map_err(|cause| BaseBranchHeadError::Contract {
                branch: branch.name().to_owned(),
                commit: commit.clone(),
                cause,
            })?;
        Ok(Self { commit, contract })
    }

    /// The language the contract declares, or the one it means when it, or the file, says none.
    pub(crate) fn language(&self) -> Language {
        self.contract
            .as_ref()
            .map_or_default(|contract| contract.language)
    }
}
