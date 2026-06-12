use hr_core::{Bias, Candle, PatternOverlay, PatternOverlayKind, Timeframe};
use hr_features::FeatureSet;
use hr_patterns::context::PatternContext;
use hr_patterns::detectors::{
    bb_squeeze, breakout_retest, candlesticks, channel_wedge, double_top_bottom, inside_bar,
    range_rejection, rsi_divergence, sweep_reclaim, triangle,
};

fn make_candle(
    symbol: &str,
    tf: Timeframe,
    ts: u64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
) -> Candle {
    let mut h = high.max(open).max(close);
    let mut l = low.min(open).min(close);
    if l <= 0.0 {
        l = 0.0001;
    }
    if h < l {
        h = l;
    }
    Candle {
        symbol: symbol.to_string(),
        timeframe: tf,
        ts_epoch_secs: ts,
        open,
        high: h,
        low: l,
        close,
        volume: 1.0,
    }
}

fn has_hline(overlays: &[PatternOverlay], kind: PatternOverlayKind) -> bool {
    overlays
        .iter()
        .any(|ov| matches!(ov, PatternOverlay::HLine { kind: k, .. } if *k == kind))
}

fn has_zone(overlays: &[PatternOverlay]) -> bool {
    overlays.iter().any(|ov| matches!(ov, PatternOverlay::Zone { .. }))
}

fn has_segment(overlays: &[PatternOverlay]) -> bool {
    overlays
        .iter()
        .any(|ov| matches!(ov, PatternOverlay::Segment { .. }))
}

fn has_cone(overlays: &[PatternOverlay], kind: PatternOverlayKind) -> bool {
    overlays
        .iter()
        .any(|ov| matches!(ov, PatternOverlay::Cone { kind: k, .. } if *k == kind))
}

