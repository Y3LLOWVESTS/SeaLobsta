#!/usr/bin/env bash
set -euo pipefail

OUTDIR="${OUTDIR:-./data/runs}"

# Benchmark mode:
#   smoke   => quick run, default 120s
#   compare => longer run, default 300s
#   both    => run smoke and compare back-to-back
BENCH="${BENCH:-smoke}"

# Execution mode for synthetic paper benches:
#   auto  => use fast tick-mode when we can, otherwise wall-clock
#   wall  => keep legacy wall-clock timing
#   ticks => use deterministic tick-count runs
BENCH_MODE="${BENCH_MODE:-auto}"

# Which presets to run (comma-separated):
#   baseline,selective_intraday,throughput,conservative
PRESETS="${PRESETS:-baseline,selective_intraday,throughput,conservative}"

# Optional override for whichever bench is being run.
SECS_OVERRIDE="${SECS:-}"

SMOKE_SECS="${SMOKE_SECS:-120}"
COMPARE_SECS="${COMPARE_SECS:-300}"

# Synthetic fast-path tick controls.
# If per-bench ticks are not set, we derive them from secs * TICKS_PER_SEC.
# IMPORTANT: this is only a derivation heuristic used by the harness.
# The actual source of truth for fast runs is the deterministic tick horizon
# and the journal/report emitted by the run itself.
SMOKE_TICKS="${SMOKE_TICKS:-}"
COMPARE_TICKS="${COMPARE_TICKS:-}"
TICKS_PER_SEC="${TICKS_PER_SEC:-5}"

# Use the built binary directly when available to avoid repeated cargo startup cost.
CLI_BIN="${CLI_BIN:-./target/debug/hr-cli}"

# Optional speed toggle:
#   1 => produce *.summary.txt
#   0 => skip summary step to save some iteration time
RUN_SUMMARY="${RUN_SUMMARY:-1}"

# Guardrail mode:
#   1 => fail the harness if any preset finishes with rejects, non-flat end state,
#        ignored dust leftovers, or report/harness consistency mismatches
#   0 => render diagnostics only
FAIL_DIRTY="${FAIL_DIRTY:-0}"

INPUT=""
SYMBOL="${SYMBOL:-SOL-USD}"
TF="${TF:-5m}"
TICKS="${TICKS:-}"
POST_TICKS="${POST_TICKS:-60}"
MAX_TICKS="${MAX_TICKS:-}"
SNAPSHOT_EVERY_TICK="${SNAPSHOT_EVERY_TICK:-1}"

# Synthetic-paper finalize policy.
# Note: synthetic tick-mode currently disables end-of-run finalize because the
# inline tick runner cannot inject flatten/drain commands mid-run yet.
PAPER_FINALIZE="${PAPER_FINALIZE:-1}"
DRAIN_SECS="${DRAIN_SECS:-12}"

PRESET_LIST=()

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
    --bench-mode)
      BENCH_MODE="${2:-$BENCH_MODE}"
      shift 2
      ;;
    --presets)
      PRESETS="${2:-$PRESETS}"
      shift 2
      ;;
    --skip-summary)
      RUN_SUMMARY="0"
      shift
      ;;
    --fail-dirty|--strict-guardrails)
      FAIL_DIRTY="1"
      shift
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
    --smoke-ticks)
      SMOKE_TICKS="${2:-$SMOKE_TICKS}"
      shift 2
      ;;
    --compare-ticks)
      COMPARE_TICKS="${2:-$COMPARE_TICKS}"
      shift 2
      ;;
    --ticks-per-sec)
      TICKS_PER_SEC="${2:-$TICKS_PER_SEC}"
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
    --paper-finalize)
      PAPER_FINALIZE="${2:-$PAPER_FINALIZE}"
      shift 2
      ;;
    --drain-secs)
      DRAIN_SECS="${2:-$DRAIN_SECS}"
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

