<p align="center">
  <img src="cynapse-logo.jpeg" width="280" alt="Cynapse Logo" />
</p>

# Cynapse

Local-first AI agent harness written in Rust. Runs offline on SBCs (Orange Pi 6 Plus) and desktops with no cloud dependencies. Powered by the standalone [**LeafcutterLLM**](https://github.com/Alartist40/LeafcutterLLM) inference engine (synced via `git subtree` and updated together with `/update`).

<p align="center">
  <img src="docs/cynapse-tui.png" width="900" alt="Cynapse TUI Screenshot" />
</p>

## Core Subsystems

- **Leafcutter 4-Tier Engine ([`LeafcutterLLM`](https://github.com/Alartist40/LeafcutterLLM) · `engine/cynapse-engine`, `engine/leafcutter_core/rust`):** Unified RAM & hardware-aware 4-tier engine — `Leafcutter T1 Fast` (CPU / sovereign `llama-server` on `:38265` with `q8_0` KV cache, `--cpu-moe`, `ngram-simple` speculative drafting, auto-disk KV >8K), `Leafcutter T2 Stream` (pure-Rust layer streaming for massive GGUFs), `Leafcutter T3 Stream` (Safetensors streaming), and `Leafcutter T4 GPU` (Vulkan/CUDA/Metal offload + optional external NVIDIA Blackwell `.basalt` routing).
- **Dendrite Memory (`memory/cynapse-memory`, `memory/dendrite-3d`):** SQLite + FTS5/BM25 memory graph, hindsight correction extractor (`#hindsight` with secret redaction), `cynapse dream` (`Quick Dream` persona rules, gated `Deep Dream` F16 surgery, `--undo`), and Braille 3D Neural Atlas.
- **Harness & Pure-Rust Soup (`harness/cynapse-core`, `harness/cynapse-tui`):** 100% Pure Rust + Leafcutter C codebase (zero Python/Node/TS), Herdr-style multi-pane Subagent Grid (`Ctrl+A` / `/agents`), strict Read-Before-Edit + `/plan` -> `/implement` tiny-model coding harness, Zero-Breach forensics (`/security`), and Attention-Only Caveman + Mazzaroth F16 GGUF trainer (`cynapse soup train`, `<250 MB` RAM).
- **Dual-Repo `/update`:** Startup notification banner checks both `cynapse-harness` and `LeafcutterLLM`; running `/update` syncs both repos, debloats legacy artifacts, rebuilds the release binary, installs to `~/.local/bin/cynapse`, and runs `doctor --fix`.

## Build & Setup

```bash
git clone https://github.com/Alartist40/cynapse-harness.git
cd cynapse-harness

# Build both sovereign Leafcutter llama-server and Cynapse release binary
./install.sh

# Run diagnostics and launch
./target/release/cynapse doctor --fix
./target/release/cynapse
```

## Launch Modes

- `cynapse` — Ratatui terminal interface (default)
- `cynapse --cli` — Line-by-line CLI mode
- `cynapse --resume <session_id>` — Resume a saved session
- `cynapse run <model>` — Run a model directly
- `cynapse soup train --base models/MiniCPM5-2B-F16.gguf --data data/mazzaroth_v15_sft.jsonl --dpo data/mazzaroth_v15_dpo.jsonl --out models/Ecliptic-2B-F16.gguf --q4 models/Ecliptic-2B-Q4_K_M.gguf` — Pure-Rust F16 training & Q4_K_M quantization
- `cynapse dream [--deep | --undo]` — Songe-style Quick Dream persona rules or gated Deep Dream weight surgery

## Slash Commands

| Command | Purpose |
| :--- | :--- |
| `/model`, `/pull` | Select local GGUF or download from Hugging Face |
| `/sdd <goal>` | Scaffold `SPEC.md` and `GATES.md` before coding |
| `/eval <a.gguf> <b.gguf>` | Sequential A/B speed and response benchmark (`data/eval_history.json`) |
| `/security` | Offline Zero-Breach forensics scan + `[a]` CyberRescue AI triage |
| `/soup` | Neuron surgery & LoRA studio (`/soup install`, `/soup remove`, `/soup harvest`) |
| `/dendrite`, `/drawer` | Brainstem-Spine-Dendrite memory atlas and node inspector |
| `/persona`, `/bots` | Manage specialist personas and delegated subagents |
| `/doctor` | Hardware, SIMD, database, and daemon diagnostics |
| `/spec`, `/thinking` | Toggle speculative prompt lookup (`F6`) and thinking blocks |
| `/undo`, `/rewind`, `/fork` | Revert file edits, rewind turns, or branch sessions |
| `/clear`, `/exit` | Reset conversation or quit |

## Shortcuts

- `Ctrl+P` — Command palette
- `Ctrl+D` — Context drawer
- `Ctrl+O` — Collapse/expand tool pills
- `F6` — Toggle speculative decoding