#[test]
fn golden_double_top_emits_overlays() {
    // ✅ Known-good sequence (this previously passed with current detector gates)
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;

    let mut candles: Vec<Candle> = Vec::new();

    // Warmup climb
    for i in 0..30 {
        let close = 95.0 + (i as f64) * 0.12;
        candles.push(make_candle(
            sym,
            tf,
            ts,
            close - 0.10,
            close + 0.20,
            close - 0.30,
            close,
        ));
        ts += tf.secs();
    }

    // First top
    candles.push(make_candle(sym, tf, ts, 99.50, 100.00, 99.20, 99.80));
    ts += tf.secs();

    // Pullback (creates neckline depth)
    for i in 0..10 {
        let close = 99.30 - (i as f64) * 0.15;
        candles.push(make_candle(
            sym,
            tf,
            ts,
            close + 0.05,
            close + 0.25,
            close - 0.35,
            close,
        ));
        ts += tf.secs();
    }

    // Recovery but keep highs under touch threshold (so we still have just two key touches)
    for i in 0..18 {
        let close = 98.00 + (i as f64) * 0.07;
        candles.push(make_candle(
            sym,
            tf,
            ts,
            close - 0.10,
            (close + 0.25).min(99.60),
            close - 0.35,
            close,
        ));
        ts += tf.secs();
    }

    // Final rejecting touch (second touch near hi + rejection close)
    candles.push(make_candle(sym, tf, ts, 99.80, 100.10, 99.50, 99.60));

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = double_top_bottom::detect(&ctx).expect("double top should trigger");
    assert_eq!(det.name, "Double Top");
    assert_eq!(det.bias, Bias::Bearish);
    assert!(det.confidence > 0.35);

    assert!(has_zone(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
}

#[test]
fn golden_range_rejection_high_emits_overlays() {
    // ✅ Known-good sequence (resistance is established BEFORE last two candles)
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;

    let mut candles: Vec<Candle> = Vec::new();

    for i in 0..58 {
        let close = 97.0 + ((i % 5) as f64 - 2.0) * 0.08;
        let (open, high, low) = (close - 0.10, close + 0.40, close - 0.40);

        // Plant a stable resistance + a deep support inside the window used by prior_*.
        if i == 10 {
            candles.push(make_candle(sym, tf, ts, 96.90, 100.00, 96.60, 97.10));
        } else if i == 15 {
            candles.push(make_candle(sym, tf, ts, 96.90, 97.40, 94.00, 96.80));
        } else {
            candles.push(make_candle(sym, tf, ts, open, high, low, close));
        }

        ts += tf.secs();
    }

    // Prev candle: approach near resistance
    candles.push(make_candle(sym, tf, ts, 99.40, 100.00, 99.00, 99.80));
    ts += tf.secs();

    // Last candle: pierce above res + close back inside
    candles.push(make_candle(sym, tf, ts, 99.70, 100.40, 99.10, 99.30));

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = range_rejection::detect(&ctx).expect("range rejection high should trigger");
    assert_eq!(det.name, "Range Rejection High");
    assert_eq!(det.bias, Bias::Bearish);
    assert!(det.confidence > 0.35);

    assert!(has_zone(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Level));
    assert!(has_cone(&det.overlays, PatternOverlayKind::Target));
}

#[test]
fn golden_breakout_retest_bullish_emits_cone() {
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;
    let mut candles: Vec<Candle> = Vec::new();

    // Establish prior structure and a stable resistance around 100.
    for i in 0..40 {
        let close = 99.00 + ((i % 4) as f64 - 1.5) * 0.12;
        if i == 8 {
            candles.push(make_candle(sym, tf, ts, 99.10, 100.00, 98.70, 99.20));
        } else if i == 13 {
            candles.push(make_candle(sym, tf, ts, 99.00, 99.40, 97.80, 98.90));
        } else {
            candles.push(make_candle(
                sym,
                tf,
                ts,
                close - 0.10,
                close + 0.35,
                close - 0.35,
                close,
            ));
        }
        ts += tf.secs();
    }

    // prev2: still below breakout threshold
    candles.push(make_candle(sym, tf, ts, 99.80, 100.00, 99.50, 99.95));
    ts += tf.secs();

    // prev1: breakout above prior resistance
    candles.push(make_candle(sym, tf, ts, 100.00, 100.85, 99.95, 100.55));
    ts += tf.secs();

    // last: retest holds
    candles.push(make_candle(sym, tf, ts, 100.50, 100.70, 100.10, 100.35));

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = breakout_retest::detect(&ctx).expect("bullish breakout retest should trigger");
    assert_eq!(det.name, "Breakout Retest");
    assert_eq!(det.bias, Bias::Bullish);
    assert!(det.confidence > 0.30);

    assert!(has_zone(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Level));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_cone(&det.overlays, PatternOverlayKind::Target));
}

#[test]
fn golden_ascending_triangle_emits_cone() {
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;
    let mut candles: Vec<Candle> = Vec::new();

    // Warmup
    for i in 0..40 {
        let close = 104.5 + if i % 2 == 0 { -0.25 } else { 0.25 };
        candles.push(make_candle(
            sym,
            tf,
            ts,
            close - 0.10,
            close + 0.35,
            close - 0.35,
            close,
        ));
        ts += tf.secs();
    }

    let mut push = |open: f64, high: f64, low: f64, close: f64, candles: &mut Vec<Candle>, ts: &mut u64| {
        candles.push(make_candle(sym, tf, *ts, open, high, low, close));
        *ts += tf.secs();
    };

    // Wave 1 -> pivot high 1, then pivot low 1
    for i in 0..6 {
        let close = 104.0 + i as f64 * 0.90;
        push(close - 0.20, close + 0.40, close - 0.50, close, &mut candles, &mut ts);
    }
    push(109.4, 110.0, 108.8, 109.2, &mut candles, &mut ts); // high1
    for i in 0..6 {
        let close = 108.5 - i as f64 * 1.30;
        push(close + 0.20, close + 0.50, close - 0.60, close, &mut candles, &mut ts);
    }
    push(100.8, 101.2, 100.0, 100.6, &mut candles, &mut ts); // low1

    // Wave 2 -> pivot high 2, then pivot low 2
    for i in 0..6 {
        let close = 102.0 + i as f64 * 1.25;
        push(close - 0.20, close + 0.40, close - 0.50, close, &mut candles, &mut ts);
    }
    push(109.3, 109.8, 108.9, 109.1, &mut candles, &mut ts); // high2
    for i in 0..6 {
        let close = 108.0 - i as f64 * 0.90;
        push(close + 0.20, close + 0.40, close - 0.50, close, &mut candles, &mut ts);
    }
    push(103.5, 103.9, 103.1, 103.4, &mut candles, &mut ts); // low2

    // Wave 3 -> pivot high 3, then pivot low 3
    for i in 0..6 {
        let close = 104.5 + i as f64 * 0.90;
        push(close - 0.20, close + 0.35, close - 0.45, close, &mut candles, &mut ts);
    }
    push(109.5, 110.1, 109.0, 109.3, &mut candles, &mut ts); // high3
    for i in 0..6 {
        let close = 108.0 - i as f64 * 0.30;
        push(close + 0.10, close + 0.35, close - 0.35, close, &mut candles, &mut ts);
    }
    push(106.8, 107.1, 106.4, 106.6, &mut candles, &mut ts); // low3

    // Breakout
    push(108.5, 109.8, 108.2, 109.4, &mut candles, &mut ts);
    push(109.6, 111.4, 109.4, 111.1, &mut candles, &mut ts);

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = triangle::detect(&ctx).expect("ascending triangle should trigger");
    assert_eq!(det.name, "Ascending Triangle");
    assert_eq!(det.bias, Bias::Bullish);
    assert!(det.confidence > 0.25);

    assert!(has_segment(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Level));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_cone(&det.overlays, PatternOverlayKind::Target));
}

