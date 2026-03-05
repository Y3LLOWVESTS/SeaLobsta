
# SeaLobsta



> ⚠️ **WORK IN PROGRESS / PREVIEW**
>
> This repository is an early, evolving preview of SeaLobsta. Expect breaking changes, incomplete features, rough edges, and frequent refactors.

SeaLobsta is a trading bot system designed to become trustworthy before it becomes live. It uses a deterministic SIM/paper engine and a “flight recorder” journal + replay GUI so strategies can be validated visually and mechanically before connecting real market data and broker APIs.

SeaLobsta is intentionally **modular**: the project is structured to add new capabilities quickly, including support for multiple API integrations (market data, brokers, and other data sources—**including social media APIs**) as well as **AI-assisted analysis** and automation.

---

<img src="assets/screenshot.png" alt="SeaLobsta Operator Console" width="900">

## Internal Codename Note

**“HoodRunner”** was the internal codename used during early development. You may still see `HOODRUNNER_*` environment variables and internal identifiers in the code. The user-facing name is **SeaLobsta**.

---

## What Exists Right Now

✅ **Deterministic SIM engine** (synthetic market)  
✅ **Journal recording** (JSONL “flight recorder”)  
✅ **REPLAY mode**: replay journal into the GUI for audit  
✅ **Operator GUI**: watchlist + bot state + patterns + chart overlays + logs  
✅ **Patterns layer** with multiple detectors and confidence scoring  
✅ **Broker seam** (paper/sim) + execution/risk seams (designed for adapters later)

The guiding principle is:

> **Engine is the authority. GUI is the truth surface.**  
> The operator should be able to verify what the bot “saw” by sight.

---

## Roadmap (Near Future)

SeaLobsta is intentionally modular so we can add features without rewriting the core.

Planned expansions include:

- **Multiple market data APIs** (live quotes/candles, exchange feeds, etc.)
- **Multiple broker adapters** (paper + real broker integrations)
- **Social media APIs** (e.g., ingest + analyze posts from selected sources/accounts)
- **AI integration**:
  - assistant-driven analysis of market context + social signals
  - summarization, clustering, and “why” explanations
  - strategy experimentation workflows and report generation

The architecture is designed so these are “pluggable” modules behind clean seams.

---

## Quickstart

### Prerequisites
- Rust toolchain (stable) + Cargo

### Build
```bash
cargo build
```

### Run a synthetic paper session (writes a journal)

```bash
cargo run -p hr-cli -- paper --journal ./data/paper.jsonl --secs 120
```

### Generate a report from the journal

```bash
cargo run -p hr-cli -- report --input ./data/paper.jsonl
```

### Launch the GUI in REPLAY mode (flight recorder)

```bash
HOODRUNNER_REPLAY=./data/paper.jsonl cargo run -p hr-gui
```

### Launch the GUI in SIM mode

```bash
cargo run -p hr-gui
```

---

## GUI Workflow (How to Audit a Pattern)

1. Run a synthetic session to generate a journal (`paper.jsonl`)
2. Launch the GUI in **REPLAY**
3. Select a symbol from the watchlist
4. Open the **Chart** tab
5. If the UI timeframe differs from the pattern timeframe early in replay, set the chart timeframe to match the pattern’s displayed timeframe (this is normal during warmup)
6. Inspect overlays (targets/invalidation/levels/zones/segments) and compare with the “why” trace

This “record → replay → audit” loop is the foundation for correctness.

---

## Repo Structure (High Level)

This is a multi-crate workspace. Key components include:

* `hr-core` — shared types + VM view models
* `hr-bus` — event bus + commands/events
* `hr-engine` — main engine loops (ingest → features → patterns → decision → risk → exec → persist)
* `hr-data` — candle building/resampling + synthetic feed
* `hr-features` — indicators/features (ATR/EMA/RSI/etc.)
* `hr-patterns` — pattern detectors + regime classification + overlays
* `hr-exec` — execution planning seam
* `hr-risk` — risk policy seam
* `hr-store` — journal/replay/persistence utilities
* `hr-cli` — CLI tools (paper/report/backtest/etc.)
* `hr-gui` — operator console (SIM/REPLAY)

---

## Environment Variables

Some common controls:

* `HOODRUNNER_REPLAY=./path/to/journal.jsonl`
  Runs the GUI in replay/flight-recorder mode.

* `HOODRUNNER_REPLAY_SLEEP_MS=0`
  Optional delay between replay records.

* `HOODRUNNER_REPLAY_PROGRESS_EVERY=5000`
  Progress log frequency during replay.

(These keep the internal codename for now; the operator-facing name is SeaLobsta.)

---

## License

**No license has been selected yet.**
Until a license is added, treat this repository as **all rights reserved** and **not licensed for reuse**.

---

## Status

SeaLobsta is currently in a “proof and polish” phase:

* tighten overlay correctness across detectors
* add golden tests for pattern correctness
* expand long-run evaluation + reporting
* then begin integrating live data + broker adapters

---

## Disclaimer

This project is for research and engineering purposes. Nothing in this repository is financial advice, and no outcomes are guaranteed.


