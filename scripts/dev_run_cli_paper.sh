#!/usr/bin/env bash
set -euo pipefail

# Paper mode convenience wrapper.
#
# Synthetic paper (default):
#   bash scripts/dev_run_cli_paper.sh
#
# Replay-driven paper (deterministic from captured candles):
#   bash scripts/dev_run_cli_paper.sh --input ./data/session_dense.jsonl
#
# With a label for outer harnesses:
#   bash scripts/dev_run_cli_paper.sh --label smoke:baseline

JOURNAL="${JOURNAL:-./data/paper_session.jsonl}"
INPUT=""
RUN_LABEL="${RUN_LABEL:-}"
SYMBOL="${SYMBOL:-SOL-USD}"
TF="${TF:-5m}"
SECS="${SECS:-60}"
TICKS="${TICKS:-}"
POST_TICKS="${POST_TICKS:-60}"
MAX_TICKS="${MAX_TICKS:-}"
SNAPSHOT_EVERY_TICK="${SNAPSHOT_EVERY_TICK:-1}"

# parse simple flags
while [[ $# -gt 0 ]]; do
  case "$1" in
    --label)
      RUN_LABEL="${2:-}"
      shift 2
      ;;
    --input)
      INPUT="${2:-}"
      shift 2
      ;;
    --journal)
      JOURNAL="${2:-$JOURNAL}"
      shift 2
      ;;
    --symbol)
      SYMBOL="${2:-$SYMBOL}"
      shift 2
      ;;
    --timeframe|--tf)
      TF="${2:-$TF}"
      shift 2
      ;;
    --secs)
      SECS="${2:-$SECS}"
      shift 2
      ;;
    --ticks)
      TICKS="${2:-}"
      shift 2
      ;;
    --post-ticks)
      POST_TICKS="${2:-$POST_TICKS}"
      shift 2
      ;;
    --max-ticks)
      MAX_TICKS="${2:-$MAX_TICKS}"
      shift 2
      ;;
    --snapshot-every-tick)
      SNAPSHOT_EVERY_TICK="${2:-$SNAPSHOT_EVERY_TICK}"
      shift 2
      ;;
    *)
      echo "Unknown arg: $1"
      exit 2
      ;;
  esac
done

# Keep the engine-side env knob in sync for both synthetic and replay-driven runs.
export HOODRUNNER_SNAPSHOT_EVERY_TICK="$SNAPSHOT_EVERY_TICK"

echo "----------------------------------------"
if [[ -n "$RUN_LABEL" ]]; then
  echo "Run label: $RUN_LABEL"
fi
echo "Journal:   $JOURNAL"
echo "Snapshot every tick: $SNAPSHOT_EVERY_TICK"

if [[ -n "$INPUT" ]]; then
  echo "Mode:      replay-driven paper"
  echo "Input:     $INPUT"
  echo "Post ticks: $POST_TICKS"
  if [[ -n "$MAX_TICKS" ]]; then
    echo "Max ticks: $MAX_TICKS"
  fi
else
  echo "Mode:      synthetic paper"
  echo "Symbol:    $SYMBOL"
  echo "Timeframe: $TF"
  if [[ -n "$TICKS" ]]; then
    echo "Ticks:     $TICKS"
  else
    echo "Secs:      $SECS"
  fi
fi
echo "----------------------------------------"

if [[ -n "$INPUT" ]]; then
  # Replay-driven paper (uses candle-driven engine).
  if [[ -n "$MAX_TICKS" ]]; then
    cargo run -p hr-cli -- paper \
      --input "$INPUT" \
      --journal "$JOURNAL" \
      --post-ticks "$POST_TICKS" \
      --max-ticks "$MAX_TICKS" \
      --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
  else
    cargo run -p hr-cli -- paper \
      --input "$INPUT" \
      --journal "$JOURNAL" \
      --post-ticks "$POST_TICKS" \
      --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
  fi
else
  # Synthetic paper (SIM engine, writes paper journal).
  if [[ -n "$TICKS" ]]; then
    cargo run -p hr-cli -- paper \
      --journal "$JOURNAL" \
      --symbol "$SYMBOL" \
      --timeframe "$TF" \
      --ticks "$TICKS"
  else
    cargo run -p hr-cli -- paper \
      --journal "$JOURNAL" \
      --symbol "$SYMBOL" \
      --timeframe "$TF" \
      --secs "$SECS"
  fi
fi

echo
echo "Report:"
echo "  cargo run -p hr-cli -- report --input $JOURNAL"
echo
echo "GUI replay:"
echo "  HOODRUNNER_REPLAY=$JOURNAL cargo run -p hr-gui"