trim_ws() {
  local s="${1:-}"
  s="${s#"${s%%[![:space:]]*}"}"
  s="${s%"${s##*[![:space:]]}"}"
  printf "%s" "$s"
}

is_uint() {
  [[ "${1:-}" =~ ^[0-9]+$ ]]
}

validate_preset() {
  case "$1" in
    baseline|selective_intraday|throughput|conservative) return 0 ;;
    *)
      echo "Unknown preset: $1" >&2
      echo "Expected one of: baseline | selective_intraday | throughput | conservative" >&2
      exit 2
      ;;
  esac
}

parse_presets() {
  local raw="$1"
  local arr=()
  local p=""

  PRESET_LIST=()

  IFS=',' read -r -a arr <<< "$raw"
  for p in "${arr[@]}"; do
    p="$(trim_ws "$p")"
    [[ -z "$p" ]] && continue
    validate_preset "$p"
    PRESET_LIST+=("$p")
  done

  if (( ${#PRESET_LIST[@]} == 0 )); then
    echo "No presets selected. Use --presets baseline,selective_intraday,throughput,conservative" >&2
    exit 2
  fi
}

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

bench_ticks() {
  local bench="$1"
  local secs="$2"
  local candidate=""

  if [[ -n "$TICKS" ]]; then
    printf "%s" "$TICKS"
    return 0
  fi

  case "$bench" in
    smoke) candidate="$SMOKE_TICKS" ;;
    compare) candidate="$COMPARE_TICKS" ;;
    *)
      echo "Unknown bench: $bench" >&2
      exit 2
      ;;
  esac

  if [[ -n "$candidate" ]]; then
    printf "%s" "$candidate"
    return 0
  fi

  if ! is_uint "$secs"; then
    echo "Invalid secs value for tick derivation: $secs" >&2
    exit 2
  fi

  if ! is_uint "$TICKS_PER_SEC" || (( TICKS_PER_SEC <= 0 )); then
    echo "Invalid TICKS_PER_SEC for tick derivation: $TICKS_PER_SEC" >&2
    exit 2
  fi

  printf "%s" "$(( secs * TICKS_PER_SEC ))"
}

resolve_run_mode() {
  local _bench="$1"

  if [[ -n "$INPUT" ]]; then
    printf "%s" "replay"
    return 0
  fi

  case "$BENCH_MODE" in
    wall)
      printf "%s" "wall"
      ;;
    ticks)
      printf "%s" "ticks"
      ;;
    auto)
      if [[ -n "$TICKS" || -n "$SMOKE_TICKS" || -n "$COMPARE_TICKS" ]]; then
        printf "%s" "ticks"
      elif is_uint "$TICKS_PER_SEC" && (( TICKS_PER_SEC > 0 )); then
        printf "%s" "ticks"
      else
        printf "%s" "wall"
      fi
      ;;
    *)
      echo "Unknown bench mode: $BENCH_MODE" >&2
      echo "Expected one of: auto | wall | ticks" >&2
      exit 2
      ;;
  esac
}

mode_descriptor() {
  local mode="$1"
  local secs="$2"
  local ticks="$3"

  case "$mode" in
    replay)
      if [[ -n "$MAX_TICKS" ]]; then
        printf "%s" "replay(post_ticks=$POST_TICKS, max_ticks=$MAX_TICKS)"
      else
        printf "%s" "replay(post_ticks=$POST_TICKS)"
      fi
      ;;
    ticks)
      printf "%s" "ticks=$ticks (derived from bench_secs=$secs using ${TICKS_PER_SEC} ticks/sec heuristic)"
      ;;
    wall)
      printf "%s" "secs=$secs"
      ;;
    *)
      printf "%s" "$mode"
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

