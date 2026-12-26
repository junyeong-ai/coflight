//! What the `coflight` commands do, which a person, an agent session or a repository's tooling runs
//! in a checkout or for a workspace, and what the wrappers a Multica runtime profile names do before
//! they become their agent CLI in a run.

mod agent_cli;
mod area_label;
mod base_branch;
mod base_branch_head;
mod base_commit;
mod board_text;
mod branches;
mod brief;
mod git;
mod gone_branch;
mod hidden;
mod in_zone;
mod issue_branch;
mod issue_comment;
mod issue_status;
mod marker;
mod new_comments;
mod note;
mod output;
mod planned_scopes;
mod publish;
mod question;
mod roadmap;
mod scope_notice;
mod setup;
mod sha256;
mod snapshot;
mod timeout;
mod validate;
mod work;
mod work_in_flight;
mod wrapper;

use std::error::Error;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::process::ExitCode;
use std::time::Instant;

use coflight_contract::{CommitSha, Language};
use coflight_multica::{DocId, Issue, IssueKey, Multica, RunContext};
use jiff::tz::TimeZone;

use crate::agent_cli::RanIn;
use crate::base_branch::BaseBranch;
use crate::base_branch_head::BaseBranchHead;
use crate::board_text::{Text, Voice};
use crate::git::Git;
use crate::in_zone::InZone;
use crate::work_in_flight::Projects;
use crate::work_in_flight::doc::{self, Shown, Target, Written};

/// What `coflight work-in-flight` is asked to gather, and where it puts it.
#[derive(Debug, clap::Args)]
pub struct WorkInFlightArgs {
    /// A project to gather, by its title, its id, or the start of its id as `multica project
    /// list` shows it; repeat it for more. Without one, every project you can see, and the issues
    /// in none.
    #[arg(long = "project", value_name = "PROJECT")]
    projects: Vec<String>,
    /// Write it to a new Multica doc, which every member of the workspace can read, and print the
    /// doc's id. Needs `--project`.
    #[arg(long, conflicts_with = "doc")]
    new_doc: bool,
    /// Rewrite the Multica doc an earlier `--new-doc` made, unless it was written from the same
    /// facts.
    /// Needs `--project`.
    #[arg(long, value_name = "ID")]
    doc: Option<String>,
    /// The language to show it in, `en` or `ko`. Without it, a doc `--doc` rewrites stays in the
    /// language it was last written in, and all else is in English: what is gathered may be of
    /// several repositories, so none of them says its language.
    #[arg(long, value_name = "LANGUAGE", value_parser = language)]
    language: Option<Language>,
}

/// The language `tag` names.
fn language(tag: &str) -> Result<Language, String> {
    Language::tagged(tag).ok_or_else(|| {
        let tags: Vec<&str> = Language::ALL.map(Language::tag).to_vec();
        format!("Coflight writes in {}", tags.join(" and "))
    })
}

/// Why `coflight work-in-flight` showed nothing.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct WorkInFlightError(Box<dyn Error + Send + Sync>);

/// Gathers the work in flight of the workspace, as far as the member signed in to Multica can see
/// it: what waits on a person to decide, each project's roadmap by area, the issues waiting on
/// others, the issues naming the same scopes, and the work under way by project, with how many
/// issues have not started. Returns it as Markdown, or writes it to a Multica doc and returns what
/// it did, each ending with a newline.
///
/// # Errors
///
/// Returns why it could not be gathered or written.
pub fn work_in_flight(args: &WorkInFlightArgs) -> Result<String, WorkInFlightError> {
    gather_work_in_flight(args).map_err(WorkInFlightError)
}

fn gather_work_in_flight(args: &WorkInFlightArgs) -> Result<String, Box<dyn Error + Send + Sync>> {
    let multica = Multica::from_env();
    let zone = TimeZone::system();
    let projects = Projects::named(&multica, &args.projects)?;
    let target = match (&args.doc, args.new_doc) {
        (Some(id), _) => Target::Existing(DocId::from(id.as_str())),
        (None, true) => Target::New,
        (None, false) => {
            let viewer = multica.signed_in_user()?;
            let work = work_in_flight::gather(&multica, projects)?;
            let shown = Shown {
                text: Text::of(args.language.unwrap_or_default()),
                zone: &zone,
            };
            return Ok(doc::render(&work, &viewer, shown));
        }
    };
    Ok(
        match doc::write(&multica, projects, &target, args.language, &zone)? {
            Written::Created(id) => {
                format!(
                    "Wrote the work in flight to a new doc, {id}; pass `--doc {id}` to rewrite it.\n"
                )
            }
            Written::Updated(id) => format!("Rewrote doc {id}.\n"),
            Written::Unchanged(id) => {
                format!("Doc {id} was written from the same facts, so it was not rewritten.\n")
            }
        },
    )
}

