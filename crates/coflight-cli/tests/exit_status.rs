//! The exit statuses repository tooling relies on beside the reports, as the `coflight` binary
//! gives them.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Runs `coflight` in `dir` with a `multica` that is not there, so no call reaches a real one.
fn coflight(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_coflight"))
        .args(args)
        .current_dir(dir)
        .env("MULTICA_CLI_PATH", dir.join("no-multica"))
        .output()
        .unwrap()
}

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

#[test]
fn a_failed_report_ends_with_1_and_an_argument_it_cannot_read_with_2() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "--quiet", "--initial-branch=main"]);
    git(
        dir.path(),
        &[
            "-c",
            "user.name=Someone",
            "-c",
            "user.email=someone@example.com",
            "commit",
            "--quiet",
            "--allow-empty",
            "--message",
            "start",
        ],
    );

    // A clone with no `origin` names no repository, so both fail once they have a worktree to try.
    for (args, failed) in [
        (&["publish", "--format", "json"][..], "/worktrees/0/outcome"),
        (&["work", "review", "--format", "json"][..], "/outcome"),
    ] {
        let output = coflight(dir.path(), args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            (report["version"].as_i64(), report.pointer(failed)),
            (Some(1), Some(&serde_json::json!("failed"))),
            "{args:?}: {report}"
        );
    }

    let output = coflight(dir.path(), &["work", "review", "--round", "0"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
}

/// A `multica` that knows the statuses `todo` and `done` and lists no issue.
const MULTICA_WITHOUT_ISSUES: &str = r#"#!/bin/sh
case "$1 $2" in
  "issue-status list") printf '%s' '[{"key": "todo", "category": "todo"}, {"key": "done", "category": "done"}]' ;;
  "issue list") printf '%s' '{"issues": [], "has_more": false}' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

#[test]
fn a_publish_on_a_branch_no_issue_records_says_so_on_stdout_and_ends_with_0_and_a_failure_with_1() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let checkout = dir.path().join("checkout");
    std::fs::create_dir(&checkout).unwrap();
    git(
        &checkout,
        &["init", "--quiet", "--initial-branch=feature/x"],
    );
    git(
        &checkout,
        &["remote", "add", "origin", "https://example.com/app.git"],
    );
    let multica = dir.path().join("multica");
    std::fs::write(&multica, MULTICA_WITHOUT_ISSUES).unwrap();
    std::fs::set_permissions(&multica, std::fs::Permissions::from_mode(0o755)).unwrap();
    let publish = |multica: &Path| {
        Command::new(env!("CARGO_BIN_EXE_coflight"))
            .arg("publish")
            .current_dir(&checkout)
            .env("MULTICA_CLI_PATH", multica)
            .output()
            .unwrap()
    };

    // A git hook runs `coflight publish >/dev/null` on every branch, so this line is hidden there.
    let unrecorded = publish(&multica);
    assert_eq!(
        (
            unrecorded.status.code(),
            String::from_utf8(unrecorded.stdout).unwrap(),
            String::from_utf8(unrecorded.stderr).unwrap()
        ),
        (
            Some(0),
            "Nothing to publish: no issue records the branch `feature/x` in this repository. Publish with --issue <key> to record it for one.\n".to_owned(),
            String::new()
        )
    );

    let failed = publish(&dir.path().join("no-multica"));
    assert_eq!(
        (failed.status.code(), failed.stdout.as_slice()),
        (Some(1), &b""[..]),
        "{failed:?}"
    );
    assert!(
        String::from_utf8(failed.stderr)
            .unwrap()
            .starts_with("Error: "),
    );
}

