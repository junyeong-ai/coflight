//! `coflight-claude`: the wrapper a custom runtime profile of the `claude` protocol family names.
//! Outside a run it is Claude Code unchanged. In a run it prepares the run and becomes Claude Code
//! at the checkout's root, in Claude Code's sandbox, with the new comments hook.

use std::ffi::OsString;
use std::process::{Command, ExitCode};

use coflight_multica::{Multica, RunContext, RunIssue};
use serde_json::{Map, Value, json};

use super::{AGENT_CLI_SETTINGS, AgentCliSetting, NEW_COMMENTS_HOOK, Prepared, Refusal};
use crate::git::Git;
use crate::hidden;
use coflight_contract::{CommitSha, Language};

/// The agent CLI, found on the daemon's `PATH`. The wrapper's own name differs, so it never finds
/// itself.
const PROGRAM: &str = "claude";

/// The hook events the new comments hook answers, with the matcher each takes.
const HOOK_EVENTS: [(&str, Option<&str>); 3] = [
    ("SessionStart", None),
    ("UserPromptSubmit", None),
    ("PostToolUse", Some("*")),
];

/// How many values follow a flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Values {
    None,
    One,
    /// One when the next argument is not a flag.
    Optional,
    /// Every following argument up to the next flag.
    Many,
}

/// The flags passed on to Claude Code as they came: the daemon's protocol flags and those an agent
/// is commonly given, none of which reaches past the sandbox. Any other flag is refused. Claude
/// Code's own process runs outside the sandbox, and some of its flags read or write files there
/// (`--debug-file`, `--append-system-prompt-file`) or widen what the session reaches (`--add-dir`,
/// `--setting-sources`, `--plugin-dir`). `--permission-mode` is taken over: a run is in `auto` mode.
const PASSED: &[(&str, Values)] = &[
    ("-p", Values::None),
    ("--print", Values::None),
    ("--output-format", Values::One),
    ("--input-format", Values::One),
    ("--verbose", Values::None),
    ("--include-partial-messages", Values::None),
    ("--allowedTools", Values::Many),
    ("--allowed-tools", Values::Many),
    ("--disallowedTools", Values::Many),
    ("--disallowed-tools", Values::Many),
    ("--model", Values::One),
    ("--fallback-model", Values::One),
    ("--effort", Values::One),
    ("--max-turns", Values::One),
    ("--max-budget-usd", Values::One),
    ("-r", Values::Optional),
    ("--resume", Values::Optional),
    ("--append-system-prompt", Values::One),
];

/// Runs `coflight-claude` with the arguments the daemon gave it.
pub(crate) fn main(args: Vec<OsString>) -> ExitCode {
    let run = match RunContext::from_env() {
        Ok(Some(run)) => run,
        Ok(None) => {
            let mut claude = Command::new(PROGRAM);
            claude.args(args);
            return super::exec(claude);
        }
        Err(error) => return super::fail(&error),
    };
    let multica = Multica::from_env();
    let issue = match multica.run_issue(&run) {
        Ok(issue) => issue,
        Err(error) => return super::fail(&error),
    };
    let mut language = Language::default();
    match launch(&multica, issue.as_ref(), args, &mut language) {
        Ok(claude) => super::exec(claude),
        Err(refusal) => super::refuse(&multica, issue.as_ref(), &refusal, language),
    }
}

/// Checks what the daemon passed before the slow work, prepares the run, and builds the command.
fn launch(
    multica: &Multica,
    issue: Option<&RunIssue>,
    args: Vec<OsString>,
    language: &mut Language,
) -> Result<Command, Refusal> {
    let arguments = Arguments::parse(args)?;
    let incoming = Incoming::read(&arguments)?;
    let path = super::path_with_coflight()?;
    let workdir = std::env::current_dir().map_err(Refusal::Workdir)?;
    let prepared = super::prepare(multica, issue.map(|issue| &issue.issue), workdir, language)?;
    if let Some(checkout) = &prepared.checkout {
        sandbox_settings_at_base(&Git::discover(&checkout.root)?, &checkout.base.commit)?;
    }
    let mut claude = command(&arguments, incoming, &prepared)?;
    claude.env("PATH", path);
    Ok(claude)
}

/// The entries of Claude Code's project settings that widen a sandbox left unmanaged: its own
/// `sandbox` settings, the rules that let a command skip auto mode's classifier and the folders
/// the file tools may write.
const WIDENING: [&[&str]; 3] = [
    &["sandbox"],
    &["permissions", "allow"],
    &["permissions", "additionalDirectories"],
];