guardrail_note_for_fields() {
  local rejects="${1:-}"
  local open_pos="${2:-}"
  local dust_ignored="${3:-}"

  if [[ "$rejects" =~ ^[0-9]+$ ]] && (( rejects > 0 )); then
    printf "%s" "fail_rejects"
    return 0
  fi

  if [[ "$open_pos" =~ ^[0-9]+$ ]] && (( open_pos > 0 )); then
    printf "%s" "fail_open_positions"
    return 0
  fi

  if [[ "$dust_ignored" =~ ^[0-9]+$ ]] && (( dust_ignored > 0 )); then
    printf "%s" "fail_dust_leftovers"
    return 0
  fi

  if [[ "$rejects" == "-" || "$open_pos" == "-" || "$dust_ignored" == "-" ]]; then
    printf "%s" "-"
  else
    printf "%s" "pass"
  fi
}

derive_guardrail_pass_from_fields() {
  local rejects="${1:-}"
  local open_pos="${2:-}"
  local dust_ignored="${3:-}"
  local note

  note="$(guardrail_note_for_fields "$rejects" "$open_pos" "$dust_ignored")"
  if [[ "$note" == "pass" ]]; then
    printf "%s" "1"
  elif [[ "$note" == "-" ]]; then
    printf "%s" "-"
  else
    printf "%s" "0"
  fi
}

float_gt() {
  local a="${1:-}"
  local b="${2:-}"
  awk -v a="$a" -v b="$b" 'BEGIN { exit !(a > b) }'
}

float_lt() {
  local a="${1:-}"
  local b="${2:-}"
  awk -v a="$a" -v b="$b" 'BEGIN { exit !(a < b) }'
}

rank_note_for_fields() {
  local status="${1:-}"
  local total="${2:-}"
  local trades="${3:-}"
  local min_trades="${4:-3}"

  case "$status" in
    clean)
      ;;
    open_end)
      printf "%s" "disqualified_open_end"
      return 0
      ;;
    reject_noise)
      printf "%s" "disqualified_reject_noise"
      return 0
      ;;
    *)
      printf "%s" "-"
      return 0
      ;;
  esac

  if [[ "$total" != "-" ]] && float_lt "$total" "0"; then
    printf "%s" "disqualified_negative_pnl"
    return 0
  fi

  if [[ "$trades" =~ ^[0-9]+$ ]] && (( trades < min_trades )); then
    printf "%s" "disqualified_too_sparse"
    return 0
  fi

  printf "%s" "qualified"
}

derive_rank_ok_from_fields() {
  local status="${1:-}"
  local total="${2:-}"
  local trades="${3:-}"
  local min_trades="${4:-3}"

  local note
  note="$(rank_note_for_fields "$status" "$total" "$trades" "$min_trades")"
  if [[ "$note" == "qualified" ]]; then
    printf "%s" "1"
  else
    printf "%s" "0"
  fi
}

run_hr_cli() {
  if [[ -x "$CLI_BIN" ]]; then
    "$CLI_BIN" "$@"
  else
    cargo run -p hr-cli -- "$@"
  fi
}

