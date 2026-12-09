use std::path::Path;
use std::process::{Command, Output};

use prlint::config::{Metadata, Policy};
use prlint::github::{PullRequest, Ref};
use prlint::metadata::{self, MetadataError, rule};
use serde_json::Value;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/metadata");
const SHIPPED_POLICY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/prlint.hujson");
const BODY: &str = "\"body\": { \"template\": \"repo\", \"sections\": { \"min-length\": {} } }";
const TITLE: &str = "\"title\": {
      \"max-length\": 72,
      \"pattern\": \"^[A-Z].*[^.]$\",
      \"forbid-prefix\": \"^(feat|fix|chore|docs|refactor|test|ci|build|perf|revert)(\\\\([^)]*\\\\))?!?:\",
      \"matches-commit-subject\": true
    }";
const METADATA: &str = "\"metadata\": {
    \"title\": {
      \"max-length\": 72,
      \"pattern\": \"^[A-Z].*[^.]$\",
      \"forbid-prefix\": \"^(feat|fix|chore|docs|refactor|test|ci|build|perf|revert)(\\\\([^)]*\\\\))?!?:\",
      \"matches-commit-subject\": true
    },
    \"labels\": { \"required\": [\"bug\", \"enhancement\", \"documentation\"], \"forbidden\": [\"wip\", \"hold\"] },
    \"size\": { \"max-files\": 64, \"max-additions\": 1500, \"max-deletions\": 1500 },
    \"issue\": { \"required\": true }
  }";
const FORBID_PREFIX: &str =
    "^(feat|fix|chore|docs|refactor|test|ci|build|perf|revert)(\\([^)]*\\))?!?:";
const LONG_TITLE: &str = "feat: add the metadata rules behind a title that runs far past the seventy two character limit of the policy.";

const RULES: [&str; 10] = [
    "metadata/title/max-length",
    "metadata/title/pattern",
    "metadata/title/forbid-prefix",
    "metadata/title/matches-commit-subject",
    "metadata/labels/required",
    "metadata/labels/forbidden",
    "metadata/size/max-files",
    "metadata/size/max-additions",
    "metadata/size/max-deletions",
    "metadata/issue/required",
];

const DISABLED: &str = "\"metadata\": { \"title\": { \"max-length\": 72, \"pattern\": \"^[A-Z]\", \"forbid-prefix\": \"^feat:\", \"matches-commit-subject\": false }, \"labels\": { \"required\": [], \"forbidden\": [] }, \"size\": { \"max-files\": 64, \"max-additions\": 1500, \"max-deletions\": 1500 }, \"issue\": { \"required\": false } }";

fn fixture(name: &str) -> String {
    Path::new(FIXTURES).join(name).display().to_string()
}

fn policy_with(metadata: &str) -> Policy {
    Policy::parse(&format!("{{ {metadata}, {BODY} }}")).expect("policy should load")
}

fn metadata() -> Metadata {
    policy_with(METADATA).metadata
}

type Break = fn(&mut PullRequest);

fn retitle(pr: &mut PullRequest, title: impl Into<String>) {
    pr.title = title.into();
    pr.commit_subjects = vec![pr.title.clone()];
}

fn pull_request() -> PullRequest {
    PullRequest {
        repo: "shikanime-x/prlint".to_string(),
        number: 17,
        title: "Add the metadata rules".to_string(),
        body: String::new(),
        labels: vec!["enhancement".to_string()],
        draft: false,
        base: Ref {
            name: "feat/input-adapter".to_string(),
            sha: "a9c04bd".to_string(),
        },
        head: Ref {
            name: "feat/metadata-rules".to_string(),
            sha: "5b0e4c7".to_string(),
        },
        additions: 420,
        deletions: 12,
        changed_files: 5,
        commit_subjects: vec!["Add the metadata rules".to_string()],
        closing_issues: vec![4],
        template: String::new(),
        org_template: None,
    }
}

fn find(metadata: &Metadata, pull_request: &PullRequest) -> Vec<prlint::finding::Finding> {
    let findings = metadata::lint(metadata, pull_request).expect("the patterns should compile");
    assert!(
        findings
            .iter()
            .all(|finding| finding.location.is_none() && !finding.message.is_empty()),
        "{findings:#?}"
    );
    findings
}

fn rules(findings: &[prlint::finding::Finding]) -> Vec<&str> {
    findings
        .iter()
        .map(|finding| finding.rule.as_str())
        .collect()
}