#[test]
fn a_publish_from_a_git_hook_ends_with_0_prints_nothing_on_stdout_and_says_only_what_failed() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let checkout = dir.path().join("checkout");
    std::fs::create_dir(&checkout).unwrap();
    git(
        &checkout,
        &["init", "--quiet", "--initial-branch=feature/x"],
    );
    git(
        &checkout,
        &["remote", "add", "origin", "https://example.com/app.git"],
    );
    let multica = dir.path().join("multica");
    std::fs::write(&multica, MULTICA_WITHOUT_ISSUES).unwrap();
    std::fs::set_permissions(&multica, std::fs::Permissions::from_mode(0o755)).unwrap();
    let hook = |multica: &Path, more: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_coflight"))
            .args(["publish", "--hook"])
            .args(more)
            .current_dir(&checkout)
            .env("MULTICA_CLI_PATH", multica)
            .output()
            .unwrap()
    };
    let said = |output: Output| {
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };

    // A branch no issue records is no failure, so nothing is said.
    assert_eq!(
        said(hook(&multica, &[])),
        (Some(0), String::new(), String::new())
    );

    let (status, stdout, stderr) = said(hook(&dir.path().join("no-multica"), &[]));
    assert_eq!((status, stdout.as_str()), (Some(0), ""), "{stderr}");
    assert!(
        stderr.starts_with("coflight publish --hook: ")
            && stderr.contains("no-multica")
            && stderr.lines().count() == 1,
        "{stderr}"
    );

    // A detached HEAD, as each commit a rebase replays is on, asks Multica nothing.
    git(
        &checkout,
        &[
            "-c",
            "user.name=Someone",
            "-c",
            "user.email=someone@example.com",
            "commit",
            "--quiet",
            "--allow-empty",
            "--message",
            "start",
        ],
    );
    git(&checkout, &["switch", "--quiet", "--detach"]);
    assert_eq!(
        said(hook(&dir.path().join("no-multica"), &[])),
        (Some(0), String::new(), String::new())
    );

    for refused in [
        &["--all"][..],
        &["--clear"],
        &["--planned", "api:orders"],
        &["--issue", "APP-12"],
        &["--format", "json"],
    ] {
        assert_eq!(
            hook(&multica, refused).status.code(),
            Some(2),
            "{refused:?}"
        );
    }
}

