//! DENDRITE v2 — Asynchronous background memory reflection worker.
//!
//! After user/agent chat turns, this worker runs an out-of-band distillation pass
//! to extract key facts (L1) and procedural workflows (L2) from the conversation
//! history, saving them into the Dendrite graph and store without blocking live output.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::graph::{Dendrite, NodeType};
use crate::store::DendriteStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    System,
    Tool,
}

#[derive(Debug, Clone)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl Message {
    pub fn text(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
        }
    }
}

fn deterministic_reflection_id(transcript: &str) -> String {
    let mut hasher = DefaultHasher::new();
    transcript.hash(&mut hasher);
    format!("reflection_{:016x}", hasher.finish())
}

/// Mask API keys, tokens, and inline secrets before persisting hindsight lessons.
pub fn redact_secrets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_inclusive(char::is_whitespace) {
        let trimmed = word.trim();
        let is_secret = trimmed.starts_with("sk-")
            || trimmed.starts_with("ghp_")
            || trimmed.starts_with("hf_")
            || trimmed.starts_with("AKIA")
            || trimmed.to_lowercase().contains("password=")
            || trimmed.to_lowercase().contains("api_key=");
        if is_secret && trimmed.len() > 8 {
            let ws_len = word.len() - word.trim_end().len();
            out.push_str("[REDACTED]");
            out.push_str(&word[word.len() - ws_len..]);
        } else {
            out.push_str(word);
        }
    }
    out
}

/// Extract `(prompt, chosen_correction, rejected_mistake)` from user corrections or tool retries.
pub fn extract_hindsight_pair(messages: &[Message]) -> Option<(String, String, String)> {
    let correction_cues = ["instead of", "don't use", "do not use", "never use", "wrong,", "use ", "prefer "];
    for i in 1..messages.len() {
        if messages[i].role != Role::User {
            continue;
        }
        let lower = messages[i].content.to_lowercase();
        let has_cue = correction_cues.iter().any(|c| lower.contains(c));
        let prev_is_mistake = messages[i - 1].role == Role::Assistant || messages[i - 1].role == Role::Tool;
        if has_cue && prev_is_mistake && !messages[i - 1].content.trim().is_empty() {
            let prompt = messages
                .iter()
                .take(i)
                .rev()
                .find(|m| m.role == Role::User)
                .map(|m| redact_secrets(&m.content))
                .unwrap_or_else(|| "Follow user project preferences.".to_string());
            let chosen = redact_secrets(messages[i].content.trim());
            let rejected: String = redact_secrets(messages[i - 1].content.trim()).chars().take(240).collect();
            return Some((prompt, chosen, rejected));
        }
    }
    None
}

/// Quick Dream: distill `#hindsight` lessons from Dendrite into a compact `<= 900`-char rules file.
pub fn run_quick_dream(graph: &Dendrite, rules_path: &std::path::Path) -> Result<usize, String> {
    let lessons: Vec<_> = graph
        .all()
        .into_iter()
        .filter(|n| n.node_type == NodeType::Lesson && n.tags.iter().any(|t| t == "#hindsight"))
        .collect();
    if lessons.is_empty() {
        return Ok(0);
    }
    if let Some(parent) = rules_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if rules_path.exists() {
        let bak = rules_path.with_extension("md.bak");
        let _ = std::fs::copy(rules_path, bak);
    }
    let mut buf = String::from("# Learned User Preferences (Quick Dream)\n");
    let mut written = 0usize;
    for node in lessons.iter().rev().take(12) {
        let chosen = node
            .content
            .lines()
            .find_map(|l| l.strip_prefix("CHOSEN: "))
            .unwrap_or(node.title.as_str());
        let line = format!("- {}\n", chosen.chars().take(120).collect::<String>());
        if buf.len() + line.len() > 900 {
            break;
        }
        buf.push_str(&line);
        written += 1;
    }
    std::fs::write(rules_path, buf).map_err(|e| e.to_string())?;
    Ok(written)
}