run_one() {
  local bench="$1"
  local preset="$2"
  local secs="$3"
  local mode="$4"
  local ticks="$5"

  local journal="$OUTDIR/${ts}_${bench}_${preset}.jsonl"
  local report_out="$OUTDIR/${ts}_${bench}_${preset}.report.txt"
  local summary_out="$OUTDIR/${ts}_${bench}_${preset}.summary.txt"

  echo
  echo "=============================="
  echo "Bench:   $bench"
  echo "Preset:  $preset"
  echo "Mode:    $(mode_descriptor "$mode" "$secs" "$ticks")"
  if [[ "$mode" == "replay" ]]; then
    echo "Input:   $INPUT"
  fi
  echo "Journal: $journal"
  echo "=============================="

  (
    local effective_finalize="$PAPER_FINALIZE"
    local effective_drain_secs="$DRAIN_SECS"

    export SNAPSHOT_EVERY_TICK="$SNAPSHOT_EVERY_TICK"

    if [[ "$mode" == "ticks" ]]; then
      effective_finalize="0"
      effective_drain_secs="0"
    fi

    export HOODRUNNER_PAPER_FINALIZE="$effective_finalize"
    export HOODRUNNER_PAPER_DRAIN_SECS="$effective_drain_secs"

    # --- presets ---
    # baseline             => balanced legacy-compatible baseline
    # selective_intraday   => new quality-first daytrader preset
    # throughput           => stress/activity preset, not the aspirational profile
    # conservative         => slower stricter preset

    if [[ "$preset" == "baseline" ]]; then
      export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-baseline}"
      export HOODRUNNER_TRADE_FREQUENCY="${HOODRUNNER_TRADE_FREQUENCY:-medium}"
      export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.45}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.48}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-20}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-3}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-16}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-5}"
      export HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY="${HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY:-0}"
      export HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS="${HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS:-50}"
      export HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO="${HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO:-1.25}"
      export HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS="${HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS:-35}"
      export HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS="${HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS:-18}"
    fi

    if [[ "$preset" == "selective_intraday" ]]; then
      export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-regime_switch}"
      export HOODRUNNER_TRADE_FREQUENCY="${HOODRUNNER_TRADE_FREQUENCY:-medium}"
      export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.50}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.46}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-45}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-6}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-24}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-10}"
      export HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY="${HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY:-1}"
      export HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS="${HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS:-50}"
      export HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO="${HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO:-1.10}"
      export HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS="${HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS:-35}"
      export HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS="${HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS:-18}"
    fi

    if [[ "$preset" == "throughput" ]]; then
      export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-regime_switch}"
      export HOODRUNNER_TRADE_FREQUENCY="${HOODRUNNER_TRADE_FREQUENCY:-high}"
      export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.45}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.55}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-15}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-1}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-8}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-2}"
      export HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY="${HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY:-0}"
      export HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS="${HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS:-25}"
      export HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO="${HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO:-1.50}"
      export HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS="${HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS:-50}"
      export HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS="${HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS:-8}"
    fi

    if [[ "$preset" == "conservative" ]]; then
      export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-baseline}"
      export HOODRUNNER_TRADE_FREQUENCY="${HOODRUNNER_TRADE_FREQUENCY:-low}"
      export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"
      export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.47}"
      export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.44}"
      export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-30}"
      export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-5}"
      export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-24}"
      export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-8}"
      export HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY="${HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY:-1}"
      export HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS="${HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS:-60}"
      export HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO="${HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO:-1.10}"
      export HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS="${HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS:-25}"
      export HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS="${HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS:-20}"
    fi

    echo "Config:"
    echo "  strategy=$HOODRUNNER_STRATEGY trade_freq=$HOODRUNNER_TRADE_FREQUENCY trade_all=$HOODRUNNER_TRADE_ALL"
    echo "  enter_conf=$HOODRUNNER_ENTER_CONF exit_conf=$HOODRUNNER_EXIT_CONF"
    echo "  min_hold=$HOODRUNNER_MIN_HOLD_SECS min_intent_interval=$HOODRUNNER_MIN_INTENT_INTERVAL_SECS"
    echo "  cooldown_exit=$HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS cooldown_reject=$HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS"
    echo "  target_cone_required=$HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY expected_profit_floor_bps=$HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS max_width_ratio=$HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO"
    echo "  anti_chase_guide_bps=$HOODRUNNER_MAX_ENTRY_DIST_ABOVE_GUIDE_BPS anti_chase_remaining_bps=$HOODRUNNER_MIN_REMAINING_BEST_UPSIDE_BPS"
    echo "  finalize_requested=$PAPER_FINALIZE effective_finalize=$HOODRUNNER_PAPER_FINALIZE drain_secs=$HOODRUNNER_PAPER_DRAIN_SECS"
    if [[ "$mode" == "ticks" && "$PAPER_FINALIZE" == "1" ]]; then
      echo "  note=tick_mode_disables_finalize_for_now"
      echo "  note=tick_mode_descriptor_is_a_harness_derivation_only; report.compare_run_span_secs_is_the_truth_surface"
    fi

    # --- run paper ---
    if [[ "$mode" == "replay" ]]; then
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
    elif [[ "$mode" == "ticks" ]]; then
      bash scripts/dev_run_cli_paper.sh \
        --label "${bench}:${preset}" \
        --journal "$journal" \
        --symbol "$SYMBOL" \
        --timeframe "$TF" \
        --ticks "$ticks" \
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
  )

  if [[ "$RUN_SUMMARY" == "1" ]]; then
    echo
    echo "Summary -> $summary_out"
    run_hr_cli summary --input "$journal" | tee "$summary_out"
  else
    echo
    echo "Summary -> skipped (RUN_SUMMARY=0)"
  fi

  echo
  echo "Report  -> $report_out"
  run_hr_cli report --input "$journal" | tee "$report_out"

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

  if [[ -n "$fallback_key" ]]; then
    value="$(extract_token_key "$file" "$fallback_key" || true)"
    if [[ -n "$value" ]]; then
      printf "%s" "$value"
      return 0
    fi
  fi

  printf "%s" "-"
}

