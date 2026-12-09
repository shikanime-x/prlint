use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::PathBuf;

use prlint::config::{ConfigError, Policy, TemplateMode};
use serde_json::Value;

const LABELED: &str = r#"{
  "metadata": {
    "title": {
      "max-length": 72,
      "pattern": "^[A-Z]",
      "forbid-prefix": "^feat:",
      "matches-commit-subject": true
    },
    "labels": { "required": ["bug"], "forbidden": ["wip"] },
    "size": { "max-files": 64, "max-additions": 1500, "max-deletions": 1500 },
    "issue": { "required": true }
  },
  "body": {
    "template": "repo",
    "sections": { "min-length": { "Why": 20 } }
  }
}"#;

const METADATA: &str = "\"metadata\": { \"title\": { \"max-length\": 72, \"pattern\": \"^[A-Z]\", \"forbid-prefix\": \"^feat:\", \"matches-commit-subject\": true }, \"labels\": { \"required\": [], \"forbidden\": [] }, \"size\": { \"max-files\": 64, \"max-additions\": 1500, \"max-deletions\": 1500 }, \"issue\": { \"required\": true } }";

const BODY: &str = "\"body\": { \"template\": \"repo\", \"sections\": { \"min-length\": {} } }";

const DOCUMENTED_KEYS: &[&str] = &[
    "metadata.title.max-length",
    "metadata.title.pattern",
    "metadata.title.forbid-prefix",
    "metadata.title.matches-commit-subject",
    "metadata.labels.required",
    "metadata.labels.forbidden",
    "metadata.size.max-files",
    "metadata.size.max-additions",
    "metadata.size.max-deletions",
    "metadata.issue.required",
    "body.template",
    "body.sections.min-length",
];

fn policy_with(metadata: &str, body: &str) -> String {
    format!("{{ {metadata}, {body} }}")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn shipped_text() -> &'static str {
    include_str!("../prlint.hujson")
}

fn parse_error(text: &str) -> ConfigError {
    Policy::parse(text).expect_err("policy should be rejected")
}

fn value_at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(value, |cursor, key| cursor.get(key))
}

#[test]
fn valid_policy_loads() {
    let policy = Policy::parse(LABELED).expect("policy should load");

    assert_eq!(policy.metadata.title.max_length, 72);
    assert_eq!(policy.metadata.title.pattern, "^[A-Z]");
    assert_eq!(policy.metadata.title.forbid_prefix, "^feat:");
    assert!(policy.metadata.title.matches_commit_subject);
    assert_eq!(policy.metadata.labels.required, ["bug"]);
    assert_eq!(policy.metadata.labels.forbidden, ["wip"]);
    assert_eq!(policy.metadata.size.max_files, 64);
    assert_eq!(policy.metadata.size.max_additions, 1500);
    assert_eq!(policy.metadata.size.max_deletions, 1500);
    assert!(policy.metadata.issue.required);
    assert_eq!(policy.body.template, TemplateMode::Repo);
    assert_eq!(
        policy.body.sections.min_length,
        BTreeMap::from([("Why".to_string(), 20)])
    );
}

#[test]
fn template_mode_accepts_org() {
    let text = LABELED.replace("\"template\": \"repo\"", "\"template\": \"org\"");

    let policy = Policy::parse(&text).expect("org template mode should load");

    assert_eq!(policy.body.template, TemplateMode::Org);
}

#[test]
fn shipped_policy_loads_from_disk() {
    let path = repo_root().join("prlint.hujson");

    let policy = Policy::load(&path).expect("shipped policy should load");

    assert!(policy.metadata.title.matches_commit_subject);
    assert!(policy.metadata.issue.required);
}