/// What `coflight publish` is asked to publish.
#[derive(Debug, clap::Args)]
pub struct PublishArgs {
    /// The issue to record the current branch for, when neither records anything yet; the
    /// checkout stays where it is. With `--clear`, the issue whose snapshot to remove, from any
    /// checkout of its repository.
    #[arg(long, value_name = "KEY")]
    issue: Option<String>,
    /// Remove the issue's snapshot, whichever checkout published it, and withdraw the scope
    /// notices it put on other issues, even once the issue is finished.
    #[arg(long)]
    clear: bool,
    /// Declare the scopes the issue's work plans to touch before it changes them, in place of
    /// those declared before, and write no snapshot; with none, remove them. With `--issue`, from
    /// any checkout of the issue's repository.
    #[arg(long, value_name = "SCOPE", num_args = 0.., conflicts_with_all = ["clear", "all"])]
    planned: Option<Vec<String>>,
    /// Publish every worktree of this clone whose branch an issue records, reading what they
    /// share of Multica once. A worktree another publish or work call holds is published once that
    /// call ends.
    #[arg(long, conflicts_with_all = ["issue", "clear"])]
    all: bool,
    /// Write only while this checkout is on this branch, whatever else is asked. On another
    /// branch or none, nothing is written and the publish says why. The branch is read once, so
    /// what is written is of the branch compared.
    #[arg(long, value_name = "BRANCH", conflicts_with = "all")]
    branch: Option<String>,
    /// How to print what was done.
    #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
    format: ReportFormat,
    /// Publish as a git hook does, from `post-commit`, `post-merge` or `post-rewrite`: the checkout
    /// the current directory is in, with its calls to Multica and git, its wait for the worktree's
    /// other publish or work call and the scopes command ending within 15 seconds in all, since git
    /// waits for the hook. It prints nothing on stdout and always exits with success; on a failure
    /// it says on stderr, in one line, what failed. A branch no issue records is no failure.
    #[arg(long, conflicts_with_all = ["all", "clear", "planned", "issue", "format"])]
    hook: bool,
}

/// How `coflight publish`, `coflight work` and `coflight validate` print what they did or found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum ReportFormat {
    /// Sentences, for a person or a hook that hands them to a session.
    Text,
    /// The report on one line, for the repository's tooling: a public contract whose schema
    /// `coflight schema` prints (`coflight-publish.v1.schema.json`, `coflight-work.v1.schema.json`,
    /// `coflight-validate.v1.schema.json`).
    Json,
}

/// Why `coflight publish` did not publish what it was asked to.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct PublishError(Box<dyn Error + Send + Sync>);

/// Publishes the work of the checkout the current directory is in to the issue its branch
/// records, as a snapshot in the issue's metadata, as `args` asks, or of every worktree of its
/// clone with `--all`, and writes to `out` what it did, or why there was nothing to publish, such
/// as a branch no issue records: a line for each worktree, or the publish report. With `--hook`,
/// it publishes as [`publish::hook`] says instead, writing nothing to `out`.
///
/// # Errors
///
/// Returns why it could not publish what it was asked to, such as a scopes command that failed,
/// or what it did when it published but could not bring a scope notice up to date. With `--hook`
/// it returns none, and says on stderr what failed. With `--all`, it returns every worktree's line when one of them failed so, after
/// publishing the others. As JSON, it writes the report first and returns how many worktrees
/// failed so; it writes none when it could try no worktree.
pub fn publish(args: &PublishArgs, out: &mut dyn Write) -> Result<(), PublishError> {
    if args.hook {
        publish::hook::publish(
            publish::hook::Called {
                multica: Multica::from_env(),
                directory: std::env::current_dir(),
                expected_branch: args.branch.clone(),
                deadline: Instant::now() + publish::hook::TIME_TO_PUBLISH,
                ran_in: RanIn::from_env(),
                now: jiff::Timestamp::now(),
            },
            &mut std::io::stderr().lock(),
        );
        return Ok(());
    }
    let failing = |error: Box<dyn Error + Send + Sync>| PublishError(error);
    let publishing = match &args.planned {
        _ if args.clear => publish::Publishing::Clear {
            issue: args.issue.clone(),
        },
        Some(scopes) => publish::Publishing::Planned {
            issue: args.issue.clone(),
            scopes: scopes.clone(),
        },
        None => publish::Publishing::Work {
            issue: args.issue.clone(),
        },
    };
    let dir = std::env::current_dir().map_err(|error| failing(error.into()))?;
    let git = Git::discover(&dir).map_err(|error| failing(error.into()))?;
    let (multica, now) = (Multica::from_env(), jiff::Timestamp::now());
    let zone = TimeZone::system();
    let outcomes = match publishing {
        publish::Publishing::Work { .. } if args.all => {
            publish::publish_all(&git, &multica, RanIn::from_env(), now)
                .map_err(|error| failing(error.into()))?
        }
        publishing => {
            let outcome = publish::publish(
                &git,
                &multica,
                &publishing,
                args.branch.as_deref(),
                RanIn::from_env(),
                now,
            );
            if args.format == ReportFormat::Text {
                let outcome = outcome.map_err(|error| failing(error.into()))?;
                let said = InZone {
                    what: &outcome,
                    zone: &zone,
                };
                return if outcome.failed_notices().is_empty() {
                    writeln!(out, "{said}").map_err(|error| failing(error.into()))
                } else {
                    Err(failing(said.to_string().into()))
                };
            }
            publish::WorktreeOutcomes::one(git.root().to_path_buf(), outcome)
        }
    };
    let failed = outcomes.failed();
    let said = InZone {
        what: &outcomes,
        zone: &zone,
    };
    match args.format {
        ReportFormat::Text if failed == 0 => {
            write!(out, "{said}").map_err(|error| failing(error.into()))
        }
        ReportFormat::Text => Err(failing(
            format!("{failed} of these worktrees could not be published:\n{said}").into(),
        )),
        ReportFormat::Json => {
            serde_json::to_writer(&mut *out, &outcomes.report())
                .map_err(|error| failing(error.into()))?;
            writeln!(out)
                .and_then(|()| out.flush())
                .map_err(|error| failing(error.into()))?;
            match failed {
                0 => Ok(()),
                failed => Err(failing(
                    format!(
                        "{failed} of the worktrees reported could not be published, or left a scope notice out of date"
                    )
                    .into(),
                )),
            }
        }
    }
}

/// What `coflight ask` is asked to ask.
#[derive(Debug, clap::Args)]
pub struct AskArgs {
    /// The key of the issue to ask, such as `APP-3`.
    key: String,
    /// The question, in Markdown. Without it, the question is read from standard input.
    #[arg(long)]
    content: Option<String>,
}

/// Why `coflight ask` did not ask, or did not record what it asked.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct AskError(Box<dyn Error + Send + Sync>);