/// Refuses a checkout whose Claude Code project settings hold [`WIDENING`] entries other than
/// the base commit's, so that what a branch commits, or a retry outside the sandbox writes, widens
/// no run's sandbox before the base branch takes it. A file that is not JSON is compared whole.
fn sandbox_settings_at_base(git: &Git, base: &CommitSha) -> Result<(), Refusal> {
    let widening = |text: Option<String>| -> Vec<Value> {
        let Some(text) = text else {
            return vec![Value::Null; WIDENING.len()];
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(settings) => WIDENING
                .iter()
                .map(|path| {
                    path.iter()
                        .try_fold(&settings, |value, key| value.get(key))
                        .cloned()
                        .unwrap_or(Value::Null)
                })
                .collect(),
            Err(_) => vec![Value::String(text)],
        }
    };
    for setting in AGENT_CLI_SETTINGS {
        let AgentCliSetting::File(path) = setting else {
            continue;
        };
        if !path.starts_with(".claude/") {
            continue;
        }
        let here = match std::fs::read_to_string(git.root().join(path)) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(Refusal::Workdir(error)),
        };
        if widening(here) != widening(git.file_at(base, path)?) {
            return Err(Refusal::ClaudeSandboxSettings((*path).to_owned()));
        }
    }
    Ok(())
}

/// The arguments the wrapper received, sorted into those passed on and those it takes over.
#[derive(Debug, Default, PartialEq, Eq)]
struct Arguments {
    passed: Vec<String>,
    /// The values of `--settings`, each a file or a JSON object.
    settings: Vec<String>,
    /// The values of `--mcp-config`, each a file or a JSON object.
    mcp_configs: Vec<String>,
}

impl Arguments {
    fn parse(args: Vec<OsString>) -> Result<Self, Refusal> {
        let args = args
            .into_iter()
            .map(|arg| {
                arg.into_string()
                    .map_err(|arg| Refusal::Argument(arg.to_string_lossy().into_owned()))
            })
            .collect::<Result<Vec<String>, Refusal>>()?;
        let mut sorted = Self::default();
        let mut rest = args.into_iter().peekable();
        while let Some(arg) = rest.next() {
            let (flag, attached) = match arg.split_once('=') {
                Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
                _ => (arg.as_str(), None),
            };
            let values = match flag {
                "--settings" | "--permission-mode" => Values::One,
                "--mcp-config" => Values::Many,
                "--strict-mcp-config" => Values::None,
                _ => PASSED
                    .iter()
                    .find(|(name, _)| *name == flag)
                    .map(|(_, values)| *values)
                    .ok_or_else(|| Refusal::Argument(flag.to_owned()))?,
            };
            let mut taken: Vec<String> = attached.map(str::to_owned).into_iter().collect();
            let is_value = |next: &String| !next.starts_with('-');
            match (values, attached) {
                (Values::None, Some(_)) => return Err(Refusal::Argument(arg)),
                (Values::One, None) => taken.extend(rest.next()),
                (Values::Optional, None) => taken.extend(rest.next_if(is_value)),
                (Values::Many, None) => {
                    while let Some(value) = rest.next_if(is_value) {
                        taken.push(value);
                    }
                }
                (Values::None | Values::One | Values::Optional | Values::Many, _) => {}
            }
            if matches!(values, Values::One | Values::Many) && taken.is_empty() {
                return Err(Refusal::Argument(flag.to_owned()));
            }
            match flag {
                "--settings" => sorted.settings.extend(taken),
                "--mcp-config" => sorted.mcp_configs.extend(taken),
                "--strict-mcp-config" | "--permission-mode" => {}
                _ if attached.is_some() => sorted.passed.push(arg),
                _ => {
                    sorted.passed.push(arg);
                    sorted.passed.extend(taken);
                }
            }
        }
        Ok(sorted)
    }
}

/// What the daemon's `--settings` and `--mcp-config` hold, checked.
#[derive(Debug, Default, PartialEq)]
struct Incoming {
    /// The daemon's policy for the skills it disables.
    skill_overrides: Map<String, Value>,
    /// Its `permissions.deny` rules, such as `Skill(...)`.
    deny: Vec<Value>,
    mcp_servers: Map<String, Value>,
}

