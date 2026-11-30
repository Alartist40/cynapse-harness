# Model Card: `Ecliptic-1.7B` (v1)

**Model Name:** `Ecliptic-1.7B` (Version `v1`)  
**Base Architecture:** `LiquidAI/LFM3-1.7B` (Hybrid Reasoning + Conv/Attention SLM, `1,731,250,944` parameters)  
**Target System:** Mazzaroth Sovereign Offline Knowledge Vault & Cynapse Harness  
**Storage Footprint:** `~1.04 GiB` (`Q4_K_M` with domain-targeted `imatrix`, `5.05 BPW`)  
**Languages:** Bilingual English (`en`) & Japanese (`ja`) parity

---

## 1. What Makes `Ecliptic-1.7B` Special

Unlike general-purpose chatbots that optimize for broad trivia and conversational filler, **`Ecliptic-1.7B` (v1)** is a **domain-specialized database, RAG, and structured UI engine** built for 100% air-gapped operation on resource-constrained edge hardware (Orange Pi 6 Plus ARMv9 SBC, low-VRAM APUs, zero cloud calls):

1. **Strict Zero-Hallucination Citation Discipline**:
   Trained with **same-category hard-negative distractor chunks** (e.g., two adjacent medical or scripture sections side-by-side) so the model cannot guess from topic priors and must emit exact `[cite: <title_or_id>]` grounded claims.
2. **Deterministic Abstention Parity (EN / 日本語)**:
   Refuses strictly when retrieved `[DOC: ...]` / `[NODE: ...]` context lacks evidence instead of fabricating medical dosages, Bible verses, or GPS coordinates.
3. **Raw A2UI JSON Engine (Balanced Quiz / Checklist / Flashcard)**:
   Emits parse-ready JSON (`quiz`, `checklist`, `flashcards`) with zero markdown fences (` ```json `), `reasoning_budget_tokens: 0` fast-path support, and uniform 25%/25%/25%/25% `correctIndex` distribution (`0..3`).
4. **SFT + DPO + CHiPS `imatrix` + Pure-Rust `.cvec.gguf` Guardrails**:
   Combines LoRA Specialist SFT (`500` grounded examples), DPO preference sharpening (`100` pairs rejecting markdown fences and ungrounded guesses), domain `llama-imatrix` quantization, and an optional zero-backprop `.cvec.gguf` control vector (`leafcutter::neuron_surgery`).

---

## 2. Architecture & Technical Specifications

| Specification | Value |
| :--- | :--- |
| **Version** | `v1` (`Ecliptic-1.7B-Q4_K_M.gguf`) |
| **LoRA Adapter Config** | `r=16`, `lora_alpha=32`, targets: `q_proj, k_proj, v_proj, o_proj, in_proj, out_proj` |
| **SFT Stage** | `500` examples (`data/mazzaroth_v15_sft.jsonl`), `4 epochs`, `lr=1.5e-4`, `max_length=1024` |
| **DPO Sharpening Stage** | `100` pairs (`data/mazzaroth_v15_dpo.jsonl`), `1 epoch`, `lr=5e-5`, `beta=0.1` |
| **Dataset Mix** | `30%` Hard-Negative RAG, `25%` A2UI JSON (`quiz`/`checklist`/`flashcards`), `15%` Abstention, `15%` Kids Feynman, `10%` EN/JA Parity, `5%` Emergency Triage |
| **Quantization Calibration** | `llama-imatrix` (`data/mazzaroth_imatrix_calib.txt`, `n_ctx=512`, `chunks=30`) |
| **Serving Defaults (`Modelfile`)** | `temperature 0.2`, `top_k 50`, `repeat_penalty 1.1`, `num_ctx 4096` |
| **Vault Backing Corpus** | Mazzaroth SQLite (`mazzaroth.db`: `438` docs, `22,263` chunks, `1,099` nodes, `1,151` links) |

---

## 3. Capabilities by Mazzaroth Subsystem

- **`03 LIBRARIAN` (RAG & Triage)**: Synthesizes multi-document chunks with `[cite: ...]` provenance, flags translation/protocol differences, and generates `3–6` step `checklist` triage JSON for emergencies.
- **`05 KIDS ACADEMY`**: Explains complex concepts across 12 taxonomy subjects (`Computing`, `Mathematics`, `Science`, `Astronomy`, etc.) using age-6–14 Feynman analogies and generates balanced 4-option `quiz` + `flashcards` JSON.
- **`02 CONSTELLATIONS` & `04 MAP`**: Computes celestial navigation aids (Polaris `Merak–Dubhe` / `Cassiopeia` pointers, `Mintaka` east-west equinox marker, altitude ≈ latitude) and field survival priorities (Rule of Threes).
- **`01 DATABASE`**: Concise bullet synthesis and related-node suggestions for 3D knowledge graph weaving.

---

## 4. Measured Hardware Baseline & Acceptance Gates

### 4.1 Verified Edge SBC Performance (Base Architecture `LFM3-1.7B` / `Glia-1.7B` on Orange Pi 6 Plus, `-t 6`, `imatrix-Q4_K_M`)
*Baseline measurements from `THESIS.md` on the exact same `LiquidAI/LFM3-1.7B` Q4_K_M architecture (14 GiB LPDDR5, 0 B swap):*
- **Model Size:** `1040.82 MiB` (`5.05 BPW`)
- **Prompt Processing:** `88.2 t/s` (`8.7x` faster than F16)
- **Token Generation:** `27.3 – 28.9 t/s` (`3.75x` faster than F16)

### 4.2 `Ecliptic-1.7B` (v1) Release Gates (`harness/cynapse-core/src/mazzaroth_eval.rs`)
*To be recorded upon completion of `synapses/soup/build_ecliptic.sh` on OPi 6 Plus:*
1. **A2UI Raw JSON Validity:** `>= 99%` (`0` markdown fences accepted)
2. **Quiz `correctIndex` Balance:** `18% – 32%` across each of `0, 1, 2, 3` (verified `15/15/15/15` in training split)
3. **Citation Faithfulness:** `>= 95%` exact `[cite: ...]` match to provided vault context
4. **Abstention Accuracy:** `>= 90%` strict EN/JA refusal on unanswerable queries
5. **Latency Budget:** `< 400 ms` TTFT and `< 3.5 s` full A2UI JSON via `/effort none` fast-path (`reasoning_budget_tokens: 0`)

---

## 5. Reproducible Build & Deployment Commands

```bash
# On Orange Pi 6 Plus (or ARMv9/x86 training host):
git pull origin main
./synapses/soup/build_ecliptic.sh

# Serve via Ollama:
ollama create ecliptic-1.7b -f models/Ecliptic-1.7B.Modelfile

# Or run directly in Cynapse with optional neuron-surgery guardrail vector:
CYNAPSE_CONTROL_VECTOR=models/Ecliptic-1.7B.cvec.gguf cynapse
```
