// crates/hr-engine/src/loops/feature.rs
use crate::state::EngineState;

/// Feature loop:
/// - Compute features from the *base* candle timeframe (15s) so the system becomes "feature-ready"
///   quickly (and so SIM stays meaningful even if the UI timeframe is large).
/// - ALSO compute features for the currently selected UI timeframe when enough candles exist.
/// - Store per-(symbol,timeframe) FeatureSets in EngineState.
///
/// This keeps the operator console honest:
/// - patterns can fall back to base TF early
/// - once the selected TF becomes ready, we switch to it and label accordingly.
pub fn tick(state: &mut EngineState, _bus: &hr_bus::Bus) {
    let tf_base = state.candles.base_timeframe();
    let tf_ui = state.focus.timeframe;

    for sym in state.symbols.clone() {
        // Base timeframe features (always attempted)
        let candles_base = state.candles.get(&sym, tf_base);
        if let Some(fs) = hr_features::FeatureSet::compute(&sym, tf_base, &candles_base) {
            state.features.insert((sym.clone(), tf_base), fs);
        }

        // Selected timeframe features (only if different from base)
        if tf_ui != tf_base {
            let candles_ui = state.candles.get(&sym, tf_ui);
            if let Some(fs) = hr_features::FeatureSet::compute(&sym, tf_ui, &candles_ui) {
                state.features.insert((sym.clone(), tf_ui), fs);
            }
        }
    }
}