/// Asks the issue `args` names a question on that issue, for the issue this checkout's branch
/// records, and records the question there, whose new comments then hold the answers. Returns
/// what it asked, as one line.
///
/// # Errors
///
/// Returns why it did not ask, such as a checkout whose branch no issue records, or why it asked
/// but did not record the question.
pub fn ask(args: &AskArgs) -> Result<String, AskError> {
    let content = match &args.content {
        Some(content) => content.clone(),
        None => {
            std::io::read_to_string(std::io::stdin()).map_err(|error| AskError(error.into()))?
        }
    };
    ask_from_checkout(&args.key, &content).map_err(AskError)
}

fn ask_from_checkout(key: &str, content: &str) -> Result<String, Box<dyn Error + Send + Sync>> {
    let git = Git::discover(&std::env::current_dir()?)?;
    let multica = Multica::from_env();
    let asking = issue_branch::of_checkout(&git, &multica)?.ok_or(
        "no issue's work is on the branch this checkout is on, since no issue records it or several finished ones do, so there is no issue to ask for; link one with `coflight work start`",
    )?;
    let asked = multica.issue(key)?;
    let voice = voice_of_checkout(&multica, &git, Some(&asking))?;
    let question = question::ask(&multica, &asking, &asked, content, &voice)?;
    Ok(format!(
        "Asked {} in comment {} and recorded the question on {}. Answers come as replies in that comment's thread, which `coflight new-comments` shows as new comments.\n",
        question.key, question.comment, asking.key
    ))
}

/// How what this checkout writes about the work of `issue`, the one its branch records, or about
/// none, reads.
fn voice_of_checkout(
    multica: &Multica,
    git: &Git,
    issue: Option<&Issue>,
) -> Result<Voice, Box<dyn Error + Send + Sync>> {
    let project = issue.and_then(|issue| issue.project.as_ref());
    let base_branch = BaseBranch::of_project(multica, git, project)?;
    let language = BaseBranchHead::read(git, &base_branch)?.language();
    Ok(Voice::new(language, RanIn::from_env()))
}

/// What `coflight note` is asked to leave.
#[derive(Debug, clap::Args)]
pub struct NoteArgs {
    /// The key of the issue to leave the note on, such as `APP-3`.
    key: String,
    /// The note, in Markdown, its first line saying what was agreed. Without it, the note is read
    /// from standard input.
    #[arg(long)]
    content: Option<String>,
}

/// Why `coflight note` did not leave the note, or did not record what it left.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct NoteError(Box<dyn Error + Send + Sync>);

/// Leaves a note on the issue `args` names, naming the issue this checkout's branch records, when
/// it records one, and recording the note there. Returns what it left, as one line.
///
/// # Errors
///
/// Returns why it did not leave the note, such as a note that says nothing, or why it left the
/// note but did not record it.
pub fn note(args: &NoteArgs) -> Result<String, NoteError> {
    let content = match &args.content {
        Some(content) => content.clone(),
        None => {
            std::io::read_to_string(std::io::stdin()).map_err(|error| NoteError(error.into()))?
        }
    };
    note_from_checkout(&args.key, &content).map_err(NoteError)
}

fn note_from_checkout(key: &str, content: &str) -> Result<String, Box<dyn Error + Send + Sync>> {
    let git = Git::discover(&std::env::current_dir()?)?;
    let multica = Multica::from_env();
    let noting = issue_branch::of_checkout(&git, &multica)?;
    let noted = multica.issue(key)?;
    let voice = voice_of_checkout(&multica, &git, noting.as_ref())?;
    let comment = note::leave(&multica, noting.as_ref(), &noted, content, &voice)?;
    let recorded = noting.map_or_else(String::new, |noting| {
        format!(" and recorded it on {}", noting.key)
    });
    Ok(format!(
        "Left a note on {key} in comment {comment}{recorded}. It starts no agent; {key}'s sessions read it as a new comment.\n",
        key = noted.key
    ))
}

/// What `coflight new-comments` is asked to read.
#[derive(Debug, clap::Args)]
#[command(after_long_help = NEW_COMMENTS_HOOK_SETTINGS)]
pub struct NewCommentsArgs {
    /// Read the issue of every worktree of this clone whose branch an issue records, reading what
    /// they share of Multica once.
    #[arg(long, conflicts_with = "hook")]
    all: bool,
    /// Answer a Claude Code or Codex hook: read the hook's input on stdin and print the new
    /// comments of the issue of the checkout the session is in as the context the agent CLI adds
    /// for `SessionStart`, `UserPromptSubmit` and `PostToolUse`, under a note on how to take them,
    /// as many as it keeps whole. In a Multica run it passes on only what Multica gives the run no
    /// other way: notes, comments on the roadmap item's issue and answers to the issue's questions.
    /// Outside a run, when no issue records the branch and it has commits the base branch lacks, it
    /// tells the session so, once for the branch, with how to link the work to an issue. When
    /// `coflight branches` found the branch of an unfinished issue gone, it asks the session that
    /// last published it, once, how the work ended, with how to settle the issue. Its reads take at
    /// most 15 seconds in all, so a Multica that does not answer holds a prompt or a tool call no
    /// longer, and a `PostToolUse` reads the comments at most every two minutes. It always exits
    /// with success, prints nothing when there is nothing to add, and says on stderr why it
    /// answered nothing.
    #[arg(long)]
    hook: bool,
}

/// How a repository places `coflight new-comments --hook` in its hook settings.
const NEW_COMMENTS_HOOK_SETTINGS: &str = r#"Placing `--hook` in a repository's hooks:

Claude Code, in .claude/settings.json:

  {
    "hooks": {
      "SessionStart": [{"hooks": [{"type": "command", "command": "coflight new-comments --hook"}]}],
      "UserPromptSubmit": [{"hooks": [{"type": "command", "command": "coflight new-comments --hook"}]}],
      "PostToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": "coflight new-comments --hook"}]}]
    }
  }

