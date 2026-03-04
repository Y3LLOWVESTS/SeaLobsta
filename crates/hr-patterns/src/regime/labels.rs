// crates/hr-patterns/src/regime/labels.rs

use hr_core::Regime;

pub fn label(r: Regime) -> &'static str {
    r.label()
}