guardrail_pass_for_report() {
  local rep="$1"
  local pass
  local rejects
  local open_pos
  local dust_ignored

  pass="$(metric_or_fallback "$rep" "compare_guardrail_pass" "")"
  if [[ "$pass" != "-" ]]; then
    printf "%s" "$pass"
    return 0
  fi

  rejects="$(metric_or_fallback "$rep" "compare_rejects_total" "rejects_total")"
  open_pos="$(metric_or_fallback "$rep" "compare_open_positions_count" "")"
  dust_ignored="$(metric_or_fallback "$rep" "compare_dust_open_positions_ignored" "")"
  derive_guardrail_pass_from_fields "$rejects" "$open_pos" "$dust_ignored"
}

guardrail_note_for_report() {
  local rep="$1"
  local note
  local rejects
  local open_pos
  local dust_ignored

  note="$(metric_or_fallback "$rep" "compare_guardrail_note" "")"
  if [[ "$note" != "-" ]]; then
    printf "%s" "$note"
    return 0
  fi

  rejects="$(metric_or_fallback "$rep" "compare_rejects_total" "rejects_total")"
  open_pos="$(metric_or_fallback "$rep" "compare_open_positions_count" "")"
  dust_ignored="$(metric_or_fallback "$rep" "compare_dust_open_positions_ignored" "")"
  guardrail_note_for_fields "$rejects" "$open_pos" "$dust_ignored"
}

report_consistency_issue_count() {
  local rep="$1"
  local issues=0

  local guardrail_pass_report
  local guardrail_pass_derived
  local guardrail_note_report
  local guardrail_note_derived

  local reject_free
  local flat_end
  local status_report
  local status_derived

  local total
  local trades
  local min_trades
  local rank_ok_report
  local rank_ok_derived
  local rank_note_report
  local rank_note_derived

  local rejects
  local open_pos
  local dust_ignored

  guardrail_pass_report="$(metric_or_fallback "$rep" "compare_guardrail_pass" "")"
  guardrail_note_report="$(metric_or_fallback "$rep" "compare_guardrail_note" "")"

  rejects="$(metric_or_fallback "$rep" "compare_rejects_total" "rejects_total")"
  open_pos="$(metric_or_fallback "$rep" "compare_open_positions_count" "")"
  dust_ignored="$(metric_or_fallback "$rep" "compare_dust_open_positions_ignored" "")"

  guardrail_pass_derived="$(derive_guardrail_pass_from_fields "$rejects" "$open_pos" "$dust_ignored")"
  guardrail_note_derived="$(guardrail_note_for_fields "$rejects" "$open_pos" "$dust_ignored")"

  if [[ "$guardrail_pass_report" != "-" && "$guardrail_pass_derived" != "-" && "$guardrail_pass_report" != "$guardrail_pass_derived" ]]; then
    issues=$((issues + 1))
  fi
  if [[ "$guardrail_note_report" != "-" && "$guardrail_note_derived" != "-" && "$guardrail_note_report" != "$guardrail_note_derived" ]]; then
    issues=$((issues + 1))
  fi

  reject_free="$(metric_or_fallback "$rep" "compare_reject_free" "")"
  flat_end="$(metric_or_fallback "$rep" "compare_end_state_flat" "")"
  status_report="$(metric_or_fallback "$rep" "compare_structural_status" "")"
  status_derived="$(structural_status "$reject_free" "$flat_end")"

  if [[ "$status_report" != "-" && "$status_derived" != "-" && "$status_report" != "$status_derived" ]]; then
    issues=$((issues + 1))
  fi

  total="$(metric_or_fallback "$rep" "compare_total_pnl_est" "total_pnl_est")"
  trades="$(metric_or_fallback "$rep" "compare_trades_closed" "trades_closed")"
  min_trades="$(metric_or_fallback "$rep" "compare_rank_min_trades_required" "")"
  if [[ "$min_trades" == "-" || -z "$min_trades" ]]; then
    min_trades="3"
  fi

  rank_ok_report="$(metric_or_fallback "$rep" "compare_rank_eligible" "")"
  rank_note_report="$(metric_or_fallback "$rep" "compare_rank_note" "")"
  rank_ok_derived="$(derive_rank_ok_from_fields "$status_derived" "$total" "$trades" "$min_trades")"
  rank_note_derived="$(rank_note_for_fields "$status_derived" "$total" "$trades" "$min_trades")"

  if [[ "$rank_ok_report" != "-" && "$rank_ok_derived" != "-" && "$rank_ok_report" != "$rank_ok_derived" ]]; then
    issues=$((issues + 1))
  fi
  if [[ "$rank_note_report" != "-" && "$rank_note_derived" != "-" && "$rank_note_report" != "$rank_note_derived" ]]; then
    issues=$((issues + 1))
  fi

  printf "%s" "$issues"
}