Codex, the same JSON in .codex/hooks.json. Codex runs a project's hooks only where the project is
trusted and each hook has been reviewed in /hooks, and has been seen to run none in a linked worktree;
where it runs none, the session runs `coflight new-comments` itself when it starts work and before it
hands work over.

Each event reads the issue the branch of the session's working directory records. It answers these
three events alone, and not those of a subagent, whose comments the session's own next event reads.
The comments an answer holds are marked read once it is printed, so hand what it prints to the agent
CLI unchanged."#;

/// Why `coflight new-comments` could not read the new comments.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct NewCommentsError(Box<dyn Error + Send + Sync>);

/// Writes to `out` the new comments of the issue this checkout's branch records, or with `--all`
/// of each issue a worktree of its clone is on, oldest first, and the replies to the questions
/// each asked, and once they are written marks them read for the checkout, so comments that could
/// not be written are read again next time. Writes nothing when there is nothing new. With
/// `--hook`, it answers the agent CLI hook whose input is on stdin instead, as
/// [`new_comments::hook`] says.
///
/// # Errors
///
/// Returns why it could not read them or write them, or, with `--all`, which worktrees it could
/// not read or mark read after writing what it read of the others. With `--hook` it returns none,
/// and says on stderr why it answered nothing.
pub fn new_comments(args: &NewCommentsArgs, out: &mut dyn Write) -> Result<(), NewCommentsError> {
    if args.hook {
        let answering = new_comments::hook::Answering {
            multica: Multica::from_env(),
            deadline: Instant::now() + new_comments::hook::TIME_TO_READ,
            directory: std::env::current_dir(),
            run: match RunContext::from_env() {
                Ok(None) => new_comments::hook::Run::Outside,
                Ok(Some(_)) => new_comments::hook::Run::In,
                Err(error) => new_comments::hook::Run::Unreadable(error.to_string()),
            },
            now: jiff::Timestamp::now(),
        };
        new_comments::hook::answer(
            &mut std::io::stdin().lock(),
            out,
            &mut std::io::stderr().lock(),
            answering,
        );
        return Ok(());
    }
    let dir = std::env::current_dir().map_err(|error| NewCommentsError(error.into()))?;
    let git = Git::discover(&dir).map_err(|error| NewCommentsError(error.into()))?;
    let read = new_comments::of_worktrees(&git, &Multica::from_env(), args.all)
        .map_err(|error| NewCommentsError(error.into()))?;
    write!(out, "{read}")
        .and_then(|()| out.flush())
        .map_err(|error| NewCommentsError(error.into()))?;
    read.mark_read()
        .map_err(|failed| NewCommentsError(failed.into()))
}

/// What `coflight roadmap` is asked.
#[derive(Debug, clap::Args)]
pub struct RoadmapArgs {
    /// The project new items' issues are created in, by its title or the start of its id. Without
    /// it, the one project that lists the repository.
    #[arg(long, value_name = "PROJECT")]
    project: Option<String>,
    /// Read the roadmap and the board and print what would be written, writing nothing.
    #[arg(long)]
    dry_run: bool,
}

/// Why `coflight roadmap` could not keep every item's issue.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct RoadmapError(Box<dyn Error + Send + Sync>);

/// Keeps an issue for each item of the roadmap the repository of the checkout the current
/// directory is in declares, and writes to `out` what it did to each.
///
/// # Errors
///
/// Returns why it could not, or, once it kept the others, which items' issues it could not keep.
pub fn roadmap(args: &RoadmapArgs, out: &mut dyn Write) -> Result<(), RoadmapError> {
    let failing = |error: Box<dyn Error + Send + Sync>| RoadmapError(error);
    let dir = std::env::current_dir().map_err(|error| failing(error.into()))?;
    let git = Git::discover(&dir).map_err(|error| failing(error.into()))?;
    let asked = roadmap::Asked {
        project: args.project.clone(),
        dry_run: args.dry_run,
    };
    let kept = roadmap::run(
        &git,
        &Multica::from_env(),
        &asked,
        RanIn::from_env(),
        jiff::Timestamp::now(),
    )
    .map_err(|error| failing(error.into()))?;
    match kept.failed() {
        0 => write!(out, "{kept}").map_err(|error| failing(error.into())),
        failed => Err(failing(
            format!("{failed} of the roadmap's items could not be kept:\n{kept}").into(),
        )),
    }
}

/// What `coflight branches` is asked.
#[derive(Debug, clap::Args)]
pub struct BranchesArgs {
    /// The project whose base branch the contract is read at, by its title or the start of its id.
    /// Without it, the one project that lists the repository.
    #[arg(long, value_name = "PROJECT")]
    project: Option<String>,
    /// Read the branches and the board and print what would be written, writing nothing.
    #[arg(long)]
    dry_run: bool,
}

/// Why `coflight branches` could not bring every branch's issue to where its work stands.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct BranchesError(Box<dyn Error + Send + Sync>);

/// Brings the issue each branch of the repository the current directory is in records to where
/// the work on the branch stands, as the repository's branches command says, and writes to `out`
/// what it did to each.
///
/// # Errors
///
/// Returns why it could not, or, once it brought the others, which branches' issues it could not.
pub fn branches(args: &BranchesArgs, out: &mut dyn Write) -> Result<(), BranchesError> {
    let failing = |error: Box<dyn Error + Send + Sync>| BranchesError(error);
    let dir = std::env::current_dir().map_err(|error| failing(error.into()))?;
    let git = Git::discover(&dir).map_err(|error| failing(error.into()))?;
    let asked = branches::Asked {
        project: args.project.clone(),
        dry_run: args.dry_run,
    };
    let kept = branches::run(
        &git,
        &Multica::from_env(),
        &asked,
        RanIn::from_env(),
        jiff::Timestamp::now(),
    )
    .map_err(|error| failing(error.into()))?;
    match kept.failed() {
        0 => write!(out, "{kept}").map_err(|error| failing(error.into())),
        failed => Err(failing(
            format!("{failed} of the branches' issues could not be brought:\n{kept}").into(),
        )),
    }
}

