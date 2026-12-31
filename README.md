<p align="center">
  <img src="cynapse-logo.jpeg" width="520" alt="Cynapse Logo" />
</p>

# Cynapse Harness

**Local-first AI agent harness written in Rust.** Runs offline on SBCs (Orange Pi 6 Plus) and desktops with zero cloud dependencies, powered by the standalone [**LeafcutterLLM**](https://github.com/Alartist40/LeafcutterLLM) 4-tier inference engine (synced via `git subtree` and updated together with `/update`).

<p align="center">
  <img src="docs/cynapse-tui.png" width="900" alt="Cynapse Main TUI — Cyberpunk Neon" />
</p>

---

## Interface Gallery

| Slash Command Autocomplete | Visual Theme Switcher (9 Themes) |
| :---: | :---: |
| <img src="docs/cynapse-commands.png" width="440" alt="Slash Command Dropdown" /> | <img src="docs/cynapse-themes.png" width="440" alt="Theme Switcher" /> |

<p align="center">
  <b>Dendrite 3D Planetary Neural Atlas (`Brainstem -> Cortex`)</b><br/>
  <img src="docs/cynapse-dendrite.png" width="880" alt="Dendrite 3D Neural Atlas" />
</p>

---

## Verified Specs & Breakthrough Achievements

| Area | Verified Achievement |
| :--- | :--- |
| **Pure-Rust SBC Model Training** | Trained **`Ecliptic-1B-v2-F16`** (`34/34` Mazzaroth RAG + CAD benchmark), **`Ecliptic-2B-F16`** & **`MiniCPM5-2B-F16`** directly in **< 250 MB RAM** via pure-Rust Soup F16 trainer (`cynapse soup train`) + automatic weak-layer GGUF scanner (`cynapse soup scan`) + Q4_K_M quantization — zero Python, zero PyTorch, zero cloud GPUs |
| **4-Tier Adaptive Engine ([`LeafcutterLLM`](https://github.com/Alartist40/LeafcutterLLM))** | `T1 Fast` (`592 MB` RSS, `q8_0` KV, speculative drafting), `T2 Stream` (`587–784 MB` active RSS across `Haru-4B-Q8_0` `6.17 GiB`, `Qwen3-VL-8B` `4.92 GiB`, and `Qwen-Image`/`Ideogram` Flow-DiT PNG), `T3 Stream` (`587 MB` active RSS across 3-stage `15.1 GiB TRELLIS.2-4B` SafeTensors -> `.glb`), `T4 GPU` (Vulkan/CUDA/Metal with Magnitude 50% UMA heap guard) |
| **Huge Models on Tight RAM** | Verified **Ornith 1.0 35B MoE** (`3,963 MB` peak RAM), **Meta-Llama-3.1-70B** (`1,145 MB` peak RAM on 4 GB hardware), and **44.3 GB External Multimodal Suite (`Haru-4B`, `Qwen3-VL-8B`, `Qwen-Image-2.1`, `Ideogram-4.6`, `TRELLIS.2-4B`)** directly over USB under `< 3.0 GB` HWM (`587–784 MB` active RSS) |
| **Dendrite Memory & 3D Atlas** | SQLite + FTS5/BM25 graph memory, hindsight correction extractor (`#hindsight` with secret redaction), `cynapse dream` (`Quick Dream` + gated `Deep Dream` + `--undo`), and live orbital 3D Braille Neural Atlas |
| **Zero-Breach Sovereign Forensics** | Embedded **405 threat IOCs** scanned 100% air-gapped with zero network sockets (`/security`) + `[a]` CyberRescue AI triage |
| **Dual-Repo `opencode`-Style `/update`** | Non-blocking startup banner checks both `cynapse-harness` and `LeafcutterLLM`; `/update` pulls both, auto-debloats legacy dirs, rebuilds, replaces `~/.local/bin/cynapse` cleanly, and runs `doctor --fix` |
| **Engineering & Quality Gates** | **100% Pure Rust + Leafcutter C** (zero Python/Node/TS), **383+ passing workspace unit tests** (`0` failed), **100% Doctor score** (`25 Pass | 0 Failed`), modular split (`app.rs`, `commands.rs`, `modals.rs`) |

---

## Core Subsystems

- **Leafcutter 4-Tier Engine ([`LeafcutterLLM`](https://github.com/Alartist40/LeafcutterLLM) · `engine/cynapse-engine`, `engine/leafcutter_core/rust`):** Hardware-aware routing across CPU fast path, `O_DIRECT` NVMe GGUF streaming, Safetensors streaming, and GPU offload.
- **Dendrite Memory (`memory/cynapse-memory`, `memory/dendrite-3d`):** Persistent SQLite + FTS5 memory graph, semantic zoom, Soma Inspector, pinned nodes, and background idle Quick Dream.
- **Harness & Pure-Rust Soup (`harness/cynapse-core`, `harness/cynapse-tui`):** Multi-session tabs (`Ctrl+1..4`), Herdr-style Subagent Grid (`Ctrl+A` / `/agents`), Read-Before-Edit + `/plan` → `/implement` harness, `#4 Neural Pulse Wave` monotonic progress bar, and Soup F16 studio (`/soup`).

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
| `/model`, `/pull` | Select local GGUF (`[FAST]` / `[BEST FIT]` / `[STREAM T2]`) or pull from Hugging Face |
| `/eval <a.gguf> <b.gguf>` | Sequential A/B benchmark with formatted comparison table (`data/eval_history.json`) |
| `/diff`, `/commit`, `/copy` | Local git diff highlighting, AI commit helper, or clipboard copy (`Ctrl+Y`) |
| `/sdd <goal>` | Scaffold `SPEC.md` and `GATES.md` before coding |
| `/security` | Offline Zero-Breach forensics scan + `[a]` CyberRescue AI triage |
| `/soup` | Neuron surgery & LoRA studio (`/soup install`, `/soup remove`, `/soup harvest`) |
| `/dendrite`, `/drawer` | 3D Planetary Neural Atlas and node inspector |
| `/persona`, `/bots`, `/agents` | Manage specialist personas and delegated subagents |
| `/update` | Dual-repo updater (`cynapse-harness` + `LeafcutterLLM`) with auto-debloat |
| `/doctor` | Hardware, SIMD, database, and daemon self-healing diagnostics |
| `/spec`, `/thinking`, `/theme` | Toggle speculative drafting (`F6`), thinking blocks, or switch 9 high-contrast themes |
| `/undo`, `/rewind`, `/fork` | Revert file edits, rewind turns, or branch sessions |
| `/clear`, `/exit` | Reset conversation or quit |

## Shortcuts

- `Ctrl+P` — Command palette
- `Ctrl+B` — Toggle sidebar (maximize chat width)
- `Ctrl+1..4` — Switch multi-session tabs
- `Ctrl+Y` — Copy latest assistant code block
- `Ctrl+D` — Context drawer
- `Ctrl+A` — Subagent grid
- `Ctrl+O` — Collapse/expand tool pills
- `F6` — Toggle speculative decoding
- `F` — Instant async `/doctor` fix when an error toast is shown
