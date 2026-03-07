#!/usr/bin/env bash
set -euo pipefail

OUTDIR="${OUTDIR:-./data/runs}"

# Benchmark mode:
#   smoke   => quick run, default 120s
#   compare => longer run, default 300s
#   both    => run smoke and compare back-to-back
BENCH="${BENCH:-smoke}"

# Optional override for whichever bench is being run.
SECS_OVERRIDE="${SECS:-}"

SMOKE_SECS="${SMOKE_SECS:-120}"
COMPARE_SECS="${COMPARE_SECS:-300}"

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
    --bench)
      BENCH="${2:-$BENCH}"
      shift 2
      ;;
    --secs)
      SECS_OVERRIDE="${2:-$SECS_OVERRIDE}"
      shift 2
      ;;
    --smoke-secs)
      SMOKE_SECS="${2:-$SMOKE_SECS}"
      shift 2
      ;;
    --compare-secs)
      COMPARE_SECS="${2:-$COMPARE_SECS}"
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

bench_secs() {
  local bench="$1"

  if [[ -n "$SECS_OVERRIDE" ]]; then
    printf "%s" "$SECS_OVERRIDE"
    return 0
  fi

  case "$bench" in
    smoke) printf "%s" "$SMOKE_SECS" ;;
    compare) printf "%s" "$COMPARE_SECS" ;;
    *)
      echo "Unknown bench: $bench" >&2
      exit 2
      ;;
  esac
}

activity_label() {
  local trades="$1"

  if [[ -z "$trades" || "$trades" == "-" ]]; then
    printf "%s" "-"
    return 0
  fi

  if ! [[ "$trades" =~ ^[0-9]+$ ]]; then
    printf "%s" "-"
    return 0
  fi

  if (( trades == 0 )); then
    printf "%s" "none"
  elif (( trades <= 2 )); then
    printf "%s" "sparse"
  elif (( trades <= 6 )); then
    printf "%s" "moderate"
  else
    printf "%s" "active"
  fi
}

yesno01() {
  case "${1:-}" in
    1) printf "%s" "yes" ;;
    0) printf "%s" "no" ;;
    *) printf "%s" "-" ;;
  esac
}

structural_status() {
  local reject_free="${1:-}"
  local flat_end="${2:-}"

  if [[ "$reject_free" == "1" && "$flat_end" == "1" ]]; then
    printf "%s" "clean"
  elif [[ "$reject_free" == "1" ]]; then
    printf "%s" "open_end"
  elif [[ "$reject_free" == "0" ]]; then
    printf "%s" "reject_noise"
  else
    printf "%s" "-"
  fi
}

run_one() {
  local bench="$1"
  local preset="$2"
  local secs="$3"

  local journal="$OUTDIR/${ts}_${bench}_${preset}.jsonl"
  local report_out="$OUTDIR/${ts}_${bench}_${preset}.report.txt"
  local summary_out="$OUTDIR/${ts}_${bench}_${preset}.summary.txt"

  echo
  echo "=============================="
  echo "Bench:  $bench"
  echo "Preset: $preset"
  echo "Secs:   $secs"
  echo "Journal: $journal"
  echo "=============================="

  (
    export SNAPSHOT_EVERY_TICK="$SNAPSHOT_EVERY_TICK"

    # --- presets ---
    # These are descriptive preset personalities, not trade quotas.
    if [[ "$preset" == "baseline" ]]; then
      export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-baseline}"
      export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.45}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.48}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-15}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-2}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-12}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-4}"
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
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.47}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.44}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-18}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-3}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-14}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-6}"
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
          --label "${bench}:${preset}" \
          --input "$INPUT" \
          --journal "$journal" \
          --post-ticks "$POST_TICKS" \
          --max-ticks "$MAX_TICKS" \
          --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
      else
        bash scripts/dev_run_cli_paper.sh \
          --label "${bench}:${preset}" \
          --input "$INPUT" \
          --journal "$journal" \
          --post-ticks "$POST_TICKS" \
          --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
      fi
    else
      if [[ -n "$TICKS" ]]; then
        bash scripts/dev_run_cli_paper.sh \
          --label "${bench}:${preset}" \
          --journal "$journal" \
          --symbol "$SYMBOL" \
          --timeframe "$TF" \
          --ticks "$TICKS" \
          --snapshot-every-tick "$SNAPSHOT_EVERY_TICK"
      else
        bash scripts/dev_run_cli_paper.sh \
          --label "${bench}:${preset}" \
          --journal "$journal" \
          --symbol "$SYMBOL" \
          --timeframe "$TF" \
          --secs "$secs" \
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

extract_exact_key() {
  local file="$1"
  local key="$2"
  awk -v key="$key" '
    index($0, key "=") == 1 {
      print substr($0, length(key) + 2)
      exit
    }
  ' "$file"
}

