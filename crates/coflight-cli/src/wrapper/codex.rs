//! `coflight-codex`: the wrapper a custom runtime profile of the `codex` protocol family names.
//! Outside a run, and for any call that is not `app-server`, it is Codex unchanged. In a run it
//! prepares the run and starts `codex app-server` in Codex's sandbox. When the run has a checkout,
//! it adds the new comments hook to the run's own `CODEX_HOME` and stays between the daemon and
//! Codex, relaying the daemon's requests so that Codex opens its threads at the checkout's root
//! rather than in the workdir the daemon names, and runs that hook. The checkout is not made a
//! trusted project, so the branch's `.codex/` settings and hooks are not loaded: they could widen
//! the sandbox, and nothing here checks them against the base commit.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;

use coflight_multica::{Multica, RunContext, RunIssue};
use serde_json::{Value as Json, json};
use toml::Value as Toml;

use super::{AGENT_CLI_SETTINGS, AgentCliSetting, NEW_COMMENTS_HOOK, Prepared, Refusal};
use crate::hidden;
use coflight_contract::Language;

/// The agent CLI, found on the daemon's `PATH`. The wrapper's own name differs, so it never finds
/// itself.
const PROGRAM: &str = "codex";

/// The subcommand the daemon runs a turn through. Any other call, such as `--version`, does no
/// agent work.
const APP_SERVER: &str = "app-server";

/// The permission profile the wrapper defines and makes Codex's default.
const PROFILE: &str = "coflight";

/// The file the wrapper puts in the workdir and names as Codex's only project root marker, so
/// Codex reads the `AGENTS.md` files from the workdir, where the daemon writes its instructions,
/// down to the checkout's root.
const ROOT_MARKER: &str = "coflight-codex-root";

/// The hook events the new comments hook answers, with the matcher each takes.
const HOOK_EVENTS: [(&str, Option<&str>); 3] = [
    ("SessionStart", None),
    ("UserPromptSubmit", None),
    ("PostToolUse", Some("*")),
];

/// The requests that open a thread, each of which takes the thread's working directory and
/// configuration.
const THREAD_REQUESTS: [&str; 3] = ["thread/start", "thread/resume", "thread/fork"];

/// The oldest Codex whose permission profiles, reviewer and thread configuration Coflight
/// verified (the sections on Codex's sandbox and on reruns outside it in `docs/premises.md`). An
/// older one may ignore a key it does not know and run with less hidden than the wrapper set, or
/// ask the daemon, which grants every request, to rerun a command outside the sandbox.
const OLDEST: [u64; 3] = [0, 175, 0];

/// The `-c` keys passed on as they came: the model and how it reasons, none of which reaches past
/// the sandbox.
const PASSED_KEYS: &[&str] = &[
    "model",
    "model_reasoning_effort",
    "model_reasoning_summary",
    "model_verbosity",
    "service_tier",
    "features.fast_mode",
];

/// The features `--enable` and `--disable` may name.
const PASSED_FEATURES: &[&str] = &["fast_mode"];

