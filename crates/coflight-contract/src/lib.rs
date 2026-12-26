//! The public contracts: the formats Coflight versions because something built apart from it reads
//! or writes them, each with a JSON Schema. [`schemas`] lists them.

mod branches;
mod problem;
mod publish_report;
mod repo_contract;
mod roadmap;
mod schemas;
mod validation_report;
mod values;
mod work_report;

pub use branches::{BranchFact, BranchFacts, BranchFactsError};
pub use problem::{Entry, JsonError, Pointer, Problem, Rule};
pub use publish_report::{
    NoticeAct, NoticeDone, NoticeFailed, NoticeReport, PublishReport, PublishedScopes, ScopeKind,
    SharedScope, Sharing, Skip, WorktreeOutcome, WorktreeReport,
};
pub use repo_contract::{
    BranchLinking, BranchesCommand, ContractError, Language, RepoContract, RoadmapCommand,
    ScopesCommand, SetupCommand, Writable,
};
pub use roadmap::{Brief, BriefField, PlannedItem, RoadmapItem, RoadmapItems, RoadmapItemsError};
pub use schemas::{ContractSchema, schemas};
pub use validation_report::{ValidationOutcome, ValidationReport};
pub use values::{CommitSha, Run, ScopePrefix, Timeout, WritablePath};
pub use work_report::{LeftReason, WorkOutcome, WorkReport, WorkSkip, WorkedIssue};
