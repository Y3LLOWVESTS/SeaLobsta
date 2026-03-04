#!/usr/bin/env bash
set -euo pipefail

# GUI convenience wrapper.
#
# SIM (default):
#   bash scripts/dev_run_gui.sh
#
# Replay:
#   HOODRUNNER_REPLAY=./data/session_dense.bt.jsonl bash scripts/dev_run_gui.sh
#
# Replay (animated):
#   HOODRUNNER_REPLAY=./data/session_dense.bt.jsonl HOODRUNNER_REPLAY_SLEEP_MS=2 bash scripts/dev_run_gui.sh

cargo run -p hr-gui