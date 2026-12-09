use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use prlint::finding::{Finding, Location};
use prlint::report::{Format, github_command};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/reporters");
const SHIPPED_POLICY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/prlint.hujson");
const FORMATS: [&str; 3] = ["text", "json", "github"];

fn fixture(name: &str) -> String {
    Path::new(FIXTURES).join(name).display().to_string()
}

fn golden(name: &str) -> String {
    fs::read_to_string(Path::new(FIXTURES).join(format!("{name}.golden")))
        .unwrap_or_else(|error| panic!("{name} should be a golden file: {error}"))
}

fn run(command: &mut Command) -> Output {
    command.output().expect("the binary should run")
}

fn prlint(args: &[&str]) -> Output {
    run(Command::new(env!("CARGO_BIN_EXE_prlint")).args(args))
}

fn lint(input: &str, format: &str) -> Output {
    prlint(&[
        "lint",
        "--config",
        SHIPPED_POLICY,
        "--input",
        input,
        "--format",
        format,
    ])
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

#[test]
fn every_format_matches_its_golden_file_with_and_without_findings() {
    for (input, stem, code) in [
        ("violating.pr.json", "violating", 1),
        ("passing.pr.json", "passing", 0),
    ] {
        for format in FORMATS {
            let output = lint(&fixture(input), format);

            assert_eq!(output.status.code(), Some(code), "{stem} {format}");
            assert!(stderr(&output).is_empty(), "{stem} {format}");
            assert_eq!(stdout(&output), golden(&format!("{stem}.{format}")));
        }
    }
}

#[test]
fn golden_outputs_carry_a_location_a_body_finding_and_escaped_characters() {
    let text = golden("violating.text");
    let github = golden("violating.github");
    let json = golden("violating.json");

    assert!(text.contains("\nbody/sections/min-length pull_request_body.md:5: "));
    assert!(text.contains(", the minimum is 20\n"));
    assert!(text.contains("section `Why: 100% done, or not` is empty"));
    assert!(github.lines().all(|line| line.starts_with("::error ")));
    assert!(!github.contains(",file="));
    assert!(!github.contains(",line="));
    assert!(github.contains("::error title=body/sections/min-length::pull_request_body.md:5: section `What` holds 5 characters%2C the minimum is 20\n"));
    assert!(github.contains("`Why%3A 100%25 done%2C or not` is empty%3A"));
    assert!(json.contains("\"location\":{\"file\":\"pull_request_body.md\",\"line\":5}"));
}

#[test]
fn a_finding_in_a_real_file_is_annotated_with_file_and_line() {
    let finding = Finding {
        rule: "metadata/title/pattern".to_string(),
        message: "title \"a: b, c%\" does not match the pattern \"^[A-Z]\"".to_string(),
        location: Some(Location {
            file: "docs/notes: a, 100%.md".to_string(),
            line: 3,
        }),
    };

    assert_eq!(
        github_command(&finding),
        golden("located.github").trim_end_matches('\n')
    );
    assert_eq!(
        Format::Github.report(std::slice::from_ref(&finding)),
        golden("located.github")
    );
    assert_eq!(
        Format::Text.report(std::slice::from_ref(&finding)),
        golden("located.text")
    );
    assert_eq!(
        Format::Json.report(std::slice::from_ref(&finding)),
        golden("located.json")
    );
}

#[test]
fn a_finding_without_a_location_omits_the_properties() {
    let finding = Finding {
        rule: "metadata/issue/required".to_string(),
        message: "no issue is closed by the pull request".to_string(),
        location: None,
    };

    assert_eq!(
        github_command(&finding),
        "::error title=metadata/issue/required::no issue is closed by the pull request"
    );
}

#[test]
fn exit_code_is_zero_without_findings() {
    for format in FORMATS {
        let output = lint(&fixture("passing.pr.json"), format);

        assert_eq!(output.status.code(), Some(0), "{format}");
    }
}

#[test]
fn exit_code_is_one_with_findings() {
    for format in FORMATS {
        let output = lint(&fixture("violating.pr.json"), format);

        assert_eq!(output.status.code(), Some(1), "{format}");
    }
}

#[test]
fn exit_code_is_two_on_a_config_or_input_error() {
    let temp = std::env::temp_dir().join(format!("prlint-reporters-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("a temporary directory");
    let broken = temp.join("broken.hujson");
    std::fs::write(&broken, "{ \"metadata\": {}, \"body\": {} }").expect("a policy file");
    let unknown = temp.join("unknown.json");
    std::fs::write(&unknown, "{}").expect("an input file");

    for (config, input) in [
        (
            temp.join("absent.hujson").display().to_string(),
            fixture("passing.pr.json"),
        ),
        (broken.display().to_string(), fixture("passing.pr.json")),
        (SHIPPED_POLICY.to_string(), fixture("absent.pr.json")),
        (SHIPPED_POLICY.to_string(), unknown.display().to_string()),
    ] {
        for format in FORMATS {
            let output = prlint(&[
                "lint", "--config", &config, "--input", &input, "--format", format,
            ]);

            assert_eq!(output.status.code(), Some(2), "{config} {input} {format}");
            assert!(stdout(&output).is_empty());
            assert!(
                stderr(&output).starts_with("prlint: "),
                "{:?}",
                stderr(&output)
            );
        }
    }
    std::fs::remove_dir_all(&temp).expect("the temporary directory is removed");
}

#[test]
fn a_dash_reads_the_pull_request_from_standard_input() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_prlint"));
    command
        .args([
            "lint",
            "--config",
            SHIPPED_POLICY,
            "--input",
            "-",
            "--format",
            "github",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("the binary should run");
    child
        .stdin
        .take()
        .expect("a piped standard input")
        .write_all(
            fs::read_to_string(Path::new(FIXTURES).join("violating.pr.json"))
                .expect("the fixture")
                .as_bytes(),
        )
        .expect("the fixture is written");
    let output = child.wait_with_output().expect("the binary exits");

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), golden("violating.github"));

    let garbage = prlint(&[
        "lint",
        "--config",
        SHIPPED_POLICY,
        "--input",
        "-",
        "--format",
        "github",
    ]);

    assert_eq!(garbage.status.code(), Some(2));
    assert_eq!(
        stderr(&garbage),
        "prlint: <stdin>: $: EOF while parsing a value at line 1 column 0\n"
    );
}

#[test]
fn an_input_without_a_template_skips_the_body_rules() {
    let text =
        fs::read_to_string(Path::new(FIXTURES).join("passing.pr.json")).expect("the fixture");
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    value.as_object_mut().expect("an object").remove("template");
    value["body"] = serde_json::json!("# Why: 100% done, or not\n\n## What\n");
    let input = std::env::temp_dir().join(format!(
        "prlint-reporters-notemplate-{}.json",
        std::process::id()
    ));
    fs::write(&input, value.to_string()).expect("an input file");

    let output = prlint(&[
        "lint",
        "--config",
        SHIPPED_POLICY,
        "--input",
        &input.display().to_string(),
    ]);
    fs::remove_file(&input).expect("the input file is removed");

    assert_eq!(output.status.code(), Some(0), "{:?}", stderr(&output));
    assert_eq!(stdout(&output), "ok: no findings\n");
}