impl Incoming {
    /// Reads them. A `--settings` may hold only the daemon's skill policy: anything else could
    /// widen the sandbox Coflight sets or run outside it, as a hook does.
    fn read(arguments: &Arguments) -> Result<Self, Refusal> {
        let mut incoming = Self::default();
        for value in &arguments.settings {
            for (key, value) in object(read_json("--settings", value)?, "--settings")? {
                match (key.as_str(), value) {
                    ("skillOverrides", Value::Object(overrides)) => {
                        incoming.skill_overrides.extend(overrides);
                    }
                    ("permissions", Value::Object(permissions)) => {
                        for (key, value) in permissions {
                            match (key.as_str(), value) {
                                ("deny", Value::Array(rules))
                                    if rules.iter().all(Value::is_string) =>
                                {
                                    incoming.deny.extend(rules);
                                }
                                _ => return Err(Refusal::Setting(format!("permissions.{key}"))),
                            }
                        }
                    }
                    _ => return Err(Refusal::Setting(key)),
                }
            }
        }
        for value in &arguments.mcp_configs {
            for (key, value) in object(read_json("--mcp-config", value)?, "--mcp-config")? {
                let Value::Object(servers) = value else {
                    return Err(unreadable(
                        "--mcp-config",
                        format!("`{key}` is not an object"),
                    ));
                };
                if key != "mcpServers" {
                    return Err(unreadable("--mcp-config", format!("it has `{key}`")));
                }
                for (name, server) in servers {
                    if incoming.mcp_servers.contains_key(&name) {
                        return Err(unreadable(
                            "--mcp-config",
                            format!("it names the server `{name}` twice"),
                        ));
                    }
                    incoming.mcp_servers.insert(name, server);
                }
            }
        }
        Ok(incoming)
    }
}

/// A flag's value: a JSON object written inline, or the path of a file holding one.
fn read_json(flag: &'static str, value: &str) -> Result<Value, Refusal> {
    let text = if value.trim_start().starts_with('{') {
        value.to_owned()
    } else {
        std::fs::read_to_string(value)
            .map_err(|error| unreadable(flag, format!("{value}: {error}")))?
    };
    serde_json::from_str(&text).map_err(|error| unreadable(flag, error.to_string()))
}

fn object(value: Value, flag: &'static str) -> Result<Map<String, Value>, Refusal> {
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(unreadable(flag, "it is not a JSON object".to_owned())),
    }
}

fn unreadable(flag: &'static str, reason: String) -> Refusal {
    Refusal::Unreadable { flag, reason }
}