/// What `coflight work` is asked to do to the issue the checkout's branch records.
#[derive(Debug, clap::Args)]
pub struct WorkArgs {
    #[command(subcommand)]
    verb: WorkVerb,
    /// Write only while this checkout is on this branch. On another branch or none, nothing is
    /// written and the call says why. The branch is read once.
    #[arg(long, value_name = "BRANCH", global = true)]
    branch: Option<String>,
    /// The commit the work is at, recorded in the comment: a revision this checkout has, such as
    /// `HEAD`, a branch or a shortened hash, which the comment records by its hash. A revision that
    /// names no commit here is refused.
    #[arg(long, value_name = "COMMIT", global = true)]
    commit: Option<String>,
    /// How to print what was done.
    #[arg(long, value_enum, default_value_t = ReportFormat::Text, global = true)]
    format: ReportFormat,
}

/// Where the work on the branch has got to.
#[derive(Debug, clap::Subcommand)]
enum WorkVerb {
    /// The work is under way: link the branch to an issue, creating it when none records the
    /// branch, and keep it in `in_progress`. An issue it creates goes under the roadmap item
    /// --parent names or, with --no-parent, under none; a call that would create one with
    /// neither is refused before it writes anything. When that issue has no assignee, it is
    /// assigned to the member --assignee names, or else to the member `multica` is signed in as,
    /// except in a Multica run; the issue of a roadmap item it goes under is not assigned. Called
    /// again, it links the same issue. Multica creates no issue while an unfinished one of the
    /// same project and the same parent, or with no parent like it, has the same title, and names
    /// that one, which --issue links. An issue it creates is noted in the git common directory
    /// under `coflight/work-start/` until it records the branch, so that a call stopped in
    /// between is finished by the next one.
    Start {
        /// The issue to link when none records the branch, by key or id.
        #[arg(long, value_name = "KEY")]
        issue: Option<String>,
        /// Move the record of the issue --issue names from the branch it records to this one,
        /// withdrawing what was published from that branch.
        #[arg(long, requires = "issue")]
        rebind: bool,
        /// The title of the issue to create, which an issue linked already is brought to: what the
        /// work changes, for the people following the board, not a branch name or a commit subject.
        #[arg(long, value_name = "TITLE")]
        title: Option<String>,
        /// The description of the issue to create, in Markdown, which an issue linked already is
        /// brought to: why the work is done, for people who read neither the code nor its plan.
        #[arg(long, value_name = "TEXT", value_parser = clap::builder::NonEmptyStringValueParser::new())]
        description: Option<String>,
        #[command(flatten)]
        brief: Box<BriefArgs>,
        /// The project the issue must be in, and a new one is created in. Without it, a new issue
        /// goes to the one project that lists the repository.
        #[arg(long, value_name = "PROJECT")]
        project: Option<String>,
        /// The member a new issue, or one with no assignee, is assigned to, in place of the member
        /// `multica` is signed in as: their name or the start of their user id. An assignee the
        /// issue has, a member, an agent or a squad, stays.
        #[arg(long, value_name = "MEMBER")]
        assignee: Option<String>,
        /// The roadmap item the work goes under, by its key or one of its refs: the issue is
        /// created as a sub-issue of the item's issue, in its project, and the item's issue moves
        /// to `in_progress` from a status not started yet. The issue carries the label of the
        /// item's area, when the item records one. An issue the branch records that is under no
        /// issue becomes a sub-issue of it; one under another issue or in another project, or one
        /// an earlier call created on the branch and not under it, is refused.
        #[arg(long, value_name = "ITEM", conflicts_with = "issue")]
        parent: Option<String>,
        /// The work goes under no roadmap item the board shows, such as work the roadmap plans no
        /// item for or keeps off the board: the issue is created with no parent. Creating an issue
        /// needs this or --parent, so that work meant for an item is never left outside it for a
        /// forgotten --parent. It changes nothing on an issue the call does not create; like
        /// --parent, it is refused with --issue, since the issue named has its place already.
        #[arg(long, conflicts_with_all = ["parent", "issue"])]
        no_parent: bool,
        /// The first line of its comment, for the people following the issue, such as what a
        /// review asked to change.
        #[arg(long, value_name = "LINE", value_parser = one_line)]
        message: Option<String>,
    },
    /// The work is handed over for review, or reviewed and waiting to land: `in_review`.
    Review {
        /// The review round, from 1.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
        round: Option<u32>,
        /// The pull request under review, once there is one.
        #[arg(long, value_name = "URL")]
        pull_request: Option<String>,
        /// The first line of its comment, for the people following the issue, such as what the
        /// round found or that it approved the work.
        #[arg(long, value_name = "LINE", value_parser = one_line)]
        message: Option<String>,
    },
    /// The work waits on other issues or on what the message says: `blocked`.
    Wait {
        /// What it waits on and from whom, in one line, the first line of its comment.
        #[arg(long, value_name = "LINE", value_parser = one_line)]
        message: String,
        /// An issue it waits on, by key; repeat for several.
        #[arg(long, value_name = "KEY")]
        on: Vec<String>,
    },
    /// Record a pause or a hand-over, such as the head commit and what comes next, moving no
    /// status.
    Note {
        /// What to record for the people following the issue, such as what comes next, in one
        /// line, which is its comment.
        #[arg(long, value_name = "LINE", value_parser = one_line)]
        message: String,
    },
    /// The work landed: withdraw its snapshot and scope notices, then `done`. The issue of the
    /// roadmap item it goes under is closed too, with a note saying so, once the roadmap no longer
    /// plans the item and every sub-issue of it is finished.
    Land {
        /// The pull request that landed it.
        #[arg(long, value_name = "URL")]
        pull_request: Option<String>,
        /// The first line of its comment, for the people following the issue, such as what the
        /// work changed for them.
        #[arg(long, value_name = "LINE", value_parser = one_line)]
        message: Option<String>,
    },
    /// The work was dropped: withdraw its snapshot and scope notices, then `cancelled`. The issue
    /// of the roadmap item it goes under is closed too, with a note saying so, once the roadmap no
    /// longer plans the item and every sub-issue of it is finished.
    Drop {
        /// The first line of its comment, for the people following the issue, such as why the
        /// work was dropped.
        #[arg(long, value_name = "LINE", value_parser = one_line)]
        message: Option<String>,
    },
}

