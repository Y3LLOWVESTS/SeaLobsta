// crates/hr-features/src/indicators/returns.rs

/// Simple return between last and k-back: (p_last/p_prev - 1).
pub fn simple_return(prices: &[f64], k_back: usize) -> Option<f64> {
    if prices.len() < (k_back + 1) {
        return None;
    }
    let p0 = prices[prices.len() - 1];
    let p1 = prices[prices.len() - 1 - k_back];
    if p1.abs() < 1e-9 {
        return None;
    }
    Some((p0 / p1) - 1.0)
}

/// Rolling stddev over last N points (population).
pub fn stddev(xs: &[f64]) -> Option<f64> {
    if xs.is_empty() {
        return None;
    }
    let mean = xs.iter().sum::<f64>() / (xs.len() as f64);
    let var = xs.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (xs.len() as f64);
    Some(var.sqrt())
}