#[test]
fn rule_ids_are_stable_dotted_strings() {
    assert_eq!(
        [
            rule::TITLE_MAX_LENGTH,
            rule::TITLE_PATTERN,
            rule::TITLE_FORBID_PREFIX,
            rule::TITLE_MATCHES_COMMIT_SUBJECT,
            rule::LABELS_REQUIRED,
            rule::LABELS_FORBIDDEN,
            rule::SIZE_MAX_FILES,
            rule::SIZE_MAX_ADDITIONS,
            rule::SIZE_MAX_DELETIONS,
            rule::ISSUE_REQUIRED,
        ],
        RULES
    );
}

#[test]
fn a_pull_request_passing_every_rule_yields_nothing() {
    assert!(find(&metadata(), &pull_request()).is_empty());
}

#[test]
fn every_limit_holds_at_its_boundary() {
    let metadata = &metadata();
    let mut titled = pull_request();
    retitle(&mut titled, "A".repeat(72));
    assert!(find(metadata, &titled).is_empty());
    for (files, additions, deletions) in [(64, 1500, 1500), (64, 0, 0), (0, 1500, 0), (0, 0, 1500)]
    {
        let mut pr = pull_request();
        pr.changed_files = files;
        pr.additions = additions;
        pr.deletions = deletions;
        assert!(
            find(metadata, &pr).is_empty(),
            "{files} {additions} {deletions}"
        );
    }
}

