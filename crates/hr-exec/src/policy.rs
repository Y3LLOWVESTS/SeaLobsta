// crates/hr-exec/src/policy.rs

use crate::order_plan::{OrderPlan, PlannedOrderKind};
use crate::replace::ReplacePolicy;
use crate::slippage::check_market_slippage;
use crate::spread::check_spread;
use hr_broker::BrokerCaps;
use hr_core::{OrderSide, OrderType, Quote};

const QTY_EPS: f64 = 1e-12;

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
    /// If false: quantize DOWN to caps precision.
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

    // No stacking
    if ctx.settings.no_stacking && ctx.has_open_orders {
        return Err(ExecReject {
            reason: "exec: open order exists (no stacking)".to_string(),
            apply_reject_cooldown: true,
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

            // Precision first
            buy_qty = caps_adjust_qty(buy_qty, &ctx.caps, ctx.settings.strict_precision)?;

            // Rescue tiny entries by lifting them to the broker's minimum tradeable size.
            // This fixes legacy table cases like LINK where the configured qty is below
            // min_notional and would otherwise spam rejects forever.
            let qty_adj_note = if let Some(min_qty) = min_tradeable_qty(&q, &ctx.caps) {
                if buy_qty + QTY_EPS < min_qty {
                    buy_qty = caps_adjust_qty(min_qty, &ctx.caps, ctx.settings.strict_precision)?;
                    Some("min_tradeable")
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
            let sl =
                check_market_slippage(OrderSide::Buy, &q, ctx.settings.max_slippage_bps);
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
            let mut qty = ctx.pos_qty;

            if qty <= 1e-9 {
                return Err(ExecReject {
                    reason: "exec: no position to exit".to_string(),
                    apply_reject_cooldown: false, // don’t cooldown on “already flat”
                });
            }

            // Caps: order type support (v0.1 market-only)
            ensure_caps_supports(&ctx.caps, OrderType::Market)?;

            // Caps: precision + mins
            qty = caps_adjust_qty(qty, &ctx.caps, ctx.settings.strict_precision)?;

            if qty <= QTY_EPS {
                return Err(ExecReject {
                    reason: "exec: exit qty rounded to zero".to_string(),
                    apply_reject_cooldown: false,
                });
            }

            caps_check_qty_and_notional(&q, qty, &ctx.caps)?;

            // Slippage gate (SIM proxy)
            let sl =
                check_market_slippage(OrderSide::Sell, &q, ctx.settings.max_slippage_bps);
            if !sl.ok {
                return Err(ExecReject {
                    reason: sl.reason,
                    apply_reject_cooldown: true,
                });
            }

            let why = format!("ok: exit_long; {}; {}", sp.reason, sl.reason);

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
                reason: format!(
                    "exec: qty {:.10} exceeds qty_precision {}",
                    qty, p
                ),
                apply_reject_cooldown: true,
            });
        }
        Ok(rounded)
    } else {
        Ok((qty * factor).floor() / factor)
    }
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
            qty = qty.max(minn / px);
        }
    }

    if qty <= 0.0 || !qty.is_finite() {
        None
    } else {
        Some(quantize_qty_up(qty, caps))
    }
}

/// Enforce broker min_qty and min_notional if provided.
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