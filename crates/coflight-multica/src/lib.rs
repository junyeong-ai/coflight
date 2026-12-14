//! The Multica surfaces Coflight relies on, and nothing else of Multica: the integration-contract
//! variables the daemon gives a runtime command, and the `multica` CLI calls Coflight makes, with the
//! parts of their JSON it reads. When Multica changes, this crate is where
//! Coflight follows.

mod cli;
mod ids;
mod repository;
mod run;

pub use cli::{
    Actor, Assignee, Blocker, COMMENT_MAX_CHARS, Comment, Dependent, Doc, Issue, IssueRun,
    IssueScope, IssueUpdate, MetadataValue, Multica, MulticaError, Named, NewAssignee, NewIssue,
    OnMerge, PostedComment, Priority, Project, ProjectResource, Repository, RunIssue, RunStart,
    RunState, StatusCatalog, StatusCategory, StatusChange, TimelineEntry, User, Visibility, Writer,
};
pub use ids::{
    ActivityId, AgentId, CommentId, DocId, IssueId, IssueKey, IssueNumber, LabelId, ProjectId,
    RunId, SquadId, StatusKey, UserId, WorkflowId,
};
pub use repository::RepositoryIdentity;
pub use run::{MissingVariable, RunContext};
