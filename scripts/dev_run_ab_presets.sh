#!/usr/bin/env bash
set -euo pipefail

OUTDIR="${OUTDIR:-./data/runs}"
SECS="${SECS:-120}"

INPUT=""
SYMBOL="${SYMBOL:-SOL-USD}"
TF="${TF:-5m}"
TICKS="${TICKS:-}"
POST_TICKS="${POST_TICKS:-60}"
MAX_TICKS="${MAX_TICKS:-}"
SNAPSHOT_EVERY_TICK="${SNAPSHOT_EVERY_TICK:-1}"

# parse simple flags
while [[ $# -gt 0 ]]; do
  case "$1" in
    --outdir)
      OUTDIR="${2:-$OUTDIR}"
      shift 2
      ;;
    --secs)
      SECS="${2:-$SECS}"
      shift 2
      ;;
    --input)
      INPUT="${2:-}"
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

mkdir -p "$OUTDIR"

ts="$(date -u +"%Y%m%d_%H%M%S")"

run_one() {
  local preset="$1"
  local journal="$OUTDIR/${ts}_${preset}.jsonl"
  local report_out="$OUTDIR/${ts}_${preset}.report.txt"
  local summary_out="$OUTDIR/${ts}_${preset}.summary.txt"

  echo
  echo "=============================="
  echo "Preset: $preset"
  echo "Journal: $journal"
  echo "=============================="

  (
    export SNAPSHOT_EVERY_TICK="$SNAPSHOT_EVERY_TICK"

    # --- presets ---
    if [[ "$preset" == "baseline" ]]; then
      export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-baseline}"
      export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.46}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.48}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-20}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-3}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-20}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-5}"
    fi

    if [[ "$preset" == "throughput" ]]; then
      export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-regime_switch}"
      export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.45}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.55}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-15}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-1}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-8}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-2}"
    fi

    if [[ "$preset" == "conservative" ]]; then
      export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-baseline}"
      export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.49}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.44}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-30}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-5}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-30}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-10}"
    fi

    echo "Config:"
    echo "  strategy=$HOODRUNNER_STRATEGY trade_all=$HOODRUNNER_TRADE_ALL"
    echo "  enter_conf=$HOODRUNNER_ENTER_CONF exit_conf=$HOODRUNNER_EXIT_CONF"
    echo "  min_hold=$HOODRUNNER_MIN_HOLD_SECS min_intent_interval=$HOODRUNNER_MIN_INTENT_INTERVAL_SECS"
    echo "  cooldown_exit=$HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS cooldown_reject=$HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS"

    # --- run paper ---
    if [[ -n "$INPUT" ]]; then
      if [[ -n "$MAX_TICKS" ]]; then
        bash scripts/dev_run_cli_paper.sh \
          --input "$INPUT" \
          --journal "$journal" \
          --post-ticks "$POST_TICKS" \
          --max-ticks "$MAX_TICKS" \
          --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
      else
        bash scripts/dev_run_cli_paper.sh \
          --input "$INPUT" \
          --journal "$journal" \
          --post-ticks "$POST_TICKS" \
          --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
      fi
    else
      if [[ -n "$TICKS" ]]; then
        bash scripts/dev_run_cli_paper.sh \
          --journal "$journal" \
          --symbol "$SYMBOL" \
          --timeframe "$TF" \
          --ticks "$TICKS" \
          --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
      else
        bash scripts/dev_run_cli_paper.sh \
          --journal "$journal" \
          --symbol "$SYMBOL" \
          --timeframe "$TF" \
          --secs "$SECS" \
          --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
      fi
    fi
  )

  echo
  echo "Summary -> $summary_out"
  cargo run -p hr-cli -- summary --input "$journal" | tee "$summary_out"

  echo
  echo "Report  -> $report_out"
  cargo run -p hr-cli -- report --input "$journal" | tee "$report_out"

  echo
  echo "GUI replay:"
  echo "  HOODRUNNER_REPLAY=$journal cargo run -p hr-gui"
}

run_one "baseline"
run_one "throughput"
run_one "conservative"

echo
echo "========================================"
echo "COMPARE (from report outputs)"
echo "========================================"

extract() {
  local file="$1"
  local key="$2"
  grep "^${key}=" "$file" | head -n 1 | cut -d= -f2-
}

extract_pf() {
  local file="$1"
  grep "^win_rate=" "$file" | awk '{for(i=1;i<=NF;i++){if($i ~ /^profit_factor=/){split($i,a,"=");print a[2];}}}'
}

extract_dd() {
  local file="$1"
  grep "^win_rate=" "$file" | awk '{for(i=1;i<=NF;i++){if($i ~ /^max_drawdown=/){split($i,a,"=");print a[2];}}}'
}

extract_rej_total() {
  local file="$1"
  grep "^rejects_total=" "$file" | awk '{for(i=1;i<=NF;i++){if($i ~ /^rejects_total=/){split($i,a,"=");print a[2];}}}'
}

extract_cd_merged() {
  local file="$1"
  grep "^cooldown_set_events=" "$file" | awk '{for(i=1;i<=NF;i++){if($i ~ /^cooldown_merged_symbol_secs=/){split($i,a,"=");print a[2];}}}'
}

printf "%-13s %-12s %-12s %-12s %-10s %-10s %-10s\n" "preset" "trades_closed" "realized_pnl" "profit_factor" "max_dd" "rejects" "cd_secs"

for preset in baseline throughput conservative; do
  rep="$OUTDIR/${ts}_${preset}.report.txt"

  tc="$(extract "$rep" "trades_closed")"
  rp="$(extract "$rep" "realized_pnl")"
  pf="$(extract_pf "$rep")"
  dd="$(extract_dd "$rep")"
  rj="$(extract_rej_total "$rep")"
  cd="$(extract_cd_merged "$rep")"

  printf "%-13s %-12s %-12s %-12s %-10s %-10s %-10s\n" "$preset" "$tc" "$rp" "$pf" "$dd" "$rj" "$cd"
done

echo
echo "Artifacts saved under: $OUTDIR"