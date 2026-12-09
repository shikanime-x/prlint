use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use prlint::body::{BODY_FILE, lint};
use prlint::config::{Body, Sections, TemplateMode};
use prlint::github::{PullRequest, Ref};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
const ORG_TEMPLATE: &str = "rental-hunt-3/GET_repos__shikanime-x__.github__contents__.github__PULL_REQUEST_TEMPLATE.md.raw";
const GHVFS_TEMPLATE: &str =
    "ghvfs-24/GET_repos__shikanime-x__ghvfs__contents__.github__pull_request_template.md.raw";

const TEMPLATE: &str = "# Why\n\n<!-- Why now: the drift, risk, or pain this closes. -->\n\n## What\n\n<!-- One-line summary, then bullet the delivered scope. -->\n\n## Verification\n\n<!-- How this was proven. -->\n\n## References\n\nRelated: <!-- full issue URL -->\n";

const FILLED: &str = "# Why\n\nThe drift check skips repositories without a template.\n\n## What\n\n- Add the body template rules\n\n## Verification\n\n- `cargo test`: 13 passed, 0 failed\n\n## References\n\nRelated: https://github.com/shikanime-x/prlint/issues/5\n";

fn policy(template: TemplateMode, min_length: &[(&str, u32)]) -> Body {
    Body {
        template,
        sections: Sections {
            min_length: min_length
                .iter()
                .map(|(name, minimum)| (name.to_string(), *minimum))
                .collect::<BTreeMap<_, _>>(),
        },
    }
}

fn pull_request(body: &str, template: &str, org_template: Option<&str>) -> PullRequest {
    PullRequest {
        repo: "shikanime-x/prlint".to_string(),
        number: 16,
        title: "Add the pull request input adapter".to_string(),
        body: body.to_string(),
        labels: Vec::new(),
        draft: false,
        base: Ref {
            name: "main".to_string(),
            sha: String::new(),
        },
        head: Ref {
            name: "feat/body-rules".to_string(),
            sha: String::new(),
        },
        additions: 0,
        deletions: 0,
        changed_files: 0,
        commit_subjects: Vec::new(),
        closing_issues: Vec::new(),
        template: template.to_string(),
        org_template: org_template.map(str::to_string),
    }
}

fn org(body: &str, min_length: &[(&str, u32)]) -> Vec<(String, String, Option<u32>)> {
    let findings = lint(
        &policy(TemplateMode::Org, min_length),
        &pull_request(body, "", Some(TEMPLATE)),
    );
    findings
        .into_iter()
        .map(|finding| {
            let line = finding.location.map(|location| {
                assert_eq!(location.file, BODY_FILE);
                location.line
            });
            (finding.rule, finding.message, line)
        })
        .collect()
}

fn fixture(path: &str) -> String {
    fs::read_to_string(Path::new(FIXTURES).join(path)).expect("the template fixture should exist")
}

#[test]
fn org_template_sections_are_required_in_that_order() {
    let template = fixture(ORG_TEMPLATE);
    let findings = lint(
        &policy(TemplateMode::Org, &[]),
        &pull_request("", "", Some(&template)),
    );
    let findings = findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        findings,
        [
            "section `Why` is missing: the template requires `# Why`",
            "section `What` is missing: the template requires `## What`",
            "section `Verification` is missing: the template requires `## Verification`",
            "section `References` is missing: the template requires `## References`",
        ]
    );
}

#[test]
fn missing_section_is_named_with_its_expected_line() {
    let findings = org(
        "# Why\n\nText.\n\n## What\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
        &[],
    );

    assert_eq!(
        findings,
        [(
            "body/sections/missing".to_string(),
            "section `Verification` is missing: the template requires `## Verification`"
                .to_string(),
            Some(9),
        )]
    );
    assert_eq!(
        org(
            "# Why\n\nText.\n\n## What\n\nText.\n\n## Verification\n\nText.\n",
            &[],
        ),
        [(
            "body/sections/missing".to_string(),
            "section `References` is missing: the template requires `## References`".to_string(),
            Some(12),
        )]
    );
}

