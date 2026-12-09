use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use prlint::github::{
    Accept, EventTarget, FetchError, GitHub, PullRequest, Ref, Response, Transport, TransportError,
    UreqTransport, event_target,
};
use serde_json::{Value, json};

const API: &str = "https://api.github.com/";
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
const GHVFS: &str = "shikanime-x/ghvfs";
const GHVFS_TEMPLATE: &str =
    "GET_repos__shikanime-x__ghvfs__contents__.github__pull_request_template.md.raw";
const ORG_TEMPLATE: &str =
    "GET_repos__shikanime-x__.github__contents__.github__PULL_REQUEST_TEMPLATE.md.raw";

#[derive(Debug, Default)]
struct Log {
    urls: Vec<String>,
    raw: Vec<String>,
    bodies: Vec<Value>,
}

#[derive(Debug)]
struct Fixture {
    api: String,
    responses: BTreeMap<String, Response>,
    overrides: Vec<(String, Response)>,
    failures: Vec<(String, String)>,
    hits: RefCell<BTreeMap<String, usize>>,
    log: RefCell<Log>,
}

impl Fixture {
    fn recorded(dir: &str) -> Self {
        let responses = fs::read_dir(Path::new(FIXTURES).join(dir))
            .expect("the fixture directory should exist")
            .map(|entry| {
                let file = entry.expect("a fixture entry").path();
                let name = file.file_name().expect("a file name").to_string_lossy();
                let body = fs::read_to_string(&file).expect("a fixture should be readable");
                let (key, status) = name.strip_suffix(".raw").map_or_else(
                    || {
                        let stem = name.strip_suffix(".json").expect("a fixture file");
                        match stem.rsplit_once('.') {
                            Some((key, code)) if code.len() == 3 => {
                                (key.to_string(), code.parse().expect("a status code"))
                            }
                            _ => (stem.to_string(), 200),
                        }
                    },
                    |key| (key.to_string(), 200),
                );
                (key, Response { status, body })
            })
            .collect();
        Self {
            api: API.to_string(),
            responses,
            overrides: Vec::new(),
            failures: Vec::new(),
            hits: RefCell::new(BTreeMap::new()),
            log: RefCell::new(Log::default()),
        }
    }

    fn at(mut self, api: &str) -> Self {
        self.api = api.to_string();
        self
    }

    fn failing(mut self, suffix: &str, message: &str) -> Self {
        self.failures
            .push((suffix.to_string(), message.to_string()));
        self
    }

    fn responding(mut self, suffix: &str, status: u16, body: String) -> Self {
        self.overrides
            .push((suffix.to_string(), Response { status, body }));
        self
    }

    fn respond(
        &self,
        method: &str,
        url: &str,
        accept: Option<Accept>,
    ) -> Result<Response, TransportError> {
        let target = url
            .strip_prefix(&self.api)
            .unwrap_or_else(|| panic!("unexpected API origin: {url}"));
        let path = target.split(['?', '&']).next().unwrap_or(target);
        let key = format!(
            "{method}_{}",
            target.replace('/', "__").replace(['?', '&'], "_")
        );
        let mut log = self.log.borrow_mut();
        log.urls.push(url.to_string());
        if accept == Some(Accept::Raw) {
            log.raw.push(path.to_string());
        }
        if accept.is_none() {
            log.bodies.push(Value::Null);
        }
        if let Some((_, message)) = self
            .failures
            .iter()
            .find(|(suffix, _)| path.ends_with(suffix.as_str()))
        {
            return Err(TransportError(message.clone()));
        }
        if let Some((_, response)) = self
            .overrides
            .iter()
            .find(|(suffix, _)| path.ends_with(suffix.as_str()))
        {
            return Ok(response.clone());
        }
        let (key, response) = self
            .responses
            .get_key_value(&key)
            .unwrap_or_else(|| panic!("no fixture recorded for {method} {path}"));
        *self.hits.borrow_mut().entry(key.clone()).or_default() += 1;
        Ok(response.clone())
    }

