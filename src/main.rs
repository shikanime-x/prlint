use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use prlint::body;
use prlint::config::Policy;
use prlint::github::{GitHub, PullRequest, event_target};
use prlint::metadata;
use prlint::report::Format;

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
            help = "Pull request model as printed by `prlint fetch`, or `-` for standard input"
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
                let mut findings = metadata::lint(&policy.metadata, &pull_request)
                    .map_err(|error| error.to_string())?;
                if has_template(&pull_request) {
                    findings.extend(body::lint(&policy.body, &pull_request));
                }
                print!("{}", format.report(&findings));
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
    let (file, text) = if path == Path::new("-") {
        let mut text = String::new();
        io::stdin()
            .read_to_string(&mut text)
            .map_err(|source| format!("cannot read standard input: {source}"))?;
        ("<stdin>".to_string(), text)
    } else {
        let file = path.display().to_string();
        let text = fs::read_to_string(path)
            .map_err(|source| format!("cannot read input file {file}: {source}"))?;
        (file, text)
    };
    let value = serde_json::from_str::<serde_json::Value>(&text)
        .map_err(|error| format!("{file}: $: {error}"))?;
    serde_path_to_error::deserialize(value).map_err(|error| {
        let message = error.inner().to_string();
        format!("{file}: {}: {message}", input_path(error.path(), &message))
    })
}

fn has_template(pull_request: &PullRequest) -> bool {
    [
        &pull_request.template,
        pull_request.org_template.as_deref().unwrap_or(""),
    ]
    .iter()
    .any(|template| !template.trim().is_empty())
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

fn main() -> ExitCode {
    match Cli::parse().run() {
        Ok(code) => code,
        Err(message) => {
            eprintln!("prlint: {message}");
            ExitCode::from(2)
        }
    }
}
