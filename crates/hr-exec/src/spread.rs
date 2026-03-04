// crates/hr-exec/src/spread.rs

use hr_core::Quote;

#[derive(Debug, Clone)]
pub struct SpreadCheck {
    pub spread_bps: f64,
    pub ok: bool,
    pub reason: String,
}

/// Spread in basis points: (ask - bid) / mid * 10_000
pub fn compute_spread_bps(q: &Quote) -> f64 {
    let bid = q.bid.max(0.0);
    let ask = q.ask.max(0.0);

    if bid <= 0.0 || ask <= 0.0 || ask < bid {
        return f64::INFINITY;
    }

    let mid = ((bid + ask) * 0.5).max(1e-9);
    ((ask - bid) / mid) * 10_000.0
}

pub fn check_spread(q: &Quote, max_spread_bps: f64) -> SpreadCheck {
    let spread_bps = compute_spread_bps(q);

    if !spread_bps.is_finite() {
        return SpreadCheck {
            spread_bps,
            ok: false,
            reason: "spread: invalid quote (bid/ask)".to_string(),
        };
    }

    if spread_bps > max_spread_bps {
        return SpreadCheck {
            spread_bps,
            ok: false,
            reason: format!("spread: {:.1} bps > {:.1} bps cap", spread_bps, max_spread_bps),
        };
    }

    SpreadCheck {
        spread_bps,
        ok: true,
        reason: format!("spread: {:.1} bps <= {:.1} bps cap", spread_bps, max_spread_bps),
    }
}