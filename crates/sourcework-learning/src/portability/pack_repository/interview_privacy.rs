//! Private evaluator files, solutions, owner tokens, and interview standards
//! remain private even inside exported attempt snapshots.
use super::{invalid, json_string, parse};
use crate::practice::{
    coding::problem::PROBLEM_FILE_PATH, interview_answers::INTERVIEW_ANSWERS_FILE_PATH,
};
use serde_json::Value;
use sourcework_core::shared::error::Result;

pub(super) fn is_private_snapshot_path(path: &str) -> bool {
    let normalized = path.trim().replace('\\', "/");
    let normalized = normalized.trim_start_matches("./");
    normalized == INTERVIEW_ANSWERS_FILE_PATH || normalized == PROBLEM_FILE_PATH
}

fn private_file(value: &Value) -> bool {
    let private_role = value
        .get("role")
        .and_then(Value::as_str)
        .is_some_and(|role| {
            matches!(
                role.trim().to_ascii_lowercase().as_str(),
                "check" | "solution"
            )
        });
    let private_path = value
        .get("path")
        .and_then(Value::as_str)
        .is_some_and(is_private_snapshot_path);
    private_role || private_path
}

pub(super) fn public_snapshot(raw: &str) -> Result<String> {
    let mut value: Value = parse(raw.as_bytes())?;
    let fields = value
        .as_object_mut()
        .ok_or_else(|| invalid("A practical activity snapshot must be an object."))?;
    let mut changed = fields.remove("interviewAnswers").is_some();
    changed |= fields.remove("workspaceOwnerToken").is_some();
    if let Some(files) = fields.get_mut("files").and_then(Value::as_array_mut) {
        let count = files.len();
        files.retain(|file| !private_file(file));
        changed |= count != files.len();
    }
    if changed {
        json_string(&value)
    } else {
        Ok(raw.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn private_interview_standards_are_omitted_from_snapshots() {
        let raw = json!({"title":"Frozen interview","interviewPlan":{"companyName":"Acme"},
            "interviewAnswers":{"questions":[{"referenceAnswer":"PRIVATE_STANDARD"}]},
            "files":[{"path":INTERVIEW_ANSWERS_FILE_PATH,"content":"PRIVATE_STANDARD"},{"path":"notes.md","content":"Learner notes"}]
        }).to_string();
        let clean = public_snapshot(&raw).expect("sanitized snapshot");
        assert!(!clean.contains("PRIVATE_STANDARD"));
        assert!(!clean.contains(INTERVIEW_ANSWERS_FILE_PATH));
        assert!(
            clean.contains("Frozen interview")
                && clean.contains("Learner notes")
                && clean.contains("interviewPlan")
        );
        let unaffected = "{ \"title\": \"Existing simulation\", \"files\": [] }";
        assert_eq!(
            public_snapshot(unaffected).expect("public snapshot"),
            unaffected
        );
    }

    #[test]
    fn hidden_evaluators_solutions_problem_spec_and_owner_tokens_are_stripped() {
        let raw = json!({
            "title": "Coding exercise",
            "workspaceOwnerToken": "secret-owner-token",
            "files": [
                {"path": "solution.py", "role": "starter", "content": "def solve(): pass"},
                {"path": "README.md", "role": "reference", "content": "Public prompt"},
                {"path": "checks.py", "role": "check", "content": "HIDDEN_CHECK_SUITE"},
                {"path": "reference/solution.py", "role": "solution", "content": "REFERENCE_SOLUTION"},
                {"path": PROBLEM_FILE_PATH, "role": "reference", "content": "HIDDEN_TESTS_JSON"}
            ]
        })
        .to_string();

        let clean = public_snapshot(&raw).expect("sanitized coding snapshot");
        assert!(!clean.contains("secret-owner-token"));
        assert!(!clean.contains("workspaceOwnerToken"));
        assert!(!clean.contains("HIDDEN_CHECK_SUITE"));
        assert!(!clean.contains("REFERENCE_SOLUTION"));
        assert!(!clean.contains("HIDDEN_TESTS_JSON"));
        assert!(!clean.contains(PROBLEM_FILE_PATH));
        assert!(clean.contains("solution.py") && clean.contains("Public prompt"));

        for (private, secret) in [
            (json!({"workspaceOwnerToken": "tok", "files": []}), "tok"),
            (
                json!({"files": [{"path": "checks.py", "role": "check", "content": "x1"}]}),
                "x1",
            ),
            (
                json!({"files": [{"path": "sol.py", "role": "solution", "content": "x2"}]}),
                "x2",
            ),
            (
                json!({"files": [{"path": "./problem/problem.json", "role": "reference", "content": "x3"}]}),
                "x3",
            ),
            (
                json!({"files": [{"path": "problem\\problem.json", "role": "reference", "content": "x4"}]}),
                "x4",
            ),
        ] {
            let clean = public_snapshot(&private.to_string()).expect("sanitized snapshot");
            assert!(!clean.contains(secret), "{clean}");
        }
    }
}
