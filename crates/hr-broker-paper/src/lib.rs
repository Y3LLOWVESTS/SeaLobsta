//! Paper broker: uses the existing SIM fill model.
//! This is the seam that later allows Robinhood/Solana adapters without rewriting the engine.

use hr_broker::{
    Broker, BrokerError, BrokerOrderRequest, BrokerOrderResponse, BrokerResult, SimOpenOrder,
};
use hr_bus::EngineEvent;
use hr_core::*;
use rand::{rngs::StdRng, Rng};
use std::collections::{BTreeMap, VecDeque};

const QTY_EPS: f64 = 1e-9;
const DUST_MIN_NOTIONAL: f64 = 1.0;

/// The PaperBroker itself stores only “configuration-ish” things.
/// All state (orders/fills/positions/accounting) lives in the engine and is passed in via `PaperCtx`.
#[derive(Debug, Default)]
pub struct PaperBroker;

pub struct PaperCtx<'a> {
    /// NEW: use engine SIM epoch (not wall clock) for timestamps.
    pub now_epoch_secs: u64,

    pub rng: &'a mut StdRng,

    pub next_order_id: &'a mut OrderId,
    pub next_fill_id: &'a mut FillId,

    pub open_orders: &'a mut BTreeMap<String, Vec<SimOpenOrder>>,
    pub recent_fills: &'a mut BTreeMap<String, VecDeque<FillView>>,

    pub pos_qty: &'a mut BTreeMap<String, f64>,
    pub pos_avg: &'a mut BTreeMap<String, f64>,

    pub account_cash: &'a mut f64,
    pub account_realized_pnl: &'a mut f64,
}

impl PaperBroker {
    pub fn new() -> Self {
        Self
    }

    /// Cancel all open orders (optionally by symbol). Returns number canceled.
    pub fn cancel_all(&mut self, ctx: &mut PaperCtx<'_>, symbol: Option<&str>) -> usize {
        let mut total = 0usize;

        if let Some(sym) = symbol {
            if let Some(v) = ctx.open_orders.get_mut(sym) {
                for o in v.iter_mut() {
                    if matches!(o.view.status, OrderStatus::Open | OrderStatus::New) {
                        o.view.status = OrderStatus::Canceled;
                        total += 1;
                    }
                }
                v.retain(|o| !matches!(o.view.status, OrderStatus::Canceled));
            }
            return total;
        }

        for (_sym, v) in ctx.open_orders.iter_mut() {
            for o in v.iter_mut() {
                if matches!(o.view.status, OrderStatus::Open | OrderStatus::New) {
                    o.view.status = OrderStatus::Canceled;
                    total += 1;
                }
            }
            v.retain(|o| !matches!(o.view.status, OrderStatus::Canceled));
        }
        total
    }

    /// Place a market order into the paper book.
    pub fn place_market(
        &mut self,
        ctx: &mut PaperCtx<'_>,
        sym: &str,
        side: OrderSide,
        qty: f64,
    ) -> OrderId {
        let id = *ctx.next_order_id;
        *ctx.next_order_id = ctx.next_order_id.wrapping_add(1);

        let now = ctx.now_epoch_secs;
        let view = OrderView {
            id,
            symbol: sym.to_string(),
            side,
            order_type: OrderType::Market,
            qty,
            price: None,
            status: OrderStatus::Open,
            created_epoch_secs: now,
            updated_epoch_secs: now,
        };

        // Slightly faster SIM delay model to reduce open-order backlog while still
        // keeping non-instant fills and occasional longer waits.
        let mut fill_in_ticks: u8 = ctx.rng.gen_range(2..=8);
        if ctx.rng.gen_bool(0.12) {
            fill_in_ticks = ctx.rng.gen_range(10..=18);
        }

        let entry = SimOpenOrder { view, fill_in_ticks };
        ctx.open_orders.entry(sym.to_string()).or_default().push(entry);
        id
    }