    fn urls(&self) -> Vec<String> {
        self.log.borrow().urls.clone()
    }

    fn paths(&self) -> Vec<String> {
        self.log
            .borrow()
            .urls
            .iter()
            .map(|url| {
                url.strip_prefix(&self.api)
                    .expect("the API prefix")
                    .to_string()
            })
            .collect()
    }

    fn raw(&self) -> Vec<String> {
        self.log.borrow().raw.clone()
    }

    fn graphql_bodies(&self) -> Vec<Value> {
        self.log
            .borrow()
            .bodies
            .iter()
            .filter(|body| !body.is_null())
            .cloned()
            .collect()
    }

    fn unused(&self) -> Vec<String> {
        self.responses
            .keys()
            .filter(|key| !self.hits.borrow().contains_key(*key))
            .cloned()
            .collect()
    }
}

impl Transport for Fixture {
    fn get(&self, url: &str, accept: Accept) -> Result<Response, TransportError> {
        self.respond("GET", url, Some(accept))
    }

    fn post_json(&self, url: &str, body: &str) -> Result<Response, TransportError> {
        let response = self.respond("POST", url, None)?;
        self.log
            .borrow_mut()
            .bodies
            .push(serde_json::from_str(body).expect("the GraphQL body should be JSON"));
        Ok(response)
    }
}

impl Transport for &Fixture {
    fn get(&self, url: &str, accept: Accept) -> Result<Response, TransportError> {
        (*self).get(url, accept)
    }

    fn post_json(&self, url: &str, body: &str) -> Result<Response, TransportError> {
        (*self).post_json(url, body)
    }
}

fn recorded(dir: &str) -> Fixture {
    Fixture::recorded(dir)
}

fn fetch(fixture: &Fixture, repo: &str, number: u64) -> Result<PullRequest, FetchError> {
    let api = fixture.api.clone();
    GitHub::new(&api, fixture).and_then(|github| github.pull_request(repo, number))
}

fn file(dir: &str, name: &str) -> String {
    fs::read_to_string(Path::new(FIXTURES).join(dir).join(name))
        .expect("a fixture should be readable")
}

fn json_file(dir: &str, name: &str) -> Value {
    serde_json::from_str(&file(dir, name)).expect("a fixture should be JSON")
}

fn sha(dir: &str, name: &str, side: &str) -> String {
    json_file(dir, name)[side]["sha"]
        .as_str()
        .expect("a recorded sha")
        .to_string()
}

#[test]
fn model_carries_every_pull_request_field() {
    let fixture = recorded("ghvfs-24");
    let pull = "GET_repos__shikanime-x__ghvfs__pulls__24.json";

    let pr = fetch(&fixture, GHVFS, 24).expect("the pull request should load");

    assert_eq!(pr.repo, GHVFS);
    assert_eq!(pr.number, 24);
    assert_eq!(
        pr.title,
        "Remove the duplicated issue template chooser config"
    );
    assert_eq!(
        pr.body,
        json_file("ghvfs-24", pull)["body"].as_str().unwrap()
    );
    assert_eq!(pr.labels, Vec::<String>::new());
    assert!(!pr.draft);
    assert_eq!(
        pr.base,
        Ref {
            name: "main".to_string(),
            sha: sha("ghvfs-24", pull, "base"),
        }
    );
    assert_eq!(
        pr.head,
        Ref {
            name: "chore/remove-issue-template-config".to_string(),
            sha: sha("ghvfs-24", pull, "head"),
        }
    );
    assert_eq!(pr.head.sha, "afeb39d3f6a6e98a1571d38d81da694735214fb2");
    assert_eq!((pr.additions, pr.deletions, pr.changed_files), (0, 5, 1));
    assert_eq!(
        pr.commit_subjects,
        ["Remove the duplicated issue template chooser config"]
    );
    assert!(pr.closing_issues.is_empty());
    assert_eq!(pr.template, file("ghvfs-24", GHVFS_TEMPLATE));
    assert_eq!(
        pr.org_template.as_deref(),
        Some(file("ghvfs-24", ORG_TEMPLATE).as_str())
    );
    assert_ne!(pr.template, pr.org_template.unwrap());
}