#[test]
fn shipped_policy_declares_every_documented_key() {
    let value = serde_json::from_str::<Value>(shipped_text())
        .expect("shipped policy should be strict JSON without comments");

    for key in DOCUMENTED_KEYS {
        assert!(
            value_at(&value, key).is_some(),
            "shipped policy lacks key {key}"
        );
    }
    assert_eq!(
        value_at(&value, "body.template"),
        Some(&Value::from("repo"))
    );
    assert_eq!(
        value_at(&value, "body.sections.min-length"),
        Some(&serde_json::json!({
            "Why": 20,
            "What": 20,
            "Verification": 20,
            "References": 10
        }))
    );
}

#[test]
fn shipped_patterns_compile_and_classify_titles() {
    let policy = Policy::parse(shipped_text()).expect("shipped policy should load");
    let pattern =
        regex::Regex::new(&policy.metadata.title.pattern).expect("title pattern should compile");
    let forbid_prefix = regex::Regex::new(&policy.metadata.title.forbid_prefix)
        .expect("forbid-prefix pattern should compile");

    for title in [
        "Add the crate skeleton",
        "Fix: keep the colon free of prefixes",
    ] {
        assert!(pattern.is_match(title), "{title} should pass the pattern");
    }
    for title in ["add a lowercase title", "Ends with a period."] {
        assert!(!pattern.is_match(title), "{title} should fail the pattern");
    }
    assert_eq!(
        policy.metadata.title.forbid_prefix,
        r"^(feat|fix|chore|docs|refactor|test|ci|build|perf|revert)(\([^)]*\))?!?:"
    );
    for title in [
        "feat: add a prefix",
        "fix(core): scoped prefix",
        "feat!: breaking prefix",
        "revert(x)!: everything",
    ] {
        assert!(
            forbid_prefix.is_match(title),
            "{title} should match the forbidden prefix"
        );
    }
    for title in ["Add a feature", "fixed: not an org prefix"] {
        assert!(
            !forbid_prefix.is_match(title),
            "{title} should not match the forbidden prefix"
        );
    }
}

#[test]
fn accepts_comments_and_trailing_commas() {
    let text = r#"{
  // metadata rules
  "metadata": {
    "title": {
      "max-length": 72, /* block comment */
      "pattern": "^[A-Z]",
      "forbid-prefix": "^feat:",
      "matches-commit-subject": true,
    },
    "labels": { "required": ["bug",], "forbidden": [], },
    "size": { "max-files": 64, "max-additions": 1500, "max-deletions": 1500, },
    "issue": { "required": true, },
  },
  "body": {
    "template": "repo",
    "sections": { "min-length": { "Why": 20, "What": 20, }, },
  },
}"#;

    let policy = Policy::parse(text).expect("comments and trailing commas should load");

    assert_eq!(policy.metadata.labels.required, ["bug"]);
    assert_eq!(policy.body.sections.min_length.len(), 2);
}

#[test]
fn rejects_unknown_keys_on_every_struct() {
    let cases = [
        ("{\"polcy\": {}}", "$.polcy"),
        (
            &policy_with("\"metadata\": {\"lables\": {}}", BODY),
            "$.metadata.lables",
        ),
        (
            &policy_with("\"metadata\": {\"title\": {\"max_length\": 72}}", BODY),
            "$.metadata.title.max_length",
        ),
        (
            &policy_with("\"metadata\": {\"labels\": {\"requried\": []}}", BODY),
            "$.metadata.labels.requried",
        ),
        (
            &policy_with("\"metadata\": {\"size\": {\"max_files\": 1}}", BODY),
            "$.metadata.size.max_files",
        ),
        (
            &policy_with("\"metadata\": {\"issue\": {\"optional\": true}}", BODY),
            "$.metadata.issue.optional",
        ),
        (
            &policy_with(METADATA, "\"body\": {\"templte\": \"repo\"}"),
            "$.body.templte",
        ),
        (
            &policy_with(METADATA, "\"body\": {\"sections\": {\"min_len\": {}}}"),
            "$.body.sections.min_len",
        ),
    ];

    for (text, path) in cases {
        let error = parse_error(text);
        let ConfigError::UnknownField {
            json_path, message, ..
        } = &error
        else {
            panic!("{text}: expected UnknownField, got {error:?}");
        };
        assert_eq!(json_path, path, "{text}");
        assert!(message.starts_with("unknown field `"), "{text}: {message}");
        assert_eq!(error.to_string(), format!("{path}: {message}"), "{text}");
    }
}