/// A non-empty line: what a comment's first line, which notifications show alone, can hold.
fn one_line(text: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("it is empty".to_owned());
    }
    if text.contains(['\n', '\r']) {
        return Err("it holds a line break; give one line".to_owned());
    }
    Ok(text.to_owned())
}

/// The brief `coflight work start` draws as the description of the issue it creates or links,
/// instead of --description, one flag for each entry.
#[derive(Debug, clap::Args)]
struct BriefArgs {
    /// One fact of what is missing or in the way now, for the brief Coflight draws as the
    /// description instead of --description, for work no roadmap item is over. Repeat it for
    /// each fact; a brief also takes --goal, --impact and --acceptance-criterion, and
    /// --non-goal when something is left out on purpose.
    #[arg(long, value_name = "LINE", value_parser = one_line, conflicts_with = "description", requires_all = ["goal", "impact", "acceptance_criteria"])]
    background: Vec<String>,
    /// One thing observable once the work is done, for the brief. What holds now is
    /// --background's to say.
    #[arg(long, value_name = "LINE", value_parser = one_line, conflicts_with = "description", requires_all = ["background", "impact", "acceptance_criteria"])]
    goal: Vec<String>,
    /// One thing that would read as a goal but is left out on purpose, for the brief.
    #[arg(long = "non-goal", value_name = "LINE", value_parser = one_line, conflicts_with = "description", requires_all = ["background", "goal", "impact", "acceptance_criteria"])]
    non_goals: Vec<String>,
    /// One person or system the change reaches, for the brief.
    #[arg(long, value_name = "LINE", value_parser = one_line, conflicts_with = "description", requires_all = ["background", "goal", "acceptance_criteria"])]
    impact: Vec<String>,
    /// One result particular to this work that a person checks to call it done, for the brief:
    /// not a step every change takes.
    #[arg(long = "acceptance-criterion", value_name = "LINE", value_parser = one_line, conflicts_with = "description", requires_all = ["background", "goal", "impact"])]
    acceptance_criteria: Vec<String>,
}

impl BriefArgs {
    /// The brief the flags give, or `None` when they give none: clap refuses a part of one.
    fn brief(&self) -> Option<coflight_contract::Brief> {
        (!self.background.is_empty()).then(|| coflight_contract::Brief {
            background: self.background.clone(),
            goal: self.goal.clone(),
            non_goals: self.non_goals.clone(),
            impact: self.impact.clone(),
            acceptance_criteria: self.acceptance_criteria.clone(),
        })
    }
}

impl WorkArgs {
    /// The commit --commit names, resolved in the checkout `git` reads.
    fn commit(&self, git: &Git) -> Result<Option<CommitSha>, work::WorkError> {
        let Some(revision) = &self.commit else {
            return Ok(None);
        };
        match git.commit(revision)? {
            Some(commit) => Ok(Some(commit)),
            None => Err(work::WorkError::UnknownCommit(revision.clone())),
        }
    }

    fn call(&self, commit: Option<CommitSha>) -> work::Call {
        let (verb, message) = match &self.verb {
            WorkVerb::Start {
                issue,
                rebind,
                title,
                description,
                brief: flags,
                project,
                assignee,
                parent,
                no_parent,
                message,
            } => (
                work::Verb::Start(work::Start {
                    issue: issue.clone(),
                    rebind: *rebind,
                    title: title.clone(),
                    description: flags
                        .brief()
                        .map(|brief| work::Description::Brief(Box::new(brief)))
                        .or_else(|| description.clone().map(work::Description::Markdown)),
                    project: project.clone(),
                    assignee: assignee.clone(),
                    placement: match (parent, no_parent) {
                        (Some(item), _) => work::Placement::UnderItem(item.clone()),
                        (None, true) => work::Placement::UnderNoItem,
                        (None, false) => work::Placement::Unsaid,
                    },
                }),
                message.clone(),
            ),
            WorkVerb::Review {
                round,
                pull_request,
                message,
            } => (
                work::Verb::Review {
                    round: *round,
                    pull_request: pull_request.clone(),
                },
                message.clone(),
            ),
            WorkVerb::Wait { message, on } => (
                work::Verb::Wait {
                    on: on.iter().map(|key| IssueKey::from(key.as_str())).collect(),
                },
                Some(message.clone()),
            ),
            WorkVerb::Note { message } => (work::Verb::Note, Some(message.clone())),
            WorkVerb::Land {
                pull_request,
                message,
            } => (
                work::Verb::Land {
                    pull_request: pull_request.clone(),
                },
                message.clone(),
            ),
            WorkVerb::Drop { message } => (work::Verb::Drop, message.clone()),
        };
        work::Call {
            verb,
            expected_branch: self.branch.clone(),
            message,
            commit,
        }
    }
}

/// Why `coflight work` could not do what it was asked.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct WorkError(Box<dyn Error + Send + Sync>);