#[test]
fn model_serializes_every_field() {
    let pr = fetch(&recorded("ghvfs-24"), GHVFS, 24).expect("the pull request should load");

    let json = serde_json::to_string(&pr).expect("the model should serialize");

    assert!(
        json.starts_with(
            r#"{"repo":"shikanime-x/ghvfs","number":24,"title":"Remove the duplicated"#
        )
    );
    assert!(json.contains(
        r#""commit_subjects":["Remove the duplicated issue template chooser config"],"closing_issues":[],"template":""#
    ));
    let value: Value = serde_json::from_str(&json).expect("the model should parse back");
    assert_eq!(value["template"], json!(file("ghvfs-24", GHVFS_TEMPLATE)));
    assert_eq!(
        value["head"]["name"],
        json!("chore/remove-issue-template-config")
    );
}

#[test]
fn repo_template_wins_over_the_org_default() {
    let fixture = recorded("ghvfs-24");

    let pr = fetch(&fixture, GHVFS, 24).expect("the pull request should load");

    assert_eq!(pr.template, file("ghvfs-24", GHVFS_TEMPLATE));
    assert!(pr.template.contains("## References"));
    assert!(!pr.template.contains("## Verification"));
    assert_eq!(
        fixture.paths(),
        [
            "repos/shikanime-x/ghvfs/pulls/24",
            "repos/shikanime-x/ghvfs/pulls/24/commits?per_page=100&page=1",
            "graphql",
            "repos/shikanime-x/ghvfs/contents/.github",
            "repos/shikanime-x/ghvfs/contents/.github/pull_request_template.md",
            "repos/shikanime-x/.github/contents/.github",
            "repos/shikanime-x/.github/contents/.github/PULL_REQUEST_TEMPLATE.md",
        ]
    );
    assert_eq!(
        fixture.raw(),
        [
            "repos/shikanime-x/ghvfs/contents/.github/pull_request_template.md",
            "repos/shikanime-x/.github/contents/.github/PULL_REQUEST_TEMPLATE.md",
        ]
    );
    let bodies = fixture.graphql_bodies();
    assert_eq!(bodies.len(), 1);
    assert_eq!(
        bodies[0]["variables"],
        json!({ "owner": "shikanime-x", "name": "ghvfs", "number": 24 })
    );
    assert!(
        bodies[0]["query"]
            .as_str()
            .unwrap()
            .contains("closingIssuesReferences(first: 100)")
    );
    assert!(fixture.unused().is_empty());
}

#[test]
fn labels_commit_subjects_and_closing_issues_come_from_the_api() {
    let fixture = recorded("rust-148716");

    let pr = fetch(&fixture, "rust-lang/rust", 148716).expect("the pull request should load");

    assert_eq!(
        pr.labels,
        [
            "A-attributes",
            "T-compiler",
            "S-waiting-on-bors",
            "A-const-generics",
            "F-gca_min_const_items",
        ]
    );
    assert_eq!(
        pr.commit_subjects,
        [
            "Fix `#[type_const]` attribute placement validation",
            "Perform WF-checking on type_const RHS's",
            "Check type_const type is ConstParamTy_ and that RHS matches it",
            "Check that impls of `#[type_const]` consts also have the attr",
        ]
    );
    assert_eq!(pr.closing_issues, [140729, 140860]);
    assert_eq!(
        (pr.additions, pr.deletions, pr.changed_files),
        (536, 170, 34)
    );
    assert_eq!(
        (pr.base.name.as_str(), pr.head.name.as_str()),
        ("master", "finish-type_const")
    );
    assert!(pr.org_template.is_none());
    assert_eq!(
        pr.template,
        file(
            "rust-148716",
            "GET_repos__rust-lang__rust__contents__.github__pull_request_template.md.raw"
        )
    );
    assert!(fixture.unused().is_empty());
}

