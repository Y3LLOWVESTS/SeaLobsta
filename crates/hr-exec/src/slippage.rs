// crates/hr-exec/src/slippage.rs

use hr_core::{OrderSide, Quote};

#[derive(Debug, Clone)]
pub struct SlippageCheck {
    pub est_slippage_bps: f64,
    pub ok: bool,
    pub reason: String,
}

/// v0.1 slippage proxy:
/// - In our SIM, fills occur at `mark` for market orders, so estimated slippage is ~0.
/// - We still keep the plumbing so future brokers can provide better estimates.
/// - If quote is missing/invalid, we treat it as “unknown” (fail-closed if you want later).
pub fn estimate_market_slippage_bps(_side: OrderSide, q: &Quote) -> f64 {
    if q.mark <= 0.0 {
        return f64::INFINITY;
    }
    0.0
}

pub fn check_market_slippage(side: OrderSide, q: &Quote, max_slippage_bps: f64) -> SlippageCheck {
    let est = estimate_market_slippage_bps(side, q);

    if !est.is_finite() {
        return SlippageCheck {
            est_slippage_bps: est,
            ok: false,
            reason: "slippage: invalid mark price".to_string(),
        };
    }

    if est > max_slippage_bps {
        return SlippageCheck {
            est_slippage_bps: est,
            ok: false,
            reason: format!("slippage: {:.1} bps > {:.1} bps cap", est, max_slippage_bps),
        };
    }

    SlippageCheck {
        est_slippage_bps: est,
        ok: true,
        reason: format!("slippage: {:.1} bps <= {:.1} bps cap", est, max_slippage_bps),
    }
}