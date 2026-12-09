use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const EVENT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/events/pull_request.json"
);
const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/reporters");
const SHIPPED_POLICY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/prlint.hujson");

const FETCH_SHIM: &str = r#"#!/bin/sh
if [ "$1" = fetch ] && [ -n "$FETCH_MODEL" ]; then
  cat "$FETCH_MODEL"
  exit $?
fi
exec "$PRLINT_BINARY" "$@"
"#;

struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "prlint-entrypoint-{tag}-{}-{serial}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("a temporary directory");
        Self(path)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Run {
    event: Option<String>,
    env: BTreeMap<&'static str, String>,
    fetch_model: Option<String>,
}

fn entrypoint(run: Run) -> Output {
    let temp = Temp::new("run");
    let bin = Path::new(env!("CARGO_BIN_EXE_prlint"));
    let shim = temp.path("prlint");
    fs::write(&shim, FETCH_SHIM).expect("the fetch shim");
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).expect("an executable shim");

    let mut command = Command::new("bash");
    command.arg(concat!(env!("CARGO_MANIFEST_DIR"), "/nix/entrypoint.sh"));
    command.env(
        "PATH",
        format!(
            "{}:{}",
            temp.0.display(),
            std::env::var("PATH").unwrap_or_default()
        ),
    );
    command.env("PRLINT_BINARY", bin);
    for name in [
        "GITHUB_EVENT_PATH",
        "GITHUB_TOKEN",
        "GITHUB_OUTPUT",
        "INPUT_CONFIG",
        "INPUT_FORMAT",
        "RUNNER_TEMP",
    ] {
        command.env_remove(name);
    }
    command.env("GITHUB_API_URL", "http://127.0.0.1:9");
    if let Some(event) = &run.event {
        command.env("GITHUB_EVENT_PATH", event);
    }
    if let Some(model) = &run.fetch_model {
        command.env("FETCH_MODEL", model);
    }
    for (name, value) in &run.env {
        command.env(name, value);
    }
    command.output().expect("bash should run the entrypoint")
}

fn run() -> Run {
    Run {
        event: None,
        env: BTreeMap::new(),
        fetch_model: None,
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("the output is UTF-8")
}

fn golden(name: &str) -> String {
    fs::read_to_string(Path::new(GOLDEN).join(format!("{name}.golden"))).expect("a golden file")
}

#[test]
fn entrypoint_exits_two_without_an_event_file() {
    let output = entrypoint(run());

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        text(&output.stderr),
        "prlint: GITHUB_EVENT_PATH is not set\n"
    );
}

#[test]
fn entrypoint_exits_two_when_the_fetch_fails() {
    let output = entrypoint(Run {
        event: Some(EVENT.to_string()),
        ..run()
    });

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(text(&output.stderr), "prlint: GITHUB_TOKEN is not set\n");
}

#[test]
fn entrypoint_exits_one_and_reports_the_findings_of_the_fetched_request() {
    let temp = Temp::new("findings");
    let output_file = temp.0.join("github_output");
    let output = entrypoint(Run {
        event: Some(EVENT.to_string()),
        env: BTreeMap::from([
            ("INPUT_FORMAT", "github".to_string()),
            ("GITHUB_OUTPUT", output_file.display().to_string()),
        ]),
        fetch_model: Some(format!("{GOLDEN}/violating.pr.json")),
    });

    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).is_empty());
    assert_eq!(text(&output.stdout), golden("violating.github"));
    assert_eq!(
        fs::read_to_string(&output_file).expect("the step output"),
        format!(
            "findings={}\n",
            golden("violating.json").trim_end_matches('\n')
        )
    );
}

#[test]
fn entrypoint_exits_one_with_the_text_format_too() {
    let output = entrypoint(Run {
        event: Some(EVENT.to_string()),
        env: BTreeMap::from([
            ("INPUT_FORMAT", "text".to_string()),
            ("INPUT_CONFIG", SHIPPED_POLICY.to_string()),
        ]),
        fetch_model: Some(format!("{GOLDEN}/violating.pr.json")),
    });

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), golden("violating.text"));
}

#[test]
fn entrypoint_exits_zero_and_outputs_an_empty_array_when_nothing_is_found() {
    let temp = Temp::new("passing");
    let output_file = temp.0.join("github_output");
    let output = entrypoint(Run {
        event: Some(EVENT.to_string()),
        env: BTreeMap::from([("GITHUB_OUTPUT", output_file.display().to_string())]),
        fetch_model: Some(format!("{GOLDEN}/passing.pr.json")),
    });

    assert_eq!(
        output.status.code(),
        Some(0),
        "{:?} {:?}",
        text(&output.stderr),
        text(&output.stdout)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(
        fs::read_to_string(&output_file).expect("the step output"),
        "findings=[]\n"
    );
}

#[test]
fn entrypoint_exits_two_on_a_config_error_without_an_output() {
    let temp = Temp::new("config");
    let output_file = temp.0.join("github_output");
    let output = entrypoint(Run {
        event: Some(EVENT.to_string()),
        env: BTreeMap::from([
            ("INPUT_CONFIG", Temp::new("absent").path("absent.hujson")),
            ("GITHUB_OUTPUT", output_file.display().to_string()),
        ]),
        fetch_model: Some(format!("{GOLDEN}/passing.pr.json")),
    });

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(text(&output.stderr).starts_with("prlint: "));
    assert!(!output_file.exists());
}
