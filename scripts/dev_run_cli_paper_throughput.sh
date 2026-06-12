#!/usr/bin/env bash
set -euo pipefail

# Fast paper session preset: more trades + shorter cooldowns.
#
# Usage:
#   bash scripts/dev_run_cli_paper_throughput.sh
#   bash scripts/dev_run_cli_paper_throughput.sh --secs 300
#   bash scripts/dev_run_cli_paper_throughput.sh --input ./data/session_dense.jsonl
#
# Env overrides (optional):
#   JOURNAL=./data/throughput.jsonl
#   SYMBOL=SOL-USD
#   TF=5m
#
# New trade-frequency profile:
#   HOODRUNNER_TRADE_FREQUENCY=low|medium|high
# Default here is "high", but explicit per-knob env vars below still win.

export HOODRUNNER_STRATEGY="${HOODRUNNER_STRATEGY:-regime_switch}"
export HOODRUNNER_TRADE_FREQUENCY="${HOODRUNNER_TRADE_FREQUENCY:-high}"
export HOODRUNNER_TRADE_ALL="${HOODRUNNER_TRADE_ALL:-1}"

# Thresholds: tuned for current pattern confidence distributions.
export HOODRUNNER_ENTER_CONF="${HOODRUNNER_ENTER_CONF:-0.45}"
export HOODRUNNER_EXIT_CONF="${HOODRUNNER_EXIT_CONF:-0.55}"

# Min-hold to avoid instant churn.
export HOODRUNNER_MIN_HOLD_SECS="${HOODRUNNER_MIN_HOLD_SECS:-15}"

# Throttle / cooldowns (per symbol)
export HOODRUNNER_MIN_INTENT_INTERVAL_SECS="${HOODRUNNER_MIN_INTENT_INTERVAL_SECS:-1}"
export HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS="${HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS:-8}"
export HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS="${HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS:-2}"

# Write dense journals for report/replay.
export SNAPSHOT_EVERY_TICK="${SNAPSHOT_EVERY_TICK:-1}"

bash scripts/dev_run_cli_paper.sh "$@"