#[test]
fn golden_evening_star_emits_overlays() {
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;

    let mut candles: Vec<Candle> = Vec::new();

    for i in 0..20 {
        let close = 99.50 + (i as f64) * 0.01;
        candles.push(make_candle(sym, tf, ts, close - 0.05, close + 0.10, close - 0.10, close));
        ts += tf.secs();
    }

    candles.push(make_candle(sym, tf, ts, 99.90, 100.28, 99.85, 100.20));
    ts += tf.secs();

    candles.push(make_candle(sym, tf, ts, 100.23, 100.32, 100.10, 100.21));
    ts += tf.secs();

    candles.push(make_candle(sym, tf, ts, 100.22, 100.24, 99.95, 100.05));

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let dets = candlesticks::detect_all(&ctx);
    let det = dets
        .into_iter()
        .find(|d| d.name == "Evening Star")
        .expect("evening star should trigger");

    assert_eq!(det.bias, Bias::Bearish);
    assert!(det.confidence > 0.35);

    assert!(has_zone(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Level));
}

#[test]
fn golden_bb_squeeze_breakout_emits_overlays() {
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;

    let mut candles: Vec<Candle> = Vec::new();

    for i in 0..40 {
        let base = 100.0 + if i % 2 == 0 { -0.25 } else { 0.25 };
        candles.push(make_candle(sym, tf, ts, base - 0.05, base + 0.10, base - 0.10, base));
        ts += tf.secs();
    }

    for i in 0..30 {
        let base = 100.0 + if i % 2 == 0 { 0.00 } else { 0.05 };
        candles.push(make_candle(sym, tf, ts, base - 0.03, base + 0.06, base - 0.06, base));
        ts += tf.secs();
    }

    candles.push(make_candle(sym, tf, ts, 100.10, 101.50, 100.00, 101.20));

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = bb_squeeze::detect(&ctx).expect("bb squeeze breakout should trigger");
    assert_eq!(det.bias, Bias::Bullish);
    assert!(det.confidence > 0.20);

    assert!(has_zone(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Guide));
}

#[test]
fn golden_channel_wedge_breakout_emits_overlays() {
    let sym = "TEST";
    let tf = Timeframe::S15;

    let mut candles: Vec<Candle> = Vec::new();
    let mut ts = 0u64;

    // Falling wedge generator (highs falling faster than lows), lots of pivot structure.
    for i in 0..99usize {
        let upper = 110.0 - 0.04 * (i as f64);
        let lower = 100.0 - 0.02 * (i as f64);
        let mid = (upper + lower) * 0.5;

        let hi = upper + if i % 5 == 2 { 1.0 } else { 0.2 };
        let lo = lower - if i % 5 == 2 { 1.0 } else { 0.2 };

        candles.push(make_candle(sym, tf, ts, mid, hi, lo, mid));
        ts += tf.secs();
    }

    // Breakout candle
    candles.push(make_candle(sym, tf, ts, 112.30, 112.80, 112.00, 112.50));

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = channel_wedge::detect(&ctx).expect("channel/wedge should trigger");
    assert_eq!(det.name, "Falling Wedge");
    assert_eq!(det.bias, Bias::Bullish);
    assert!(det.confidence > 0.25);

    assert!(has_segment(&det.overlays));
    assert!(has_zone(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_cone(&det.overlays, PatternOverlayKind::Target));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Level));
}

