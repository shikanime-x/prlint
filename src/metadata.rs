use regex::Regex;
use thiserror::Error;

use crate::config::Metadata;
use crate::finding::Finding;
use crate::github::PullRequest;

pub mod rule {
    pub const TITLE_MAX_LENGTH: &str = "metadata/title/max-length";
    pub const TITLE_PATTERN: &str = "metadata/title/pattern";
    pub const TITLE_FORBID_PREFIX: &str = "metadata/title/forbid-prefix";
    pub const TITLE_MATCHES_COMMIT_SUBJECT: &str = "metadata/title/matches-commit-subject";
    pub const LABELS_REQUIRED: &str = "metadata/labels/required";
    pub const LABELS_FORBIDDEN: &str = "metadata/labels/forbidden";
    pub const SIZE_MAX_FILES: &str = "metadata/size/max-files";
    pub const SIZE_MAX_ADDITIONS: &str = "metadata/size/max-additions";
    pub const SIZE_MAX_DELETIONS: &str = "metadata/size/max-deletions";
    pub const ISSUE_REQUIRED: &str = "metadata/issue/required";
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{json_path}: {message}")]
pub struct MetadataError {
    pub json_path: String,
    pub message: String,
}

pub fn lint(
    metadata: &Metadata,
    pull_request: &PullRequest,
) -> Result<Vec<Finding>, MetadataError> {
    let title = &metadata.title;
    let pattern = compile(&title.pattern, "$.metadata.title.pattern")?;
    let forbid_prefix = compile(&title.forbid_prefix, "$.metadata.title.forbid-prefix")?;
    let pr_title = &pull_request.title;
    let mut findings = Vec::new();
    let length = pr_title.chars().count();
    if length > title.max_length as usize {
        findings.push(finding(
            rule::TITLE_MAX_LENGTH,
            format!(
                "title is {length} characters, the limit is {}",
                title.max_length
            ),
        ));
    }
    if !pattern.is_match(pr_title) {
        findings.push(finding(
            rule::TITLE_PATTERN,
            format!(
                "title {pr_title:?} does not match the pattern {:?}",
                title.pattern
            ),
        ));
    }
    if forbid_prefix.is_match(pr_title) {
        findings.push(finding(
            rule::TITLE_FORBID_PREFIX,
            format!(
                "title {pr_title:?} matches the forbidden prefix pattern {:?}",
                title.forbid_prefix
            ),
        ));
    }
    if let [subject] = pull_request.commit_subjects.as_slice() {
        if title.matches_commit_subject && subject != pr_title {
            findings.push(finding(
                rule::TITLE_MATCHES_COMMIT_SUBJECT,
                format!("title {pr_title:?} differs from the commit subject {subject:?}"),
            ));
        }
    }
    let labels = &pull_request.labels;
    if !metadata.labels.required.is_empty()
        && !metadata
            .labels
            .required
            .iter()
            .any(|label| labels.contains(label))
    {
        findings.push(finding(
            rule::LABELS_REQUIRED,
            format!(
                "none of the required labels is present: {}",
                metadata.labels.required.join(", ")
            ),
        ));
    }
    let forbidden = metadata
        .labels
        .forbidden
        .iter()
        .map(String::as_str)
        .filter(|label| labels.iter().any(|present| present == label))
        .collect::<Vec<_>>();
    if !forbidden.is_empty() {
        findings.push(finding(
            rule::LABELS_FORBIDDEN,
            format!("forbidden labels are present: {}", forbidden.join(", ")),
        ));
    }
    let size = &metadata.size;
    if pull_request.changed_files > size.max_files {
        findings.push(finding(
            rule::SIZE_MAX_FILES,
            format!(
                "{} files changed, the limit is {}",
                pull_request.changed_files, size.max_files
            ),
        ));
    }
    if pull_request.additions > size.max_additions {
        findings.push(finding(
            rule::SIZE_MAX_ADDITIONS,
            format!(
                "{} lines added, the limit is {}",
                pull_request.additions, size.max_additions
            ),
        ));
    }
    if pull_request.deletions > size.max_deletions {
        findings.push(finding(
            rule::SIZE_MAX_DELETIONS,
            format!(
                "{} lines deleted, the limit is {}",
                pull_request.deletions, size.max_deletions
            ),
        ));
    }
    if metadata.issue.required && pull_request.closing_issues.is_empty() {
        findings.push(finding(
            rule::ISSUE_REQUIRED,
            "no issue is closed by the pull request".to_string(),
        ));
    }
    Ok(findings)
}

fn compile(pattern: &str, json_path: &str) -> Result<Regex, MetadataError> {
    let error = |message: String| MetadataError {
        json_path: json_path.to_string(),
        message,
    };
    if pattern.is_empty() {
        return Err(error("the pattern is empty".to_string()));
    }
    Regex::new(pattern).map_err(|source| error(source.to_string()))
}

fn finding(rule: &str, message: String) -> Finding {
    Finding {
        rule: rule.to_string(),
        message,
        location: None,
    }
}