/// Runs `coflight validate` with `args` in `dir`, with `document` on its standard input.
fn validate(dir: &Path, args: &[&str], document: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_coflight"))
        .arg("validate")
        .args(args)
        .current_dir(dir)
        .env("MULTICA_CLI_PATH", dir.join("no-multica"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(document.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn validate_ends_with_0_and_says_nothing_for_what_coflight_takes_and_with_1_and_every_problem_otherwise()
 {
    let dir = tempfile::tempdir().unwrap();
    let branches = "coflight-branches.v1.schema.json";

    let taken = validate(dir.path(), &[branches], r#"{"version": 1, "branches": []}"#);
    assert_eq!(
        (
            taken.status.code(),
            taken.stdout.is_empty(),
            taken.stderr.is_empty()
        ),
        (Some(0), true, true),
        "{taken:?}"
    );

    let refused = validate(dir.path(), &[branches], REFUSED_BRANCHES);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(
        String::from_utf8(refused.stderr)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        [
            "Error: standard input is not `coflight-branches.v1.schema.json` as Coflight reads it:",
            "`a` is answered more than once",
            "`b` has the round 0; rounds count from 1",
        ]
    );

    let unjudged = validate(dir.path(), &["coflight-work.v1.schema.json"], "{}");
    assert_eq!(unjudged.status.code(), Some(1), "{unjudged:?}");
    assert!(
        String::from_utf8(unjudged.stderr)
            .unwrap()
            .contains("`coflight-work.v1.schema.json` is not a format `coflight validate` judges"),
    );
}

const REFUSED_BRANCHES: &str = r#"{"version": 1, "branches": [{"state": "unknown", "branch": "a"}, {"state": "unknown", "branch": "a"}, {"state": "review", "branch": "b", "round": 0}]}"#;

#[test]
fn validate_as_json_reports_each_rule_broken_by_its_code_and_place_and_ends_as_the_text_does() {
    let dir = tempfile::tempdir().unwrap();
    let json = |dir: &Path, format: &str, document: &str| {
        let output = validate(dir, &[format, "--format", "json"], document);
        let report = (!output.stdout.is_empty())
            .then(|| serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap());
        (output.status.code(), report)
    };
    let branches = "coflight-branches.v1.schema.json";

    assert_eq!(
        json(dir.path(), branches, r#"{"version": 1, "branches": []}"#),
        (
            Some(0),
            Some(serde_json::json!({"version": 1, "outcome": "taken"}))
        )
    );
    assert_eq!(
        json(dir.path(), branches, REFUSED_BRANCHES),
        (
            Some(1),
            Some(
                serde_json::json!({"version": 1, "outcome": "refused", "problems": [
                    {"rule": "repeated", "entries": [{"index": 0, "key": "a"}, {"index": 1, "key": "a"}],
                     "pointers": ["/branches/0/branch", "/branches/1/branch"], "message": "`a` is answered more than once"},
                    {"rule": "below_minimum", "entries": [{"index": 2, "key": "b"}],
                     "pointers": ["/branches/2/round"], "message": "`b` has the round 0; rounds count from 1"}
                ]})
            )
        )
    );
    // The report details a refusal, so standard error only says there was one.
    let refused = validate(
        dir.path(),
        &[branches, "--format", "json"],
        REFUSED_BRANCHES,
    );
    assert_eq!(
        String::from_utf8(refused.stderr).unwrap(),
        "Error: standard input is not `coflight-branches.v1.schema.json` as Coflight reads it; the report names every rule it breaks\n"
    );
    assert_eq!(
        json(dir.path(), "coflight-work.v1.schema.json", "{}"),
        (Some(1), None)
    );

    // Planned scopes are judged by the working tree's prefixes; a contract there that cannot be
    // read leaves the document unjudged rather than taken.
    git(dir.path(), &["init", "--quiet"]);
    let contract = dir.path().join("coflight.toml");
    std::fs::write(
        &contract,
        "version = 0\n[scopes]\nrun = \"true\"\nprefixes = [\"unit:\"]\n",
    )
    .unwrap();
    let roadmap = "coflight-roadmap-items.v1.schema.json";
    let items = r#"{"version": 1, "items": [{"state": "planned", "key": "sign-in", "title": "Sign-in", "source": "https://example.com/roadmap.md#sign-in", "scopes": ["unit:auth", "api:auth", "api:session"]}]}"#;
    let (status, report) = json(dir.path(), roadmap, items);
    let report = report.unwrap();
    assert_eq!(
        (
            status,
            &report["problems"][0]["rule"],
            &report["problems"][0]["pointers"]
        ),
        (
            Some(1),
            &serde_json::json!("outside_prefixes"),
            &serde_json::json!(["/items/0/scopes/1", "/items/0/scopes/2"])
        )
    );
    std::fs::write(&contract, "version = 9\n").unwrap();
    let (status, report) = json(dir.path(), roadmap, items);
    assert_eq!(
        (status, &report.unwrap()["outcome"]),
        (Some(1), &serde_json::json!("failed"))
    );
}

/// Runs `coflight new-comments --hook` in `dir`, outside a run, with `input` on stdin and a
/// `multica` that is not there.
fn hook(dir: &Path, input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_coflight"))
        .args(["new-comments", "--hook"])
        .current_dir(dir)
        .env("MULTICA_CLI_PATH", dir.join("no-multica"))
        .env_remove("MULTICA_TASK_ID")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn the_hook_ends_with_0_and_answers_nothing_but_a_line_on_stderr_saying_why() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = dir.path().join("elsewhere");
    let checkout = dir.path().join("checkout");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::create_dir(&checkout).unwrap();
    git(
        &checkout,
        &["init", "--quiet", "--initial-branch=coflight/APP-12"],
    );
    git(
        &checkout,
        &["remote", "add", "origin", "https://example.com/app.git"],
    );
    let event = |cwd: &Path| {
        serde_json::json!({"session_id": "session-1", "hook_event_name": "SessionStart", "cwd": cwd})
            .to_string()
    };

    for (input, why) in [
        (event(&elsewhere), "git"),
        (event(&checkout), "no-multica"),
        ("{".to_owned(), "is not an agent CLI's hook event"),
    ] {
        let output = hook(dir.path(), &input);
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            (output.status.code(), output.stdout.as_slice()),
            (Some(0), &b""[..]),
            "{input}: {stderr}"
        );
        assert!(
            stderr.starts_with("coflight new-comments --hook: ")
                && stderr.contains(why)
                && stderr.lines().count() == 1,
            "{input}: {stderr}"
        );
    }
}
