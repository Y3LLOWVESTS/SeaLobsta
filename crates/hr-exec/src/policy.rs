use crate::order_plan::{OrderPlan, PlannedOrderKind};
use crate::replace::ReplacePolicy;
use crate::slippage::check_market_slippage;
use crate::spread::check_spread;
use hr_broker::BrokerCaps;
use hr_core::{OrderSide, OrderType, Quote};

const QTY_EPS: f64 = 1e-12;
const MIN_NOTIONAL_BUFFER_BPS: f64 = 25.0;
const MIN_NOTIONAL_BUFFER_ABS: f64 = 1e-9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecIntentKind {
    EnterLong,
    ExitLong,
}

#[derive(Debug, Clone)]
pub struct ExecIntent {
    pub symbol: String,
    pub kind: ExecIntentKind,

    /// Human reason that came from decision/risk (used in logs).
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct ExecSettings {
    /// Maximum allowed spread (bps). In SIM snapshots bid==ask so this is usually 0.
    pub max_spread_bps: f64,

    /// Maximum allowed slippage (bps). In SIM proxy is ~0 but kept for future venues.
    pub max_slippage_bps: f64,

    /// Do not place a new order if there is any open order for the symbol.
    pub no_stacking: bool,

    /// Fallback entry size map (behavior-preserving from engine exec).
    pub default_entry_qty: f64,

    pub replace_policy: ReplacePolicy,

    /// If true: reject qty that cannot be represented at caps precision.
    /// If false: quantize DOWN to caps precision for ordinary sizing.
    ///
    /// Note: entry minimum-rescue may still quantize UP internally so the
    /// final order remains tradeable after precision/min-notional enforcement.
    ///
    /// v0.1 default: false (quantize) to avoid float-noise rejections in SIM/replay.
    pub strict_precision: bool,
}

impl Default for ExecSettings {
    fn default() -> Self {
        Self {
            max_spread_bps: 25.0,
            max_slippage_bps: 30.0,
            no_stacking: true,
            default_entry_qty: 0.01,
            replace_policy: ReplacePolicy::default(),
            strict_precision: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExecContext {
    pub quote: Option<Quote>,

    /// Current position qty (for exits).
    pub pos_qty: f64,

    /// Engine-derived: whether there are open orders for this symbol.
    pub has_open_orders: bool,

    /// Optional override for entry qty (e.g., ATR sizing from hr-risk).
    /// If None, we use legacy symbol table / default_entry_qty.
    pub entry_qty_override: Option<f64>,

    /// Broker capability surface (min sizes, supported order types, precision).
    pub caps: BrokerCaps,

    pub settings: ExecSettings,
}

#[derive(Debug, Clone)]
pub struct ExecReject {
    pub reason: String,
    pub apply_reject_cooldown: bool,
}

pub fn build_plan(intent: &ExecIntent, ctx: &ExecContext) -> Result<OrderPlan, ExecReject> {
    let q = ctx.quote.clone().ok_or_else(|| ExecReject {
        reason: "exec: missing quote".to_string(),
        apply_reject_cooldown: true,
    })?;

    // No stacking. Treat this as a busy/defer condition, not a cooldown-worthy hard failure.
    if ctx.settings.no_stacking && ctx.has_open_orders {
        return Err(ExecReject {
            reason: "exec: open order exists (no stacking)".to_string(),
            apply_reject_cooldown: false,
        });
    }

    // Spread gate
    let sp = check_spread(&q, ctx.settings.max_spread_bps);
    if !sp.ok {
        return Err(ExecReject {
            reason: sp.reason,
            apply_reject_cooldown: true,
        });
    }

    match intent.kind {
        ExecIntentKind::EnterLong => {
            // Entry qty source:
            // 1) optional override (risk sizing)
            // 2) legacy symbol table
            // 3) default_entry_qty
            let (qty_src, mut buy_qty) = if let Some(qty) = ctx.entry_qty_override {
                ("override", qty)
            } else {
                (
                    "legacy",
                    entry_qty_for_symbol(&intent.symbol)
                        .unwrap_or(ctx.settings.default_entry_qty),
                )
            };

            if !buy_qty.is_finite() || buy_qty <= 0.0 {
                return Err(ExecReject {
                    reason: "exec: invalid entry qty".to_string(),
                    apply_reject_cooldown: true,
                });
            }

            // Caps: order type support (v0.1 market-only)
            ensure_caps_supports(&ctx.caps, OrderType::Market)?;

            // Ordinary precision handling first.
            buy_qty = caps_adjust_qty(buy_qty, &ctx.caps, ctx.settings.strict_precision)?;

            // Then enforce a safe, precision-aware minimum tradeable quantity.
            // This uses a small buffer above exact min_notional so we do not land
            // right on the edge and fall back below minimum after quantization.
            let qty_adj_note = if let Some(min_qty) = min_tradeable_qty(&q, &ctx.caps) {
                if buy_qty + QTY_EPS < min_qty {
                    buy_qty = min_qty;
                    Some("min_tradeable_buffered")
                } else {
                    None
                }
            } else {
                None
            };

            caps_check_qty_and_notional(&q, buy_qty, &ctx.caps)?;

            if buy_qty <= QTY_EPS {
                return Err(ExecReject {
                    reason: "exec: entry qty too small".to_string(),
                    apply_reject_cooldown: true,
                });
            }

            // Slippage gate (SIM proxy)
            let sl = check_market_slippage(OrderSide::Buy, &q, ctx.settings.max_slippage_bps);
            if !sl.ok {
                return Err(ExecReject {
                    reason: sl.reason,
                    apply_reject_cooldown: true,
                });
            }

            let why = match qty_adj_note {
                Some(adj) => format!(
                    "ok: enter_long; qty_src={}; qty_adj={}; {}; {}",
                    qty_src, adj, sp.reason, sl.reason
                ),
                None => format!(
                    "ok: enter_long; qty_src={}; {}; {}",
                    qty_src, sp.reason, sl.reason
                ),
            };

            Ok(OrderPlan::market(
                &intent.symbol,
                PlannedOrderKind::Entry,
                OrderSide::Buy,
                buy_qty,
                why,
                Some(q),
            ))
        }

        ExecIntentKind::ExitLong => {
            if ctx.pos_qty <= QTY_EPS {
                return Err(ExecReject {
                    reason: "exec: no position to exit".to_string(),
                    apply_reject_cooldown: false, // don’t cooldown on “already flat”
                });
            }

            // Caps: order type support (v0.1 market-only)
            ensure_caps_supports(&ctx.caps, OrderType::Market)?;

            // Close-only precision handling favors exact flattening over leaving immortal dust.
            let (qty, precision_adj_note) =
                caps_adjust_close_qty(ctx.pos_qty, &ctx.caps, ctx.settings.strict_precision)?;

            if qty <= QTY_EPS {
                return Err(ExecReject {
                    reason: "exec: exit qty rounded to zero".to_string(),
                    apply_reject_cooldown: false,
                });
            }

            // Close-only exception:
            // ExitLong in v0.1 is always a full-position close intent, not a partial take-profit.
            // If the current position drifts below venue min_qty/min_notional, we still allow
            // the reducing close instead of rejecting forever.
            let close_adj_note = caps_check_close_qty_and_notional(&q, qty, &ctx.caps)?;

            // Slippage gate (SIM proxy)
            let sl = check_market_slippage(OrderSide::Sell, &q, ctx.settings.max_slippage_bps);
            if !sl.ok {
                return Err(ExecReject {
                    reason: sl.reason,
                    apply_reject_cooldown: true,
                });
            }

            let mut why = "ok: exit_long".to_string();
            if let Some(adj) = precision_adj_note {
                why.push_str("; qty_adj=");
                why.push_str(adj);
            }
            if let Some(adj) = close_adj_note {
                why.push_str("; qty_adj=");
                why.push_str(adj);
            }
            why.push_str("; ");
            why.push_str(&sp.reason);
            why.push_str("; ");
            why.push_str(&sl.reason);

            Ok(OrderPlan::market(
                &intent.symbol,
                PlannedOrderKind::Exit,
                OrderSide::Sell,
                qty,
                why,
                Some(q),
            ))
        }
    }
}

fn ensure_caps_supports(caps: &BrokerCaps, t: OrderType) -> Result<(), ExecReject> {
    if caps.supports(t) {
        Ok(())
    } else {
        Err(ExecReject {
            reason: format!("exec: broker does not support {}", t.label()),
            apply_reject_cooldown: true,
        })
    }
}

fn caps_adjust_qty(
    qty: f64,
    caps: &BrokerCaps,
    strict_precision: bool,
) -> Result<f64, ExecReject> {
    if !qty.is_finite() || qty <= 0.0 {
        return Err(ExecReject {
            reason: "exec: qty <= 0".to_string(),
            apply_reject_cooldown: true,
        });
    }

    let Some(p) = caps.qty_precision else {
        return Ok(qty);
    };

    let factor = 10_f64.powi((p.min(12)) as i32);
    if !factor.is_finite() || factor <= 0.0 {
        return Ok(qty);
    }

    if strict_precision {
        let rounded = (qty * factor).round() / factor;
        if (rounded - qty).abs() > 1e-12 {
            return Err(ExecReject {
                reason: format!("exec: qty {:.10} exceeds qty_precision {}", qty, p),
                apply_reject_cooldown: true,
            });
        }
        Ok(rounded)
    } else {
        Ok((qty * factor).floor() / factor)
    }
}

fn caps_adjust_close_qty(
    qty: f64,
    caps: &BrokerCaps,
    _strict_precision: bool,
) -> Result<(f64, Option<&'static str>), ExecReject> {
    if !qty.is_finite() || qty <= 0.0 {
        return Err(ExecReject {
            reason: "exec: qty <= 0".to_string(),
            apply_reject_cooldown: false,
        });
    }

    let Some(p) = caps.qty_precision else {
        return Ok((qty, None));
    };

    let factor = 10_f64.powi((p.min(12)) as i32);
    if !factor.is_finite() || factor <= 0.0 {
        return Ok((qty, None));
    }

    let rounded = (qty * factor).round() / factor;
    if (rounded - qty).abs() <= 1e-12 {
        return Ok((rounded, None));
    }

    // For full-position close intents, prefer preserving the exact raw quantity
    // rather than flooring and leaving uncloseable dust behind.
    Ok((qty, Some("close_preserve_raw_qty")))
}

fn quantize_qty_up(qty: f64, caps: &BrokerCaps) -> f64 {
    let Some(p) = caps.qty_precision else {
        return qty;
    };

    let factor = 10_f64.powi((p.min(12)) as i32);
    if !factor.is_finite() || factor <= 0.0 {
        return qty;
    }

    (qty * factor).ceil() / factor
}

fn buffered_min_notional(minn: f64) -> f64 {
    if !minn.is_finite() || minn <= 0.0 {
        return minn;
    }

    (minn * (1.0 + (MIN_NOTIONAL_BUFFER_BPS / 10_000.0))) + MIN_NOTIONAL_BUFFER_ABS
}

fn min_tradeable_qty(q: &Quote, caps: &BrokerCaps) -> Option<f64> {
    let px = q.mark.max(0.0);
    if !px.is_finite() || px <= 0.0 {
        return None;
    }

    let mut qty = 0.0_f64;

    if let Some(minq) = caps.min_qty {
        if minq.is_finite() && minq > 0.0 {
            qty = qty.max(minq);
        }
    }

    if let Some(minn) = caps.min_notional {
        if minn.is_finite() && minn > 0.0 {
            let target_notional = buffered_min_notional(minn);
            qty = qty.max(target_notional / px);
        }
    }

    if qty <= 0.0 || !qty.is_finite() {
        None
    } else {
        Some(quantize_qty_up(qty, caps))
    }
}

/// Enforce broker min_qty and min_notional if provided (strict entry path).
fn caps_check_qty_and_notional(
    q: &Quote,
    qty: f64,
    caps: &BrokerCaps,
) -> Result<(), ExecReject> {
    if qty <= 0.0 {
        return Err(ExecReject {
            reason: "exec: qty <= 0".to_string(),
            apply_reject_cooldown: true,
        });
    }

    if let Some(minq) = caps.min_qty {
        if qty + 1e-12 < minq {
            return Err(ExecReject {
                reason: format!("exec: qty {:.10} < min_qty {:.10}", qty, minq),
                apply_reject_cooldown: true,
            });
        }
    }

    if let Some(minn) = caps.min_notional {
        let px = q.mark.max(0.0);
        if px <= 0.0 {
            return Err(ExecReject {
                reason: "exec: invalid mark for notional calc".to_string(),
                apply_reject_cooldown: true,
            });
        }
        let notional = qty * px;
        if notional + 1e-9 < minn {
            return Err(ExecReject {
                reason: format!(
                    "exec: notional {:.4} < min_notional {:.4}",
                    notional, minn
                ),
                apply_reject_cooldown: true,
            });
        }
    }

    Ok(())
}

/// Close-only validation.
///
/// For v0.1 ExitLong, we allow a reducing close even when the current position's
/// notional/qty has drifted below entry minima. We still reject obviously-invalid
/// quantities/marks, but below-min closes become tagged exceptions instead of rejects.
fn caps_check_close_qty_and_notional(
    q: &Quote,
    qty: f64,
    caps: &BrokerCaps,
) -> Result<Option<&'static str>, ExecReject> {
    if qty <= 0.0 {
        return Err(ExecReject {
            reason: "exec: qty <= 0".to_string(),
            apply_reject_cooldown: false,
        });
    }

    let below_min_qty = if let Some(minq) = caps.min_qty {
        qty + 1e-12 < minq
    } else {
        false
    };

    let below_min_notional = if let Some(minn) = caps.min_notional {
        let px = q.mark.max(0.0);
        if px <= 0.0 {
            return Err(ExecReject {
                reason: "exec: invalid mark for notional calc".to_string(),
                apply_reject_cooldown: false,
            });
        }
        let notional = qty * px;
        notional + 1e-9 < minn
    } else {
        false
    };

    let note = match (below_min_qty, below_min_notional) {
        (false, false) => None,
        (true, false) => Some("close_below_min_qty"),
        (false, true) => Some("close_below_min_notional"),
        (true, true) => Some("close_below_min_qty_notional"),
    };

    Ok(note)
}

/// Behavior-preserving entry sizing moved from engine exec.rs.
/// (We can replace this entirely once ATR sizing is battle-tested.)
fn entry_qty_for_symbol(sym: &str) -> Option<f64> {
    let q = match sym {
        "BTC-USD" => 0.0111,
        "ETH-USD" => 0.0158,
        "SOL-USD" => 0.0180,
        "DOGE-USD" => 800.0,
        "AVAX-USD" => 0.42,
        "LINK-USD" => 0.0650,
        _ => return None,
    };
    Some(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f64, b: f64) {
        assert!(
            (a - b).abs() <= 1e-12,
            "expected {} ~= {}, diff={}",
            a,
            b,
            (a - b).abs()
        );
    }

    fn test_quote(mark: f64) -> Quote {
        Quote {
            symbol: "TEST-USD".to_string(),
            bid: mark,
            ask: mark,
            mark,
            epoch_secs: 1,
        }
    }

    fn test_caps(
        min_qty: Option<f64>,
        min_notional: Option<f64>,
        qty_precision: Option<u32>,
    ) -> BrokerCaps {
        BrokerCaps {
            supported_order_types: vec![OrderType::Market],
            supports_cancel_all: true,
            supports_replace: false,
            min_qty,
            min_notional,
            qty_precision,
            price_precision: Some(2),
        }
    }

    fn base_settings() -> ExecSettings {
        ExecSettings {
            max_spread_bps: 25.0,
            max_slippage_bps: 30.0,
            no_stacking: true,
            default_entry_qty: 0.01,
            replace_policy: ReplacePolicy::default(),
            strict_precision: false,
        }
    }

    #[test]
    fn open_order_exists_is_busy_not_cooldown_worthy() {
        let intent = ExecIntent {
            symbol: "TEST-USD".to_string(),
            kind: ExecIntentKind::EnterLong,
            reason: "test entry".to_string(),
        };

        let ctx = ExecContext {
            quote: Some(test_quote(100.0)),
            pos_qty: 0.0,
            has_open_orders: true,
            entry_qty_override: Some(0.1),
            caps: test_caps(Some(0.001), Some(1.0), Some(4)),
            settings: base_settings(),
        };

        let err = build_plan(&intent, &ctx).expect_err("open order exists should defer");
        assert!(err.reason.contains("open order exists"));
        assert!(!err.apply_reject_cooldown);
    }

    #[test]
    fn exit_long_allows_close_below_min_notional() {
        let intent = ExecIntent {
            symbol: "TEST-USD".to_string(),
            kind: ExecIntentKind::ExitLong,
            reason: "test exit".to_string(),
        };

        let ctx = ExecContext {
            quote: Some(test_quote(100.0)),
            pos_qty: 0.05, // $5 notional
            has_open_orders: false,
            entry_qty_override: None,
            caps: test_caps(Some(0.001), Some(10.0), Some(4)),
            settings: base_settings(),
        };

        let plan = build_plan(&intent, &ctx).expect("close-only exit should be allowed");
        assert_eq!(plan.kind, PlannedOrderKind::Exit);
        approx_eq(plan.orders[0].qty, 0.05);
        assert!(plan.exec_reason.contains("qty_adj=close_below_min_notional"));
    }

    #[test]
    fn exit_long_allows_close_below_min_qty() {
        let intent = ExecIntent {
            symbol: "TEST-USD".to_string(),
            kind: ExecIntentKind::ExitLong,
            reason: "test exit".to_string(),
        };

        let ctx = ExecContext {
            quote: Some(test_quote(100.0)),
            pos_qty: 0.05, // above $1 notional, below min_qty
            has_open_orders: false,
            entry_qty_override: None,
            caps: test_caps(Some(0.10), Some(1.0), Some(4)),
            settings: base_settings(),
        };

        let plan = build_plan(&intent, &ctx).expect("close-only exit should be allowed");
        assert_eq!(plan.kind, PlannedOrderKind::Exit);
        approx_eq(plan.orders[0].qty, 0.05);
        assert!(plan.exec_reason.contains("qty_adj=close_below_min_qty"));
    }

    #[test]
    fn exit_long_allows_close_below_both_qty_and_notional() {
        let intent = ExecIntent {
            symbol: "TEST-USD".to_string(),
            kind: ExecIntentKind::ExitLong,
            reason: "test exit".to_string(),
        };

        let ctx = ExecContext {
            quote: Some(test_quote(100.0)),
            pos_qty: 0.05, // below min_qty and below $10 notional
            has_open_orders: false,
            entry_qty_override: None,
            caps: test_caps(Some(0.10), Some(10.0), Some(4)),
            settings: base_settings(),
        };

        let plan = build_plan(&intent, &ctx).expect("close-only exit should be allowed");
        assert_eq!(plan.kind, PlannedOrderKind::Exit);
        approx_eq(plan.orders[0].qty, 0.05);
        assert!(plan
            .exec_reason
            .contains("qty_adj=close_below_min_qty_notional"));
    }

    #[test]
    fn exit_long_preserves_raw_qty_when_precision_would_leave_dust() {
        let intent = ExecIntent {
            symbol: "TEST-USD".to_string(),
            kind: ExecIntentKind::ExitLong,
            reason: "test exit".to_string(),
        };

        let ctx = ExecContext {
            quote: Some(test_quote(100.0)),
            pos_qty: 0.0049,
            has_open_orders: false,
            entry_qty_override: None,
            caps: test_caps(None, None, Some(2)),
            settings: base_settings(),
        };

        let plan = build_plan(&intent, &ctx).expect("raw close qty should be preserved");
        assert_eq!(plan.kind, PlannedOrderKind::Exit);
        approx_eq(plan.orders[0].qty, 0.0049);
        assert!(plan.exec_reason.contains("qty_adj=close_preserve_raw_qty"));
    }

    #[test]
    fn enter_long_rescues_to_buffered_tradeable_qty() {
        let intent = ExecIntent {
            symbol: "TEST-USD".to_string(),
            kind: ExecIntentKind::EnterLong,
            reason: "test entry".to_string(),
        };

        let ctx = ExecContext {
            quote: Some(test_quote(100.0)),
            pos_qty: 0.0,
            has_open_orders: false,
            entry_qty_override: Some(0.01),
            caps: test_caps(Some(0.01), Some(10.0), Some(2)),
            settings: base_settings(),
        };

        let plan = build_plan(&intent, &ctx).expect("entry should be rescued upward");
        assert_eq!(plan.kind, PlannedOrderKind::Entry);
        approx_eq(plan.orders[0].qty, 0.11);
        assert!(plan.exec_reason.contains("qty_src=override"));
        assert!(plan.exec_reason.contains("qty_adj=min_tradeable_buffered"));
    }

    #[test]
    fn strict_precision_rejects_unrepresentable_qty() {
        let intent = ExecIntent {
            symbol: "TEST-USD".to_string(),
            kind: ExecIntentKind::EnterLong,
            reason: "test entry".to_string(),
        };

        let mut settings = base_settings();
        settings.strict_precision = true;

        let ctx = ExecContext {
            quote: Some(test_quote(100.0)),
            pos_qty: 0.0,
            has_open_orders: false,
            entry_qty_override: Some(0.12345),
            caps: test_caps(Some(0.001), Some(1.0), Some(2)),
            settings,
        };

        let err = build_plan(&intent, &ctx).expect_err("strict precision should reject");
        assert!(err.reason.contains("exceeds qty_precision 2"));
    }
}