#[test]
fn golden_inside_bar_breakout_emits_overlays() {
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;

    let mut candles: Vec<Candle> = Vec::new();

    for i in 0..18 {
        let close = 100.0 + (i as f64) * 0.05;
        candles.push(make_candle(sym, tf, ts, close - 0.05, close + 0.15, close - 0.15, close));
        ts += tf.secs();
    }

    candles.push(make_candle(sym, tf, ts, 100.95, 102.20, 100.40, 101.80));
    ts += tf.secs();

    candles.push(make_candle(sym, tf, ts, 101.70, 102.00, 100.85, 101.25));
    ts += tf.secs();

    candles.push(make_candle(sym, tf, ts, 101.30, 103.20, 101.10, 103.00));

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = inside_bar::detect(&ctx).expect("inside bar breakout should trigger");
    assert_eq!(det.name, "Inside Bar Breakout");
    assert_eq!(det.bias, Bias::Bullish);
    assert!(det.confidence > 0.25);

    assert!(has_zone(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Level));
}

#[test]
fn golden_sweep_reclaim_emits_overlays() {
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;

    let mut candles: Vec<Candle> = Vec::new();

    for i in 0..28 {
        let base = 100.0 + if i % 2 == 0 { -0.20 } else { 0.20 };
        candles.push(make_candle(sym, tf, ts, base - 0.05, 101.00, 99.00, base));
        ts += tf.secs();
    }

    candles.push(make_candle(sym, tf, ts, 100.10, 101.00, 99.00, 100.00));
    ts += tf.secs();

    candles.push(make_candle(sym, tf, ts, 99.80, 100.50, 98.30, 99.70));

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = sweep_reclaim::detect(&ctx).expect("sweep reclaim should trigger");
    assert_eq!(det.name, "Sweep Reclaim");
    assert_eq!(det.bias, Bias::Bullish);
    assert!(det.confidence > 0.25);

    assert!(has_zone(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Level));
}

#[test]
fn golden_rsi_bull_divergence_emits_overlays() {
    let sym = "TEST";
    let tf = Timeframe::S15;
    let mut ts = 0u64;

    // down 25, up 20, down 10, then chop 15.
    let mut closes: Vec<f64> = Vec::new();
    let mut p = 110.0;

    for _ in 0..25 {
        p -= 0.35;
        closes.push(p);
    }
    for _ in 0..20 {
        p += 0.4;
        closes.push(p);
    }
    for _ in 0..10 {
        p -= 0.18;
        closes.push(p);
    }
    for i in 0..15 {
        p += if i % 2 == 0 { 0.12 } else { -0.10 };
        closes.push(p);
    }

    assert_eq!(closes.len(), 70);

    let spike_low = |idx: usize| -> f64 {
        match idx {
            5 => 6.0,
            23 => 0.8,
            54 => 7.0,
            _ => 0.0,
        }
    };
    let spike_high = |idx: usize| -> f64 {
        match idx {
            12 => 0.7,
            38 => 0.9,
            62 => 0.6,
            _ => 0.0,
        }
    };

    let mut candles: Vec<Candle> = Vec::new();
    for (i, close) in closes.iter().copied().enumerate() {
        let open = close - 0.05;
        let high = close + 0.25 + spike_high(i);
        let low = close - 0.25 - spike_low(i);
        candles.push(make_candle(sym, tf, ts, open, high, low, close));
        ts += tf.secs();
    }

    let fs = FeatureSet::compute(sym, tf, &candles).expect("features compute");
    let ctx = PatternContext::new(&candles, &fs);

    let det = rsi_divergence::detect(&ctx).expect("rsi bull divergence should trigger");
    assert_eq!(det.name, "RSI Bull Divergence");
    assert_eq!(det.bias, Bias::Bullish);
    assert!(det.confidence > 0.25);

    assert!(has_segment(&det.overlays));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Invalidation));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Target));
    assert!(has_hline(&det.overlays, PatternOverlayKind::Level));
}