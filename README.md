# Coflight

Coflight shows the work in flight across checkouts, people and repositories on Multica, so parallel work
is coordinated before it collides.

- People work in Claude Code or Codex sessions in their own checkouts.
- The repository's own tooling commits, runs checks and opens pull requests.
- The team follows each piece of work on its Multica issue.

## How it fits

```mermaid
flowchart LR
    subgraph checkout["Each checkout"]
        session["Claude Code or Codex session<br/>a person, or an unattended run"]
        tooling["Repository tooling<br/>commits, checks, pull requests"]
        contract["coflight.toml<br/>scopes, roadmap, branch facts"]
    end
    coflight(["coflight"])
    board[("Multica<br/>issues, comments, docs")]
    team["The team"]

    session -- "publish, ask, note" --> coflight
    tooling -- "work verbs, roadmap, branches" --> coflight
    coflight -- "runs the declared commands" --> contract
    coflight -- "through the multica CLI" --> board
    board -- "new comments, through a hook" --> session
    team -- "follows and comments" --> board
```

## What it does

| Need | Command |
|---|---|
| See all unfinished work, what waits on a person first, in the terminal or a Multica doc | `coflight work-in-flight` |
| Publish what a checkout is changing before it pushes, and tell issues that touch the same scopes | `coflight publish` |
| Ask another issue a question, or leave it a note that changes its work | `coflight ask`, `coflight note` |
| Bring the board's unread comments into the running agent session, and tell it once when its work is on no issue or the branch it published is gone | `coflight new-comments --hook` |
| Keep the board in step with git: roadmap items as issues, each issue's status as its work moves | `coflight roadmap`, `coflight work`, `coflight branches` |
| Run issues assigned to a Multica agent with no person present, in a sandboxed agent CLI | `coflight-claude`, `coflight-codex` |

What Coflight writes names the agent sessions it ran in, and work it starts is assigned to the person who
started it.

## What it leaves to others

- **Multica** keeps issues, assignment, the inbox and notifications.
- **The repository** keeps planning, checks, commits, pull requests, merges and review. Coflight only runs
  the commands its contract, `coflight.toml`, declares. In an unattended run too, the agent commits as the
  repository's harness says.

A [decision record](docs/decisions/coflight-centers-on-showing-and-coordinating-the-work-in-flight-and-leaves-commits-to-the-repository.md)
sets this boundary.

## Is it for you

Coflight fits a repository where:

- the team splits work into issues in a Multica workspace, and several agent sessions work at once.
  Coflight does not work without Multica;
- commits, pull requests and review go through the repository's own tooling. The board moves through work
  verbs or branch facts, and unpushed work is shared with `coflight publish`.

You need:

- a member account in a Multica workspace, a project to put issues in, and the `multica` CLI signed in as
  that account;
- git, and Claude Code or Codex.

## Get started

1. Install the latest release globally, and keep it current. Repositories do not pin a version: every
   checkout runs the one global `coflight`. Other ways to install are under
   [Install](docs/guides/local-sessions.md#install).

   ```bash
   curl -fsSL https://raw.githubusercontent.com/junyeong-ai/coflight/main/install.sh | sh
   ```

2. Sign in to Multica: `multica login`.
3. Adopt Coflight in your repository one step at a time:
   [Adopt Coflight in a repository](docs/guides/repository-contract.md#adopt-coflight-in-a-repository).

From then on, the repository's tooling and its sessions call `coflight` as the work moves.

## Guides

| To | Read |
|---|---|
| See what waits on a person and what is in flight | [See the work in flight](docs/guides/work-in-flight.md) |
| Start, review, wait on, hand over and land work from the repository's tooling | [Move work with the work verbs](docs/guides/local-sessions.md#move-work-with-the-work-verbs) |
| Publish unpushed work and settle shared scopes with other issues | [Publish work before you push](docs/guides/local-sessions.md#publish-work-before-you-push) |
| Ask another issue, or leave it a note that changes its work | [Ask another issue](docs/guides/local-sessions.md#ask-another-issue) |
| Bring the board's comments into a working session to steer it | [Watch and steer](docs/guides/local-sessions.md#watch-and-steer) |
| Put the roadmap on the board | [Put the roadmap on the board](docs/guides/local-sessions.md#put-the-roadmap-on-the-board) |
| Declare the board's language, scopes, a roadmap and branch facts in `coflight.toml` | [Write the repository contract](docs/guides/repository-contract.md) |
| Check the contract and the commands' output before they land | [Validate before it lands](docs/guides/repository-contract.md#validate-before-it-lands) |
| Run issues with no person present, through the wrappers | [Run Multica issues through the wrappers](docs/guides/multica-runs.md) |

## More

- How to install and use Coflight: [docs/guides/](docs/guides/). Why it is built this way:
  [docs/decisions/](docs/decisions/).
- What the other documents hold, and the conventions, checks and release process for people and agents
  changing this repository: [AGENTS.md](AGENTS.md).