#[test]
fn renamed_section_is_reported_as_missing_at_its_line() {
    let findings = org(
        "# Why\n\nText.\n\n## What changed\n\nText.\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
        &[],
    );

    assert_eq!(
        findings,
        [
            (
                "body/sections/missing".to_string(),
                "section `What` is missing: the template requires `## What`".to_string(),
                Some(5),
            ),
            (
                "body/sections/unexpected".to_string(),
                "heading `What changed` is not in the template".to_string(),
                Some(5),
            ),
        ]
    );
}

#[test]
fn reordered_section_is_reported_as_out_of_order() {
    let findings = org(
        "## What\n\nText.\n\n# Why\n\nText.\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
        &[],
    );

    assert_eq!(
        findings,
        [(
            "body/sections/order".to_string(),
            "section `What` at line 1 is out of order: the template places it after `Why`"
                .to_string(),
            Some(1),
        )]
    );
}

#[test]
fn empty_section_is_named_with_its_line() {
    let findings = org(
        "# Why\n\nText.\n\n## What\n\n\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
        &[],
    );

    assert_eq!(
        findings,
        [(
            "body/sections/empty".to_string(),
            "section `What` is empty: HTML comments and the template placeholder do not count"
                .to_string(),
            Some(5),
        )]
    );
}

#[test]
fn html_comments_do_not_count_as_content() {
    let findings = org(
        "# Why\n\n<!--\nText.\nMore text.\n-->\n\n## What\n\nText. <!-- a note -->\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
        &[],
    );

    assert_eq!(
        findings,
        [(
            "body/sections/empty".to_string(),
            "section `Why` is empty: HTML comments and the template placeholder do not count"
                .to_string(),
            Some(1),
        )]
    );
}

#[test]
fn verbatim_template_copy_fails() {
    let findings = org(TEMPLATE, &[]);

    assert_eq!(
        findings
            .iter()
            .map(|(rule, message, line)| (rule.as_str(), message.as_str(), *line))
            .collect::<Vec<_>>(),
        [
            (
                "body/sections/empty",
                "section `Why` is empty: HTML comments and the template placeholder do not count",
                Some(1)
            ),
            (
                "body/sections/empty",
                "section `What` is empty: HTML comments and the template placeholder do not count",
                Some(5)
            ),
            (
                "body/sections/empty",
                "section `Verification` is empty: HTML comments and the template placeholder do not count",
                Some(9)
            ),
            (
                "body/sections/empty",
                "section `References` is empty: HTML comments and the template placeholder do not count",
                Some(13)
            ),
        ]
    );
}

#[test]
fn filled_body_passes() {
    let findings = org(
        FILLED,
        &[
            ("Why", 20),
            ("What", 20),
            ("Verification", 20),
            ("References", 10),
        ],
    );

    assert_eq!(findings, []);
}

#[test]
fn min_length_fails_a_short_section() {
    let findings = org(FILLED, &[("Why", 70)]);

    assert_eq!(
        findings,
        [(
            "body/sections/min-length".to_string(),
            "section `Why` holds 54 characters, the minimum is 70".to_string(),
            Some(1),
        )]
    );
}

#[test]
fn min_length_passes_a_long_enough_section() {
    let findings = org(FILLED, &[("Why", 54), ("What", 29), ("References", 46)]);

    assert_eq!(findings, []);
}

#[test]
fn repo_template_wins_over_the_org_template() {
    let org_template = fixture(ORG_TEMPLATE);
    let template = fixture(GHVFS_TEMPLATE);
    let body = "# Why\n\nText.\n\n## What\n\nText.\n\n## References\n\nRelated: https://github.com/shikanime-x/ghvfs/issues/1\n";
    let pull_request = pull_request(body, &template, Some(&org_template));

    assert!(lint(&policy(TemplateMode::Repo, &[]), &pull_request).is_empty());
    assert_eq!(
        lint(&policy(TemplateMode::Org, &[]), &pull_request)
            .iter()
            .map(|finding| finding.message.as_str())
            .collect::<Vec<_>>(),
        ["section `Verification` is missing: the template requires `## Verification`"]
    );
}

