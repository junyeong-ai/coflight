//! What a maintainer meets when `coflight.toml` is right, and when it is wrong.

use coflight_contract::{
    BranchLinking, ContractError, Language, Pointer, Problem, RepoContract, Rule,
};

const FULL: &str = r#"
version = 0
branch_linking = "tooling"

[[setup]]
run = "pnpm install --frozen-lockfile"
timeout = "20m"

[[setup]]
run = "cargo fetch"

[[writable]]
path = "~/Library/pnpm/store/"

[[writable]]
path = "/opt/cache"

[scopes]
run = "scripts/scopes"
timeout = "30s"
prefixes = ["api:", "unit:payments/"]

[roadmap]
run = "scripts/roadmap"
timeout = "20m"

[branches]
run = "scripts/branches"
"#;

#[test]
fn a_contract_reads_with_its_defaults() {
    let contract = RepoContract::parse(FULL).unwrap();
    let setup: Vec<(&str, u64)> = contract
        .setup
        .iter()
        .map(|command| {
            (
                command.run.as_ref(),
                command.timeout.duration().as_secs().unsigned_abs(),
            )
        })
        .collect();
    assert_eq!(
        setup,
        [
            ("pnpm install --frozen-lockfile", 1200),
            ("cargo fetch", 600)
        ]
    );
    let writable: Vec<&str> = contract
        .writable
        .iter()
        .map(|writable| writable.path.as_ref())
        .collect();
    assert_eq!(writable, ["~/Library/pnpm/store", "/opt/cache"]);
    let scopes = contract.scopes.unwrap();
    assert_eq!(
        (
            scopes.run.as_ref(),
            scopes.timeout.duration().as_secs().unsigned_abs()
        ),
        ("scripts/scopes", 30)
    );
    let accepted: Vec<bool> = [
        "api:orders",
        "unit:payments/refunds",
        "unit:billing/x",
        "orders",
    ]
    .into_iter()
    .map(|scope| scopes.accepts(scope))
    .collect();
    assert_eq!(accepted, [true, true, false, false]);
    let roadmap = contract.roadmap.unwrap();
    assert_eq!(
        (
            roadmap.run.as_ref(),
            roadmap.timeout.duration().as_secs().unsigned_abs()
        ),
        ("scripts/roadmap", 1200)
    );
    let branches = contract.branches.unwrap();
    assert_eq!(
        (
            branches.run.as_ref(),
            branches.timeout.duration().as_secs().unsigned_abs()
        ),
        ("scripts/branches", 600)
    );

    assert_eq!(contract.branch_linking, BranchLinking::Tooling);

    let bare = RepoContract::parse("version = 0").unwrap();
    assert!(bare.setup.is_empty() && bare.writable.is_empty());
    assert_eq!(bare.branch_linking, BranchLinking::Session);
    assert_eq!(bare.language, Language::English);
    assert_eq!(
        (bare.scopes, bare.roadmap, bare.branches),
        (None, None, None)
    );
    let open = RepoContract::parse("version = 0\n[scopes]\nrun = \"scripts/scopes\"\n").unwrap();
    assert!(open.scopes.unwrap().accepts("anything:at-all"));
}

#[test]
fn the_contract_names_a_language_by_its_tag() {
    for language in Language::ALL {
        let text = format!("version = 0\nlanguage = \"{}\"\n", language.tag());
        assert_eq!(RepoContract::parse(&text).unwrap().language, language);
        assert_eq!(Language::tagged(language.tag()), Some(language));
    }
    assert!(matches!(
        RepoContract::parse("version = 0\nlanguage = \"korean\"\n"),
        Err(ContractError::Shape { .. })
    ));
}

#[test]
fn the_version_is_judged_before_the_keys_a_newer_one_may_add() {
    assert!(matches!(
        RepoContract::parse("version = 1\n[review]\nquorum = 2\n"),
        Err(ContractError::UnsupportedVersion { found: 1, reads: 0 })
    ));
    for text in ["[scopes]\nrun = \"make\"\n", "version = \"0\""] {
        assert!(
            matches!(
                RepoContract::parse(text),
                Err(ContractError::MissingVersion { reads: 0 })
            ),
            "{text}"
        );
    }
}

