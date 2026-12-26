//! The `coflight` command. `coflight work-in-flight` shows a person the unfinished work of a Multica workspace.
//! `coflight publish` publishes a checkout's work to its issue. `coflight ask` asks another issue
//! a question for it, `coflight note` leaves a note on another issue, and `coflight new-comments`
//! prints what was said since the checkout last read.
//! `coflight work` moves the issue a checkout's branch records as its work moves on, `coflight
//! branches` brings every branch's issue to where the repository says its work stands, and
//! `coflight roadmap` keeps an issue for each item of the repository's roadmap. `coflight schema`
//! prints the schemas of the public contracts this installation knows, and `coflight validate`
//! judges a document a repository gives Coflight to read as Coflight would.

use anyhow::Context;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "coflight",
    version,
    about = "Shows and coordinates the work in flight across checkouts, people and repositories, on Multica"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the unfinished work of the Multica workspace you are signed in to: first what waits on
    /// a person to decide, each kind with what the person can do (runs that stopped, issues blocked
    /// on no issue, issues whose branch is gone, issues left under a finished roadmap item, roadmap
    /// items left for a person to close, planned roadmap items whose issue ended), then each
    /// project's roadmap by area with what each item waits for, the issues waiting on others, the
    /// issues naming the same scopes and the work under way by project, with how many issues have
    /// not started. A started roadmap item nobody has and no branch carries shows in the roadmap
    /// alone. Prints Markdown, or writes it to a Multica doc.
    WorkInFlight(coflight_cli::WorkInFlightArgs),
    /// Publish what this checkout holds of its issue's work, pushed or not, to the issue as a
    /// snapshot: the scopes the repository's contract names for the paths it changed and the agent
    /// sessions that last published it. The snapshot holds while the issue is unfinished, and
    /// nothing renews it. Run it whenever the branch changes, such as from the repository's git
    /// hooks `post-commit`, `post-merge` and `post-rewrite` as `coflight publish --hook`; it writes
    /// only what changed. `--all` publishes every worktree of the clone.
    Publish(coflight_cli::PublishArgs),
    /// Ask another issue a question on that issue, for the issue this checkout's branch records.
    /// The question is recorded there, and the answers in its thread come back as that issue's new
    /// comments.
    Ask(coflight_cli::AskArgs),
    /// Leave a note on another issue, such as an agreement that changes its work. The note opens
    /// with `/note`, so Multica starts no agent for it, whoever the issue is assigned to, and still
    /// notifies the issue's subscribers; that issue's sessions read it as a new comment. When this
    /// checkout's branch records an issue, the note names it and is recorded there. Since a note
    /// starts no agent, a question that needs an answer, or what the agent or squad assigned to the
    /// issue has to act on, goes through `coflight ask`, which starts it.
    Note(coflight_cli::NoteArgs),
    /// Print the comments on this checkout's issue it has not read, and the replies to the
    /// questions the issue asked, oldest first, under a note on how to take them, and mark them
    /// read. Prints nothing when there is nothing new. `--hook` answers a Claude Code or Codex hook
    /// in the form the agent CLI adds to the session.
    NewComments(coflight_cli::NewCommentsArgs),
    /// Move the issue the checkout's branch records as its work moves on, as the repository's tooling
    /// calls it: `start`, `review`, `wait`, `note`, `land`, `drop`. Each keeps the issue's status and
    /// leaves at most one comment for the people following it, which names the agent sessions the
    /// call ran in; called again with the same values, from any session, it writes nothing new.
    Work(coflight_cli::WorkArgs),
    /// Keep an issue on the board for each item of the repository's roadmap, as the command its
    /// contract declares prints them: create the issues of new items, bring those that record no
    /// branch to their items, work going on in sub-issues under them included, and close those the
    /// roadmap says were done or dropped, with a note on each saying so. Run it
    /// as often as you like, such as after each change to the base branch; it writes only what
    /// changed.
    Roadmap(coflight_cli::RoadmapArgs),
    /// Bring the issue each branch records to where its work stands, as the command the
    /// repository's contract declares reads it from git: under way, in review, waiting, landed or
    /// dropped, by the rules of `coflight work`, from any checkout of the repository. A status
    /// someone moved by hand is moved back with a comment saying so; a branch the repository cannot
    /// tell about is left as it is. Run it as often as you like; it writes only what changed.
    Branches(coflight_cli::BranchesArgs),
    /// Print the JSON Schema of a public contract, such as `coflight-publish.v1.schema.json` for
    /// what `coflight publish --format json` prints, as this installation reads or writes it.
    /// Without a name, list the schemas it knows.
    Schema(coflight_cli::SchemaArgs),
    /// Judge a document on standard input as Coflight judges it when it reads that format, for a
    /// repository's gate: prints nothing and exits 0 when Coflight would take it, and otherwise
    /// prints every rule it breaks, one to a line, and exits 1. A document it cannot read, such as
    /// one with an unknown key, is told of the first place alone, since reading stops there. With
    /// `--format json` it prints the validation report instead, whose schema is
    /// `coflight-validate.v1.schema.json`: each rule broken by a code that does not change, the
    /// items it is broken in and where, as JSON Pointers.
    ///
    /// It judges the formats Coflight reads from a repository, by their schemas' file names:
    /// `coflight.toml`, and what the roadmap and branches commands print. It applies every rule
    /// Coflight applies to them, those a JSON Schema cannot hold included, such as a key listed
    /// twice; a validator of the schema alone misses those.
    /// For roadmap items it also judges that each planned scope begins with a prefix `[scopes]`
    /// declares, in the `coflight.toml` of this checkout's working tree, as the branch will land
    /// it; outside a checkout, or without that file or prefixes, any scope is taken. What needs
    /// the board is not judged: that a roadmap or branches command answers every key or branch it
    /// is given. It writes nothing and reaches no Multica.
    Validate(coflight_cli::ValidateArgs),
}

fn main() -> anyhow::Result<()> {
    coflight_process::end_commands_on_termination()
        .context("cannot catch the signals that end it")?;
    match Cli::parse().command {
        Command::WorkInFlight(args) => print!("{}", coflight_cli::work_in_flight(&args)?),
        Command::Publish(args) => coflight_cli::publish(&args, &mut std::io::stdout().lock())?,
        Command::Ask(args) => print!("{}", coflight_cli::ask(&args)?),
        Command::Note(args) => print!("{}", coflight_cli::note(&args)?),
        Command::NewComments(args) => {
            coflight_cli::new_comments(&args, &mut std::io::stdout().lock())?;
        }
        Command::Schema(args) => print!("{}", coflight_cli::schema(&args)?),
        Command::Validate(args) => coflight_cli::validate(
            &args,
            &mut std::io::stdin().lock(),
            &mut std::io::stdout().lock(),
        )?,
        Command::Work(args) => coflight_cli::work(&args, &mut std::io::stdout().lock())?,
        Command::Roadmap(args) => coflight_cli::roadmap(&args, &mut std::io::stdout().lock())?,
        Command::Branches(args) => coflight_cli::branches(&args, &mut std::io::stdout().lock())?,
    }
    Ok(())
}