/// Export `#hindsight` lessons from Dendrite as DPO JSONL (`{"prompt","chosen","rejected"}`) for Deep Dream.
pub fn export_hindsight_dpo(graph: &Dendrite, out_jsonl: &std::path::Path) -> Result<usize, String> {
    let lessons: Vec<_> = graph
        .all()
        .into_iter()
        .filter(|n| n.node_type == NodeType::Lesson && n.tags.iter().any(|t| t == "#hindsight"))
        .collect();
    if lessons.is_empty() {
        return Ok(0);
    }
    if let Some(parent) = out_jsonl.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut out = String::new();
    let mut count = 0usize;
    for node in lessons {
        let prompt = node.content.lines().find_map(|l| l.strip_prefix("PROMPT: ")).unwrap_or("");
        let chosen = node.content.lines().find_map(|l| l.strip_prefix("CHOSEN: ")).unwrap_or("");
        let rejected = node.content.lines().find_map(|l| l.strip_prefix("REJECTED: ")).unwrap_or("");
        if !chosen.is_empty() && !rejected.is_empty() {
            let line = format!(
                "{{\"prompt\":{:?},\"chosen\":{:?},\"rejected\":{:?}}}\n",
                prompt, chosen, rejected
            );
            out.push_str(&line);
            count += 1;
        }
    }
    std::fs::write(out_jsonl, out).map_err(|e| e.to_string())?;
    Ok(count)
}

/// Reflects on recent chat history and distills L1 atomic facts / L2 procedures.
pub struct ReflectionWorker {
    graph: Arc<Dendrite>,
    store: Option<Arc<DendriteStore>>,
    in_flight: Arc<AtomicBool>,
}

