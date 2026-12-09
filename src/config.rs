use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use jsonc_parser::ParseOptions;
use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub metadata: Metadata,
    pub body: Body,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub title: Title,
    pub labels: Labels,
    pub size: Size,
    pub issue: Issue,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Title {
    #[serde(rename = "max-length")]
    pub max_length: u32,
    pub pattern: String,
    #[serde(rename = "forbid-prefix")]
    pub forbid_prefix: String,
    #[serde(rename = "matches-commit-subject")]
    pub matches_commit_subject: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Labels {
    pub required: Vec<String>,
    pub forbidden: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    #[serde(rename = "max-files")]
    pub max_files: u32,
    #[serde(rename = "max-additions")]
    pub max_additions: u32,
    #[serde(rename = "max-deletions")]
    pub max_deletions: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemplateMode {
    Repo,
    Org,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub template: TemplateMode,
    pub sections: Sections,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sections {
    #[serde(rename = "min-length")]
    pub min_length: BTreeMap<String, u32>,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    Io {
        file: String,
        #[source]
        source: std::io::Error,
    },
    Parse {
        file: String,
        line: usize,
        column: usize,
        message: String,
    },
    InvalidValue {
        file: String,
        json_path: String,
        message: String,
    },
    UnknownField {
        file: String,
        json_path: String,
        message: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { file, source } => {
                write!(f, "cannot read policy file {file}: {source}")
            }
            Self::Parse {
                file,
                line,
                column,
                message,
            } => write!(
                f,
                "{}line {line}, column {column}: {message}",
                file_prefix(file)
            ),
            Self::InvalidValue {
                file,
                json_path,
                message,
            }
            | Self::UnknownField {
                file,
                json_path,
                message,
            } => write!(f, "{}{json_path}: {message}", file_prefix(file)),
        }
    }
}

impl ConfigError {
    pub fn file(&self) -> &str {
        match self {
            Self::Io { file, .. }
            | Self::Parse { file, .. }
            | Self::InvalidValue { file, .. }
            | Self::UnknownField { file, .. } => file,
        }
    }

    pub fn json_path(&self) -> Option<&str> {
        match self {
            Self::InvalidValue { json_path, .. } | Self::UnknownField { json_path, .. } => {
                Some(json_path)
            }
            Self::Io { .. } | Self::Parse { .. } => None,
        }
    }

    fn in_file(mut self, file: &Path) -> Self {
        let file = file.display().to_string();
        match &mut self {
            Self::Io { file: target, .. }
            | Self::Parse { file: target, .. }
            | Self::InvalidValue { file: target, .. }
            | Self::UnknownField { file: target, .. } => *target = file,
        }
        self
    }
}

fn file_prefix(file: &str) -> impl fmt::Display + '_ {
    struct Prefix<'a>(&'a str);

    impl fmt::Display for Prefix<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            if self.0.is_empty() {
                Ok(())
            } else {
                write!(f, "{}: ", self.0)
            }
        }
    }

    Prefix(file)
}

fn json_path(path: &serde_path_to_error::Path, message: &str) -> String {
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

impl Policy {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            file: path.display().to_string(),
            source,
        })?;
        Self::parse(&text).map_err(|error| error.in_file(path))
    }

    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let value = jsonc_parser::parse_to_serde_value(text, &ParseOptions::default()).map_err(
            |error| ConfigError::Parse {
                file: String::new(),
                line: error.line_display(),
                column: error.column_display(),
                message: error.kind().to_string(),
            },
        )?;
        let value = value.ok_or_else(|| ConfigError::Parse {
            file: String::new(),
            line: 1,
            column: 1,
            message: "empty policy document".to_string(),
        })?;
        let policy: Policy = serde_path_to_error::deserialize(value).map_err(|error| {
            let message = error.inner().to_string();
            let json_path = json_path(error.path(), &message);
            match message.starts_with("unknown field `") {
                true => ConfigError::UnknownField {
                    file: String::new(),
                    json_path,
                    message,
                },
                false => ConfigError::InvalidValue {
                    file: String::new(),
                    json_path,
                    message,
                },
            }
        })?;
        Ok(policy)
    }
}