#[test]
fn missing_template_is_a_finding() {
    let no_org_template = pull_request(FILLED, TEMPLATE, None);
    let empty = pull_request(FILLED, "", Some(""));
    let blank = pull_request(FILLED, " ", None);

    assert_eq!(
        lint(&policy(TemplateMode::Org, &[]), &no_org_template)
            .iter()
            .map(|finding| (finding.rule.as_str(), finding.message.as_str()))
            .collect::<Vec<_>>(),
        [(
            "body/template/missing",
            "the org template is missing: the required body sections cannot be resolved",
        )]
    );
    assert_eq!(
        lint(&policy(TemplateMode::Repo, &[]), &empty)
            .iter()
            .map(|finding| (finding.rule.as_str(), finding.message.as_str()))
            .collect::<Vec<_>>(),
        [(
            "body/template/missing",
            "the repository template is missing: the required body sections cannot be resolved",
        )]
    );
    assert_eq!(
        lint(&policy(TemplateMode::Repo, &[]), &blank)
            .iter()
            .map(|finding| finding.message.as_str())
            .collect::<Vec<_>>(),
        ["the repository template is missing: the required body sections cannot be resolved"]
    );
    assert_eq!(
        lint(
            &policy(TemplateMode::Org, &[]),
            &pull_request(FILLED, TEMPLATE, None)
        )
        .iter()
        .map(|finding| finding.message.as_str())
        .collect::<Vec<_>>(),
        ["the org template is missing: the required body sections cannot be resolved"]
    );
    assert_eq!(
        lint(
            &policy(TemplateMode::Repo, &[]),
            &pull_request(FILLED, "No headings here.", Some(TEMPLATE))
        )
        .iter()
        .map(|finding| finding.message.as_str())
        .collect::<Vec<_>>(),
        ["the template has no headings: the required body sections cannot be resolved"]
    );
}

#[test]
fn sub_headings_count_towards_their_section() {
    let findings = org(
        "# Why\n\n## What\n\nText.\n\n### Detail\n\nMore text.\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
        &[("What", 30)],
    );

    assert_eq!(
        findings,
        [
            (
                "body/sections/empty".to_string(),
                "section `Why` is empty: HTML comments and the template placeholder do not count"
                    .to_string(),
                Some(1),
            ),
            (
                "body/sections/min-length".to_string(),
                "section `What` holds 29 characters, the minimum is 30".to_string(),
                Some(3),
            ),
        ]
    );
    assert_eq!(org(FILLED, &[("What", 29), ("## References", 46)]), []);
}

#[test]
fn repo_mode_falls_back_to_the_org_template() {
    let findings = lint(
        &policy(TemplateMode::Repo, &[("Why", 54), ("References", 46)]),
        &pull_request(FILLED, "", Some(TEMPLATE)),
    );

    assert_eq!(findings, []);
}

#[test]
fn unexpected_heading_is_reported_at_its_line() {
    let body = FILLED.replace("## Verification", "## Notes\n\nText.\n\n## Verification");

    assert_eq!(
        org(&body, &[]),
        [(
            "body/sections/unexpected".to_string(),
            "heading `Notes` is not in the template".to_string(),
            Some(9),
        )]
    );
}

#[test]
fn unexpected_section_content_stays_out_of_the_previous_section() {
    let body = "# Why\n\nText.\n\n## Notes\n\nA long note that must not count towards the `Why` section at all.\n\n## What\n\nText.\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n";

    assert_eq!(
        org(body, &[("Why", 30)]),
        [
            (
                "body/sections/min-length".to_string(),
                "section `Why` holds 5 characters, the minimum is 30".to_string(),
                Some(1),
            ),
            (
                "body/sections/unexpected".to_string(),
                "heading `Notes` is not in the template".to_string(),
                Some(5),
            ),
        ]
    );
}

#[test]
fn body_matching_the_template_headings_passes() {
    assert_eq!(org(FILLED, &[]), []);
    assert_eq!(org(FILLED, &[("Why", 54), ("References", 46)]), []);
}

