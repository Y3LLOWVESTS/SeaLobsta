#!/usr/bin/env bash
set -euo pipefail

INPUT="${1:-./data/session_dense.jsonl}"
OUT="${2:-${INPUT%.jsonl}.bt.jsonl}"

# TRUE backtest: recompute from recorded candles into a new output journal.
HOODRUNNER_SNAPSHOT_EVERY_TICK=1 \
cargo run -p hr-cli -- backtest --input "$INPUT" --output "$OUT" --post-ticks 60

echo
echo "Report:"
cargo run -p hr-cli -- report --input "$OUT"

echo
echo "GUI replay:"
echo "HOODRUNNER_REPLAY=$OUT cargo run -p hr-gui"