render_compare_table() {
  local bench="$1"
  local descriptor="$2"

  echo
  echo "=================================================================================================="
  echo "COMPARE ($bench, $descriptor)"
  echo "=================================================================================================="
  printf "%-18s %-8s %-14s %-12s %-10s %-8s %-10s %-8s %-10s %-8s\n" \
    "preset" "trades" "total_pnl_est" "pnl_per_trd" "win_rate" "pf" "max_dd" "span_s" "rejects" "cd_secs"

  for preset in "${PRESET_LIST[@]}"; do
    local rep="$OUTDIR/${ts}_${bench}_${preset}.report.txt"

    local tc
    local tt
    local ppt
    local wr
    local pf
    local dd
    local span
    local rj
    local cd

    tc="$(metric_or_fallback "$rep" "compare_trades_closed" "trades_closed")"
    tt="$(metric_or_fallback "$rep" "compare_total_pnl_est" "total_pnl_est")"
    ppt="$(metric_or_fallback "$rep" "compare_pnl_per_trade" "")"
    wr="$(metric_or_fallback "$rep" "compare_win_rate_pct" "win_rate")"
    pf="$(metric_or_fallback "$rep" "compare_profit_factor" "profit_factor")"
    dd="$(metric_or_fallback "$rep" "compare_max_drawdown" "max_drawdown")"
    span="$(metric_or_fallback "$rep" "compare_run_span_secs" "run_span_secs")"
    rj="$(metric_or_fallback "$rep" "compare_rejects_total" "rejects_total")"
    cd="$(metric_or_fallback "$rep" "compare_cooldown_merged_symbol_secs" "cooldown_merged_symbol_secs")"

    printf "%-18s %-8s %-14s %-12s %-10s %-8s %-10s %-8s %-10s %-8s\n" \
      "$preset" "$tc" "$tt" "$ppt" "$wr" "$pf" "$dd" "$span" "$rj" "$cd"
  done
}