#[test]
fn a_bad_value_is_refused_where_it_is() {
    for (text, expected, at) in [
        (
            FULL.replace("scripts/branches", " "),
            "`run` is blank",
            "/branches/run",
        ),
        (
            FULL.replace("cargo fetch", ""),
            "`run` is blank",
            "/setup/1/run",
        ),
        (
            FULL.replace("20m", "20"),
            "is not a duration with units",
            "/roadmap/timeout",
        ),
        (
            FULL.replace("20m", "0s"),
            "is not positive",
            "/roadmap/timeout",
        ),
        (
            format!("{FULL}retries = 2\n"),
            "unknown field `retries`",
            "/branches/retries",
        ),
        (writable("cache"), "it is relative", "/writable/0/path"),
        (
            writable("~"),
            "the whole home directory",
            "/writable/0/path",
        ),
        (
            writable("~/"),
            "the whole home directory",
            "/writable/0/path",
        ),
        (writable("/"), "the whole file system", "/writable/0/path"),
        (
            writable("~/.cache/*"),
            "it is a pattern",
            "/writable/0/path",
        ),
        (
            writable("~/.cache/../.ssh"),
            "`..` component",
            "/writable/0/path",
        ),
        (
            writable("~/.cache//pnpm"),
            "empty, `.` or `..` component",
            "/writable/0/path",
        ),
        (writable("~\\.cache"), "it is relative", "/writable/0/path"),
        (writable("~/.cache\\pnpm"), "holds `\\`", "/writable/0/path"),
    ] {
        let error = RepoContract::parse(&text).unwrap_err();
        let message = error.to_string();
        assert!(message.contains(expected), "{expected}: {message}");
        assert!(message.contains("line"), "no location in: {message}");
        let problems = error.problems();
        assert_eq!(
            (
                problems[0].rule,
                problems[0].pointers.iter().map(Pointer::as_str).collect()
            ),
            (Rule::Shape, vec![at]),
            "{message}"
        );
    }
    let syntax = RepoContract::parse("version = 0\n[scopes\n").unwrap_err();
    assert!(matches!(syntax, ContractError::Syntax(_)), "{syntax}");
    assert_eq!(syntax.problems()[0].pointers, Vec::<Pointer>::new());
}

#[test]
fn scope_prefixes_that_could_accept_nothing_or_no_scope_are_refused() {
    let scopes = |prefixes: &str| {
        RepoContract::parse(&format!(
            "version = 0\n[scopes]\nrun = \"scripts/scopes\"\nprefixes = {prefixes}\n"
        ))
    };
    let Err(ContractError::Invalid(problems)) = scopes("[]") else {
        panic!("an empty list of prefixes was accepted");
    };
    assert_eq!(
        messages(&problems),
        [
            "`scopes.prefixes` lists no prefix, so no scope could be published; list the prefixes scopes may have, or leave it out to accept any"
        ]
    );
    let Err(ContractError::Invalid(problems)) = scopes(r#"["api:", "api:"]"#) else {
        panic!("a repeated prefix was accepted");
    };
    assert_eq!(
        messages(&problems),
        ["`scopes.prefixes` lists `api:` more than once"]
    );
    for (prefixes, said) in [
        (
            r#"["unit: payments"]"#,
            "scope prefix `unit: payments` holds whitespace",
        ),
        (r#"[""]"#, "a scope prefix is empty"),
    ] {
        let Err(error @ ContractError::Shape { .. }) = scopes(prefixes) else {
            panic!("{prefixes} was accepted");
        };
        assert!(error.to_string().contains(said), "{error}");
    }
}

#[test]
fn a_writable_path_listed_twice_is_refused_once_its_trailing_slash_is_dropped() {
    let text = format!(
        "{}{}",
        writable("~/.cargo/registry/"),
        "[[writable]]\npath = \"~/.cargo/registry\"\n[[writable]]\npath = \"/tmp/a\"\n[[writable]]\npath = \"/tmp/a\"\n"
    );
    let Err(ContractError::Invalid(problems)) = RepoContract::parse(&text) else {
        panic!("duplicates were accepted");
    };
    assert_eq!(
        problems
            .iter()
            .map(|problem| (
                problem.message.as_str(),
                problem.pointers.iter().map(Pointer::as_str).collect()
            ))
            .collect::<Vec<_>>(),
        [
            (
                "`writable` lists `~/.cargo/registry` more than once",
                vec!["/writable/0/path", "/writable/1/path"]
            ),
            (
                "`writable` lists `/tmp/a` more than once",
                vec!["/writable/2/path", "/writable/3/path"]
            ),
        ]
    );
}

fn messages(problems: &[Problem]) -> Vec<&str> {
    problems
        .iter()
        .map(|problem| problem.message.as_str())
        .collect()
}

#[test]
fn the_schema_pins_the_version_and_refuses_unknown_keys() {
    let schema = serde_json::to_value(RepoContract::schema()).unwrap();
    assert_eq!(schema["title"], "coflight.toml");
    assert_eq!(schema["properties"]["version"]["const"], 0);
    assert_eq!(schema["additionalProperties"], false);
}

fn writable(path: &str) -> String {
    format!("version = 0\n[[writable]]\npath = {}\n", toml_string(path))
}

fn toml_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\"))
}
