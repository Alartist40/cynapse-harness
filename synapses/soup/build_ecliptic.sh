#!/usr/bin/env bash
# End-to-end Orange Pi 6 Plus build script for Ecliptic-1.7B (v1).
set -euo pipefail

export OMP_NUM_THREADS="${OMP_NUM_THREADS:-6}"
REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO_ROOT"

echo "[1/5] Ecliptic-1.7B v1 Specialist SFT (500 Hard-Negative Examples)..."
soup train --config synapses/soup/mazzaroth_v15_sft.yaml --yes

echo "[2/5] Ecliptic-1.7B v1 Post-SFT DPO Sharpening (100 Preference Pairs)..."
soup train --config synapses/soup/mazzaroth_v15_dpo.yaml --yes

echo "[3/5] Merging LoRA & Exporting F16 GGUF..."
soup export --adapter output/ecliptic-1.7b-dpo --format gguf --out models/Ecliptic-1.7B-F16.gguf

echo "[4/5] Calibrating CHiPS-Protected imatrix & Quantizing to Q4_K_M..."
./bin/llama-imatrix \
  -m models/Ecliptic-1.7B-F16.gguf \
  -f data/mazzaroth_imatrix_calib.txt \
  -o models/ecliptic_imatrix.dat \
  -c 512 -t "$OMP_NUM_THREADS" --chunks 30

./bin/llama-quantize \
  --imatrix models/ecliptic_imatrix.dat \
  models/Ecliptic-1.7B-F16.gguf \
  models/Ecliptic-1.7B-Q4_K_M.gguf \
  Q4_K_M

echo "[5/5] Registering Ecliptic-1.7B (v1) in Ollama..."
if command -v ollama >/dev/null 2>&1; then
  ollama create ecliptic-1.7b -f models/Ecliptic-1.7B.Modelfile
fi

echo "[✓] Built models/Ecliptic-1.7B-Q4_K_M.gguf (apply CYNAPSE_CONTROL_VECTOR via /soup [v])."