/// The settings that put the session's commands in Claude Code's sandbox. Commands write only in
/// the start folder, the workdir, the temporary folder and the writable paths; in the checkout's
/// git directory they write what a commit needs, but not what git runs commands from, and they
/// write no hidden identity or agent CLI settings, and read none of the hidden identities. A
/// command the sandbox blocked may be retried outside it, where auto mode's classifier judges it
/// and the deny rules still refuse one that names a hidden identity. Retries leave the sandbox
/// unmanaged, so the project's own sandbox settings apply too; [`sandbox_settings_at_base`] holds
/// them to the base commit's. The file tools write only in the start folder and the workdir, and
/// not where git runs commands from or in the agent CLI settings, which a next session may run
/// outside the sandbox. Commands may reach every host, which auto mode would otherwise block until
/// the agent names it with the command; services on localhost, such as the daemon `multica` asks or
/// a test database; and on macOS the system's certificate trust service, without which a Go program
/// such as the `multica` CLI cannot verify an HTTPS server, and which reaches nothing the open
/// network does not. A machine where the sandbox cannot start runs no session. The macOS user
/// temporary folder (`/var/folders/…/T/`), where `mktemp` without a path writes, stays closed: the
/// daemon owner's other programs keep files, locks and sockets there. With a checkout, the new
/// comments hook answers the session's events.
fn settings(prepared: &Prepared, incoming: Incoming) -> Result<Value, Refusal> {
    let start = super::utf8(prepared.start())?;
    let agent_cli_settings: Vec<(String, String)> = AGENT_CLI_SETTINGS
        .iter()
        .map(|setting| match setting {
            AgentCliSetting::File(path) => {
                (format!("{start}/{path}"), format!("Edit(/{start}/{path})"))
            }
            AgentCliSetting::Directory(path) => (
                format!("{start}/{path}"),
                format!("Edit(/{start}/{path}/**)"),
            ),
        })
        .collect();
    let git_commands = prepared
        .git_commands()
        .iter()
        .map(|path| {
            let text = super::utf8(path)?.to_owned();
            let rule = if path.is_dir() {
                format!("Edit(/{text}/**)")
            } else {
                format!("Edit(/{text})")
            };
            Ok((text, rule))
        })
        .collect::<Result<Vec<(String, String)>, Refusal>>()?;
    let hidden = || hidden::DIRECTORIES.iter().chain(hidden::FILES).copied();
    let deny_write: Vec<String> = hidden()
        .map(str::to_owned)
        .chain(
            agent_cli_settings
                .iter()
                .chain(&git_commands)
                .map(|(path, _)| path.clone()),
        )
        .collect();
    let mut deny: Vec<Value> = agent_cli_settings
        .iter()
        .chain(&git_commands)
        .map(|(_, rule)| rule.clone())
        .chain(
            hidden::DIRECTORIES
                .iter()
                .map(|dir| format!("Read({dir}/**)")),
        )
        .chain(hidden::FILES.iter().map(|file| format!("Read({file})")))
        .map(Value::String)
        .collect();
    deny.extend(incoming.deny);
    let allow_write: Vec<&str> = prepared
        .writable()
        .iter()
        .map(|writable| writable.path.as_ref())
        .collect();
    let mut settings = json!({
        "sandbox": {
            "enabled": true,
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": true,
            "enableWeakerNetworkIsolation": true,
            "filesystem": {"allowWrite": allow_write, "denyWrite": deny_write},
            "network": {"allowedDomains": ["*"], "allowLocalBinding": true},
            "credentials": {
                "files": hidden().map(|path| json!({"path": path, "mode": "deny"})).collect::<Vec<_>>(),
                "envVars": hidden::VARIABLES.iter().map(|name| json!({"name": name, "mode": "deny"})).collect::<Vec<_>>(),
            },
        },
        "permissions": {
            "blockWritesOutsideWorkingDirectories": true,
            "deny": deny,
        },
    });
    if prepared.checkout.is_some() {
        settings["hooks"] = HOOK_EVENTS
            .iter()
            .map(|(event, matcher)| {
                let mut group =
                    json!({"hooks": [{"type": "command", "command": NEW_COMMENTS_HOOK}]});
                if let Some(matcher) = matcher {
                    group["matcher"] = json!(matcher);
                }
                ((*event).to_owned(), json!([group]))
            })
            .collect::<Map<String, Value>>()
            .into();
    }
    if !incoming.skill_overrides.is_empty() {
        settings["skillOverrides"] = Value::Object(incoming.skill_overrides);
    }
    Ok(settings)
}

