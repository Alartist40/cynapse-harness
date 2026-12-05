//! SlotManager for llama-server KV-cache pinning.
//!
//! Pinned slots:
//! - Slot 0: Interactive user chat session (never evicted by background tasks)
//! - Slot 1: Out-of-band memory reflection and procedural distillation

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotPurpose {
    Interactive,
    Reflection,
    Subagent(u32),
    Draft(u32),
}

impl SlotPurpose {
    pub fn id(&self) -> u32 {
        match self {
            SlotPurpose::Interactive => 0,
            SlotPurpose::Reflection => 1,
            SlotPurpose::Subagent(sub_id) => 2 + *sub_id,
            SlotPurpose::Draft(draft_id) => 16 + *draft_id,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SlotManager {
    reflection_busy: Arc<AtomicBool>,
    active_subagents: Arc<std::sync::Mutex<std::collections::HashSet<u32>>>,
}

impl Default for SlotManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SlotManager {
    pub fn new() -> Self {
        Self {
            reflection_busy: Arc::new(AtomicBool::new(false)),
            active_subagents: Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
        }
    }

    /// Acquires the reflection slot if available. Returns false if already busy.
    pub fn try_acquire_reflection(&self) -> bool {
        self.reflection_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    /// Releases the reflection slot.
    pub fn release_reflection(&self) {
        self.reflection_busy.store(false, Ordering::SeqCst);
    }

    /// Allocates an available subagent slot ID (returns SlotPurpose::Subagent).
    pub fn acquire_subagent_slot(&self, max_concurrent: u32) -> Option<SlotPurpose> {
        let mut active = self.active_subagents.lock().ok()?;
        for i in 0..max_concurrent {
            if !active.contains(&i) {
                active.insert(i);
                return Some(SlotPurpose::Subagent(i));
            }
        }
        None
    }

    /// Releases an allocated subagent slot.
    pub fn release_subagent_slot(&self, purpose: SlotPurpose) {
        if let SlotPurpose::Subagent(id) = purpose {
            if let Ok(mut active) = self.active_subagents.lock() {
                active.remove(&id);
            }
        }
    }

    /// Returns default completion params for slot pinning:
    /// `slot_id`, `id_slot`, and `cache_prompt: true`.
    pub fn slot_params(purpose: SlotPurpose) -> (u32, bool) {
        (purpose.id(), true)
    }
}

const SNAPSHOT_MAGIC: &[u8; 8] = b"CYNSNAP1";

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Append a 16-byte integrity trailer (`CYNSNAP1` + FNV-1a checksum) to a saved KV prefix snapshot.
pub fn seal_snapshot_file(path: &std::path::Path) -> std::io::Result<()> {
    let data = std::fs::read(path)?;
    let sum = fnv1a_64(&data);
    let mut f = std::fs::OpenOptions::new().append(true).open(path)?;
    use std::io::Write;
    f.write_all(SNAPSHOT_MAGIC)?;
    f.write_all(&sum.to_le_bytes())?;
    Ok(())
}

/// Verify a sealed KV prefix snapshot; returns false if truncated or corrupted.
pub fn verify_sealed_snapshot(path: &std::path::Path) -> bool {
    let Ok(data) = std::fs::read(path) else { return false; };
    if data.len() < 16 {
        return false;
    }
    let split = data.len() - 16;
    if &data[split..split + 8] != SNAPSHOT_MAGIC {
        return false;
    }
    let stored = u64::from_le_bytes(data[split + 8..].try_into().unwrap_or([0; 8]));
    fnv1a_64(&data[..split]) == stored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slot_allocation_and_release() {
        let mgr = SlotManager::new();
        assert_eq!(SlotPurpose::Interactive.id(), 0);
        assert_eq!(SlotPurpose::Reflection.id(), 1);

        assert!(mgr.try_acquire_reflection());
        // Second concurrent acquisition should fail
        assert!(!mgr.try_acquire_reflection());

        mgr.release_reflection();
        assert!(mgr.try_acquire_reflection());
    }

    #[test]
    fn test_subagent_dynamic_slot_allocation() {
        let mgr = SlotManager::new();
        let slot0 = mgr.acquire_subagent_slot(2).expect("slot 0");
        assert_eq!(slot0.id(), 2);

        let slot1 = mgr.acquire_subagent_slot(2).expect("slot 1");
        assert_eq!(slot1.id(), 3);

        // Cap of 2 reached
        assert!(mgr.acquire_subagent_slot(2).is_none());

        // Release slot0
        mgr.release_subagent_slot(slot0);
        let slot_reacquired = mgr.acquire_subagent_slot(2).expect("reacquired");
        assert_eq!(slot_reacquired.id(), 2);
    }

    #[test]
    fn test_seal_and_verify_snapshot_roundtrip_and_tamper() {
        let p = std::env::temp_dir().join("cynapse_test_kv_snap.bin");
        std::fs::write(&p, b"kv-prefix-payload-0123456789").unwrap();
        assert!(!verify_sealed_snapshot(&p));
        seal_snapshot_file(&p).unwrap();
        assert!(verify_sealed_snapshot(&p));
        let mut raw = std::fs::read(&p).unwrap();
        raw[0] ^= 0xFF;
        std::fs::write(&p, &raw).unwrap();
        assert!(!verify_sealed_snapshot(&p));
        let _ = std::fs::remove_file(&p);
    }
}