#[test]
fn unexpected_headings_are_reported_in_document_order() {
    let body = FILLED
        .replace("## Verification", "## Notes\n\nText.\n\n## Verification")
        .replace("## References", "## Changelog\n\nText.\n\n## References");

    assert_eq!(
        org(&body, &[]),
        [
            (
                "body/sections/unexpected".to_string(),
                "heading `Notes` is not in the template".to_string(),
                Some(9),
            ),
            (
                "body/sections/unexpected".to_string(),
                "heading `Changelog` is not in the template".to_string(),
                Some(17),
            ),
        ]
    );
}

#[test]
fn unexpected_heading_between_required_sections_keeps_their_order() {
    let body = "# Why\n\nText.\n\n## Notes\n\nText.\n\n## What\n\nText.\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n";

    assert_eq!(
        org(body, &[]),
        [(
            "body/sections/unexpected".to_string(),
            "heading `Notes` is not in the template".to_string(),
            Some(5),
        )]
    );
    assert_eq!(
        org(
            "# Why\n\nText.\n\n## Notes\n\nText.\n\n## Verification\n\nText.\n\n## What\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
            &[],
        ),
        [
            (
                "body/sections/order".to_string(),
                "section `Verification` at line 9 is out of order: the template places it after `What`"
                    .to_string(),
                Some(9),
            ),
            (
                "body/sections/unexpected".to_string(),
                "heading `Notes` is not in the template".to_string(),
                Some(5),
            ),
        ]
    );
    assert_eq!(
        org(
            "# Why\n\nText.\n\n## Notes\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
            &[],
        )
        .iter()
        .map(|(rule, _, line)| (rule.as_str(), *line))
        .collect::<Vec<_>>(),
        [
            ("body/sections/missing", Some(5)),
            ("body/sections/missing", Some(5)),
            ("body/sections/unexpected", Some(5)),
        ]
    );
}

#[test]
fn deep_sub_heading_under_a_section_is_not_unexpected() {
    let body = FILLED.replace(
        "- Add the body template rules",
        "- Add the body template rules\n\n#### Detail\n\nMore text.",
    );

    assert_eq!(org(&body, &[]), []);
}

#[test]
fn sub_heading_repeating_a_template_heading_is_not_the_section() {
    let body = "# Why\n\n### What\n\nText.\n\n## What\n\nText.\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n";

    assert_eq!(org(body, &[]), []);
    assert_eq!(
        org(
            "# Why\n\n### What\n\nText.\n\n## Verification\n\nText.\n\n## References\n\nRelated: https://x.test/1\n",
            &[],
        ),
        [(
            "body/sections/missing".to_string(),
            "section `What` is missing: the template requires `## What`".to_string(),
            Some(7),
        )]
    );
}

#[test]
fn heading_at_or_shallower_than_the_deepest_template_heading_is_a_section() {
    let lint_against = |body: &str, template: &str| {
        lint(
            &policy(TemplateMode::Org, &[]),
            &pull_request(body, "", Some(template)),
        )
        .into_iter()
        .map(|finding| {
            let line = finding.location.map(|location| {
                assert_eq!(location.file, BODY_FILE);
                location.line
            });
            (finding.rule, finding.message, line)
        })
        .collect::<Vec<_>>()
    };

    assert_eq!(
        lint_against(
            "# Summary\n\nText.\n\n## Before\n\nText.\n\n## After\n\nText.\n",
            "## Before\n\n<!-- a -->\n\n## After\n\n<!-- b -->\n",
        ),
        [(
            "body/sections/unexpected".to_string(),
            "heading `Summary` is not in the template".to_string(),
            Some(1),
        )]
    );
    assert_eq!(
        lint_against(
            "## Added\n\nText.\n\n### Changed\n\nText.\n\n#### Note\n\nText.\n",
            "### Added\n\n<!-- a -->\n\n### Changed\n\n<!-- b -->\n",
        ),
        [
            (
                "body/sections/missing".to_string(),
                "section `Added` is missing: the template requires `### Added`".to_string(),
                Some(1),
            ),
            (
                "body/sections/unexpected".to_string(),
                "heading `Added` is not in the template".to_string(),
                Some(1),
            ),
        ]
    );
}