#[test]
fn rejects_mistyped_values_with_path() {
    let title = |field: &str| {
        policy_with(
            &format!(
                "\"metadata\": {{\"title\": {{\"max-length\": 72, \"pattern\": \"^[A-Z]\", \"forbid-prefix\": \"^feat:\", {field}}}}}"
            ),
            BODY,
        )
    };
    let cases = [
        (
            title("\"max-length\": \"72\""),
            "$.metadata.title.max-length",
        ),
        (title("\"max-length\": -1"), "$.metadata.title.max-length"),
        (
            title("\"matches-commit-subject\": \"true\""),
            "$.metadata.title.matches-commit-subject",
        ),
        (
            policy_with("\"metadata\": {\"labels\": {\"required\": \"bug\"}}", BODY),
            "$.metadata.labels.required",
        ),
        (
            policy_with("\"metadata\": {\"labels\": {\"required\": [1]}}", BODY),
            "$.metadata.labels.required[0]",
        ),
        (
            policy_with("\"metadata\": {\"issue\": {\"required\": 1}}", BODY),
            "$.metadata.issue.required",
        ),
        (
            policy_with(METADATA, "\"body\": {\"template\": \"team\"}"),
            "$.body.template",
        ),
        (
            policy_with(METADATA, "\"body\": {\"template\": \"REPO\"}"),
            "$.body.template",
        ),
        (
            policy_with(
                METADATA,
                "\"body\": {\"sections\": {\"min-length\": {\"Why\": \"20\"}}}",
            ),
            "$.body.sections.min-length.Why",
        ),
        (
            policy_with("\"metadata\": {\"title\": 72}", BODY),
            "$.metadata.title",
        ),
        ("[]".to_string(), "$"),
        ("\"policy\"".to_string(), "$"),
    ];

    for (text, path) in cases {
        let error = parse_error(&text);
        let ConfigError::InvalidValue {
            json_path, message, ..
        } = &error
        else {
            panic!("{text}: expected InvalidValue, got {error:?}");
        };
        assert_eq!(json_path, path, "{text}");
        assert!(!message.is_empty(), "{text}");
        assert_eq!(error.to_string(), format!("{path}: {message}"), "{text}");
    }
}

#[test]
fn rejects_missing_required_keys_with_path() {
    let cases = [
        (policy_with("\"metadata\": {}", BODY), "$.metadata.title"),
        (policy_with(METADATA, "\"body\": {}"), "$.body.template"),
        ("{}".to_string(), "$.metadata"),
        (
            policy_with("\"metadata\": {\"title\": {}}", BODY),
            "$.metadata.title.max-length",
        ),
        (
            policy_with("\"metadata\": {\"title\": {\"max-length\": 72}}", BODY),
            "$.metadata.title.pattern",
        ),
        (
            policy_with("\"metadata\": {\"labels\": {\"required\": []}}", BODY),
            "$.metadata.labels.forbidden",
        ),
        (
            policy_with("\"metadata\": {\"size\": {}}", BODY),
            "$.metadata.size.max-files",
        ),
        (
            policy_with("\"metadata\": {\"issue\": {}}", BODY),
            "$.metadata.issue.required",
        ),
        (
            policy_with(METADATA, "\"body\": {\"template\": \"repo\"}"),
            "$.body.sections",
        ),
        (
            policy_with(
                METADATA,
                "\"body\": {\"template\": \"repo\", \"sections\": {}}",
            ),
            "$.body.sections.min-length",
        ),
    ];

    for (text, path) in cases {
        let error = parse_error(&text);
        let ConfigError::InvalidValue {
            json_path, message, ..
        } = &error
        else {
            panic!("{text}: expected InvalidValue, got {error:?}");
        };
        let missing = path.rsplit('.').next().expect("path has a last segment");
        assert_eq!(json_path, path, "{text}: {error}");
        assert_eq!(message, &format!("missing field `{missing}`"), "{text}");
        assert_eq!(error.to_string(), format!("{path}: {message}"), "{text}");
    }
}