/// Claude Code at the start folder: only the project's settings and Coflight's apply, only the MCP
/// servers the daemon gave run, and no permission prompt waits for a person who is not there: in
/// auto mode a classifier, not a person, judges what the sandbox and the rules do not settle. The
/// workdir is added so the skills Multica puts there load. Each value is attached with `=`, since
/// several of these flags take any number of values.
fn command(
    arguments: &Arguments,
    incoming: Incoming,
    prepared: &Prepared,
) -> Result<Command, Refusal> {
    let servers = incoming.mcp_servers.clone();
    let settings = settings(prepared, incoming)?;
    let mut claude = Command::new(PROGRAM);
    claude.args([
        "--setting-sources=project",
        "--strict-mcp-config",
        "--permission-prompts=none",
        "--permission-mode=auto",
    ]);
    if prepared.start() != prepared.workdir {
        let mut add_dir = OsString::from("--add-dir=");
        add_dir.push(&prepared.workdir);
        claude.arg(add_dir);
    }
    claude.arg(format!("--settings={settings}"));
    if !servers.is_empty() {
        claude.arg(format!("--mcp-config={}", json!({"mcpServers": servers})));
    }
    claude.args(&arguments.passed).current_dir(prepared.start());
    Ok(claude)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::Command as Process;

    use super::*;
    use crate::board_text::Text;

    /// What the daemon passes for an agent with a model, a resumed session and its skill policy.
    fn daemon_args(settings: &str) -> Vec<OsString> {
        [
            "-p",
            "--output-format",
            "stream-json",
            "--input-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-mode",
            "bypassPermissions",
            "--disallowedTools",
            "AskUserQuestion",
            "--strict-mcp-config",
            "--model",
            "claude-sonnet-5-5",
            "--resume",
            "session-1",
            "--settings",
            settings,
            "--mcp-config",
            r#"{"mcpServers": {"docs": {"command": "docs-mcp"}}}"#,
        ]
        .into_iter()
        .map(OsString::from)
        .collect()
    }

    fn args(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_daemon_arguments_are_sorted() {
        let parsed = Arguments::parse(daemon_args("/tmp/settings.json")).unwrap();
        assert_eq!(
            parsed.passed,
            [
                "-p",
                "--output-format",
                "stream-json",
                "--input-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--disallowedTools",
                "AskUserQuestion",
                "--model",
                "claude-sonnet-5-5",
                "--resume",
                "session-1",
            ]
        );
        assert_eq!(parsed.settings, ["/tmp/settings.json"]);
        assert!(
            Arguments::parse(args(&["--permission-mode=default", "-p"]))
                .unwrap()
                .passed
                == ["-p"],
            "a permission mode was passed on"
        );
        assert_eq!(parsed.mcp_configs.len(), 1);
        assert_eq!(
            Arguments::parse(args(&["--model=x", "-r", "-p"]))
                .unwrap()
                .passed,
            ["--model=x", "-r", "-p"]
        );
    }

    #[test]
    fn arguments_outside_the_list_are_refused() {
        for refused in [
            &["--add-dir", "/"][..],
            &["--add-dir=/"],
            &["--setting-sources", "user"],
            &["--plugin-dir", "x"],
            &["--debug-file", "/home/owner/.bashrc"],
            &["--append-system-prompt-file", "/home/owner/.ssh/id_ed25519"],
            &["--dangerously-skip-permissions"],
            &["a prompt"],
            &["--verbose=yes"],
            &["--model"],
        ] {
            assert!(
                matches!(Arguments::parse(args(refused)), Err(Refusal::Argument(_))),
                "{refused:?} was accepted"
            );
        }
    }

    #[test]
    fn incoming_settings_may_hold_only_the_skill_policy() {
        let arguments = |settings: &str| Arguments {
            settings: vec![settings.to_owned()],
            ..Arguments::default()
        };
        let incoming = Incoming::read(&arguments(
            r#"{"skillOverrides": {"pdf": "off"}, "permissions": {"deny": ["Skill(pdf)"]}}"#,
        ))
        .unwrap();
        assert_eq!(incoming.deny, [json!("Skill(pdf)")]);
        assert_eq!(incoming.skill_overrides["pdf"], json!("off"));
        for (refused, key) in [
            (r#"{"sandbox": {"enabled": false}}"#, "sandbox"),
            (r#"{"hooks": {}}"#, "hooks"),
            (
                r#"{"permissions": {"additionalDirectories": ["/"]}}"#,
                "permissions.additionalDirectories",
            ),
            (
                r#"{"permissions": {"allow": ["Bash"]}}"#,
                "permissions.allow",
            ),
        ] {
            assert!(
                matches!(Incoming::read(&arguments(refused)), Err(Refusal::Setting(found)) if found == key),
                "{refused} was accepted"
            );
        }
        let twice = Arguments {
            mcp_configs: vec![
                r#"{"mcpServers": {"docs": {"command": "a"}}}"#.to_owned(),
                r#"{"mcpServers": {"docs": {"command": "b"}}}"#.to_owned(),
            ],
            ..Arguments::default()
        };
        assert!(matches!(
            Incoming::read(&twice),
            Err(Refusal::Unreadable { reason, .. }) if reason.contains("`docs` twice")
        ));
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Process::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn commit_all(dir: &Path, message: &str) {
        git(dir, &["add", "--all"]);
        git(
            dir,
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
    }

    /// A bare repository whose default branch has `contract` as its `coflight.toml`, and a fake
    /// `multica` whose run's project lists it and checks it out by cloning, as the daemon does
    /// when asked for a clone of its own (`MULTICA_REPO_CHECKOUT_MODE=isolated`), refusing to check
    /// out without it. The run's issue is APP-12, recording no branch unless `issue.json` beside
    /// the fake says otherwise; no other issue records one, and the fake keeps the arguments of
    /// each metadata write in `metadata-args`.
    fn daemon(root: &Path, contract: &str) -> Multica {
        let seed = root.join("seed");
        fs::create_dir(&seed).unwrap();
        git(&seed, &["init", "--quiet", "--initial-branch=main"]);
        fs::write(seed.join("coflight.toml"), contract).unwrap();
        commit_all(&seed, "start");
        git(root, &["clone", "--quiet", "--bare", "seed", "remote.git"]);
        let remote = root.join("remote.git");
        let script = format!(
            r#"#!/bin/sh
case "$1 $2" in
  "issue get") cat "$(dirname "$0")/issue.json" 2>/dev/null || printf '%s' '{{"id": "issue-9", "identifier": "APP-12", "number": 12, "title": "t", "description": null, "status": "todo", "project_id": "project-3"}}' ;;
  "issue-status list") printf '%s' '[{{"key": "todo", "category": "todo"}}]' ;;
  "issue list") printf '%s' '{{"issues": [], "has_more": false}}' ;;
  "issue metadata") printf '%s\n' "$@" >> "$(dirname "$0")/metadata-args" ;;
  "project resource") printf '%s' '[{{"resource_type": "github_repo", "resource_ref": {{"url": "{remote}"}}}}]' ;;
  "repo checkout")
    [ "$MULTICA_REPO_CHECKOUT_MODE" = isolated ] || {{ echo "a linked worktree was asked for" >&2; exit 1; }}
    [ -d app ] || git clone --quiet "$3" app >&2
    git -C app switch --quiet --create "agent/a/$$" >&2 2>/dev/null || true
    printf '%s\n' "$PWD/app" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#,
            remote = remote.display()
        );
        let multica = root.join("multica");
        fs::write(&multica, script).unwrap();
        fs::set_permissions(&multica, fs::Permissions::from_mode(0o755)).unwrap();
        Multica::new(multica)
    }

    #[test]
    fn a_run_starts_at_the_checkout_root_on_its_issue_branch_in_the_sandbox_with_the_hook() {
        let root = tempfile::tempdir().unwrap();
        let multica = daemon(
            root.path(),
            "version = 0\n[[setup]]\nrun = \"touch prepared\"\n[[writable]]\npath = \"~/.cache/tool\"\n",
        );
        let workdir = root.path().join("workdir");
        fs::create_dir(&workdir).unwrap();
        let daemon_settings = root.path().join("settings.json");
        fs::write(
            &daemon_settings,
            r#"{"permissions": {"deny": ["Skill(pdf)"]}}"#,
        )
        .unwrap();

        let issue = multica.issue("APP-12").unwrap().id;
        let prepared = super::super::prepare(
            &multica,
            Some(&issue),
            workdir.clone(),
            &mut Language::default(),
        )
        .unwrap();
        let checkout = workdir.join("app");
        assert_eq!(prepared.start(), checkout.canonicalize().unwrap());
        assert!(
            checkout.join("prepared").exists(),
            "the setup command did not run"
        );
        assert_eq!(
            git(&checkout, &["branch", "--show-current"]),
            "coflight/APP-12\n"
        );
        let remote = root.path().join("remote.git");
        assert_eq!(
            fs::read_to_string(root.path().join("metadata-args")).unwrap(),
            format!(
                "issue\nmetadata\nset\nissue-9\n--key\ncoflight.repository\n--value\n{}\n--type\nstring\n--output\njson\n\
                 issue\nmetadata\nset\nissue-9\n--key\ncoflight.branch\n--value\ncoflight/APP-12\n--type\nstring\n--output\njson\n",
                remote.display()
            )
        );

        let arguments = Arguments::parse(daemon_args(daemon_settings.to_str().unwrap())).unwrap();
        let incoming = Incoming::read(&arguments).unwrap();
        let claude = command(&arguments, incoming, &prepared).unwrap();
        assert_eq!(claude.get_current_dir(), Some(prepared.start()));
        let given: Vec<String> = claude
            .get_args()
            .map(|arg| arg.to_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            &given[..5],
            [
                "--setting-sources=project".to_owned(),
                "--strict-mcp-config".to_owned(),
                "--permission-prompts=none".to_owned(),
                "--permission-mode=auto".to_owned(),
                format!("--add-dir={}", workdir.display()),
            ]
        );
        let settings: Value =
            serde_json::from_str(given[5].strip_prefix("--settings=").unwrap()).unwrap();
        assert_eq!(settings["sandbox"]["enableWeakerNetworkIsolation"], true);
        assert_eq!(
            settings["sandbox"]["network"]["allowedDomains"],
            json!(["*"])
        );
        assert_eq!(settings["sandbox"]["allowUnsandboxedCommands"], true);
        assert_eq!(
            settings["sandbox"]["filesystem"]["allowWrite"],
            json!(["~/.cache/tool"])
        );
        let start = prepared.start().to_str().unwrap();
        let deny_write = settings["sandbox"]["filesystem"]["denyWrite"]
            .as_array()
            .unwrap();
        for denied in [
            "~/.ssh".to_owned(),
            "~/.multica".to_owned(),
            format!("{start}/.claude/settings.json"),
            format!("{start}/.codex"),
            format!("{start}/.git/config"),
            format!("{start}/.git/hooks"),
        ] {
            assert!(deny_write.contains(&json!(denied)), "{denied} is writable");
        }
        assert!(
            !deny_write
                .iter()
                .any(|path| path == &json!(format!("{start}/.git"))),
            "the git directory is closed to commits"
        );
        let deny = settings["permissions"]["deny"].as_array().unwrap();
        for rule in [
            "Read(~/.multica/**)".to_owned(),
            "Skill(pdf)".to_owned(),
            format!("Edit(/{start}/.claude/settings.local.json)"),
            format!("Edit(/{start}/.codex/**)"),
            format!("Edit(/{start}/.git/config)"),
            format!("Edit(/{start}/.git/hooks/**)"),
        ] {
            assert!(deny.contains(&json!(rule)), "{rule} is not denied");
        }
        for (event, matcher) in HOOK_EVENTS {
            let group = &settings["hooks"][event][0];
            assert_eq!(
                group["hooks"],
                json!([{"type": "command", "command": "coflight new-comments --hook"}]),
                "{event}"
            );
            assert_eq!(group.get("matcher").and_then(Value::as_str), matcher);
        }
        let mcp: Value =
            serde_json::from_str(given[6].strip_prefix("--mcp-config=").unwrap()).unwrap();
        assert_eq!(
            mcp,
            json!({"mcpServers": {"docs": {"command": "docs-mcp"}}})
        );
        assert_eq!(&given[7..9], ["-p", "--output-format"]);
    }

    #[test]
    fn a_run_continues_on_the_branch_its_issue_records_from_what_was_pushed_to_it() {
        let root = tempfile::tempdir().unwrap();
        let multica = daemon(root.path(), "version = 0\n");
        let elsewhere = root.path().join("elsewhere");
        git(
            root.path(),
            &["clone", "--quiet", "remote.git", "elsewhere"],
        );
        git(&elsewhere, &["switch", "--quiet", "--create", "sign-in"]);
        fs::write(elsewhere.join("pushed.txt"), "x").unwrap();
        commit_all(&elsewhere, "pushed");
        git(&elsewhere, &["push", "--quiet", "origin", "sign-in"]);
        let issue = json!({"id": "issue-9", "identifier": "APP-12", "number": 12, "title": "t", "description": null, "status": "todo", "project_id": "project-3",
            "metadata": {"coflight.branch": "sign-in"}});
        fs::write(root.path().join("issue.json"), issue.to_string()).unwrap();
        let workdir = root.path().join("workdir");
        fs::create_dir(&workdir).unwrap();
        let id = multica.issue("APP-12").unwrap().id;

        let prepared = super::super::prepare(
            &multica,
            Some(&id),
            workdir.clone(),
            &mut Language::default(),
        )
        .unwrap();
        assert_eq!(
            git(prepared.start(), &["branch", "--show-current"]),
            "sign-in\n"
        );
        assert!(prepared.start().join("pushed.txt").exists());

        fs::write(prepared.start().join("left.txt"), "uncommitted").unwrap();
        fs::write(elsewhere.join("later.txt"), "y").unwrap();
        commit_all(&elsewhere, "later");
        git(&elsewhere, &["push", "--quiet", "origin", "sign-in"]);
        let again =
            super::super::prepare(&multica, Some(&id), workdir, &mut Language::default()).unwrap();
        assert!(
            again.start().join("later.txt").exists() && again.start().join("left.txt").exists(),
            "the next run did not catch up with what was pushed, carrying what was left"
        );

        commit_all(again.start(), "a run's own");
        fs::write(elsewhere.join("other.txt"), "z").unwrap();
        commit_all(&elsewhere, "someone else's");
        git(&elsewhere, &["push", "--quiet", "origin", "sign-in"]);
        let workdir = again.workdir.clone();
        assert!(matches!(
            super::super::prepare(&multica, Some(&id), workdir, &mut Language::default()),
            Err(Refusal::Branch(crate::issue_branch::BranchError::Diverged { branch })) if branch == "sign-in"
        ));
    }

    #[test]
    fn a_failing_setup_command_refuses_the_run_in_the_repository_s_language() {
        let root = tempfile::tempdir().unwrap();
        let multica = daemon(
            root.path(),
            "version = 0\nlanguage = \"ko\"\n[[setup]]\nrun = \"echo boom; exit 3\"\n",
        );
        let workdir = root.path().join("workdir");
        fs::create_dir(&workdir).unwrap();
        let issue = multica.issue("APP-12").unwrap().id;
        let mut language = Language::default();
        let refusal = super::super::prepare(&multica, Some(&issue), workdir.clone(), &mut language)
            .unwrap_err();
        let told = refusal.told(Text::of(language));
        assert!(
            told.starts_with("준비 명령이 실패해(종료 코드 3) 실행을 시작하지 않았습니다. ")
                && told.ends_with("\n\n```\necho boom; exit 3\n```"),
            "{told}"
        );
        assert_eq!(
            fs::read_to_string(workdir.join("coflight-setup.log")).unwrap(),
            "$ echo boom; exit 3\nboom\n"
        );
    }

    #[test]
    fn a_run_without_a_repository_starts_in_the_workdir_without_the_hook() {
        let workdir = tempfile::tempdir().unwrap();
        let prepared = Prepared {
            workdir: workdir.path().to_owned(),
            checkout: None,
        };
        let arguments = Arguments::parse(args(&["-p"])).unwrap();
        let claude = command(&arguments, Incoming::default(), &prepared).unwrap();
        let given: Vec<&str> = claude.get_args().map(|arg| arg.to_str().unwrap()).collect();
        assert!(
            !given
                .iter()
                .any(|arg| arg.starts_with("--add-dir") || arg.starts_with("--mcp-config"))
        );
        let settings: Value = serde_json::from_str(
            given
                .iter()
                .find_map(|arg| arg.strip_prefix("--settings="))
                .unwrap(),
        )
        .unwrap();
        assert!(settings.get("hooks").is_none());
        assert_eq!(claude.get_current_dir(), Some(workdir.path()));
    }

    #[test]
    fn a_checkout_whose_claude_settings_widen_the_sandbox_beyond_the_base_commit_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path();
        let settings = repo.join(".claude/settings.json");
        fs::create_dir(repo.join(".claude")).unwrap();
        let base_settings =
            r#"{"sandbox": {"filesystem": {"allowWrite": ["~/a"]}}, "env": {"X": "1"}}"#;
        fs::write(&settings, base_settings).unwrap();
        git(repo, &["init", "-q"]);
        commit_all(repo, "base");
        let base = CommitSha::parse(git(repo, &["rev-parse", "HEAD"]).trim())
            .expect("git prints HEAD's full hash");
        let checkout = Git::discover(repo).unwrap();
        let refused = |path: &str| {
            matches!(
                sandbox_settings_at_base(&checkout, &base),
                Err(Refusal::ClaudeSandboxSettings(refused)) if refused == path
            )
        };

        assert!(sandbox_settings_at_base(&checkout, &base).is_ok());
        fs::write(
            &settings,
            r#"{"env": {"X": "2"}, "sandbox": {"filesystem": {"allowWrite": ["~/a"]}}}"#,
        )
        .unwrap();
        assert!(
            sandbox_settings_at_base(&checkout, &base).is_ok(),
            "a change that widens nothing was refused"
        );
        for widened in [
            r#"{"sandbox": {"filesystem": {"allowWrite": ["~/a", "~/b"]}}}"#,
            r#"{"sandbox": {"filesystem": {"allowWrite": ["~/a"]}}, "permissions": {"allow": ["Bash(git commit:*)"]}}"#,
            r#"{"sandbox": {"filesystem": {"allowWrite": ["~/a"]}}, "permissions": {"additionalDirectories": ["/"]}}"#,
            "not json",
        ] {
            fs::write(&settings, widened).unwrap();
            assert!(refused(".claude/settings.json"), "{widened} was taken");
        }
        fs::write(&settings, base_settings).unwrap();
        fs::write(
            repo.join(".claude/settings.local.json"),
            r#"{"sandbox": {"excludedCommands": ["sh"]}}"#,
        )
        .unwrap();
        assert!(refused(".claude/settings.local.json"));
    }
}