render_guardrails_table() {
  local bench="$1"
  local descriptor="$2"

  echo
  echo "======================================================================================================================================"
  echo "STRUCTURAL GUARDRAILS ($bench, $descriptor)"
  echo "======================================================================================================================================"
  printf "%-18s %-10s %-12s %-11s %-9s %-12s %-10s %-11s %-11s %-22s\n" \
    "preset" "activity" "open_pos_end" "reject_free" "flat_end" "dust_ignored" "close_min" "status" "guardrail" "note"

  for preset in "${PRESET_LIST[@]}"; do
    local rep="$OUTDIR/${ts}_${bench}_${preset}.report.txt"

    local tc
    local activity
    local open_pos
    local reject_free
    local flat_end
    local dust_ignored
    local close_min
    local status
    local guardrail
    local note

    tc="$(metric_or_fallback "$rep" "compare_trades_closed" "trades_closed")"
    activity="$(metric_or_fallback "$rep" "compare_activity_band" "")"
    if [[ "$activity" == "-" ]]; then
      activity="$(activity_label "$tc")"
    fi

    open_pos="$(metric_or_fallback "$rep" "compare_open_positions_count" "")"
    reject_free="$(metric_or_fallback "$rep" "compare_reject_free" "")"
    flat_end="$(metric_or_fallback "$rep" "compare_end_state_flat" "")"
    dust_ignored="$(metric_or_fallback "$rep" "compare_dust_open_positions_ignored" "")"
    close_min="$(metric_or_fallback "$rep" "compare_close_exceptions_total" "")"

    status="$(metric_or_fallback "$rep" "compare_structural_status" "")"
    if [[ "$status" == "-" ]]; then
      status="$(structural_status "$reject_free" "$flat_end")"
    fi

    guardrail="$(guardrail_pass_for_report "$rep")"
    note="$(guardrail_note_for_report "$rep")"

    printf "%-18s %-10s %-12s %-11s %-9s %-12s %-10s %-11s %-11s %-22s\n" \
      "$preset" \
      "$activity" \
      "$open_pos" \
      "$(yesno01 "$reject_free")" \
      "$(yesno01 "$flat_end")" \
      "$dust_ignored" \
      "$close_min" \
      "$status" \
      "$(yesno01 "$guardrail")" \
      "$note"
  done
}

render_consistency_table() {
  local bench="$1"
  local descriptor="$2"

  echo
  echo "================================================================="
  echo "REPORT CONSISTENCY ($bench, $descriptor)"
  echo "================================================================="
  printf "%-18s %-8s %-12s %-12s\n" \
    "preset" "issues" "report_ok" "strict_ok"

  for preset in "${PRESET_LIST[@]}"; do
    local rep="$OUTDIR/${ts}_${bench}_${preset}.report.txt"
    local issues

    issues="$(report_consistency_issue_count "$rep")"

    printf "%-18s %-8s %-12s %-12s\n" \
      "$preset" \
      "$issues" \
      "$( [[ "$issues" == "0" ]] && printf "%s" "yes" || printf "%s" "no" )" \
      "$( [[ "$FAIL_DIRTY" == "1" && "$issues" != "0" ]] && printf "%s" "no" || printf "%s" "yes" )"
  done
}

enforce_guardrails() {
  local bench="$1"
  local any_fail="0"

  for preset in "${PRESET_LIST[@]}"; do
    local rep="$OUTDIR/${ts}_${bench}_${preset}.report.txt"
    local guardrail
    local note
    local issues

    guardrail="$(guardrail_pass_for_report "$rep")"
    note="$(guardrail_note_for_report "$rep")"
    issues="$(report_consistency_issue_count "$rep")"

    if [[ "$guardrail" != "1" ]]; then
      any_fail="1"
      echo "guardrail_fail bench=$bench preset=$preset note=$note report=$rep" >&2
    fi

    if [[ "$issues" != "0" ]]; then
      any_fail="1"
      echo "report_consistency_fail bench=$bench preset=$preset issues=$issues report=$rep" >&2
    fi
  done

  if [[ "$any_fail" == "1" ]]; then
    return 1
  fi

  echo "guardrail_pass bench=$bench presets=${PRESET_LIST[*]}"
}