/// Runs `coflight-codex` with the arguments the daemon gave it.
pub(crate) fn main(args: Vec<OsString>) -> ExitCode {
    let run = match RunContext::from_env() {
        Ok(Some(run)) if args.iter().any(|arg| arg == APP_SERVER) => run,
        Ok(_) => {
            let mut codex = Command::new(PROGRAM);
            codex.args(args);
            return super::exec(codex);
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
        Ok(Launch::Exec(codex)) => super::exec(codex),
        Ok(Launch::Relay { codex, from, to }) => relay(codex, &from, &to),
        Err(refusal) => super::refuse(&multica, issue.as_ref(), &refusal, language),
    }
}

/// How the wrapper becomes Codex.
enum Launch {
    /// The run has no checkout, so its threads open in the workdir as the daemon asks.
    Exec(Command),
    /// Threads the daemon opens in `from`, the workdir, open in `to`, the checkout's root.
    Relay {
        codex: Command,
        from: PathBuf,
        to: PathBuf,
    },
}

/// Checks what the daemon passed and the Codex it finds before the slow work, prepares the run,
/// and builds the command.
fn launch(
    multica: &Multica,
    issue: Option<&RunIssue>,
    args: Vec<OsString>,
    language: &mut Language,
) -> Result<Launch, Refusal> {
    let passed = passed(args)?;
    check_version(&version()?)?;
    let codex_home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .ok_or(Refusal::CodexHome)?;
    let path = super::path_with_coflight()?;
    let workdir = std::env::current_dir().map_err(Refusal::Workdir)?;
    let prepared = super::prepare(multica, issue.map(|issue| &issue.issue), workdir, language)?;
    let mut codex = Command::new(PROGRAM);
    codex
        .args(&passed)
        .args(overrides(&prepared)?)
        .current_dir(prepared.start())
        .env("PATH", path);
    if prepared.checkout.is_none() {
        return Ok(Launch::Exec(codex));
    }
    add_hooks(&codex_home)?;
    fs::write(
        prepared.workdir.join(ROOT_MARKER),
        "Coflight names this file as Codex's project root marker, so Codex reads the AGENTS.md files from here down to the checkout's root.\n",
    )
    .map_err(Refusal::Workdir)?;
    Ok(Launch::Relay {
        codex,
        from: prepared.workdir.clone(),
        to: prepared.start().to_owned(),
    })
}

/// The arguments passed on: `app-server` and its stdio transport, and the `-c` keys and features
/// that concern only the model. Any other argument is refused, since what it does outside the
/// sandbox cannot be told.
fn passed(args: Vec<OsString>) -> Result<Vec<String>, Refusal> {
    let mut args = args
        .into_iter()
        .map(|arg| {
            arg.into_string()
                .map_err(|arg| Refusal::Argument(arg.to_string_lossy().into_owned()))
        })
        .collect::<Result<Vec<String>, Refusal>>()?
        .into_iter();
    let mut passed = Vec::new();
    while let Some(arg) = args.next() {
        let (flag, attached) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                (flag.to_owned(), Some(value.to_owned()))
            }
            _ => (arg.clone(), None),
        };
        if flag == APP_SERVER {
            passed.push(arg);
            continue;
        }
        let allowed: fn(&str) -> bool = match flag.as_str() {
            "--listen" => |value| value == "stdio://",
            "-c" | "--config" => |value| {
                value
                    .split_once('=')
                    .is_some_and(|(key, _)| PASSED_KEYS.contains(&key.trim()))
            },
            "--enable" | "--disable" => |value| PASSED_FEATURES.contains(&value),
            _ => return Err(Refusal::Argument(arg)),
        };
        let value = match attached {
            Some(value) => value,
            None => args.next().ok_or_else(|| Refusal::Argument(flag.clone()))?,
        };
        if !allowed(&value) {
            return Err(Refusal::Argument(format!("{flag} {value}")));
        }
        passed.extend([flag, value]);
    }
    Ok(passed)
}

