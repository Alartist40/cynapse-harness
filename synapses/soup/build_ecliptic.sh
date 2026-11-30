#!/usr/bin/env bash
# Pure-Rust sequential F16 GGUF trainer & Q4_K_M quantizer for Ecliptic (MiniCPM5-1B & MiniCPM5-2B).
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO_ROOT"

BIN="${REPO_ROOT}/target/release/cynapse"
if [ ! -x "$BIN" ]; then
  cargo build --release --bin cynapse
fi

echo "[1/2] Training MiniCPM5-1B-F16.gguf -> Ecliptic-1B-F16.gguf & Ecliptic-1B-Q4_K_M.gguf (<250 MB RAM)..."
"$BIN" soup train \
  --base models/MiniCPM5-1B-F16.gguf \
  --data data/mazzaroth_v15_sft.jsonl \
  --dpo data/mazzaroth_v15_dpo.jsonl \
  --out models/Ecliptic-1B-F16.gguf \
  --q4 models/Ecliptic-1B-Q4_K_M.gguf \
  --cvec models/Ecliptic-1B.cvec.gguf \
  --epochs 3 \
  --scale 0.025

echo "[2/2] Training MiniCPM5-2B-F16.gguf -> Ecliptic-2B-F16.gguf & Ecliptic-2B-Q4_K_M.gguf (<250 MB RAM)..."
"$BIN" soup train \
  --base models/MiniCPM5-2B-F16.gguf \
  --data data/mazzaroth_v15_sft.jsonl \
  --dpo data/mazzaroth_v15_dpo.jsonl \
  --out models/Ecliptic-2B-F16.gguf \
  --q4 models/Ecliptic-2B-Q4_K_M.gguf \
  --cvec models/Ecliptic-2B.cvec.gguf \
  --epochs 3 \
  --scale 0.025

echo "[✓] Sequential F16 GGUF training & quantization complete for Ecliptic-1B and Ecliptic-2B."
