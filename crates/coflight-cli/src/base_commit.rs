//! The base commit HEAD's branch started from, and the repository contract read there.

use coflight_contract::{ContractError, RepoContract};

use crate::base_branch::BaseBranch;
use crate::git::{Git, GitError};
use coflight_contract::CommitSha;

/// The commit HEAD's branch started from on the base branch, and the repository contract there.
/// A branch's own changes to `coflight.toml` widen nothing until they reach the base branch.
#[derive(Debug)]
pub(crate) struct Base {
    pub(crate) branch: BaseBranch,
    pub(crate) commit: CommitSha,
    /// `None` when the base commit has no `coflight.toml`.
    pub(crate) contract: Option<RepoContract>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum BaseError {
    #[error(
        "`{file}` at the base commit {commit} cannot be read: {cause}\nFix the contract on the base branch, then rebase or merge this branch onto that commit.",
        file = RepoContract::FILE
    )]
    Contract {
        commit: CommitSha,
        cause: ContractError,
    },
    #[error(transparent)]
    Git(#[from] GitError),
}

impl Base {
    pub(crate) fn read(git: &Git, branch: BaseBranch) -> Result<Self, BaseError> {
        let commit = git.base_commit(branch.name())?;
        let contract = git
            .file_at(&commit, RepoContract::FILE)?
            .map(|text| RepoContract::parse(&text))
            .transpose()
            .map_err(|cause| BaseError::Contract {
                commit: commit.clone(),
                cause,
            })?;
        Ok(Self {
            branch,
            commit,
            contract,
        })
    }
}
