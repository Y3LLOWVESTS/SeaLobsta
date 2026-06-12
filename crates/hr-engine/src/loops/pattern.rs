// crates/hr-engine/src/loops/pattern.rs

use crate::state::EngineState;
use hr_bus::EngineEvent;
use hr_core::*;

pub fn tick(state: &mut EngineState, bus: &hr_bus::Bus) {
    let tf_ui = state.focus.timeframe;
    let tf_base = state.candles.base_timeframe();

    // Speed policy:
    // - if trade_all is on, keep non-focus watchlist rows fresher (every 2 ticks)
    // - if trade_all is off, prioritize the focus symbol and refresh non-focus rows
    //   much less often so headless/paper runs spend less time on unused symbols
    let non_focus_stride = if state.decision_cfg.trade_all { 2 } else { 8 };

    for sym in state.symbols.clone() {
        if sym != state.focus.symbol && (state.tick % non_focus_stride != 0) {
            continue;
        }

        // Candles for each timeframe we might use
        let candles_base = state.candles.get(&sym, tf_base);
        let candles_ui = if tf_ui != tf_base {
            state.candles.get(&sym, tf_ui)
        } else {
            Vec::new()
        };

        // Prefer selected timeframe if ready; otherwise fall back to base.
        let key_ui = (sym.clone(), tf_ui);
        let key_base = (sym.clone(), tf_base);

        let mut used_tf = tf_base;
        let mut used_candles = candles_base.clone();
        let mut used_fs = state.features.get(&key_base).cloned();

        if tf_ui == tf_base {
            used_tf = tf_base;
            used_candles = candles_base.clone();
            used_fs = state.features.get(&key_base).cloned();
        } else if candles_ui.len() >= 12 {
            if let Some(fs_ui) = state.features.get(&key_ui).cloned() {
                used_tf = tf_ui;
                used_candles = candles_ui.clone();
                used_fs = Some(fs_ui);
            }
        }

        // If we don't have features yet, emit a warming placeholder so GUI isn't empty.
        let Some(fs) = used_fs else {
            emit_warming(state, bus, &sym, tf_ui);
            continue;
        };

        // Warm-up gate aligns with FeatureSet::compute (>= 12 candles)
        if used_candles.len() < 12 {
            emit_warming(state, bus, &sym, tf_ui);
            continue;
        }

        // Prefer hr-patterns; fallback to legacy derive_pattern if needed.
        let mut used_regime: Regime;
        let mut pat_name: String;
        let mut bias: Bias;
        let mut conf: f32;
        let mut inv: Option<String>;
        let mut tgt: Option<String>;
        let mut overlays: Vec<PatternOverlay>;
        let mut why: Vec<WhyPoint>;

        // Primary path: hr-patterns analyze
        let pr = hr_patterns::analyze(&used_candles, &fs);
        used_regime = pr.regime;
        pat_name = pr.name.to_string();
        bias = pr.bias;
        conf = pr.confidence;
        inv = pr.invalidation_hint;
        tgt = pr.target_hint;
        overlays = pr.overlays;
        why = pr.why;

        // Safety fallback: if hr-patterns returns too-cold confidence, use legacy heuristic
        // (keeps behavior stable while detectors mature).
        if conf < 0.20 {
            let (r2, n2, b2, c2, i2, t2, w2) = derive_pattern(&used_candles, &fs);
            used_regime = r2;
            pat_name = n2.to_string();
            bias = b2;
            conf = c2;
            inv = i2;
            tgt = t2;
            overlays = Vec::new(); // legacy path has no structured overlays
            why = w2;
        }

        // If we're still using base TF while UI selected something else, be explicit and
        // slightly de-rate confidence until selected TF is ready.
        if used_tf != tf_ui {
            conf = (conf * 0.60).clamp(0.10, 0.98);
            why.push(WhyPoint {
                short: "TF".to_string(),
                detail: format!(
                    "Using {} until {} has ≥12 candles",
                    used_tf.label(),
                    tf_ui.label()
                ),
                weight: 0.15,
            });
        }

        let detail = PatternTop {
            name: pat_name.clone(),
            timeframe: used_tf, // label with the timeframe we actually used
            bias,
            confidence: conf,
            invalidation_hint: inv,
            target_hint: tgt,
            overlays,
            why,
        };

        state.last_detail.insert(sym.clone(), detail.clone());

        bus.publish_event(EngineEvent::PatternDetail {
            symbol: sym.clone(),
            detail,
        });

        let status = SymbolStatus {
            symbol: sym.clone(),
            timeframe: used_tf, // status timeframe reflects computation TF
            regime: used_regime,
            top_pattern: pat_name,
            bias,
            confidence: conf,
            updated_ago_secs: 0,
        };

        // Cache truth surface for persistence/replay
        state.last_status.insert(sym.clone(), status.clone());

        bus.publish_event(EngineEvent::SymbolStatus(status));
    }

    emit_focus_snapshot(state, bus);
}

