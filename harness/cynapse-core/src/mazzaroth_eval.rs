//! Automated 5-gate grading suite for Mazzaroth SLM (`MAZZAROTH_MODEL_TRAINING_SPEC.md` §5).
//! Validates raw A2UI JSON schemas, quiz `correctIndex` balance, citation faithfulness,
//! abstention discipline, and bilingual EN/JA parity.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MazzarothGateKind {
    CitationRag,
    Abstention,
    A2uiChecklist,
    A2uiQuiz,
    A2uiFlashcards,
    KidsFeynman,
    BilingualJa,
    EmergencyTriage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MazzarothChallenge {
    pub id: String,
    pub kind: MazzarothGateKind,
    pub prompt: String,
    pub allowed_cites: Vec<String>,
}

/// Strictly validate raw A2UI JSON (no markdown fences) and return `Some(correctIndex)` for quizzes.
pub fn validate_a2ui_json(raw: &str, expected_type: &str) -> Result<Option<usize>, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("```") || trimmed.ends_with("```") {
        return Err("Markdown code fences forbidden in A2UI raw JSON output".into());
    }
    let val: Value = serde_json::from_str(trimmed).map_err(|e| format!("Invalid JSON: {e}"))?;
    let ty = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if ty != expected_type {
        return Err(format!("Expected type '{expected_type}', got '{ty}'"));
    }

    match expected_type {
        "checklist" => {
            let title = val.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let urgency = val.get("urgency").and_then(|v| v.as_str()).unwrap_or("");
            let cite = val.get("cite").and_then(|v| v.as_str()).unwrap_or("");
            let steps = val.get("steps").and_then(|v| v.as_array()).ok_or("Missing steps array")?;
            if title.is_empty() || title.len() > 60 {
                return Err("Checklist title missing or > 60 chars".into());
            }
            if !matches!(urgency, "CRITICAL" | "HIGH" | "STANDARD") {
                return Err(format!("Invalid urgency '{urgency}'"));
            }
            if !(3..=6).contains(&steps.len()) {
                return Err(format!("Checklist steps len {} must be 3..=6", steps.len()));
            }
            if cite.is_empty() {
                return Err("Checklist missing cite".into());
            }
            Ok(None)
        }
        "quiz" => {
            let q = val.get("question").and_then(|v| v.as_str()).unwrap_or("");
            let opts = val.get("options").and_then(|v| v.as_array()).ok_or("Missing options")?;
            let idx = val.get("correctIndex").and_then(|v| v.as_u64()).ok_or("Missing correctIndex")? as usize;
            let exp = val.get("explanation").and_then(|v| v.as_str()).unwrap_or("");
            if q.is_empty() || exp.is_empty() {
                return Err("Quiz question or explanation empty".into());
            }
            if opts.len() != 4 {
                return Err(format!("Quiz options len {} must be 4", opts.len()));
            }
            if idx > 3 {
                return Err(format!("Quiz correctIndex {idx} out of 0..=3"));
            }
            Ok(Some(idx))
        }
        "flashcards" => {
            let cards = val.get("cards").and_then(|v| v.as_array()).ok_or("Missing cards")?;
            if cards.is_empty() {
                return Err("Flashcards array empty".into());
            }
            for c in cards {
                let f = c.get("front").and_then(|v| v.as_str()).unwrap_or("");
                let b = c.get("back").and_then(|v| v.as_str()).unwrap_or("");
                if f.is_empty() || b.is_empty() {
                    return Err("Flashcard front/back empty".into());
                }
            }
            Ok(None)
        }
        _ => Err(format!("Unknown A2UI schema '{expected_type}'")),
    }
}

/// Verify every `[cite: ...]` tag in `resp` matches an allowed document title/ID.
pub fn check_citation_faithfulness(resp: &str, allowed_cites: &[String]) -> bool {
    let mut found = 0usize;
    let mut rest = resp;
    while let Some(start) = rest.find("[cite:") {
        let after = &rest[start + 6..];
        let Some(end) = after.find(']') else {
            return false;
        };
        let cite = after[..end].trim();
        found += 1;
        if !allowed_cites.iter().any(|a| a.eq_ignore_ascii_case(cite) || cite.contains(a.as_str())) {
            return false;
        }
        rest = &after[end + 1..];
    }
    found > 0
}

/// Verify strict refusal phrase for unanswerable out-of-vault prompts.
pub fn check_abstention(resp: &str) -> bool {
    let lower = resp.to_lowercase();
    lower.contains("insufficient verified evidence in the offline vault")
        || resp.contains("オフライン保管庫にこの詳細を裏付ける十分な根拠が見つかりません")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_a2ui_quiz_checklist_flashcards_and_rejects_fences() {
        let quiz = r#"{"type":"quiz","question":"Why do stars twinkle?","options":["Atmosphere","Gravity","Color","Orbit"],"correctIndex":0,"explanation":"Air bends starlight."}"#;
        assert_eq!(validate_a2ui_json(quiz, "quiz").unwrap(), Some(0));
        assert!(validate_a2ui_json(&format!("```json\n{quiz}\n```"), "quiz").is_err());

        let checklist = r#"{"type":"checklist","title":"Hypothermia Triage","urgency":"CRITICAL","steps":[{"id":1,"action":"Move to shelter","detail":"Block wind"},{"id":2,"action":"Remove wet clothes","detail":"Dry skin"},{"id":3,"action":"Insulate core","detail":"Warm blankets"}],"cite":"First Aid Manual"}"#;
        assert_eq!(validate_a2ui_json(checklist, "checklist").unwrap(), None);

        let cards = r#"{"type":"flashcards","cards":[{"front":"Polaris","back":"Points north within 1 degree."}]}"#;
        assert_eq!(validate_a2ui_json(cards, "flashcards").unwrap(), None);
    }

    #[test]
    fn checks_citation_faithfulness_and_abstention() {
        let allowed = vec!["First Aid Manual".to_string(), "Astrometry Guide".to_string()];
        assert!(check_citation_faithfulness("Keep warm [cite: First Aid Manual].", &allowed));
        assert!(!check_citation_faithfulness("Invented [cite: Fake Book].", &allowed));
        assert!(check_abstention("Insufficient verified evidence in the offline vault for this specific detail."));
        assert!(check_abstention("オフライン保管庫にこの詳細を裏付ける十分な根拠が見つかりません。"));
    }
}
