use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use prlint::config::Policy;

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