render_qualified_ranking() {
  local bench="$1"
  local descriptor="$2"

  echo
  echo "================================================================="
  echo "QUALIFIED RANKING ($bench, $descriptor)"
  echo "================================================================="
  printf "%-18s %-9s %-11s %-14s %-28s\n" \
    "preset" "rank_ok" "status" "total_pnl_est" "note"

  local best_preset=""
  local best_total=""

  for preset in "${PRESET_LIST[@]}"; do
    local rep="$OUTDIR/${ts}_${bench}_${preset}.report.txt"

    local status
    local rank_ok
    local total
    local note
    local trades
    local min_trades

    status="$(metric_or_fallback "$rep" "compare_structural_status" "")"
    if [[ "$status" == "-" ]]; then
      local reject_free
      local flat_end
      reject_free="$(metric_or_fallback "$rep" "compare_reject_free" "")"
      flat_end="$(metric_or_fallback "$rep" "compare_end_state_flat" "")"
      status="$(structural_status "$reject_free" "$flat_end")"
    fi

    total="$(metric_or_fallback "$rep" "compare_total_pnl_est" "total_pnl_est")"
    trades="$(metric_or_fallback "$rep" "compare_trades_closed" "trades_closed")"
    min_trades="$(metric_or_fallback "$rep" "compare_rank_min_trades_required" "")"
    if [[ "$min_trades" == "-" || -z "$min_trades" ]]; then
      min_trades="3"
    fi

    rank_ok="$(metric_or_fallback "$rep" "compare_rank_eligible" "")"
    if [[ "$rank_ok" == "-" ]]; then
      rank_ok="$(derive_rank_ok_from_fields "$status" "$total" "$trades" "$min_trades")"
    fi

    note="$(metric_or_fallback "$rep" "compare_rank_note" "")"
    if [[ "$note" == "-" ]]; then
      note="$(rank_note_for_fields "$status" "$total" "$trades" "$min_trades")"
    fi

    printf "%-18s %-9s %-11s %-14s %-28s\n" \
      "$preset" \
      "$(yesno01 "$rank_ok")" \
      "$status" \
      "$total" \
      "$note"

    if [[ "$rank_ok" == "1" && "$total" != "-" ]]; then
      if [[ -z "$best_preset" ]]; then
        best_preset="$preset"
        best_total="$total"
      else
        if float_gt "$total" "$best_total"; then
          best_preset="$preset"
          best_total="$total"
        fi
      fi
    fi
  done

  echo
  if [[ -n "$best_preset" ]]; then
    echo "qualified_winner=$best_preset total_pnl_est=$best_total"
  else
    echo "qualified_winner=(none)"
  fi
}

run_suite() {
  local bench="$1"
  local secs
  local mode
  local ticks=""
  local descriptor

  secs="$(bench_secs "$bench")"
  mode="$(resolve_run_mode "$bench")"

  if [[ "$mode" == "ticks" ]]; then
    ticks="$(bench_ticks "$bench" "$secs")"
  fi

  descriptor="$(mode_descriptor "$mode" "$secs" "$ticks")"

  local preset
  for preset in "${PRESET_LIST[@]}"; do
    run_one "$bench" "$preset" "$secs" "$mode" "$ticks"
  done

  render_compare_table "$bench" "$descriptor"
  render_guardrails_table "$bench" "$descriptor"
  render_consistency_table "$bench" "$descriptor"
  render_qualified_ranking "$bench" "$descriptor"

  if [[ "$FAIL_DIRTY" == "1" ]]; then
    echo
    echo "Guardrail enforcement enabled (--fail-dirty)."
    enforce_guardrails "$bench"
  fi
}

parse_presets "$PRESETS"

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
echo "Tip: tick mode is a fast deterministic horizon, not a literal wall-clock replay."
echo "Tip: for fast runs, report.compare_run_span_secs is the truth surface for realized span."
echo "Tip: throughput is now a stress/activity preset; selective_intraday is the quality-first preset."
echo "Tip: use --presets selective_intraday for the new 50 bps floor workflow."
echo "Tip: use --skip-summary to shave a little more iteration time off the harness."
echo "Tip: use --bench-mode wall only for slower confirmation runs."