use clap::ValueEnum;

use crate::body::BODY_FILE;
use crate::finding::Finding;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Text,
    Json,
    Github,
}

impl Format {
    pub fn report(self, findings: &[Finding]) -> String {
        match self {
            Self::Text if findings.is_empty() => "ok: no findings\n".to_string(),
            Self::Text => findings.iter().map(text_line).collect(),
            Self::Json => format!(
                "{}\n",
                serde_json::to_string(findings).expect("a finding serializes")
            ),
            Self::Github => findings
                .iter()
                .map(|finding| format!("{}\n", github_command(finding)))
                .collect(),
        }
    }
}

fn text_line(finding: &Finding) -> String {
    match &finding.location {
        Some(location) => format!(
            "{} {}:{}: {}\n",
            finding.rule, location.file, location.line, finding.message
        ),
        None => format!("{}: {}\n", finding.rule, finding.message),
    }
}

pub fn github_command(finding: &Finding) -> String {
    let (message, file, line) = match &finding.location {
        Some(location) if location.file == BODY_FILE => (
            format!(
                "{BODY_FILE}:{}: {}",
                location.line,
                command_value(&finding.message)
            ),
            None,
            None,
        ),
        Some(location) => (
            command_value(&finding.message),
            Some(command_value(&location.file)),
            Some(location.line),
        ),
        None => (command_value(&finding.message), None, None),
    };
    let mut properties = Vec::new();
    if let (Some(file), Some(line)) = (file, line) {
        properties.push(format!("file={file}"));
        properties.push(format!("line={line}"));
    }
    properties.push(format!("title={}", command_value(&finding.rule)));
    format!("::error {}::{message}", properties.join(","))
}

fn command_value(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace(':', "%3A")
        .replace(',', "%2C")
}