#[test]
fn draft_pull_request_keeps_its_draft_flag() {
    let fixture = recorded("machines-1936");

    let pr =
        fetch(&fixture, "shikanime-labs/machines", 1936).expect("the pull request should load");

    assert!(pr.draft);
    assert_eq!(pr.labels, ["bug", "risk:low"]);
    assert_eq!(pr.org_template.as_deref(), Some(pr.template.as_str()));
    assert!(pr.template.contains("## Verification"));
    assert!(fixture.unused().is_empty());
}

#[test]
fn org_default_is_the_fallback_template() {
    let fixture = recorded("rental-hunt-3");

    let pr = fetch(&fixture, "shikanime-x/rental-hunt", 3).expect("the pull request should load");

    assert_eq!(pr.template, file("rental-hunt-3", ORG_TEMPLATE));
    assert_eq!(pr.org_template.as_deref(), Some(pr.template.as_str()));
    assert_eq!(
        fixture.paths(),
        [
            "repos/shikanime-x/rental-hunt/pulls/3",
            "repos/shikanime-x/rental-hunt/pulls/3/commits?per_page=100&page=1",
            "graphql",
            "repos/shikanime-x/rental-hunt/contents/.github",
            "repos/shikanime-x/rental-hunt/contents",
            "repos/shikanime-x/rental-hunt/contents/docs",
            "repos/shikanime-x/.github/contents/.github",
            "repos/shikanime-x/.github/contents/.github/PULL_REQUEST_TEMPLATE.md",
        ]
    );
    assert!(fixture.unused().is_empty());
}

#[test]
fn template_is_found_in_the_docs_location() {
    let fixture = recorded("vscode-cmake-tools-5159");

    let pr = fetch(&fixture, "microsoft/vscode-cmake-tools", 5159)
        .expect("the pull request should load");

    assert!(
        pr.template
            .starts_with("<!-- Thanks for your contribution!")
    );
    assert!(pr.org_template.is_none());
    assert_eq!(
        fixture.paths()[3..],
        [
            "repos/microsoft/vscode-cmake-tools/contents/.github",
            "repos/microsoft/vscode-cmake-tools/contents",
            "repos/microsoft/vscode-cmake-tools/contents/docs",
            "repos/microsoft/vscode-cmake-tools/contents/docs/pull_request_template.md",
            "repos/microsoft/.github/contents/.github",
            "repos/microsoft/.github/contents",
            "repos/microsoft/.github/contents/docs",
        ]
    );
    assert!(fixture.unused().is_empty());
}

#[test]
fn root_template_is_matched_case_insensitively() {
    let fixture = recorded("openbadges-1");

    let pr = fetch(&fixture, "totara/openbadges", 1).expect("the pull request should load");

    assert!(
        pr.template
            .starts_with("*** PLEASE DO NOT OPEN PULL REQUESTS VIA GITHUB ***")
    );
    assert!(pr.org_template.is_none());
    assert_eq!(
        fixture.paths()[3..6],
        [
            "repos/totara/openbadges/contents/.github",
            "repos/totara/openbadges/contents",
            "repos/totara/openbadges/contents/PULL_REQUEST_TEMPLATE.txt",
        ]
    );
    assert!(fixture.unused().is_empty());
}

#[test]
fn template_directory_is_not_a_template() {
    let fixture = recorded("dotnet-runtime-138865");

    let error =
        fetch(&fixture, "dotnet/runtime", 138865).expect_err("a directory is not a template");

    assert_eq!(
        error.to_string(),
        "no pull request template in dotnet/runtime or dotnet/.github"
    );
    assert_eq!(
        fixture.paths()[3..],
        [
            "repos/dotnet/runtime/contents/.github",
            "repos/dotnet/runtime/contents",
            "repos/dotnet/runtime/contents/docs",
            "repos/dotnet/.github/contents/.github",
            "repos/dotnet/.github/contents",
            "repos/dotnet/.github/contents/docs",
        ]
    );
    assert!(fixture.raw().is_empty());
    assert!(fixture.unused().is_empty());
}

