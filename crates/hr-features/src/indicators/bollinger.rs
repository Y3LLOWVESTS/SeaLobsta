// crates/hr-features/src/indicators/bollinger.rs
use crate::indicators::returns::stddev;

/// Simple Bollinger bands (SMA +/- k*stddev) for the last window.
/// Returns (mid, upper, lower).
pub fn bollinger_last(prices: &[f64], window: usize, k: f64) -> Option<(f64, f64, f64)> {
    if prices.len() < window.max(2) {
        return None;
    }
    let w = window;
    let slice = &prices[prices.len() - w..];
    let mid = slice.iter().sum::<f64>() / (w as f64);
    let sd = stddev(slice)?;
    Some((mid, mid + k * sd, mid - k * sd))
}

/// Bollinger bandwidth = (upper - lower) / mid (unitless).
pub fn bollinger_bandwidth_last(prices: &[f64], window: usize, k: f64) -> Option<f64> {
    let (mid, upper, lower) = bollinger_last(prices, window, k)?;
    let m = mid.abs().max(1e-12);
    Some(((upper - lower).abs() / m).max(0.0))
}