#[test]
fn rejects_syntax_errors_with_position() {
    let error = parse_error("{\n  \"metadata\": {\n  },\n  \"body\": }\n");

    let ConfigError::Parse {
        line,
        column,
        message,
        ..
    } = &error
    else {
        panic!("expected Parse, got {error:?}");
    };
    assert_eq!(*line, 4);
    assert_eq!(*column, 11);
    assert_eq!(message, "Unexpected close brace");
    assert_eq!(error.json_path(), None);
    assert_eq!(
        error.to_string(),
        format!("line {line}, column {column}: {message}")
    );
}

#[test]
fn rejects_an_empty_document() {
    for text in ["", "   \n", "// only a comment"] {
        let error = parse_error(text);

        let ConfigError::Parse { message, .. } = &error else {
            panic!("{text:?}: expected Parse, got {error:?}");
        };
        assert_eq!(message, "empty policy document");
    }
}

#[test]
fn io_error_names_the_file() {
    let path = repo_root().join("does-not-exist.hujson");

    let error = Policy::load(&path).expect_err("missing file should fail");

    let ConfigError::Io { file, source, .. } = &error else {
        panic!("expected Io, got {error:?}");
    };
    assert_eq!(file, &path.display().to_string());
    assert_eq!(source.kind(), ErrorKind::NotFound);
    assert_eq!(error.file(), file);
    assert_eq!(error.json_path(), None);
    assert!(error.to_string().contains("does-not-exist.hujson"));
}

#[test]
fn load_prefixes_errors_with_the_file_name() {
    let dir = std::env::temp_dir().join(format!("prlint-config-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch directory should be creatable");
    let bad_key = dir.join("bad-key.hujson");
    std::fs::write(
        &bad_key,
        policy_with("\"metadata\": {\"lables\": {}}", BODY),
    )
    .expect("scratch file should be writable");
    let bad_value = dir.join("bad-value.hujson");
    std::fs::write(
        &bad_value,
        policy_with("\"metadata\": {\"title\": {\"max-length\": \"72\"}}", BODY),
    )
    .expect("scratch file should be writable");
    let bad_syntax = dir.join("bad-syntax.hujson");
    std::fs::write(&bad_syntax, "{").expect("scratch file should be writable");

    let unknown = Policy::load(&bad_key).expect_err("unknown key should fail");
    let invalid = Policy::load(&bad_value).expect_err("mistyped value should fail");
    let syntax = Policy::load(&bad_syntax).expect_err("syntax error should fail");

    let prefix = dir.display().to_string();
    assert_eq!(
        unknown.to_string(),
        format!(
            "{prefix}/bad-key.hujson: $.metadata.lables: unknown field `lables`, expected one of `title`, `labels`, `size`, `issue`"
        )
    );
    assert_eq!(
        invalid.to_string(),
        format!(
            "{prefix}/bad-value.hujson: $.metadata.title.max-length: invalid type: string \"72\", expected u32"
        )
    );
    assert!(
        syntax
            .to_string()
            .starts_with(&format!("{prefix}/bad-syntax.hujson: line ")),
        "{}",
        syntax
    );
    assert_eq!(unknown.file(), &format!("{prefix}/bad-key.hujson"));

    std::fs::remove_dir_all(&dir).expect("scratch directory should be removable");
}