extract_token_key() {
  local file="$1"
  local key="$2"
  awk -v key="$key" '
    {
      for (i = 1; i <= NF; i++) {
        if ($i ~ ("^" key "=")) {
          sub("^" key "=", "", $i)
          print $i
          exit
        }
      }
    }
  ' "$file"
}

metric_or_fallback() {
  local file="$1"
  local primary_key="$2"
  local fallback_key="$3"
  local value

  value="$(extract_exact_key "$file" "$primary_key" || true)"
  if [[ -n "$value" ]]; then
    printf "%s" "$value"
    return 0
  fi

  value="$(extract_token_key "$file" "$fallback_key" || true)"
  if [[ -n "$value" ]]; then
    printf "%s" "$value"
    return 0
  fi

  printf "%s" "-"
}

render_compare_table() {
  local bench="$1"
  local secs="$2"

  echo
  echo "========================================"
  echo "COMPARE ($bench, secs=$secs)"
  echo "========================================"
  printf "%-13s %-12s %-12s %-12s %-10s %-10s %-10s\n" \
    "preset" "trades_closed" "realized_pnl" "profit_factor" "max_dd" "rejects" "cd_secs"

  for preset in baseline throughput conservative; do
    local rep="$OUTDIR/${ts}_${bench}_${preset}.report.txt"

    local tc
    local rp
    local pf
    local dd
    local rj
    local cd

    tc="$(metric_or_fallback "$rep" "compare_trades_closed" "trades_closed")"
    rp="$(metric_or_fallback "$rep" "compare_realized_pnl" "realized_pnl")"
    pf="$(metric_or_fallback "$rep" "compare_profit_factor" "profit_factor")"
    dd="$(metric_or_fallback "$rep" "compare_max_drawdown" "max_drawdown")"
    rj="$(metric_or_fallback "$rep" "compare_rejects_total" "rejects_total")"
    cd="$(metric_or_fallback "$rep" "compare_cooldown_merged_symbol_secs" "cooldown_merged_symbol_secs")"

    printf "%-13s %-12s %-12s %-12s %-10s %-10s %-10s\n" \
      "$preset" "$tc" "$rp" "$pf" "$dd" "$rj" "$cd"
  done
}

render_guardrails_table() {
  local bench="$1"
  local secs="$2"

  echo
  echo "========================================"
  echo "STRUCTURAL GUARDRAILS ($bench, secs=$secs)"
  echo "========================================"
  printf "%-13s %-10s %-12s %-11s %-9s %-11s %-12s\n" \
    "preset" "activity" "open_pos_end" "reject_free" "flat_end" "status" "note"

  for preset in baseline throughput conservative; do
    local rep="$OUTDIR/${ts}_${bench}_${preset}.report.txt"

    local tc
    local activity
    local open_pos
    local reject_free
    local flat_end
    local status
    local note

    tc="$(metric_or_fallback "$rep" "compare_trades_closed" "trades_closed")"
    activity="$(metric_or_fallback "$rep" "compare_activity_band" "")"
    if [[ "$activity" == "-" ]]; then
      activity="$(activity_label "$tc")"
    fi

    open_pos="$(metric_or_fallback "$rep" "compare_open_positions_count" "")"
    reject_free="$(metric_or_fallback "$rep" "compare_reject_free" "")"
    flat_end="$(metric_or_fallback "$rep" "compare_end_state_flat" "")"

    status="$(structural_status "$reject_free" "$flat_end")"

    if [[ "$status" == "clean" ]]; then
      note="good"
    elif [[ "$status" == "open_end" ]]; then
      note="inspect_end"
    elif [[ "$status" == "reject_noise" ]]; then
      note="inspect_rejects"
    else
      note="-"
    fi

    printf "%-13s %-10s %-12s %-11s %-9s %-11s %-12s\n" \
      "$preset" \
      "$activity" \
      "$open_pos" \
      "$(yesno01 "$reject_free")" \
      "$(yesno01 "$flat_end")" \
      "$status" \
      "$note"
  done
}

run_suite() {
  local bench="$1"
  local secs
  secs="$(bench_secs "$bench")"

  run_one "$bench" "baseline" "$secs"
  run_one "$bench" "throughput" "$secs"
  run_one "$bench" "conservative" "$secs"

  render_compare_table "$bench" "$secs"
  render_guardrails_table "$bench" "$secs"
}

case "$BENCH" in
  smoke)
    run_suite "smoke"
    ;;
  compare)
    run_suite "compare"
    ;;
  both)
    run_suite "smoke"
    echo
    run_suite "compare"
    ;;
  *)
    echo "Unknown bench: $BENCH"
    echo "Expected one of: smoke | compare | both"
    exit 2
    ;;
esac

echo
echo "Artifacts saved under: $OUTDIR"