struct InFlightGuard(Arc<AtomicBool>);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl ReflectionWorker {
    pub fn new(
        graph: Arc<Dendrite>,
        store: Option<Arc<DendriteStore>>,
    ) -> Self {
        Self {
            graph,
            store,
            in_flight: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Run reflection on recent conversation messages in a background Tokio
    /// task, guarding against overlapping background runs.
    ///
    /// Admission gating: only runs if `verified` is true (the turn had no tool execution failures or vetoes).
    pub fn spawn_reflection(&self, messages: Vec<Message>, verified: bool) {
        if !verified {
            return;
        }
        if messages.len() < 2 {
            return;
        }

        if self
            .in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let graph = self.graph.clone();
        let store = self.store.clone();
        let in_flight = self.in_flight.clone();

        tokio::spawn(async move {
            let _guard = InFlightGuard(in_flight);
            let _ = Self::do_reflection(graph, store, &messages).await;
        });
    }

    async fn do_reflection(
        graph: Arc<Dendrite>,
        store: Option<Arc<DendriteStore>>,
        messages: &[Message],
    ) -> Result<(), String> {
        let mut full_transcript = String::new();
        for msg in messages.iter() {
            let role = match msg.role {
                Role::User => "User",
                Role::Assistant => "Assistant",
                Role::System => "System",
                Role::Tool => "Tool",
            };
            if !msg.content.is_empty() {
                full_transcript.push_str(&format!("{}: {}\n", role, msg.content));
            }
        }

        if full_transcript.is_empty() {
            return Ok(());
        }

        let node_id = deterministic_reflection_id(&full_transcript);
        let title = format!("Reflected Memory {}", &node_id[..16.min(node_id.len())]);

        let lower = full_transcript.to_lowercase();
        let error_signals = ["error", "failed", "bug:", "fix ", "exception", "panic!", "resolved", "issue"];
        let proc_signals = ["how to", "procedure", "step 1", "step 2", "steps:", "workflow:", "recipe", "commands:"];

        let error_score: usize = error_signals.iter().filter(|&&sig| lower.contains(sig)).count();
        let proc_score: usize = proc_signals.iter().filter(|&&sig| lower.contains(sig)).count();

        let (node_type, tag) = if error_score > 0 && error_score >= proc_score {
            (NodeType::Lesson, "#lesson")
        } else if proc_score > 0 {
            (NodeType::Procedure, "#procedure")
        } else {
            (NodeType::AtomicFact, "#fact")
        };

        let node = graph.upsert(
            &node_id,
            &title,
            &full_transcript,
            node_type,
            Some(vec!["#reflection".into(), tag.into()]),
        );

        if let Some(s) = &store {
            let _ = s.save(&node);
        }

        let turn_id = format!("turn_{}", node_id);
        let turn_title = format!("Conversation Turn {}", &node_id[..16.min(node_id.len())]);
        let turn_node = graph.upsert(
            &turn_id,
            &turn_title,
            &full_transcript,
            NodeType::TurnLog,
            Some(vec!["#transcript".into()]),
        );
        if let Some(s) = &store {
            let _ = s.save(&turn_node);
        }

        if let Some((prompt, chosen, rejected)) = extract_hindsight_pair(messages) {
            let hid = format!("hindsight_{}", &node_id[..16.min(node_id.len())]);
            let h_body = format!("PROMPT: {}\nCHOSEN: {}\nREJECTED: {}", prompt, chosen, rejected);
            let h_node = graph.upsert(
                &hid,
                &format!("Hindsight: {}", chosen.chars().take(48).collect::<String>()),
                &h_body,
                NodeType::Lesson,
                Some(vec!["#hindsight".into(), "#lesson".into()]),
            );
            if let Some(s) = &store {
                let _ = s.save(&h_node);
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_reflection_distills_lesson_on_error() {
        let graph = Arc::new(Dendrite::new());
        let messages = vec![
            Message::text(Role::User, "Cargo build failed with borrow checker error"),
            Message::text(Role::Assistant, "The fix is to clone the Arc before the spawn."),
        ];

        let res = ReflectionWorker::do_reflection(graph.clone(), None, &messages).await;
        assert!(res.is_ok());

        let all = graph.all();
        let lesson_node = all.iter().find(|n| n.node_type == NodeType::Lesson);
        assert!(lesson_node.is_some(), "Expected a Lesson node to be distilled from error resolution");
        let lesson = lesson_node.unwrap();
        assert!(lesson.tags.contains(&"#lesson".to_string()));
    }

    #[tokio::test]
    async fn test_reflection_distills_procedure_on_steps() {
        let graph = Arc::new(Dendrite::new());
        let messages = vec![
            Message::text(Role::User, "how to deploy cynapse mini to production?"),
            Message::text(Role::Assistant, "Follow this procedure: step 1 run tests, step 2 build release."),
        ];

        let res = ReflectionWorker::do_reflection(graph.clone(), None, &messages).await;
        assert!(res.is_ok());

        let all = graph.all();
        let proc_node = all.iter().find(|n| n.node_type == NodeType::Procedure);
        assert!(proc_node.is_some(), "Expected a Procedure node to be distilled from procedural steps");
    }

    #[tokio::test]
    async fn test_reflection_admission_gate_unverified_skips() {
        let graph = Arc::new(Dendrite::new());
        let worker = ReflectionWorker::new(graph.clone(), None);
        let messages = vec![
            Message::text(Role::User, "run command failed with permission error"),
            Message::text(Role::Assistant, "let me try something else"),
        ];

        // Gated: verified = false -> nothing distilled
        worker.spawn_reflection(messages, false);
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
        assert_eq!(graph.all().len(), 0, "Unverified turn must not admit reflections into memory graph");
    }

    #[tokio::test]
    async fn test_reflection_admission_gate_verified_runs() {
        let graph = Arc::new(Dendrite::new());
        let worker = ReflectionWorker::new(graph.clone(), None);
        let messages = vec![
            Message::text(Role::User, "how to deploy cynapse mini?"),
            Message::text(Role::Assistant, "Procedure: step 1 run cargo test, step 2 run cargo build."),
        ];

        // Gated: verified = true -> reflection runs
        worker.spawn_reflection(messages, true);
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        assert!(graph.all().len() > 0, "Verified turn must admit reflections into memory graph");
    }

    #[tokio::test]
    async fn test_hindsight_correction_redacts_secrets_and_runs_quick_dream() {
        let graph = Arc::new(Dendrite::new());
        let messages = vec![
            Message::text(Role::User, "Install packages with api_key=sk-supersecret123456"),
            Message::text(Role::Assistant, "Running npm install..."),
            Message::text(Role::User, "Wrong, use pnpm instead of npm in this repo."),
        ];
        ReflectionWorker::do_reflection(graph.clone(), None, &messages).await.unwrap();

        let tmp = std::env::temp_dir().join(format!("cynapse_dream_test_{}", std::process::id()));
        let rules = tmp.join("learned_rules.md");
        let dpo = tmp.join("hindsight_dpo.jsonl");
        assert_eq!(run_quick_dream(&graph, &rules).unwrap(), 1);
        assert_eq!(export_hindsight_dpo(&graph, &dpo).unwrap(), 1);

        let rules_txt = std::fs::read_to_string(&rules).unwrap();
        assert!(rules_txt.contains("use pnpm instead of npm"));
        let dpo_txt = std::fs::read_to_string(&dpo).unwrap();
        assert!(!dpo_txt.contains("sk-supersecret123456"));
        assert!(dpo_txt.contains("[REDACTED]"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
