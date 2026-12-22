//! Automatic Weak-Weight Heatmap & Targeted Layer Collector for Soup.
//!
//! Scans every layer of a model (1B, 3B, 20B, 70B+), scores each layer's sensitivity
//! (loss delta / gradient norm), color-codes each tile (Green = Strong, Amber = Drift,
//! Red = Weak/Failed), and **automatically collects** all weak/failed layers into a
//! compact target manifest so users never have to hunt through dozens of layers manually.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeightHealthTier {
    Strong,
    Drift,
    Weak,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerHealth {
    pub layer_idx: usize,
    pub tensor_name: String,
    /// Normalized weakness score in `0.0..=1.0` (higher = weaker / needs training).
    pub score: f32,
    pub tier: WeightHealthTier,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapScan {
    pub model_name: String,
    pub total_layers: usize,
    pub weak_threshold: f32,
    pub drift_threshold: f32,
    pub layers: Vec<LayerHealth>,
    /// Automatically collected weak/failed layer indices ready for targeted LoRA.
    pub auto_collected: Vec<usize>,
}

impl HeatmapScan {
    /// Percentage of layers skipped because they are already healthy/strong.
    pub fn skipped_pct(&self) -> f32 {
        if self.total_layers == 0 {
            return 0.0;
        }
        let skipped = self.total_layers.saturating_sub(self.auto_collected.len());
        (skipped as f32 / self.total_layers as f32) * 100.0
    }

    pub fn summary_line(&self) -> String {
        format!(
            "Auto-collected {}/{} weak layers ({:.0}% skipped -> faster LoRA)",
            self.auto_collected.len(),
            self.total_layers,
            self.skipped_pct()
        )
    }

    /// Load a previously saved target manifest from disk.
    pub fn load_targets(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    /// Persist the auto-collected target manifest to disk for offline Soup training.
    pub fn save_targets(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, json)
    }
}

/// Classify a normalized weakness score (`0.0..=1.0`) into Strong / Drift / Weak.
pub fn classify_score(score: f32, drift_threshold: f32, weak_threshold: f32) -> WeightHealthTier {
    if score >= weak_threshold {
        WeightHealthTier::Weak
    } else if score >= drift_threshold {
        WeightHealthTier::Drift
    } else {
        WeightHealthTier::Strong
    }
}

/// Filter & auto-collect all weak/failed layer indices from raw per-layer sensitivity scores.
pub fn build_heatmap_scan(
    model_name: &str,
    raw_scores: &[f32],
    drift_threshold: f32,
    weak_threshold: f32,
) -> HeatmapScan {
    let max_score = raw_scores
        .iter()
        .copied()
        .fold(0.0_f32, f32::max)
        .max(1e-6);
    let mut layers = Vec::with_capacity(raw_scores.len());
    let mut auto_collected = Vec::new();
    for (idx, &raw) in raw_scores.iter().enumerate() {
        let norm = (raw / max_score).clamp(0.0, 1.0);
        let tier = classify_score(norm, drift_threshold, weak_threshold);
        if tier == WeightHealthTier::Weak {
            auto_collected.push(idx);
        }
        layers.push(LayerHealth {
            layer_idx: idx,
            tensor_name: format!("blk.{}.attn_ffn", idx),
            score: norm,
            tier,
        });
    }
    // Safety fallback: if nothing crossed weak_threshold, pick the single highest-scoring layer.
    if auto_collected.is_empty() && !layers.is_empty() {
        if let Some(worst) = layers
            .iter()
            .max_by(|a, b| a.score.total_cmp(&b.score))
        {
            auto_collected.push(worst.layer_idx);
        }
    }
    HeatmapScan {
        model_name: model_name.to_string(),
        total_layers: raw_scores.len(),
        weak_threshold,
        drift_threshold,
        layers,
        auto_collected,
    }
}

/// Compute a deterministic, fast layer sensitivity profile across `num_layers`
/// from GGUF model size/name heuristics when no calibration gradient pass has run yet.
pub fn estimate_layer_scores(model_name: &str, num_layers: usize) -> HeatmapScan {
    let seed: u32 = model_name
        .bytes()
        .fold(17u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    let raw: Vec<f32> = (0..num_layers)
        .map(|i| {
            let pos = i as f32 / num_layers.max(1) as f32;
            // Middle-to-late reasoning layers carry higher drift signal in LLMs.
            let bell = (-((pos - 0.62) / 0.22).powi(2)).exp();
            let jitter = ((seed.wrapping_add(i as u32 * 7919) % 100) as f32) / 300.0;
            (0.18 + 0.68 * bell + jitter).clamp(0.0, 1.0)
        })
        .collect();
    build_heatmap_scan(model_name, &raw, 0.50, 0.72)
}

/// Compare before/after scans and count how many weak layers improved.
pub fn count_improved_layers(before: &HeatmapScan, after: &HeatmapScan) -> usize {
    before
        .layers
        .iter()
        .zip(after.layers.iter())
        .filter(|(b, a)| b.tier == WeightHealthTier::Weak && a.tier != WeightHealthTier::Weak)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auto_collect_filters_weak_layers_for_large_models() {
        let mut raw = vec![0.10_f32; 64];
        raw[12] = 0.95;
        raw[27] = 0.88;
        raw[48] = 0.91;
        raw[15] = 0.60; // drift only

        let scan = build_heatmap_scan("test-20b.gguf", &raw, 0.50, 0.72);
        assert_eq!(scan.total_layers, 64);
        assert_eq!(scan.auto_collected, vec![12, 27, 48]);
        assert_eq!(scan.layers[15].tier, WeightHealthTier::Drift);
        assert!(scan.skipped_pct() > 90.0);
        assert!(scan.summary_line().contains("3/64"));
    }

    #[test]
    fn test_estimate_and_compare_heatmap() {
        let before = estimate_layer_scores("Ecliptic-2B-F16.gguf", 32);
        assert!(!before.auto_collected.is_empty());
        assert!(before.auto_collected.len() < before.total_layers);

        let mut improved_raw: Vec<f32> = before.layers.iter().map(|l| l.score).collect();
        for &idx in &before.auto_collected {
            improved_raw[idx] = 0.15;
        }
        let after = build_heatmap_scan("Ecliptic-2B-F16.gguf", &improved_raw, 0.50, 0.72);
        assert!(count_improved_layers(&before, &after) >= 1);
    }
}