#[test]
fn commits_are_read_page_by_page() {
    let fixture = recorded("typescript-27205");

    let pr = fetch(&fixture, "microsoft/TypeScript", 27205).expect("the pull request should load");

    assert_eq!(pr.commit_subjects.len(), 138);
    assert_eq!(
        pr.commit_subjects[0],
        "Assert CompilerHost.readDiretory for projectReferences with include"
    );
    assert_eq!(
        pr.commit_subjects[137],
        "Only report expando use-before-def for identical control flow containers (#27199)"
    );
    assert_eq!(
        fixture.paths()[1..3],
        [
            "repos/microsoft/TypeScript/pulls/27205/commits?per_page=100&page=1",
            "repos/microsoft/TypeScript/pulls/27205/commits?per_page=100&page=2",
        ]
    );
    assert!(!fixture.paths().iter().any(|path| path.contains("page=3")));
    assert!(fixture.unused().is_empty());
}

#[test]
fn api_url_keeps_its_path() {
    let fixture = recorded("ghvfs-24").at("https://ghe.example.com/api/v3/");

    let pr = fetch(&fixture, GHVFS, 24).expect("the pull request should load");

    assert_eq!(pr.number, 24);
    assert_eq!(
        fixture.urls()[..2],
        [
            "https://ghe.example.com/api/v3/repos/shikanime-x/ghvfs/pulls/24",
            "https://ghe.example.com/api/v3/repos/shikanime-x/ghvfs/pulls/24/commits?per_page=100&page=1",
        ]
    );
}

#[test]
fn api_url_without_a_host_is_rejected() {
    for (api, message) in [
        ("api.github.com", "relative URL without a base"),
        ("data:text/plain,api", "the URL cannot hold a path"),
    ] {
        let error = GitHub::new(api, recorded("ghvfs-24")).expect_err("an invalid API URL");

        assert_eq!(
            error.to_string(),
            format!("{api} is not a valid API URL: {message}")
        );
    }
}

#[test]
fn repo_must_be_an_owner_and_a_name() {
    for repo in [
        "ghvfs",
        "shikanime-x/ghvfs/extra",
        "",
        "/ghvfs",
        "shikanime-x/",
        "shikanime x/ghvfs",
    ] {
        let fixture = recorded("ghvfs-24");
        let error = fetch(&fixture, repo, 24).expect_err("an invalid repository");

        assert_eq!(
            error.to_string(),
            format!("{repo} is not an OWNER/REPO name")
        );
        assert!(fixture.urls().is_empty(), "no request for {repo}");
    }
}

#[test]
fn http_error_reports_status_and_message() {
    for (number, status, message) in [(99999, 404, "Not Found"), (24, 401, "Bad credentials")] {
        let error = fetch(&recorded("errors"), GHVFS, number).expect_err("an HTTP error");

        assert_eq!(
            error.to_string(),
            format!(
                "https://api.github.com/repos/shikanime-x/ghvfs/pulls/{number}: HTTP {status}: {message}"
            )
        );
        assert!(matches!(
            error,
            FetchError::Http {
                status: found,
                message: found_message,
                ..
            } if found == status && found_message == message
        ));
    }
}

#[test]
fn transport_failure_names_the_request() {
    let fixture = recorded("ghvfs-24").failing("/pulls/24/commits", "tcp connect error");

    let error = fetch(&fixture, GHVFS, 24).expect_err("a transport failure");

    assert_eq!(
        error.to_string(),
        "https://api.github.com/repos/shikanime-x/ghvfs/pulls/24/commits?per_page=100&page=1: tcp connect error"
    );
    assert!(matches!(error, FetchError::Transport { .. }));
}