    /// Tick open orders for a symbol and generate fills at `mark`.
    /// Returns `true` if we exited to flat on a sell.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_symbol_orders_and_fill(
        &mut self,
        ctx: &mut PaperCtx<'_>,
        sym: &str,
        mark: f64,
        bus: &hr_bus::Bus,
    ) -> bool {
        let now = ctx.now_epoch_secs;
        let Some(oo) = ctx.open_orders.get_mut(sym) else {
            return false;
        };

        let mut exited_to_flat = false;

        for o in oo.iter_mut() {
            if o.fill_in_ticks > 0 {
                o.fill_in_ticks -= 1;
            }
        }

        for o in oo.iter_mut() {
            if o.fill_in_ticks != 0 {
                continue;
            }
            if !matches!(o.view.status, OrderStatus::Open | OrderStatus::New) {
                continue;
            }

            let remaining = o.view.qty;
            if remaining <= QTY_EPS {
                o.view.qty = 0.0;
                o.view.status = OrderStatus::Filled;
                o.view.updated_epoch_secs = now;
                continue;
            }

            let is_partial = ctx.rng.gen_bool(0.25);
            let fill_qty = if is_partial {
                (remaining * 0.5).max(0.0001).min(remaining)
            } else {
                remaining
            };

            let fill_id = *ctx.next_fill_id;
            *ctx.next_fill_id = ctx.next_fill_id.wrapping_add(1);

            let fill = FillView {
                id: fill_id,
                order_id: o.view.id,
                symbol: sym.to_string(),
                side: o.view.side,
                qty: fill_qty,
                price: mark,
                epoch_secs: now,
            };

            // account cash + realized PnL:
            let avg_before = *ctx.pos_avg.get(sym).unwrap_or(&0.0);
            let qty_before = *ctx.pos_qty.get(sym).unwrap_or(&0.0);

            match fill.side {
                OrderSide::Buy => {
                    *ctx.account_cash -= fill.qty * fill.price;
                }
                OrderSide::Sell => {
                    *ctx.account_cash += fill.qty * fill.price;
                    if qty_before > QTY_EPS {
                        *ctx.account_realized_pnl += (fill.price - avg_before) * fill.qty;
                    }
                }
            }

            apply_fill_to_position(sym, &fill, ctx.pos_qty, ctx.pos_avg);

            // Dust cleanup on the position itself:
            // if a partial SELL leaves only sub-min-notional residue, treat it as flat
            // so exec doesn't keep trying to liquidate dust forever.
            let mut qty_after = *ctx.pos_qty.get(sym).unwrap_or(&0.0);
            let position_dust_flattened = if fill.side == OrderSide::Sell
                && qty_after > QTY_EPS
                && mark > 0.0
                && qty_after * mark < DUST_MIN_NOTIONAL
            {
                ctx.pos_qty.insert(sym.to_string(), 0.0);
                ctx.pos_avg.insert(sym.to_string(), 0.0);
                qty_after = 0.0;
                true
            } else {
                false
            };

            if fill.side == OrderSide::Sell && qty_before > QTY_EPS && qty_after.abs() < QTY_EPS {
                exited_to_flat = true;
            }

            let mut remaining_after_fill = (remaining - fill_qty).max(0.0);

            // Dust cleanup on the order remainder:
            // if the leftover slice is tiny, close it out so it doesn't keep a working
            // order around and create “open order exists” churn.
            if remaining_after_fill <= QTY_EPS
                || (mark > 0.0 && remaining_after_fill * mark < DUST_MIN_NOTIONAL)
                || position_dust_flattened
            {
                remaining_after_fill = 0.0;
            }

            o.view.qty = remaining_after_fill;
            o.view.updated_epoch_secs = now;

            if o.view.qty <= QTY_EPS {
                o.view.qty = 0.0;
                o.view.status = OrderStatus::Filled;
            } else {
                o.view.status = OrderStatus::Open;
                o.fill_in_ticks = ctx.rng.gen_range(1..=4);
            }

            let dq = ctx.recent_fills.entry(sym.to_string()).or_default();
            dq.push_front(fill.clone());
            while dq.len() > 30 {
                dq.pop_back();
            }

            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: now,
                level: LogLevel::Trace,
                symbol: Some(sym.to_string()),
                message: if is_partial {
                    format!(
                        "Partial fill: {} {} {:.4} @ {:.2} (ord #{}, rem {:.4})",
                        sym,
                        fill.side.label(),
                        fill.qty,
                        fill.price,
                        fill.order_id,
                        o.view.qty
                    )
                } else {
                    format!(
                        "Fill: {} {} {:.4} @ {:.2} (ord #{})",
                        sym,
                        fill.side.label(),
                        fill.qty,
                        fill.price,
                        fill.order_id
                    )
                },
            }));

            if position_dust_flattened {
                bus.publish_event(EngineEvent::Log(LogEntry {
                    epoch_secs: now,
                    level: LogLevel::Trace,
                    symbol: Some(sym.to_string()),
                    message: format!(
                        "Dust cleanup: {} residual position flattened (< ${:.2} notional)",
                        sym, DUST_MIN_NOTIONAL
                    ),
                }));
            }
        }

        oo.retain(|o| !matches!(o.view.status, OrderStatus::Filled));
        exited_to_flat
    }
}

/// Optional: implement the generic Broker trait (used later by non-engine callers).
/// For now, it just provides a typed surface; engine uses the richer methods above.
impl Broker for PaperBroker {
    fn place_order(&mut self, req: BrokerOrderRequest) -> BrokerResult<BrokerOrderResponse> {
        if req.order_type != OrderType::Market {
            return Err(BrokerError::new(
                "paper broker v0.1 supports market orders only",
            ));
        }
        // This trait method is not used by the engine yet (engine uses `place_market` with ctx).
        Err(BrokerError::new(
            "paper broker place_order requires PaperCtx; use PaperBroker::place_market",
        ))
    }

    fn cancel_all(&mut self, _symbol: Option<&str>) -> BrokerResult<usize> {
        Err(BrokerError::new(
            "paper broker cancel_all requires PaperCtx; use PaperBroker::cancel_all(ctx, ...)",
        ))
    }
}

fn apply_fill_to_position(
    sym: &str,
    fill: &FillView,
    pos_qty: &mut BTreeMap<String, f64>,
    pos_avg: &mut BTreeMap<String, f64>,
) {
    let q0 = *pos_qty.get(sym).unwrap_or(&0.0);
    let a0 = *pos_avg.get(sym).unwrap_or(&0.0);

    match fill.side {
        OrderSide::Buy => {
            let q1 = q0 + fill.qty;
            let a1 = if q0.abs() < QTY_EPS {
                fill.price
            } else {
                ((q0 * a0) + (fill.qty * fill.price)) / q1.max(QTY_EPS)
            };
            pos_qty.insert(sym.to_string(), q1);
            pos_avg.insert(sym.to_string(), a1);
        }
        OrderSide::Sell => {
            let sell_qty = fill.qty.min(q0.max(0.0));
            let q1 = q0 - sell_qty;

            if q1.abs() < QTY_EPS {
                pos_qty.insert(sym.to_string(), 0.0);
                pos_avg.insert(sym.to_string(), 0.0);
            } else {
                pos_qty.insert(sym.to_string(), q1);
                pos_avg.insert(sym.to_string(), a0);
            }
        }
    }
}