#[test]
fn each_rule_fails_alone_with_its_message() {
    let forbidden = format!(
        "title \"feat: Add the metadata rules\" matches the forbidden prefix pattern {FORBID_PREFIX:?}"
    );
    let cases: [(&str, Break, &str, String); 10] = [
        (
            "max-length",
            |pr| retitle(pr, "A".repeat(73)),
            rule::TITLE_MAX_LENGTH,
            "title is 73 characters, the limit is 72".to_string(),
        ),
        (
            "pattern",
            |pr| retitle(pr, "add the metadata rules"),
            rule::TITLE_PATTERN,
            "title \"add the metadata rules\" does not match the pattern \"^[A-Z].*[^.]$\""
                .to_string(),
        ),
        (
            "forbid-prefix",
            |pr| retitle(pr, "feat: Add the metadata rules"),
            rule::TITLE_FORBID_PREFIX,
            forbidden,
        ),
        (
            "matches-commit-subject",
            |pr| pr.commit_subjects = vec!["Add the rules".to_string()],
            rule::TITLE_MATCHES_COMMIT_SUBJECT,
            "title \"Add the metadata rules\" differs from the commit subject \"Add the rules\""
                .to_string(),
        ),
        (
            "labels.required",
            |pr| pr.labels = vec!["help wanted".to_string()],
            rule::LABELS_REQUIRED,
            "none of the required labels is present: bug, enhancement, documentation".to_string(),
        ),
        (
            "labels.forbidden",
            |pr| pr.labels = vec!["enhancement".to_string(), "hold".to_string()],
            rule::LABELS_FORBIDDEN,
            "forbidden labels are present: hold".to_string(),
        ),
        (
            "max-files",
            |pr| pr.changed_files = 65,
            rule::SIZE_MAX_FILES,
            "65 files changed, the limit is 64".to_string(),
        ),
        (
            "max-additions",
            |pr| pr.additions = 1501,
            rule::SIZE_MAX_ADDITIONS,
            "1501 lines added, the limit is 1500".to_string(),
        ),
        (
            "max-deletions",
            |pr| pr.deletions = 1501,
            rule::SIZE_MAX_DELETIONS,
            "1501 lines deleted, the limit is 1500".to_string(),
        ),
        (
            "issue.required",
            |pr| pr.closing_issues = Vec::new(),
            rule::ISSUE_REQUIRED,
            "no issue is closed by the pull request".to_string(),
        ),
    ];

    for (key, break_rule, expected_rule, expected_message) in cases {
        let mut pr = pull_request();
        break_rule(&mut pr);
        let policy = if key == "forbid-prefix" {
            policy_with(&METADATA.replace(r#""^[A-Z].*[^.]$""#, r#"".*""#))
        } else {
            policy_with(METADATA)
        };
        let findings = find(&policy.metadata, &pr);

        assert_eq!(rules(&findings), [expected_rule], "{key}: {findings:#?}");
        assert_eq!(findings[0].message, expected_message, "{key}");
    }
}

#[test]
fn disabled_rules_never_report() {
    let policy = policy_with(DISABLED);
    let mut pr = pull_request();
    pr.commit_subjects = vec!["Another subject".to_string()];
    pr.labels = vec!["wip".to_string()];
    pr.closing_issues = Vec::new();

    assert!(find(&policy.metadata, &pr).is_empty());
}

#[test]
fn commit_subject_applies_to_single_commit_pull_requests_only() {
    let metadata = &metadata();
    for subjects in [
        vec![
            "Another subject".to_string(),
            "Add the metadata rules".to_string(),
        ],
        Vec::new(),
    ] {
        let mut pr = pull_request();
        pr.commit_subjects = subjects;

        assert!(find(metadata, &pr).is_empty());
    }
}

#[test]
fn one_of_the_required_labels_is_enough() {
    let metadata = &metadata();
    for label in ["bug", "enhancement", "documentation"] {
        let mut pr = pull_request();
        pr.labels = vec!["wip".to_string(), label.to_string()];

        assert_eq!(
            rules(&find(metadata, &pr)),
            [rule::LABELS_FORBIDDEN],
            "{label}"
        );
    }
}

#[test]
fn forbidden_labels_report_once_in_policy_order() {
    let mut pr = pull_request();
    pr.labels = vec![
        "hold".to_string(),
        "enhancement".to_string(),
        "wip".to_string(),
    ];
    let findings = find(&metadata(), &pr);

    assert_eq!(rules(&findings), [rule::LABELS_FORBIDDEN]);
    assert_eq!(
        findings[0].message,
        "forbidden labels are present: wip, hold"
    );
}

#[test]
fn a_pull_request_breaking_every_rule_reports_each_rule_once() {
    let mut pr = pull_request();
    pr.title = LONG_TITLE.to_string();
    pr.commit_subjects = vec!["Add the metadata rules".to_string()];
    pr.labels = vec!["wip".to_string(), "hold".to_string()];
    pr.changed_files = 65;
    pr.additions = 1501;
    pr.deletions = 1501;
    pr.closing_issues = Vec::new();

    assert_eq!(rules(&find(&metadata(), &pr)), RULES);
}

#[test]
fn title_length_counts_characters_not_bytes() {
    let metadata = &metadata();
    let mut pr = pull_request();
    let wide = format!("A{}b", "é".repeat(70));
    assert_eq!((wide.chars().count(), wide.len()), (72, 142));
    retitle(&mut pr, wide);
    assert!(find(metadata, &pr).is_empty());
    retitle(&mut pr, format!("A{}b", "é".repeat(71)));
    assert_eq!(rules(&find(metadata, &pr)), [rule::TITLE_MAX_LENGTH]);
}

#[test]
fn invalid_patterns_are_reported_with_their_path() {
    for (key, other, path) in [
        (
            "pattern",
            "\"forbid-prefix\": \"^feat:\"",
            "$.metadata.title.pattern",
        ),
        (
            "forbid-prefix",
            "\"pattern\": \"^[A-Z]\"",
            "$.metadata.title.forbid-prefix",
        ),
    ] {
        for (pattern, message) in [
            ("", "the pattern is empty"),
            (
                "[",
                "regex parse error:\n    [\n    ^\nerror: unclosed character class",
            ),
            (
                "(",
                "regex parse error:\n    (\n    ^\nerror: unclosed group",
            ),
        ] {
            let title = format!(
                "\"title\": {{ \"max-length\": 72, {key}: {pattern:?}, {other}, \"matches-commit-subject\": true }}"
            );
            let policy = policy_with(&METADATA.replace(TITLE, &title));
            let error = metadata::lint(&policy.metadata, &pull_request())
                .expect_err("an invalid pattern should fail");

            assert_eq!(
                error,
                MetadataError {
                    json_path: path.to_string(),
                    message: message.to_string(),
                },
                "{key} {pattern:?}"
            );
        }
    }
}

fn prlint(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_prlint"))
        .args(args)
        .output()
        .expect("the binary should run")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

#[test]
fn cli_passing_fixture_exits_zero_with_every_format() {
    for config in [fixture("policy.hujson"), SHIPPED_POLICY.to_string()] {
        for (format, expected) in [
            ("text", "ok: no findings\n"),
            ("json", "[]\n"),
            ("github", ""),
        ] {
            let output = prlint(&[
                "lint",
                "--config",
                &config,
                "--input",
                &fixture("passing.json"),
                "--format",
                format,
            ]);

            assert_eq!(
                output.status.code(),
                Some(0),
                "{format}: {:?}",
                output.status
            );
            assert_eq!(stdout(&output), expected, "{format}");
            assert!(stderr(&output).is_empty(), "{format}");
        }
    }
}

#[test]
fn cli_violating_fixture_exits_one_with_one_finding_per_rule() {
    let lint = [
        "lint",
        "--config",
        &fixture("policy.hujson"),
        "--input",
        &fixture("violating.json"),
    ];
    let output = prlint(&lint);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).is_empty());
    assert_eq!(
        stdout(&output),
        format!(
            "metadata/title/max-length: title is 109 characters, the limit is 72\n\
             metadata/title/pattern: title {LONG_TITLE:?} does not match the pattern \"^[A-Z].*[^.]$\"\n\
             metadata/title/forbid-prefix: title {LONG_TITLE:?} matches the forbidden prefix pattern {FORBID_PREFIX:?}\n\
             metadata/title/matches-commit-subject: title {LONG_TITLE:?} differs from the commit subject \"Add the metadata rules\"\n\
             metadata/labels/required: none of the required labels is present: bug, enhancement, documentation\n\
             metadata/labels/forbidden: forbidden labels are present: wip, hold\n\
             metadata/size/max-files: 65 files changed, the limit is 64\n\
             metadata/size/max-additions: 1501 lines added, the limit is 1500\n\
             metadata/size/max-deletions: 1501 lines deleted, the limit is 1500\n\
             metadata/issue/required: no issue is closed by the pull request\n"
        )
    );

    let json = prlint(&[lint.as_slice(), &["--format", "json"]].concat());

    assert_eq!(json.status.code(), Some(1));
    assert!(stderr(&json).is_empty());
    let findings = serde_json::from_str::<Vec<Value>>(&stdout(&json)).expect("a JSON array");
    for finding in &findings {
        assert_eq!(
            finding
                .as_object()
                .expect("an object")
                .keys()
                .collect::<Vec<_>>(),
            ["message", "rule"]
        );
    }
    let reported = findings
        .iter()
        .map(|finding| finding["rule"].as_str().expect("a rule id"))
        .collect::<Vec<_>>();
    assert_eq!(reported, RULES);
    assert_eq!(findings[6]["message"], "65 files changed, the limit is 64");

    let github = prlint(&[lint.as_slice(), &["--format", "github"]].concat());

    assert_eq!(github.status.code(), Some(1));
    assert!(stderr(&github).is_empty());
    let out = stdout(&github);
    let lines = out.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 10);
    assert_eq!(
        lines[6],
        "::error title=metadata/size/max-files::65 files changed%2C the limit is 64"
    );
    assert!(
        lines[1].starts_with("::error title=metadata/title/pattern::title "),
        "{}",
        lines[1]
    );
}