#[test]
fn a_typed_wrong_response_field_is_reported_with_its_path() {
    let fixture = recorded("ghvfs-24").responding(
        "/pulls/24",
        200,
        r#"{"number": 24, "title": "x", "draft": false, "labels": [], "additions": "many"}"#
            .to_string(),
    );

    let error = fetch(&fixture, GHVFS, 24).expect_err("a decode error");

    assert_eq!(
        error.to_string(),
        r#"https://api.github.com/repos/shikanime-x/ghvfs/pulls/24: $.additions: invalid type: string "many", expected u32"#
    );
    assert!(matches!(error, FetchError::Decode { .. }));
}

#[test]
fn a_response_that_is_not_json_is_reported() {
    let fixture = recorded("ghvfs-24").responding("/pulls/24", 200, "<html>".to_string());

    let error = fetch(&fixture, GHVFS, 24).expect_err("a decode error");

    assert!(
        error.to_string().starts_with(
            "https://api.github.com/repos/shikanime-x/ghvfs/pulls/24: $: expected value"
        )
    );
}

#[test]
fn graphql_errors_are_reported() {
    for (name, message) in [
        (
            "POST_graphql_bad_variables.json",
            "Variable $number of type Int! was provided invalid value",
        ),
        (
            "POST_graphql_missing_pr.json",
            "Could not resolve to a PullRequest with the number of 99999.",
        ),
    ] {
        let fixture = recorded("ghvfs-24").responding("graphql", 200, file("errors", name));
        let error = fetch(&fixture, GHVFS, 24).expect_err("a GraphQL error");

        assert_eq!(
            error.to_string(),
            format!("https://api.github.com/graphql: GraphQL error: {message}")
        );
        assert!(matches!(error, FetchError::Graphql { .. }));
    }
}

#[test]
fn fetch_needs_a_token() {
    unsafe {
        std::env::set_var("GITHUB_TOKEN", "");
        let empty = GitHub::<UreqTransport>::from_env().expect_err("an empty token is refused");
        std::env::remove_var("GITHUB_TOKEN");

        assert_eq!(empty.to_string(), "GITHUB_TOKEN is not set");
        let missing = GitHub::<UreqTransport>::from_env().expect_err("a missing token is refused");

        assert_eq!(missing.to_string(), "GITHUB_TOKEN is not set");
    }
}

const EVENTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/events");

#[test]
fn pull_request_event_names_its_pull_request() {
    let target = event_target(Path::new(EVENTS).join("pull_request.json"))
        .expect("the event should name a pull request");

    assert_eq!(
        target,
        EventTarget {
            repo: GHVFS.to_string(),
            number: 24,
        }
    );
}

#[test]
fn comment_event_on_a_pull_request_names_it() {
    let target = event_target(Path::new(EVENTS).join("issue_comment_on_pr.json"))
        .expect("the event should name a pull request");

    assert_eq!(
        target,
        EventTarget {
            repo: GHVFS.to_string(),
            number: 24,
        }
    );
}

#[test]
fn issue_event_is_not_a_pull_request() {
    let path = Path::new(EVENTS).join("issue.json");
    let error = event_target(&path).expect_err("an issue event is refused");

    assert_eq!(
        error.to_string(),
        format!("{}: the event is not about a pull request", path.display())
    );
}

#[test]
fn missing_event_file_is_reported() {
    let path = Path::new(EVENTS).join("missing.json");
    let error = event_target(&path).expect_err("a missing file is refused");

    assert_eq!(
        error.to_string(),
        format!(
            "cannot read event file {}: No such file or directory (os error 2)",
            path.display()
        )
    );
}

#[test]
fn event_without_a_repository_is_reported_with_its_path() {
    let path = std::env::temp_dir().join(format!("prlint-event-{}.json", std::process::id()));
    fs::write(&path, r#"{"action": "opened", "number": 24}"#).expect("an event file");

    let error = event_target(&path).expect_err("an event without a repository is refused");

    fs::remove_file(&path).expect("the event file is removed");
    assert_eq!(
        error.to_string(),
        format!(
            "{}: $.repository: missing field `repository`",
            path.display()
        )
    );
}