/// Does what `args` asks to the issue the branch of the checkout the current directory is in
/// records, and writes to `out` what it did, as a sentence or the work report.
///
/// # Errors
///
/// Returns why it could not do it. As JSON, it writes the report, failed, first; it writes none
/// when it could not read the checkout.
pub fn work(args: &WorkArgs, out: &mut dyn Write) -> Result<(), WorkError> {
    let failing = |error: Box<dyn Error + Send + Sync>| WorkError(error);
    let dir = std::env::current_dir().map_err(|error| failing(error.into()))?;
    let git = Git::discover(&dir).map_err(|error| failing(error.into()))?;
    let outcome = args.commit(&git).and_then(|commit| {
        work::run(
            &git,
            &Multica::from_env(),
            &args.call(commit),
            RanIn::from_env(),
        )
    });
    match args.format {
        ReportFormat::Text => {
            let outcome = outcome.map_err(|error| failing(error.into()))?;
            writeln!(out, "{outcome}").map_err(|error| failing(error.into()))
        }
        ReportFormat::Json => {
            let reported = match &outcome {
                Ok(outcome) => outcome.reported(),
                Err(error) => coflight_contract::WorkOutcome::Failed {
                    error: error.to_string(),
                },
            };
            serde_json::to_writer(&mut *out, &coflight_contract::WorkReport::new(reported))
                .map_err(|error| failing(error.into()))?;
            writeln!(out)
                .and_then(|()| out.flush())
                .map_err(|error| failing(error.into()))?;
            outcome.map(drop).map_err(|error| failing(error.into()))
        }
    }
}

/// What `coflight schema` is asked to print.
#[derive(Debug, clap::Args)]
pub struct SchemaArgs {
    /// The schema to print, by its file name, such as `coflight-publish.v1.schema.json`. Without
    /// it, the file names of every schema this installation knows, one to a line.
    #[arg(value_name = "FILE")]
    file: Option<String>,
}

/// Why `coflight schema` printed no schema.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct SchemaError(Box<dyn Error + Send + Sync>);

/// The schema of the public contract `args` names, as the file of that name under `contracts/`
/// holds it for this version, or the file names of every one this installation knows.
///
/// # Errors
///
/// Returns why it printed none, such as a name this installation does not know.
pub fn schema(args: &SchemaArgs) -> Result<String, SchemaError> {
    let schemas = coflight_contract::schemas();
    let Some(file) = &args.file else {
        return Ok(schemas
            .iter()
            .flat_map(|contract| [contract.file.as_str(), "\n"])
            .collect());
    };
    let Some(contract) = schemas.iter().find(|contract| &contract.file == file) else {
        let known: Vec<&str> = schemas
            .iter()
            .map(|contract| contract.file.as_str())
            .collect();
        return Err(SchemaError(
            format!(
                "this installation knows no schema `{file}`; it knows {}",
                known.join(", ")
            )
            .into(),
        ));
    };
    contract.text().map_err(|error| SchemaError(error.into()))
}

/// What `coflight validate` is asked to judge.
#[derive(Debug, clap::Args)]
pub struct ValidateArgs {
    /// The format to judge standard input as, by its schema's file name, as `coflight schema`
    /// lists it: `coflight-toml.v0.schema.json` for `coflight.toml`,
    /// `coflight-roadmap-items.v1.schema.json` for what the roadmap command prints, or
    /// `coflight-branches.v1.schema.json` for what the branches command prints.
    #[arg(value_name = "FILE")]
    file: String,
    /// How to print the judgement.
    #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
    format: ReportFormat,
}

/// Why `coflight validate` refused the document, or could not judge it.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct ValidateError(Box<dyn Error + Send + Sync>);

/// Judges the document `input` holds as Coflight judges the format `args` names when it reads it,
/// in the checkout the current directory is in, if any, and writes to `out` nothing, or the
/// validation report. Writes nothing else and reaches no Multica.
///
/// # Errors
///
/// Returns every rule the document breaks, one to a line, or why it could not judge it, such as a
/// format Coflight does not read from a repository. As JSON, it writes the report first and says
/// only that the document was refused, which the report details; it writes none for a format it
/// does not judge.
pub fn validate(
    args: &ValidateArgs,
    input: &mut dyn Read,
    out: &mut dyn Write,
) -> Result<(), ValidateError> {
    let failing = |error: Box<dyn Error + Send + Sync>| ValidateError(error);
    let format = validate::Format::named(&args.file).map_err(|error| failing(error.into()))?;
    let judged = validate::judge_input(format, input);
    if args.format == ReportFormat::Json {
        let outcome = match &judged {
            Ok(()) => coflight_contract::ValidationOutcome::Taken,
            Err(validate::ValidateError::Refused { problems, .. }) => {
                coflight_contract::ValidationOutcome::Refused {
                    problems: problems.clone(),
                }
            }
            Err(error) => coflight_contract::ValidationOutcome::Failed {
                error: error.to_string(),
            },
        };
        serde_json::to_writer(
            &mut *out,
            &coflight_contract::ValidationReport::new(outcome),
        )
        .map_err(|error| failing(error.into()))?;
        writeln!(out)
            .and_then(|()| out.flush())
            .map_err(|error| failing(error.into()))?;
        if let Err(validate::ValidateError::Refused { file, .. }) = judged {
            return Err(failing(
                format!(
                    "standard input is not `{file}` as Coflight reads it; the report names every rule it breaks"
                )
                .into(),
            ));
        }
    }
    judged.map_err(|error| failing(error.into()))
}

/// Runs `coflight-claude` with the arguments after its name: Claude Code unchanged outside a run,
/// and in a run Claude Code at the checkout's root, in its sandbox, with the new comments hook. It
/// returns only when it does not become Claude Code.
pub fn claude_wrapper(args: Vec<OsString>) -> ExitCode {
    wrapper::claude::main(args)
}

