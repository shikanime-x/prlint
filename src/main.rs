use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use prlint::config::Policy;
use prlint::github::{GitHub, event_target};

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
    #[command(about = "Load a policy file and report the result")]
    Lint {
        #[arg(long, value_name = "PATH", default_value = "prlint.hujson")]
        config: PathBuf,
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

impl Cli {
    fn run(self) -> Result<(), String> {
        match self.command {
            Command::Lint { config, .. } => {
                Policy::load(&config).map_err(|error| error.to_string())?;
                println!("ok: policy loaded");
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
            }
        }
        Ok(())
    }
}

fn main() -> ExitCode {
    match Cli::parse().run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("prlint: {message}");
            ExitCode::from(2)
        }
    }
}