#[test]
fn cli_without_input_loads_the_policy_only() {
    let output = prlint(&["lint", "--config", SHIPPED_POLICY]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "ok: policy loaded\n");
}

#[test]
fn cli_reports_a_missing_or_incomplete_input_with_exit_two() {
    for (name, message) in [
        (
            "missing.json",
            "cannot read input file {path}: No such file or directory (os error 2)".to_string(),
        ),
        (
            "missing-labels.json",
            "{path}: $.labels: missing field `labels`".to_string(),
        ),
    ] {
        let path = fixture(name);
        let output = prlint(&["lint", "--config", SHIPPED_POLICY, "--input", &path]);

        assert_eq!(output.status.code(), Some(2), "{name}");
        assert!(stdout(&output).is_empty(), "{name}");
        assert_eq!(
            stderr(&output),
            format!("prlint: {}\n", message.replace("{path}", &path)),
            "{name}"
        );
    }
}

#[test]
fn cli_reports_an_invalid_pattern_with_exit_two() {
    let path = std::env::temp_dir().join(format!("prlint-metadata-{}.hujson", std::process::id()));
    std::fs::write(
        &path,
        format!(
            "{{ {}, {BODY} }}",
            METADATA.replace(TITLE, &TITLE.replace("\"^[A-Z].*[^.]$\"", "\"[\""))
        ),
    )
    .expect("a policy file");

    let output = prlint(&[
        "lint",
        "--config",
        &path.display().to_string(),
        "--input",
        &fixture("passing.json"),
    ]);
    std::fs::remove_file(&path).expect("the policy file is removed");

    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).is_empty());
    assert!(
        stderr(&output)
            .starts_with("prlint: $.metadata.title.pattern: regex parse error:\n    [\n    ^\n"),
        "{}",
        stderr(&output)
    );
}