/// Runs `coflight-codex` with the arguments after its name: Codex unchanged outside a run and for
/// any call that is not `app-server`, and in a run Codex in its sandbox, its threads opened at the
/// checkout's root with the new comments hook. It returns only when it does not become Codex or
/// when the Codex it relays to ends.
pub fn codex_wrapper(args: Vec<OsString>) -> ExitCode {
    wrapper::codex::main(args)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    #[derive(clap::Parser)]
    struct Work {
        #[command(flatten)]
        work: WorkArgs,
    }

    fn start(args: &[&str]) -> Result<work::Start, clap::error::ErrorKind> {
        use clap::Parser as _;
        let parsed =
            Work::try_parse_from(["coflight"].iter().chain(args)).map_err(|error| error.kind())?;
        let work::Verb::Start(start) = parsed.work.call(None).verb else {
            panic!("not start");
        };
        Ok(start)
    }

    fn started(args: &[&str]) -> Result<Option<work::Description>, clap::error::ErrorKind> {
        start(args).map(|start| start.description)
    }

    #[test]
    fn the_publish_hook_s_help_names_how_long_it_may_take() {
        use clap::CommandFactory as _;
        #[derive(clap::Parser)]
        struct Publish {
            #[command(flatten)]
            publish: PublishArgs,
        }
        let help = Publish::command()
            .get_arguments()
            .find(|argument| argument.get_id() == "hook")
            .and_then(|argument| argument.get_long_help().or_else(|| argument.get_help()))
            .map_or_default(ToString::to_string);
        let limit = publish::hook::TIME_TO_PUBLISH.as_secs();
        assert!(help.contains(&format!("within {limit} seconds")), "{help}");
    }

    #[test]
    fn the_hook_s_help_names_how_long_its_reads_of_multica_may_take() {
        use clap::CommandFactory as _;
        #[derive(clap::Parser)]
        struct Read {
            #[command(flatten)]
            read: NewCommentsArgs,
        }
        let help = Read::command()
            .get_arguments()
            .find(|argument| argument.get_id() == "hook")
            .and_then(|argument| argument.get_long_help().or_else(|| argument.get_help()))
            .map_or_default(ToString::to_string);
        let limit = new_comments::hook::TIME_TO_READ.as_secs();
        assert!(help.contains(&format!("at most {limit} seconds")), "{help}");
    }

    #[test]
    fn work_start_takes_a_whole_brief_and_refuses_a_part_or_one_beside_a_description() {
        let brief = [
            "start",
            "--background",
            "Only passwords sign people in.",
            "--goal",
            "A link by email signs people in.",
            "--impact",
            "App users",
            "--acceptance-criterion",
            "A link signs in.",
            "--acceptance-criterion",
            "A used link does not.",
        ];
        let lines = |lines: &[&str]| lines.iter().map(ToString::to_string).collect();
        assert_eq!(
            started(&brief),
            Ok(Some(work::Description::Brief(Box::new(
                coflight_contract::Brief {
                    background: lines(&["Only passwords sign people in."]),
                    goal: lines(&["A link by email signs people in."]),
                    non_goals: Vec::new(),
                    impact: lines(&["App users"]),
                    acceptance_criteria: lines(&["A link signs in.", "A used link does not."]),
                }
            ))))
        );
        assert_eq!(
            started(&["start", "--description", "Why."]),
            Ok(Some(work::Description::Markdown("Why.".to_owned())))
        );
        assert_eq!(
            started(&["start", "--goal", "A link signs people in."]),
            Err(clap::error::ErrorKind::MissingRequiredArgument)
        );
        assert_eq!(
            started(&[&brief[..], &["--description", "Why."]].concat()),
            Err(clap::error::ErrorKind::ArgumentConflict)
        );
        assert_eq!(
            started(&[&brief[..], &["--non-goal", "Passwords\nstay."]].concat()),
            Err(clap::error::ErrorKind::ValueValidation)
        );
    }

    #[test]
    fn work_start_takes_no_parent_in_place_of_parent_and_refuses_it_beside_parent_or_issue() {
        assert_eq!(
            start(&["start", "--title", "Sign-in", "--no-parent"])
                .unwrap()
                .placement,
            work::Placement::UnderNoItem
        );
        assert_eq!(
            start(&["start", "--title", "Sign-in", "--parent", "sign-in"])
                .unwrap()
                .placement,
            work::Placement::UnderItem("sign-in".to_owned())
        );
        assert_eq!(
            start(&["start"]).unwrap().placement,
            work::Placement::Unsaid
        );
        for refused in [
            &["start", "--no-parent", "--parent", "sign-in"][..],
            &["start", "--issue", "APP-12", "--no-parent"],
        ] {
            assert_eq!(
                start(refused).map(drop),
                Err(clap::error::ErrorKind::ArgumentConflict),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn schema_lists_and_prints_the_files_under_contracts_and_refuses_a_name_it_does_not_know() {
        let contracts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts");
        let files: BTreeSet<String> = std::fs::read_dir(&contracts)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        let listed = schema(&SchemaArgs { file: None }).unwrap();
        assert_eq!(
            listed.lines().map(str::to_owned).collect::<BTreeSet<_>>(),
            files
        );
        for file in &files {
            let printed = schema(&SchemaArgs {
                file: Some(file.clone()),
            })
            .unwrap();
            assert_eq!(
                printed,
                std::fs::read_to_string(contracts.join(file)).unwrap()
            );
        }
        let refused = schema(&SchemaArgs {
            file: Some("coflight-publish.v9.schema.json".to_owned()),
        })
        .unwrap_err()
        .to_string();
        assert!(
            refused.contains("knows no schema `coflight-publish.v9.schema.json`")
                && refused.contains("coflight-publish.v1.schema.json"),
            "{refused}"
        );
    }
}