fn emit_focus_snapshot(state: &mut EngineState, bus: &hr_bus::Bus) {
    let sym = state.focus.symbol.clone();
    if let Some(d) = state.last_detail.get(&sym).cloned() {
        bus.publish_event(EngineEvent::PatternDetail {
            symbol: sym,
            detail: d,
        });
    }
}

fn emit_warming(state: &mut EngineState, bus: &hr_bus::Bus, sym: &str, tf_ui: Timeframe) {
    let detail = PatternTop {
        name: "Warming up".to_string(),
        timeframe: tf_ui,
        bias: Bias::Neutral,
        confidence: 0.10,
        invalidation_hint: None,
        target_hint: None,
        overlays: vec![],
        why: vec![
            WhyPoint {
                short: "Data".to_string(),
                detail: "Waiting for enough candles/features".to_string(),
                weight: 0.10,
            },
            WhyPoint {
                short: "Tip".to_string(),
                detail: "Let SIM run ~30–45 seconds to become feature-ready".to_string(),
                weight: 0.10,
            },
        ],
    };

    // Cache for focus snapshot so GUI stays populated
    state.last_detail.insert(sym.to_string(), detail.clone());

    bus.publish_event(EngineEvent::PatternDetail {
        symbol: sym.to_string(),
        detail: detail.clone(),
    });

    let status = SymbolStatus {
        symbol: sym.to_string(),
        timeframe: tf_ui,
        // Warming is intentionally conservative; "Ranging" is fine here as a placeholder regime.
        regime: Regime::Ranging,
        top_pattern: "Warming up".to_string(),
        bias: Bias::Neutral,
        confidence: 0.10,
        updated_ago_secs: 0,
    };

    // Cache truth surface for persistence/replay
    state.last_status.insert(sym.to_string(), status.clone());

    bus.publish_event(EngineEvent::SymbolStatus(status));
}

