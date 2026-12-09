use prlint::finding::{Finding, Location};
use serde_json::json;

#[test]
fn finding_serializes_without_a_location() {
    let finding = Finding {
        rule: "title.max-length".to_string(),
        message: "title is 80 characters, the limit is 72".to_string(),
        location: None,
    };

    let value = serde_json::to_value(&finding).expect("finding should serialize");

    assert_eq!(
        value,
        json!({
            "rule": "title.max-length",
            "message": "title is 80 characters, the limit is 72",
        })
    );
}

#[test]
fn finding_serializes_with_a_location() {
    let finding = Finding {
        rule: "body.section-empty".to_string(),
        message: "section `Why` only holds the template placeholder".to_string(),
        location: Some(Location {
            file: "pull_request_template.md".to_string(),
            line: 3,
        }),
    };

    let value = serde_json::to_value(&finding).expect("finding should serialize");

    assert_eq!(
        value,
        json!({
            "rule": "body.section-empty",
            "message": "section `Why` only holds the template placeholder",
            "location": { "file": "pull_request_template.md", "line": 3 },
        })
    );
}
