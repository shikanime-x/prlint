use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use prlint::config::Policy;
use prlint::finding::Finding;
use prlint::github::{GitHub, PullRequest, Ref, event_target};
use prlint::metadata;
use serde::Deserialize;

#[derive(Parser)]
#[command(
    name = "prlint",
    version,
    about = "Lint pull requests against org policy: metadata rules and body template"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Lint a pull request against a policy file")]
    Lint {
        #[arg(long, value_name = "PATH", default_value = "prlint.hujson")]
        config: PathBuf,
        #[arg(
            long,
            value_name = "PATH",
            help = "Pull request model as printed by `prlint fetch`"
        )]
        input: Option<PathBuf>,
        #[arg(long, value_enum, value_name = "FORMAT", default_value_t = Format::Text)]
        format: Format,
    },
    #[command(about = "Print a pull request and its resolved template as JSON")]
    Fetch {
        #[arg(
            long,
            value_name = "PATH",
            help = "GitHub event file to read the repository and pull request from",
            conflicts_with = "repo"
        )]
        event_file: Option<PathBuf>,
        #[arg(
            long,
            value_name = "OWNER/REPO",
            help = "Repository of the pull request",
            requires = "pr"
        )]
        repo: Option<String>,
        #[arg(
            long,
            value_name = "NUMBER",
            help = "Pull request number",
            requires = "repo"
        )]
        pr: Option<u64>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
    Github,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    repo: String,
    number: u64,
    title: String,
    body: String,
    labels: Vec<String>,
    draft: bool,
    base: InputRef,
    head: InputRef,
    additions: u32,
    deletions: u32,
    changed_files: u32,
    commit_subjects: Vec<String>,
    closing_issues: Vec<u64>,
    template: String,
    org_template: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputRef {
    name: String,
    sha: String,
}

impl Cli {
    fn run(self) -> Result<ExitCode, String> {
        match self.command {
            Command::Lint {
                config,
                input,
                format,
            } => {
                let policy = Policy::load(&config).map_err(|error| error.to_string())?;
                let Some(input) = input else {
                    println!("ok: policy loaded");
                    return Ok(ExitCode::SUCCESS);
                };
                let pull_request = read_pull_request(&input)?;
                let findings = metadata::lint(&policy.metadata, &pull_request)
                    .map_err(|error| error.to_string())?;
                report(&findings, format);
                Ok(if findings.is_empty() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                })
            }
            Command::Fetch {
                event_file,
                repo,
                pr,
            } => {
                let github = GitHub::from_env().map_err(|error| error.to_string())?;
                let target = match (event_file, repo, pr) {
                    (Some(path), None, None) => event_target(path)
                        .map_err(|error| error.to_string())
                        .map(|target| (target.repo, target.number)),
                    (None, Some(repo), Some(pr)) => Ok((repo, pr)),
                    _ => Err("pass either --event-file or --repo and --pr".to_string()),
                }?;
                let pull_request = github
                    .pull_request(&target.0, target.1)
                    .map_err(|error| error.to_string())?;
                let json = serde_json::to_string_pretty(&pull_request)
                    .map_err(|error| error.to_string())?;
                println!("{json}");
                Ok(ExitCode::SUCCESS)
            }
        }
    }
}

fn read_pull_request(path: &Path) -> Result<PullRequest, String> {
    let file = path.display().to_string();
    let text = fs::read_to_string(path)
        .map_err(|source| format!("cannot read input file {file}: {source}"))?;
    let value = serde_json::from_str::<serde_json::Value>(&text)
        .map_err(|error| format!("{file}: $: {error}"))?;
    let input: Input = serde_path_to_error::deserialize(value).map_err(|error| {
        let message = error.inner().to_string();
        format!("{file}: {}: {message}", input_path(error.path(), &message))
    })?;
    let InputRef {
        name: base,
        sha: base_sha,
    } = input.base;
    let InputRef {
        name: head,
        sha: head_sha,
    } = input.head;
    Ok(PullRequest {
        repo: input.repo,
        number: input.number,
        title: input.title,
        body: input.body,
        labels: input.labels,
        draft: input.draft,
        base: Ref {
            name: base,
            sha: base_sha,
        },
        head: Ref {
            name: head,
            sha: head_sha,
        },
        additions: input.additions,
        deletions: input.deletions,
        changed_files: input.changed_files,
        commit_subjects: input.commit_subjects,
        closing_issues: input.closing_issues,
        template: input.template,
        org_template: input.org_template,
    })
}

fn input_path(path: &serde_path_to_error::Path, message: &str) -> String {
    let path = path.to_string();
    let path = path.strip_prefix('.').unwrap_or(&path);
    let missing = message
        .strip_prefix("missing field `")
        .and_then(|rest| rest.strip_suffix('`'));
    match (path.is_empty(), missing) {
        (true, None) => "$".to_string(),
        (true, Some(field)) => format!("$.{field}"),
        (false, None) => format!("$.{path}"),
        (false, Some(field)) => format!("$.{path}.{field}"),
    }
}

fn report(findings: &[Finding], format: Format) {
    match format {
        Format::Text if findings.is_empty() => println!("ok: no findings"),
        Format::Text => {
            for Finding {
                rule,
                message,
                location,
            } in findings
            {
                match location {
                    Some(location) => {
                        println!("{rule} {}:{}: {message}", location.file, location.line)
                    }
                    None => println!("{rule}: {message}"),
                }
            }
        }
        Format::Json => {
            let json = serde_json::to_string(findings).expect("a finding serializes");
            println!("{json}");
        }
        Format::Github => {
            for Finding {
                rule,
                message,
                location,
            } in findings
            {
                let mut command = "::error".to_string();
                if let Some(location) = location {
                    command.push_str(&format!(
                        ",file={},line={}",
                        command_value(&location.file),
                        location.line
                    ));
                }
                command.push_str(&format!(
                    " title={}::{}",
                    command_value(rule),
                    command_value(message)
                ));
                println!("{command}");
            }
        }
    }
}

fn command_value(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace(':', "%3A")
        .replace(',', "%2C")
}

fn main() -> ExitCode {
    match Cli::parse().run() {
        Ok(code) => code,
        Err(message) => {
            eprintln!("prlint: {message}");
            ExitCode::from(2)
        }
    }
}
