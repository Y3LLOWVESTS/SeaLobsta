// crates/hr-features/src/indicators/zscore.rs
use crate::indicators::returns::stddev;

/// Z-score of last value vs mean/stddev of last window.
pub fn zscore_last(xs: &[f64], window: usize) -> Option<f64> {
    if xs.len() < window.max(2) {
        return None;
    }
    let slice = &xs[xs.len() - window..];
    let mean = slice.iter().sum::<f64>() / (slice.len() as f64);
    let sd = stddev(slice)?;
    if sd.abs() < 1e-12 {
        return Some(0.0);
    }
    Some((xs[xs.len() - 1] - mean) / sd)
}