use crate::config::{Body, TemplateMode};
use crate::finding::{Finding, Location};
use crate::github::PullRequest;

pub const BODY_FILE: &str = "pull_request_body.md";

#[derive(Debug)]
struct Heading {
    level: usize,
    text: String,
    line: u32,
    start: usize,
    end: usize,
}

impl Heading {
    fn marked(&self) -> String {
        format!("{} {}", "#".repeat(self.level), self.text)
    }
}

#[derive(Debug)]
struct Section {
    heading: Heading,
    content: String,
}

pub fn lint(policy: &Body, pull_request: &PullRequest) -> Vec<Finding> {
    let blank = |template: &&str| template.trim().is_empty();
    let template = match policy.template {
        TemplateMode::Repo => Some(pull_request.template.as_str())
            .filter(|template| !blank(template))
            .or(pull_request.org_template.as_deref()),
        TemplateMode::Org => pull_request.org_template.as_deref(),
    }
    .filter(|template| !blank(template));
    let required = template.map_or_else(Vec::new, |template| sections(template, |_| true));
    let unresolved = match (template, required.is_empty()) {
        (None, _) => Some(format!(
            "the {} template is missing",
            match policy.template {
                TemplateMode::Repo => "repository",
                TemplateMode::Org => "org",
            }
        )),
        (Some(_), true) => Some("the template has no headings".to_string()),
        (Some(_), false) => None,
    };
    if let Some(unresolved) = unresolved {
        return vec![finding(
            "body/template/missing",
            format!("{unresolved}: the required body sections cannot be resolved"),
            None,
        )];
    }
    let deepest = required
        .iter()
        .map(|section| section.heading.level)
        .max()
        .unwrap_or(0);
    let required_heading = |heading: &Heading| {
        required
            .iter()
            .any(|section| section.heading.marked() == heading.marked())
    };
    let is_section = |heading: &Heading| heading.level <= deepest;
    let mut outline = sections(&pull_request.body, is_section);
    outline.retain(|section| is_section(&section.heading));
    let mut findings = Vec::new();
    let mut present: Vec<Option<usize>> = Vec::with_capacity(required.len());
    let mut cursor = 0;
    for section in &required {
        let name = &section.heading.text;
        let wanted = section.heading.marked();
        let at = outline[cursor..]
            .iter()
            .position(|found| found.heading.marked() == wanted)
            .map(|at| at + cursor);
        match at {
            Some(at) => {
                present.push(Some(at));
                cursor = at + 1;
            }
            None => {
                let line = match present.iter().flatten().last() {
                    Some(&at) => outline
                        .get(at + 1)
                        .map_or(pull_request.body.lines().count() as u32 + 1, |next| {
                            next.heading.line
                        }),
                    None => outline.first().map_or(1, |next| next.heading.line),
                };
                let earlier = outline[..cursor]
                    .iter()
                    .find(|found| found.heading.marked() == wanted);
                present.push(None);
                findings.push(match earlier {
                    Some(earlier) => finding(
                        "body/sections/order",
                        format!(
                            "section `{name}` at line {} is out of order: the template places it after `{}`",
                            earlier.heading.line,
                            required[present.len() - 2].heading.text
                        ),
                        Some(earlier.heading.line),
                    ),
                    None => finding(
                        "body/sections/missing",
                        format!("section `{name}` is missing: the template requires `{wanted}`"),
                        Some(line),
                    ),
                });
            }
        }
    }
    for (section, found) in required.iter().zip(present) {
        let Some(at) = found else {
            continue;
        };
        let found = &outline[at];
        let name = &section.heading.text;
        let Some(text) = filled(&found.content, &section.content) else {
            findings.push(finding(
                "body/sections/empty",
                format!(
                    "section `{name}` is empty: HTML comments and the template placeholder do not count"
                ),
                Some(found.heading.line),
            ));
            continue;
        };
        let minimum = policy
            .sections
            .min_length
            .get(name.as_str())
            .or_else(|| policy.sections.min_length.get(&found.heading.marked()));
        let length = text.chars().count();
        if let Some(minimum) = minimum.filter(|minimum| length < **minimum as usize) {
            findings.push(finding(
                "body/sections/min-length",
                format!("section `{name}` holds {length} characters, the minimum is {minimum}"),
                Some(found.heading.line),
            ));
        }
    }
    findings.extend(
        outline
            .iter()
            .filter(|found| !required_heading(&found.heading))
            .map(|found| {
                finding(
                    "body/sections/unexpected",
                    format!("heading `{}` is not in the template", found.heading.text),
                    Some(found.heading.line),
                )
            }),
    );
    findings
}

fn filled<'a>(content: &'a str, placeholder: &str) -> Option<&'a str> {
    if content.is_empty() || content == placeholder {
        return None;
    }
    Some(
        content
            .strip_prefix(placeholder)
            .map_or(content, str::trim_start),
    )
}

fn sections(source: &str, boundary: impl Fn(&Heading) -> bool) -> Vec<Section> {
    let mut sections = headings(source)
        .into_iter()
        .map(|heading| Section {
            content: String::new(),
            heading,
        })
        .collect::<Vec<_>>();
    let mut end = source.len();
    for section in sections.iter_mut().rev() {
        if boundary(&section.heading) {
            section.content = strip_comments(&source[section.heading.end..end])
                .trim()
                .to_string();
            end = section.heading.start;
        }
    }
    sections
}

fn headings(source: &str) -> Vec<Heading> {
    let comments = comments(source);
    let mut headings = Vec::new();
    let mut start = 0;
    for (index, line) in source.split('\n').enumerate() {
        let commented = comments
            .iter()
            .any(|&(from, to)| from <= start && start < to);
        let heading = (!commented).then(|| atx_heading(line)).flatten();
        if let Some((level, text)) = heading {
            headings.push(Heading {
                level,
                text,
                line: index as u32 + 1,
                start,
                end: start + line.len(),
            });
        }
        start += line.len() + 1;
    }
    headings
}

fn atx_heading(line: &str) -> Option<(usize, String)> {
    let line = line.trim_end();
    let rest = line.trim_start_matches(' ');
    let level = rest.len() - rest.trim_start_matches('#').len();
    let after = &rest[level..];
    if line.len() - rest.len() > 3 || !(1..=6).contains(&level) || !after.starts_with(' ') {
        return None;
    }
    let text = after.trim();
    (!text.is_empty()).then(|| (level, text.to_string()))
}

fn comments(source: &str) -> Vec<(usize, usize)> {
    let mut comments = Vec::new();
    let mut rest = source;
    while let Some(open) = rest.find("<!--") {
        let from = open + (source.len() - rest.len());
        let to = rest[open + 4..]
            .find("-->")
            .map_or(source.len(), |close| from + 4 + close + 3);
        comments.push((from, to));
        rest = &source[to..];
    }
    comments
}

fn strip_comments(source: &str) -> String {
    let mut text = String::new();
    let mut last = 0;
    for &(from, to) in &comments(source) {
        text.push_str(&source[last..from]);
        last = to;
    }
    text.push_str(&source[last..]);
    text
}

fn finding(rule: &str, message: String, line: Option<u32>) -> Finding {
    Finding {
        rule: rule.to_string(),
        message,
        location: line.map(|line| Location {
            file: BODY_FILE.to_string(),
            line,
        }),
    }
}
