use std::env;
use std::fmt;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

const API_VERSION: &str = "2022-11-28";
const PAGE_SIZE: usize = 100;
const TEMPLATE_LOCATIONS: [&str; 3] = [".github", "", "docs"];
const TEMPLATE_NAMES: [&str; 3] = [
    "pull_request_template.md",
    "pull_request_template.txt",
    "pull_request_template",
];
const CLOSING_ISSUES_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      closingIssuesReferences(first: 100) { nodes { number } }
    }
  }
}";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullRequest {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub draft: bool,
    pub base: Ref,
    pub head: Ref,
    pub additions: u32,
    pub deletions: u32,
    pub changed_files: u32,
    pub commit_subjects: Vec<String>,
    pub closing_issues: Vec<u64>,
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub org_template: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ref {
    pub name: String,
    pub sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventTarget {
    pub repo: String,
    pub number: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accept {
    Json,
    Raw,
}

impl Accept {
    fn as_str(self) -> &'static str {
        match self {
            Self::Json => "application/vnd.github+json",
            Self::Raw => "application/vnd.github.raw+json",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Error)]
#[error("{0}")]
pub struct TransportError(pub String);

pub trait Transport {
    fn get(&self, url: &str, accept: Accept) -> Result<Response, TransportError>;
    fn post_json(&self, url: &str, body: &str) -> Result<Response, TransportError>;
}

#[derive(Debug)]
pub struct UreqTransport {
    agent: ureq::Agent,
    token: String,
}

impl UreqTransport {
    pub fn new(token: impl Into<String>) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .user_agent(concat!("prlint/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self {
            agent,
            token: token.into(),
        }
    }

    fn token_header(&self) -> String {
        format!("Bearer {}", self.token)
    }
}

impl Transport for UreqTransport {
    fn get(&self, url: &str, accept: Accept) -> Result<Response, TransportError> {
        let mut response = self
            .agent
            .get(url)
            .header("Authorization", self.token_header())
            .header("Accept", accept.as_str())
            .header("X-GitHub-Api-Version", API_VERSION)
            .call()
            .map_err(transport_error)?;
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(transport_error)?;
        Ok(Response {
            status: response.status().as_u16(),
            body,
        })
    }

    fn post_json(&self, url: &str, body: &str) -> Result<Response, TransportError> {
        let mut response = self
            .agent
            .post(url)
            .header("Authorization", self.token_header())
            .header("Accept", Accept::Json.as_str())
            .content_type("application/json")
            .header("X-GitHub-Api-Version", API_VERSION)
            .send(body)
            .map_err(transport_error)?;
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(transport_error)?;
        Ok(Response {
            status: response.status().as_u16(),
            body: text,
        })
    }
}

fn transport_error(error: ureq::Error) -> TransportError {
    TransportError(error.to_string())
}

#[derive(Debug, Error)]
pub enum FetchError {
    #[error("GITHUB_TOKEN is not set")]
    MissingToken,
    #[error("{url} is not a valid API URL: {message}")]
    ApiUrl { url: String, message: String },
    #[error("{repo} is not an OWNER/REPO name")]
    InvalidRepo { repo: String },
    #[error("cannot read event file {file}: {source}")]
    EventIo {
        file: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{file}: the event is not about a pull request")]
    NotAPullRequest { file: String },
    #[error("{target}: HTTP {status}: {message}")]
    Http {
        target: String,
        status: u16,
        message: String,
    },
    #[error("{target}: {message}")]
    Transport { target: String, message: String },
    #[error("{target}: {json_path}: {message}")]
    Decode {
        target: String,
        json_path: String,
        message: String,
    },
    #[error("{target}: GraphQL error: {message}")]
    Graphql { target: String, message: String },
    #[error("no pull request template in {repo} or {org}/.github")]
    TemplateNotFound { repo: String, org: String },
}

#[derive(Debug, Deserialize)]
struct Pull {
    number: u64,
    title: String,
    body: Option<String>,
    draft: bool,
    labels: Vec<Label>,
    base: GitRef,
    head: GitRef,
    additions: u32,
    deletions: u32,
    changed_files: u32,
}

#[derive(Debug, Deserialize)]
struct Label {
    name: String,
}

#[derive(Debug, Deserialize)]
struct GitRef {
    #[serde(rename = "ref")]
    name: String,
    sha: String,
}

#[derive(Debug, Deserialize)]
struct Commit {
    commit: CommitInfo,
}

#[derive(Debug, Deserialize)]
struct CommitInfo {
    message: String,
}

#[derive(Debug, Deserialize)]
struct ContentsEntry {
    name: String,
    path: String,
    #[serde(rename = "type")]
    kind: String,
}

impl ContentsEntry {
    fn is_template(&self) -> bool {
        self.kind == "file"
            && TEMPLATE_NAMES
                .iter()
                .any(|name| self.name.eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Deserialize)]
struct Graphql<T> {
    data: Option<T>,
    errors: Option<Vec<GraphqlError>>,
}

#[derive(Debug, Deserialize)]
struct GraphqlError {
    message: String,
}

#[derive(Debug, Deserialize)]
struct RepositoryLookup {
    repository: Option<PullRequestLookup>,
}

#[derive(Debug, Deserialize)]
struct PullRequestLookup {
    #[serde(rename = "pullRequest")]
    pull_request: Option<ClosingIssues>,
}

#[derive(Debug, Deserialize)]
struct ClosingIssues {
    #[serde(rename = "closingIssuesReferences")]
    references: ClosingIssueNodes,
}

#[derive(Debug, Deserialize)]
struct ClosingIssueNodes {
    nodes: Vec<IssueNumber>,
}

#[derive(Debug, Deserialize)]
struct IssueNumber {
    number: u64,
}

#[derive(Debug, Deserialize)]
struct Event {
    repository: EventRepository,
    pull_request: Option<EventPullRequest>,
    issue: Option<EventIssue>,
}

#[derive(Debug, Deserialize)]
struct EventRepository {
    full_name: String,
}

#[derive(Debug, Deserialize)]
struct EventPullRequest {
    number: u64,
}

#[derive(Debug, Deserialize)]
struct EventIssue {
    number: u64,
    pull_request: Option<serde_json::Value>,
}

impl Event {
    fn pull_request_number(&self) -> Option<u64> {
        match (&self.pull_request, &self.issue) {
            (Some(pull_request), _) => Some(pull_request.number),
            (None, Some(issue)) if issue.pull_request.is_some() => Some(issue.number),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct GitHub<T> {
    api_url: Url,
    transport: T,
}

impl GitHub<UreqTransport> {
    pub fn from_env() -> Result<Self, FetchError> {
        let token = env::var("GITHUB_TOKEN")
            .ok()
            .filter(|token| !token.is_empty())
            .ok_or(FetchError::MissingToken)?;
        let api_url =
            env::var("GITHUB_API_URL").unwrap_or_else(|_| "https://api.github.com".to_string());
        Self::new(&api_url, UreqTransport::new(token))
    }
}

impl<T: Transport> GitHub<T> {
    pub fn new(api_url: &str, transport: T) -> Result<Self, FetchError> {
        let api_url = Url::parse(api_url).map_err(|error| FetchError::ApiUrl {
            url: api_url.to_string(),
            message: error.to_string(),
        })?;
        let github = Self { api_url, transport };
        github.endpoint(&[], &[])?;
        Ok(github)
    }

    pub fn pull_request(&self, repo: &str, number: u64) -> Result<PullRequest, FetchError> {
        let (owner, name) = split_repo(repo)?;
        let pull: Pull = self.get_json(
            &self.endpoint(&["repos", owner, name, "pulls", &number.to_string()], &[])?,
        )?;
        let commit_subjects = self.commit_subjects(owner, name, number)?;
        let closing_issues = self.closing_issues(owner, name, number)?;
        let Pull {
            number,
            title,
            body,
            draft,
            labels,
            base,
            head,
            additions,
            deletions,
            changed_files,
        } = pull;
        let GitRef {
            name: base_ref,
            sha: base_sha,
        } = base;
        let GitRef {
            name: head_ref,
            sha: head_sha,
        } = head;
        let template = self.template_in(repo)?;
        let org_template = self.template_in(&format!("{owner}/.github"))?;
        let (template, org_template) = match (template, org_template) {
            (Some(template), org_template) => (template, org_template),
            (None, Some(org_template)) => (org_template.clone(), Some(org_template)),
            (None, None) => {
                return Err(FetchError::TemplateNotFound {
                    repo: repo.to_string(),
                    org: owner.to_string(),
                });
            }
        };
        Ok(PullRequest {
            repo: repo.to_string(),
            number,
            title,
            body: body.unwrap_or_default(),
            labels: labels.into_iter().map(|label| label.name).collect(),
            draft,
            base: Ref {
                name: base_ref,
                sha: base_sha,
            },
            head: Ref {
                name: head_ref,
                sha: head_sha,
            },
            additions,
            deletions,
            changed_files,
            commit_subjects,
            closing_issues,
            template,
            org_template,
        })
    }

    fn commit_subjects(
        &self,
        owner: &str,
        name: &str,
        number: u64,
    ) -> Result<Vec<String>, FetchError> {
        let mut subjects = Vec::new();
        let mut page = 1;
        loop {
            let url = self.endpoint(
                &[
                    "repos",
                    owner,
                    name,
                    "pulls",
                    &number.to_string(),
                    "commits",
                ],
                &[("per_page", PAGE_SIZE), ("page", page)],
            )?;
            let commits: Vec<Commit> = self.get_json(&url)?;
            let last_page = commits.len() < PAGE_SIZE;
            subjects.extend(commits.into_iter().map(|commit| {
                commit
                    .commit
                    .message
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string()
            }));
            if last_page {
                return Ok(subjects);
            }
            page += 1;
        }
    }

    fn closing_issues(&self, owner: &str, name: &str, number: u64) -> Result<Vec<u64>, FetchError> {
        let url = self.endpoint(&["graphql"], &[])?;
        let body = serde_json::json!({
            "query": CLOSING_ISSUES_QUERY,
            "variables": { "owner": owner, "name": name, "number": number },
        })
        .to_string();
        let response = self.send(&url, self.transport.post_json(url.as_str(), &body))?;
        let response: Graphql<RepositoryLookup> = decode(&url, &response.body)?;
        let lookup = response
            .data
            .and_then(|data| data.repository)
            .and_then(|repository| repository.pull_request);
        let messages = response
            .errors
            .unwrap_or_default()
            .into_iter()
            .map(|error| error.message)
            .collect::<Vec<_>>();
        let graphql_error = |message: String| FetchError::Graphql {
            target: url.to_string(),
            message,
        };
        let closing = match (lookup, messages.is_empty()) {
            (Some(closing), true) => closing,
            (None, true) => return Err(graphql_error("the pull request is not found".to_string())),
            (_, false) => return Err(graphql_error(messages.join(", "))),
        };
        Ok(closing
            .references
            .nodes
            .into_iter()
            .map(|issue| issue.number)
            .collect())
    }

    fn template_in(&self, repo: &str) -> Result<Option<String>, FetchError> {
        let (owner, name) = split_repo(repo)?;
        for location in TEMPLATE_LOCATIONS {
            let mut path = vec!["repos", owner, name, "contents"];
            if !location.is_empty() {
                path.push(location);
            }
            let Some(entries) =
                self.get_optional::<Vec<ContentsEntry>>(&self.endpoint(&path, &[])?)?
            else {
                continue;
            };
            let Some(entry) = entries.iter().find(|entry| entry.is_template()) else {
                continue;
            };
            let mut path = vec!["repos", owner, name, "contents"];
            path.extend(entry.path.split('/'));
            return Ok(Some(self.get(&self.endpoint(&path, &[])?, Accept::Raw)?));
        }
        Ok(None)
    }

    fn endpoint(&self, path: &[&str], query: &[(&str, usize)]) -> Result<Url, FetchError> {
        let mut url = self.api_url.clone();
        url.path_segments_mut()
            .map_err(|_| FetchError::ApiUrl {
                url: self.api_url.to_string(),
                message: "the URL cannot hold a path".to_string(),
            })?
            .pop_if_empty()
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(query.iter().map(|(key, value)| (*key, value.to_string())));
        }
        Ok(url)
    }

    fn get(&self, url: &Url, accept: Accept) -> Result<String, FetchError> {
        Ok(self
            .send(url, self.transport.get(url.as_str(), accept))?
            .body)
    }

    fn get_json<D: serde::de::DeserializeOwned>(&self, url: &Url) -> Result<D, FetchError> {
        decode(url, &self.get(url, Accept::Json)?)
    }

    fn get_optional<D: serde::de::DeserializeOwned>(
        &self,
        url: &Url,
    ) -> Result<Option<D>, FetchError> {
        match self.get_json(url) {
            Ok(value) => Ok(Some(value)),
            Err(FetchError::Http { status: 404, .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn send(
        &self,
        url: &Url,
        outcome: Result<Response, TransportError>,
    ) -> Result<Response, FetchError> {
        let response = outcome.map_err(|error| FetchError::Transport {
            target: url.to_string(),
            message: error.0,
        })?;
        if response.status >= 400 {
            return Err(FetchError::Http {
                target: url.to_string(),
                status: response.status,
                message: status_message(&response.body),
            });
        }
        Ok(response)
    }
}

pub fn event_target(path: impl AsRef<Path>) -> Result<EventTarget, FetchError> {
    let file = path.as_ref().display().to_string();
    let text = fs::read_to_string(path.as_ref()).map_err(|source| FetchError::EventIo {
        file: file.clone(),
        source,
    })?;
    let event: Event = decode(&file, &text)?;
    let number = event
        .pull_request_number()
        .ok_or(FetchError::NotAPullRequest { file: file.clone() })?;
    Ok(EventTarget {
        repo: event.repository.full_name,
        number,
    })
}

fn split_repo(repo: &str) -> Result<(&str, &str), FetchError> {
    let parts = repo.split('/').collect::<Vec<_>>();
    match parts.as_slice() {
        [owner, name] if is_repo_part(owner) && is_repo_part(name) => Ok((owner, name)),
        _ => Err(FetchError::InvalidRepo {
            repo: repo.to_string(),
        }),
    }
}

fn is_repo_part(part: &str) -> bool {
    !part.is_empty()
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn decode<D: serde::de::DeserializeOwned>(
    target: impl fmt::Display,
    text: &str,
) -> Result<D, FetchError> {
    let target = target.to_string();
    let value =
        serde_json::from_str::<serde_json::Value>(text).map_err(|error| FetchError::Decode {
            target: target.clone(),
            json_path: "$".to_string(),
            message: error.to_string(),
        })?;
    serde_path_to_error::deserialize(value).map_err(|error| {
        let message = error.inner().to_string();
        let path = error.path().to_string();
        let path = path.strip_prefix('.').unwrap_or(&path);
        let missing = message
            .strip_prefix("missing field `")
            .and_then(|rest| rest.strip_suffix('`'));
        let json_path = match (path.is_empty(), missing) {
            (true, None) => "$".to_string(),
            (true, Some(field)) => format!("$.{field}"),
            (false, None) => format!("$.{path}"),
            (false, Some(field)) => format!("$.{path}.{field}"),
        };
        FetchError::Decode {
            target,
            json_path,
            message,
        }
    })
}

fn status_message(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(|message| message.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.to_string())
}
