

use crate::state::EngineState;
use hr_bus::EngineEvent;
use hr_core::*;

/// Publish per-symbol position + orders + fills snapshots.
/// This is the “telemetry truth” surface the GUI consumes.
pub fn tick(state: &mut EngineState, bus: &hr_bus::Bus) {
    for sym in state.symbols.clone() {
        let qty = *state.pos_qty.get(&sym).unwrap_or(&0.0);
        let avg = *state.pos_avg.get(&sym).unwrap_or(&0.0);
        let mark = *state.pos_mark.get(&sym).unwrap_or(&0.0);
        let upnl = if qty.abs() < 1e-9 { 0.0 } else { (mark - avg) * qty };

        bus.publish_event(EngineEvent::Position(PositionStatus {
            symbol: sym.clone(),
            qty,
            avg_price: avg,
            mark_price: mark,
            unrealized_pnl: upnl,
        }));

        let orders_view = state
            .open_orders
            .get(&sym)
            .map(|v| v.iter().map(|o| o.view.clone()).collect::<Vec<_>>())
            .unwrap_or_default();

        let fills_view = state
            .recent_fills
            .get(&sym)
            .map(|d| d.iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();

        bus.publish_event(EngineEvent::OrdersSnapshot {
            symbol: sym.clone(),
            orders: orders_view,
        });
        bus.publish_event(EngineEvent::FillsSnapshot {
            symbol: sym.clone(),
            fills: fills_view,
        });
    }
}