/// Legacy heuristic logic: classify regime + pick a single "top" pattern label + why-trace.
/// Kept as fallback while hr-patterns detectors mature.
fn derive_pattern(
    candles: &[Candle],
    fs: &hr_features::FeatureSet,
) -> (Regime, &'static str, Bias, f32, Option<String>, Option<String>, Vec<WhyPoint>) {
    let close = fs.close.max(1e-9);
    let slope = fs.ema_slope_norm; // normalized
    let atr_pct = fs.atr_pct;

    // Regime thresholds (tune later)
    let volatile = atr_pct > 0.012;
    let trend_up = slope > 0.00055;
    let trend_dn = slope < -0.00055;

    let regime = if volatile {
        Regime::Volatile
    } else if trend_up {
        Regime::TrendingUp
    } else if trend_dn {
        Regime::TrendingDown
    } else {
        Regime::Ranging
    };

    // Level context: recent high/low
    let (rh, rl) = recent_high_low(candles, 24);
    let near_high = ((close - rh).abs() / close) < 0.0025;
    let near_low = ((close - rl).abs() / close) < 0.0025;

    // Detect breakout + retest (simple)
    let brk_up = breakout_retest_up(candles, fs.atr);
    let brk_dn = breakout_retest_down(candles, fs.atr);

    // Pattern selection priority
    let (pat, bias) = if brk_up {
        ("Breakout Retest", Bias::Bullish)
    } else if brk_dn {
        ("Breakdown Retest", Bias::Bearish)
    } else {
        match regime {
            Regime::TrendingUp => {
                if fs.atr_pct < 0.008 && near_high {
                    ("Bull Flag", Bias::Bullish)
                } else {
                    ("Expansion Break", Bias::Bullish)
                }
            }
            Regime::TrendingDown => {
                if fs.atr_pct < 0.008 && near_low {
                    ("Bear Flag", Bias::Bearish)
                } else {
                    ("Lower-High Rejection", Bias::Bearish)
                }
            }
            Regime::Volatile => ("Expansion Break", Bias::Neutral),
            Regime::Ranging => {
                if near_high {
                    ("Lower-High Rejection", Bias::Bearish)
                } else if near_low {
                    ("Breakout Retest", Bias::Bullish)
                } else {
                    ("Breakout Retest", Bias::Neutral)
                }
            }
        }
    };

    // Confidence model (bounded)
    let base = 0.45_f32;
    let slope_boost = (slope.abs() * 800.0).min(0.35) as f32;
    let vol_penalty = if volatile { 0.10 } else { 0.0 };
    let level_boost = if brk_up || brk_dn || near_high || near_low {
        0.10
    } else {
        0.0
    };
    let conf = (base + slope_boost + level_boost - vol_penalty).clamp(0.35, 0.98);

    // Invalidation/target hints (human-ish)
    let inv = Some("break prior swing".to_string());
    let tgt = Some("measured move".to_string());

    // Why trace derived from actual features (weights are f32)
    let mut why = Vec::new();
    why.push(WhyPoint {
        short: "Structure".to_string(),
        detail: format!("recent hi/lo: {:.2} / {:.2}", rh, rl),
        weight: (0.10 + level_boost).min(0.35),
    });
    why.push(WhyPoint {
        short: "Momentum".to_string(),
        detail: format!("ema slope (norm): {:+.5}", slope),
        weight: (0.10 + slope_boost).min(0.35),
    });
    why.push(WhyPoint {
        short: "Volatility".to_string(),
        detail: format!("atr%: {:.2}%", atr_pct * 100.0),
        weight: (0.08 + (atr_pct * 8.0).min(0.22) as f32).min(0.30),
    });
    why.push(WhyPoint {
        short: "Level reaction".to_string(),
        detail: if brk_up || brk_dn {
            "break + retest signature present".to_string()
        } else if near_high || near_low {
            "price is reacting near a key level".to_string()
        } else {
            "no strong level reaction".to_string()
        },
        weight: (0.08 + level_boost).min(0.28),
    });

    (regime, pat, bias, conf, inv, tgt, why)
}

fn recent_high_low(candles: &[Candle], lookback: usize) -> (f64, f64) {
    let n = candles.len();
    let lb = lookback.min(n).max(1);
    let slice = &candles[n - lb..];
    let mut hi = slice[0].high;
    let mut lo = slice[0].low;
    for c in slice.iter() {
        if c.high > hi {
            hi = c.high;
        }
        if c.low < lo {
            lo = c.low;
        }
    }
    (hi, lo)
}

/// Very simple breakout+retest up:
fn breakout_retest_up(candles: &[Candle], atr: f64) -> bool {
    if candles.len() < 30 || atr <= 0.0 {
        return false;
    }
    let (hi, _) = recent_high_low(&candles[..candles.len() - 6], 20);
    let thr_break = hi + 0.25 * atr;
    let thr_retest = 0.35 * atr;

    let break_idx = candles
        .iter()
        .enumerate()
        .rev()
        .take(12)
        .find_map(|(i, c)| if c.close > thr_break { Some(i) } else { None });

    let Some(bi) = break_idx else {
        return false;
    };

    for c in candles.iter().skip(bi + 1) {
        if (c.close - hi).abs() <= thr_retest {
            return true;
        }
    }
    false
}

fn breakout_retest_down(candles: &[Candle], atr: f64) -> bool {
    if candles.len() < 30 || atr <= 0.0 {
        return false;
    }
    let (_, lo) = recent_high_low(&candles[..candles.len() - 6], 20);
    let thr_break = lo - 0.25 * atr;
    let thr_retest = 0.35 * atr;

    let break_idx = candles
        .iter()
        .enumerate()
        .rev()
        .take(12)
        .find_map(|(i, c)| if c.close < thr_break { Some(i) } else { None });

    let Some(bi) = break_idx else {
        return false;
    };

    for c in candles.iter().skip(bi + 1) {
        if (c.close - lo).abs() <= thr_retest {
            return true;
        }
    }
    false
}