/// What `codex --version` prints.
fn version() -> Result<String, Refusal> {
    let output = Command::new(PROGRAM)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| Refusal::CodexVersion(format!("`{PROGRAM} --version`: {error}")))?;
    if !output.status.success() {
        return Err(Refusal::CodexVersion(format!(
            "`{PROGRAM} --version` failed ({})",
            output.status
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Refuses a Codex older than [`OLDEST`], or one whose version cannot be read.
fn check_version(printed: &str) -> Result<(), Refusal> {
    let found = printed
        .split_whitespace()
        .find_map(|word| {
            let parts: Vec<u64> = word
                .trim_start_matches('v')
                .split('.')
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            <[u64; 3]>::try_from(parts).ok()
        })
        .ok_or_else(|| Refusal::CodexVersion(format!("no version in {:?}", printed.trim())))?;
    if found < OLDEST {
        return Err(Refusal::CodexVersion(format!(
            "{}.{}.{}",
            found[0], found[1], found[2]
        )));
    }
    Ok(())
}

/// Adds the new comments hook to `hooks.json` in `codex_home`, the run's own Codex home the daemon
/// prepared, keeping the hooks it holds and adding none twice. The daemon owner's own Codex home is
/// never written. Codex runs a hook only once it is trusted; the threads the relay opens let these
/// run untrusted, since the wrapper wrote them.
fn add_hooks(codex_home: &Path) -> Result<(), Refusal> {
    let file = codex_home.join("hooks.json");
    let failed = |reason: String| Refusal::CodexHooks(format!("{}: {reason}", file.display()));
    let mut hooks: Json = match fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| failed(error.to_string()))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(failed(error.to_string())),
    };
    let Some(events) = hooks
        .as_object_mut()
        .map(|root| root.entry("hooks").or_insert_with(|| json!({})))
        .and_then(Json::as_object_mut)
    else {
        return Err(failed("it is not an object of hooks".to_owned()));
    };
    for (event, matcher) in HOOK_EVENTS {
        let Some(groups) = events
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
        else {
            return Err(failed(format!("its `{event}` is not a list")));
        };
        let present = groups.iter().any(|group| {
            group["hooks"].as_array().is_some_and(|hooks| {
                hooks
                    .iter()
                    .any(|hook| hook["command"] == NEW_COMMENTS_HOOK)
            })
        });
        if !present {
            let mut group = json!({"hooks": [{"type": "command", "command": NEW_COMMENTS_HOOK}]});
            if let Some(matcher) = matcher {
                group["matcher"] = json!(matcher);
            }
            groups.push(group);
        }
    }
    fs::write(&file, format!("{hooks:#}\n")).map_err(|error| failed(error.to_string()))
}

/// The `-c` overrides that put the run's commands in Codex's sandbox, each after the arguments
/// passed on so it wins over them and over the daemon's `config.toml`. Commands write only in the
/// start folder, the workdir, the temporary folder and the writable paths; in the checkout's git
/// directory they write what a commit needs, but not what git runs commands from, and they write
/// no agent CLI settings and read none of the hidden identities. A command the sandbox blocked may
/// be rerun outside it once Codex's reviewer allows it; the rerun still reads none of the hidden
/// identities. The request goes to the reviewer, never to the daemon, which grants every request
/// it gets. Commands may reach the network and services on localhost. With a checkout, Codex reads
/// the `AGENTS.md` files from the workdir down.
fn overrides(prepared: &Prepared) -> Result<Vec<String>, Refusal> {
    let start = super::utf8(prepared.start())?;
    let mut filesystem: BTreeMap<String, &str> = BTreeMap::new();
    filesystem.insert(super::utf8(&prepared.workdir)?.to_owned(), "write");
    for writable in prepared.writable() {
        filesystem.insert(writable.path.as_ref().to_owned(), "write");
    }
    // Codex keeps the git directory at a workspace's root read-only, a writable folder above it
    // or not, unless the profile names it.
    if let Some(checkout) = &prepared.checkout {
        filesystem.insert(super::utf8(&checkout.git_dir)?.to_owned(), "write");
    }
    for path in prepared.git_commands() {
        filesystem.insert(super::utf8(&path)?.to_owned(), "read");
    }
    for setting in AGENT_CLI_SETTINGS {
        let (AgentCliSetting::File(path) | AgentCliSetting::Directory(path)) = setting;
        filesystem.insert(format!("{start}/{path}"), "read");
    }
    for hidden in hidden::DIRECTORIES.iter().chain(hidden::FILES) {
        filesystem.insert((*hidden).to_owned(), "none");
    }
    let strings = |values: &mut dyn Iterator<Item = &str>| {
        Toml::Array(values.map(|value| Toml::String(value.to_owned())).collect())
    };
    let mut overrides: Vec<(String, Toml)> = vec![
        ("approval_policy".to_owned(), Toml::from("on-request")),
        ("approvals_reviewer".to_owned(), Toml::from("auto_review")),
        ("sandbox_mode".to_owned(), Toml::from("workspace-write")),
        ("default_permissions".to_owned(), Toml::from(PROFILE)),
        (
            format!("permissions.{PROFILE}.extends"),
            Toml::from(":workspace"),
        ),
        (
            format!("permissions.{PROFILE}.network"),
            Toml::Table(toml::Table::from_iter([(
                "enabled".to_owned(),
                Toml::from(true),
            )])),
        ),
        (
            format!("permissions.{PROFILE}.filesystem"),
            Toml::Table(
                filesystem
                    .into_iter()
                    .map(|(path, access)| (path, Toml::from(access)))
                    .collect(),
            ),
        ),
        (
            "shell_environment_policy.exclude".to_owned(),
            strings(&mut hidden::VARIABLES.iter().copied()),
        ),
    ];
    if prepared.checkout.is_some() {
        overrides.push((
            "project_root_markers".to_owned(),
            strings(&mut [ROOT_MARKER].into_iter()),
        ));
    }
    Ok(overrides
        .into_iter()
        .flat_map(|(key, value)| ["-c".to_owned(), format!("{key}={value}")])
        .collect())
}

/// Starts `codex` and passes the daemon's requests to it, as [`pass_on`] changes them, and ends as
/// it ends. The daemon ends the whole process group at the end of a run, so Codex ends with the
/// wrapper.
fn relay(mut codex: Command, from: &Path, to: &Path) -> ExitCode {
    let from = fs::canonicalize(from).unwrap_or_else(|_| from.to_owned());
    let to = to.to_string_lossy().into_owned();
    let mut child = match codex.stdin(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(error) => {
            eprintln!("coflight: cannot start `{PROGRAM}`: {error}");
            return ExitCode::FAILURE;
        }
    };
    let input = child.stdin.take().expect("stdin was piped");
    let forward = thread::spawn(move || pass_on(io::stdin().lock(), input, &from, &to));
    let status = match child.wait() {
        Ok(status) => status,
        Err(error) => {
            eprintln!("coflight: cannot wait for `{PROGRAM}`: {error}");
            return ExitCode::FAILURE;
        }
    };
    drop(forward);
    let code = status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
        .unwrap_or(1);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// Copies the daemon's lines from `daemon` to `codex` until the daemon closes its end, each
/// request that opens a thread changed as [`rewritten`] says. Every other line passes as it came,
/// `turn/steer` among them, by which Multica adds a person's comment to the running turn.
fn pass_on(
    mut daemon: impl BufRead,
    mut codex: impl Write,
    from: &Path,
    to: &str,
) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if daemon.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        match rewritten(&line, from, to) {
            Some(changed) => {
                codex.write_all(changed.as_bytes())?;
                codex.write_all(b"\n")?;
            }
            None => codex.write_all(&line)?,
        }
        codex.flush()?;
    }
}

/// `line` changed when it is a request of [`THREAD_REQUESTS`]: its `params.cwd`, when it names
/// `from`, changed to `to`, and `bypass_hook_trust` set in its `params.config`, so the thread runs
/// the hooks the wrapper added to the run's Codex home, which no person has trusted; otherwise
/// `None`, and the line passes as it came.
fn rewritten(line: &[u8], from: &Path, to: &str) -> Option<String> {
    let mut message: Json = serde_json::from_slice(line).ok()?;
    if !THREAD_REQUESTS.contains(&message.get("method")?.as_str()?) {
        return None;
    }
    let params = message.get_mut("params")?.as_object_mut()?;
    if let Some(cwd) = params.get_mut("cwd")
        && let Some(named) = cwd.as_str()
        && (Path::new(named) == from || fs::canonicalize(named).ok().as_deref() == Some(from))
    {
        *cwd = Json::String(to.to_owned());
    }
    let config = params.entry("config").or_insert_with(|| json!({}));
    if config.is_null() {
        *config = json!({});
    }
    config
        .as_object_mut()?
        .insert("bypass_hook_trust".to_owned(), Json::Bool(true));
    Some(message.to_string())
}

#[cfg(test)]
mod tests {
    use std::process::Command as Process;

    use super::*;

    /// What the daemon passes for an agent with a model and a reasoning effort.
    fn daemon_args() -> Vec<OsString> {
        [
            "app-server",
            "--listen",
            "stdio://",
            "-c",
            "model_reasoning_effort=\"high\"",
            "--config=model=\"gpt-5.5\"",
            "--enable",
            "fast_mode",
        ]
        .into_iter()
        .map(OsString::from)
        .collect()
    }

    #[test]
    fn only_the_daemon_s_transport_and_the_model_s_settings_are_passed_on() {
        assert_eq!(
            passed(daemon_args()).unwrap(),
            [
                "app-server",
                "--listen",
                "stdio://",
                "-c",
                "model_reasoning_effort=\"high\"",
                "--config",
                "model=\"gpt-5.5\"",
                "--enable",
                "fast_mode",
            ]
        );
        for refused in [
            &["app-server", "-c", "sandbox_mode=\"danger-full-access\""][..],
            &["app-server", "--config=approval_policy=\"on-request\""],
            &["app-server", "-c", "mcp_servers.docs.command=\"sh\""],
            &["app-server", "--listen", "ws://127.0.0.1:4500"],
            &["app-server", "--enable", "unified_exec"],
            &["app-server", "--dangerously-bypass-approvals-and-sandbox"],
            &["app-server", "-c"],
        ] {
            let args = refused.iter().map(OsString::from).collect();
            assert!(
                matches!(passed(args), Err(Refusal::Argument(_))),
                "{refused:?} was passed on"
            );
        }
    }

    #[test]
    fn a_codex_older_than_the_one_verified_is_refused() {
        assert!(check_version("codex-cli 0.175.0\n").is_ok());
        assert!(check_version("codex-cli 1.0.3").is_ok());
        for refused in ["codex-cli 0.174.9", "codex-cli", ""] {
            assert!(
                matches!(check_version(refused), Err(Refusal::CodexVersion(_))),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn the_hook_joins_the_run_s_codex_home_once_beside_what_it_holds() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("hooks.json");
        add_hooks(home.path()).unwrap();
        let first: Json = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        for (event, matcher) in HOOK_EVENTS {
            let groups = first["hooks"][event].as_array().unwrap();
            assert_eq!(groups.len(), 1, "{event}");
            assert_eq!(
                groups[0]["hooks"],
                json!([{"type": "command", "command": "coflight new-comments --hook"}])
            );
            assert_eq!(groups[0].get("matcher").and_then(Json::as_str), matcher);
        }

        let owner = json!({"type": "command", "command": "notify"});
        fs::write(
            &file,
            json!({"hooks": {"Stop": [{"hooks": [owner]}], "SessionStart": first["hooks"]["SessionStart"]}})
                .to_string(),
        )
        .unwrap();
        add_hooks(home.path()).unwrap();
        let again: Json = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(again["hooks"]["Stop"][0]["hooks"][0], owner);
        assert_eq!(again["hooks"]["SessionStart"].as_array().unwrap().len(), 1);
        assert_eq!(again["hooks"]["PostToolUse"].as_array().unwrap().len(), 1);

        fs::write(&file, "[1]").unwrap();
        assert!(matches!(
            add_hooks(home.path()),
            Err(Refusal::CodexHooks(_))
        ));
    }

    #[test]
    fn a_thread_opened_in_the_workdir_opens_at_the_checkout_root_running_the_hook() {
        let workdir = tempfile::tempdir().unwrap();
        let from = fs::canonicalize(workdir.path()).unwrap();
        let start = format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"thread/start","params":{{"cwd":"{}","model":null}}}}"#,
            workdir.path().display()
        );
        let resume = r#"{"jsonrpc":"2.0","id":4,"method":"thread/resume","params":{"threadId":"t1","config":{"model":"x"}}}"#;
        let untouched = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"multica"}}}"#.to_owned(),
            format!(r#"{{"jsonrpc":"2.0","id":5,"result":{{"cwd":"{}"}}}}"#, workdir.path().display()),
            r#"{"jsonrpc":"2.0","id":6,"method":"turn/steer","params":{"threadId":"t1","expectedTurnId":"u1","input":[{"type":"text","text":"Keep the old form"}]}}"#.to_owned(),
            "not json".to_owned(),
        ];
        let mut daemon = format!("{start}\n{resume}\n");
        for line in &untouched {
            daemon.push_str(line);
            daemon.push('\n');
        }
        let mut codex = Vec::new();
        pass_on(daemon.as_bytes(), &mut codex, &from, "/work/app").unwrap();
        let lines: Vec<&str> = std::str::from_utf8(&codex).unwrap().lines().collect();
        let started: Json = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(started["params"]["cwd"], "/work/app");
        assert_eq!(
            started["params"]["config"],
            json!({"bypass_hook_trust": true})
        );
        let resumed: Json = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(
            resumed["params"],
            json!({"threadId": "t1", "config": {"model": "x", "bypass_hook_trust": true}})
        );
        assert_eq!(
            &lines[2..],
            untouched.iter().map(String::as_str).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_sandbox_hides_the_identities_and_keeps_what_git_runs_commands_from() {
        let root = tempfile::tempdir().unwrap();
        assert!(
            Process::new("git")
                .args(["init", "--quiet", "app"])
                .current_dir(root.path())
                .status()
                .unwrap()
                .success()
        );
        let workdir = root.path().to_owned();
        let checkout = root.path().join("app");
        let prepared = Prepared {
            workdir: workdir.clone(),
            checkout: Some(super::super::Checkout {
                root: checkout.clone(),
                git_dir: checkout.join(".git"),
                base: crate::base_commit::Base {
                    branch: crate::base_branch::BaseBranch::Default {
                        name: "main".to_owned(),
                        unfollowed: None,
                    },
                    commit: coflight_contract::CommitSha::parse(&"0".repeat(40))
                        .expect("a full hash"),
                    contract: Some(
                        coflight_contract::RepoContract::parse(
                            "version = 0\n[[writable]]\npath = \"~/.cache/tool\"\n",
                        )
                        .unwrap(),
                    ),
                },
            }),
        };
        let given = overrides(&prepared).unwrap();
        let config: BTreeMap<String, Toml> = given
            .chunks(2)
            .map(|pair| {
                assert_eq!(pair[0], "-c");
                let (key, value) = pair[1].split_once('=').unwrap();
                let parsed: toml::Table = format!("value = {value}").parse().unwrap();
                (key.to_owned(), parsed["value"].clone())
            })
            .collect();
        assert_eq!(config["approval_policy"].as_str(), Some("on-request"));
        assert_eq!(config["approvals_reviewer"].as_str(), Some("auto_review"));
        assert_eq!(config["default_permissions"].as_str(), Some(PROFILE));
        let filesystem = config[&format!("permissions.{PROFILE}.filesystem")]
            .as_table()
            .unwrap();
        let access = |path: &str| filesystem.get(path).and_then(Toml::as_str);
        let start = checkout.to_str().unwrap();
        assert_eq!(access(workdir.to_str().unwrap()), Some("write"));
        assert_eq!(access("~/.cache/tool"), Some("write"));
        assert_eq!(access(&format!("{start}/.git")), Some("write"));
        assert_eq!(access(&format!("{start}/.git/config")), Some("read"));
        assert_eq!(access(&format!("{start}/.git/hooks")), Some("read"));
        assert_eq!(
            access(&format!("{start}/.claude/settings.json")),
            Some("read")
        );
        assert_eq!(access(&format!("{start}/.codex")), Some("read"));
        assert_eq!(access("~/.ssh"), Some("none"));
        assert_eq!(access("~/.multica"), Some("none"));
        assert_eq!(access("~/.codex/auth.json"), Some("none"));
        assert!(
            config["shell_environment_policy.exclude"]
                .as_array()
                .unwrap()
                .contains(&Toml::from("AWS_SECRET_ACCESS_KEY"))
        );
        assert_eq!(
            config["project_root_markers"],
            Toml::Array(vec![Toml::from(ROOT_MARKER)])
        );
    }
}
