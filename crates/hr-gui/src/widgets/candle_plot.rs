// crates/hr-gui/src/widgets/candle_plot.rs

use eframe::egui;
use hr_core::Candle;

#[derive(Clone, Copy)]
pub struct PlotOpts {
    pub height: f32,
    pub pad_px: f32,
}

impl Default for PlotOpts {
    fn default() -> Self {
        Self {
            height: 260.0,
            pad_px: 10.0,
        }
    }
}

/// Overlay line category (lets us style pattern levels differently than EMA).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Overlay,       // EMA, etc.
    Level,         // generic support/resistance/neckline
    Target,        // target line
    Invalidation,  // invalidation line
    Guide,         // extra guide lines (BB bands etc)
}

#[derive(Clone)]
struct Line {
    label: String,
    pts: Vec<(u64, f64)>,
    kind: LineKind,
}

// Collector for overlays + markers + segments (no Ui borrows stored here).
pub struct PlotBuilder {
    lines: Vec<Line>,
    markers: Vec<Marker>,
    segments: Vec<Segment>,
    zones: Vec<Zone>,
}

#[derive(Clone)]
struct Marker {
    t: u64,
    p: f64,
    kind: MarkerKind,
}

#[derive(Clone, Copy)]
enum MarkerKind {
    Buy,
    Sell,
}

#[derive(Clone)]
struct Segment {
    t0: u64,
    p0: f64,
    t1: u64,
    p1: f64,
    kind: SegmentKind,
    label: String,
}

#[derive(Clone)]
struct Zone {
    t0: u64,
    t1: u64,
    lo: f64,
    hi: f64,
    kind: LineKind,
    label: String,
}

#[derive(Clone, Copy)]
enum SegmentKind {
    Trade,
    Overlay(LineKind),
}

impl PlotBuilder {
    /// Generic overlay polyline (EMA etc).
    pub fn line(&mut self, name: impl Into<String>, pts: &[(u64, f64)]) {
        self.lines.push(Line {
            label: name.into(),
            pts: pts.to_vec(),
            kind: LineKind::Overlay,
        });
    }

    /// Styled overlay polyline (pattern levels, guides).
    #[allow(dead_code)]
    pub fn line_kind(&mut self, kind: LineKind, name: impl Into<String>, pts: &[(u64, f64)]) {
        self.lines.push(Line {
            label: name.into(),
            pts: pts.to_vec(),
            kind,
        });
    }

    /// Convenience: horizontal line from t0..t1 at price.
    pub fn hline(&mut self, kind: LineKind, label: impl Into<String>, t0: u64, t1: u64, price: f64) {
        self.lines.push(Line {
            label: label.into(),
            pts: vec![(t0, price), (t1, price)],
            kind,
        });
    }

    pub fn marker_buy(&mut self, t: u64, price: f64) {
        self.markers.push(Marker {
            t,
            p: price,
            kind: MarkerKind::Buy,
        });
    }

    pub fn marker_sell(&mut self, t: u64, price: f64) {
        self.markers.push(Marker {
            t,
            p: price,
            kind: MarkerKind::Sell,
        });
    }

    /// Draw a trade segment from entry -> exit (you supply timestamps + prices).
    pub fn segment_trade(&mut self, t0: u64, p0: f64, t1: u64, p1: f64) {
        self.segments.push(Segment {
            t0,
            p0,
            t1,
            p1,
            kind: SegmentKind::Trade,
            label: String::new(),
        });
    }

    /// Draw a labeled segment (used for pattern necklines / trendlines).
    pub fn segment_kind(
        &mut self,
        kind: LineKind,
        label: impl Into<String>,
        t0: u64,
        p0: f64,
        t1: u64,
        p1: f64,
    ) {
        self.segments.push(Segment {
            t0,
            p0,
            t1,
            p1,
            kind: SegmentKind::Overlay(kind),
            label: label.into(),
        });
    }

    /// Draw a labeled price band (used for EMA zones, mother-bar ranges, etc).
    pub fn zone(
        &mut self,
        kind: LineKind,
        label: impl Into<String>,
        t0: u64,
        t1: u64,
        lo: f64,
        hi: f64,
    ) {
        self.zones.push(Zone {
            t0,
            t1,
            lo,
            hi,
            kind,
            label: label.into(),
        });
    }
}

pub fn plot<F: FnOnce(&mut PlotBuilder)>(
    ui: &mut egui::Ui,
    candles: &[Candle],
    opts: PlotOpts,
    add_overlays: F,
) {
    let (rect, _resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), opts.height),
        egui::Sense::hover(),
    );

    let painter = ui.painter_at(rect);

    // Capture visuals/colors BEFORE building PlotBuilder (prevents ui borrow conflicts)
    let bg = ui.visuals().extreme_bg_color;
    let text = ui.visuals().text_color();
    let wick_color = ui.visuals().widgets.inactive.fg_stroke.color;
    let border_color = ui.visuals().widgets.noninteractive.bg_stroke.color;

    // Background
    painter.rect_filled(rect, 6.0, bg);

    if candles.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "no candles",
            egui::FontId::monospace(14.0),
            text,
        );
        return;
    }

    // Window stats
    let t0 = candles.first().unwrap().ts_epoch_secs;
    let t1 = candles.last().unwrap().ts_epoch_secs.max(t0 + 1);

    let mut pmin = f64::INFINITY;
    let mut pmax = f64::NEG_INFINITY;
    for c in candles {
        pmin = pmin.min(c.low);
        pmax = pmax.max(c.high);
    }
    if !pmin.is_finite() || !pmax.is_finite() || (pmax - pmin).abs() < 1e-12 {
        pmin = candles.last().unwrap().close * 0.99;
        pmax = candles.last().unwrap().close * 1.01;
    }

    // Build overlays + markers + segments
    let mut pb = PlotBuilder {
        lines: Vec::new(),
        markers: Vec::new(),
        segments: Vec::new(),
        zones: Vec::new(),
    };
    add_overlays(&mut pb);

    // Coordinate mapping
    let inner = rect.shrink(opts.pad_px);
    let w = inner.width().max(1.0);
    let h = inner.height().max(1.0);

    let tx = |t: u64| -> f32 {
        let a = (t.saturating_sub(t0)) as f32;
        let b = (t1.saturating_sub(t0).max(1)) as f32;
        inner.left() + (a / b) * w
    };
    let py = |p: f64| -> f32 {
        let a = (p - pmin) as f32;
        let b = ((pmax - pmin).max(1e-9)) as f32;
        inner.bottom() - (a / b) * h
    };

    // Draw zones (behind candles)
    for z in &pb.zones {
        let (color, _width) = match z.kind {
            LineKind::Overlay => (egui::Color32::from_rgb(120, 170, 255), 1.5),
            LineKind::Level => (egui::Color32::from_rgb(220, 220, 220), 1.2),
            LineKind::Target => (egui::Color32::from_rgb(80, 220, 120), 1.8),
            LineKind::Invalidation => (egui::Color32::from_rgb(230, 80, 80), 1.8),
            LineKind::Guide => (egui::Color32::from_rgb(200, 180, 255), 1.1),
        };
        let fill = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28);

        let x0 = tx(z.t0);
        let x1 = tx(z.t1);
        let left = x0.min(x1);
        let right = x0.max(x1);

        let y0 = py(z.lo);
        let y1 = py(z.hi);
        let top = y0.min(y1);
        let bot = y0.max(y1);

        let zr = egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bot)).intersect(inner);
        if zr.width() >= 1.0 && zr.height() >= 1.0 {
            painter.rect_filled(zr, 0.0, fill);
            painter.rect_stroke(zr, 0.0, egui::Stroke::new(1.0, color));

            // Label on the right edge at mid price
            let pmid = (z.lo + z.hi) * 0.5;
            let y = py(pmid).clamp(inner.top() + 2.0, inner.bottom() - 2.0);
            painter.text(
                egui::pos2(inner.right() - 4.0, y),
                egui::Align2::RIGHT_CENTER,
                &z.label,
                egui::FontId::monospace(10.0),
                color,
            );
        }
    }

    // Draw candles
    let n = candles.len().max(2);
    let body_w = (w / (n as f32)).max(2.0).min(10.0);

    for c in candles {
        let x = tx(c.ts_epoch_secs);
        let y_open = py(c.open);
        let y_close = py(c.close);
        let y_high = py(c.high);
        let y_low = py(c.low);

        let bullish = c.close >= c.open;

        let wick = egui::Stroke::new(1.0, wick_color);
        painter.line_segment([egui::pos2(x, y_high), egui::pos2(x, y_low)], wick);

        let top = y_open.min(y_close);
        let bot = y_open.max(y_close);
        let body_rect = egui::Rect::from_min_max(
            egui::pos2(x - body_w * 0.5, top),
            egui::pos2(x + body_w * 0.5, bot.max(top + 1.0)),
        );

        let fill = if bullish {
            egui::Color32::from_rgb(70, 200, 120)
        } else {
            egui::Color32::from_rgb(220, 80, 80)
        };

        painter.rect_filled(body_rect, 0.0, fill);
    }

    // Draw segments (trades + pattern lines)
    for s in &pb.segments {
        let x0 = tx(s.t0);
        let y0 = py(s.p0);
        let x1 = tx(s.t1);
        let y1 = py(s.p1);

        let (color, width) = match s.kind {
            SegmentKind::Trade => {
                let c = if s.p1 >= s.p0 {
                    egui::Color32::from_rgb(80, 220, 120)
                } else {
                    egui::Color32::from_rgb(230, 80, 80)
                };
                (c, 2.0)
            }
            SegmentKind::Overlay(k) => {
                let c = match k {
                    LineKind::Overlay => egui::Color32::from_rgb(120, 170, 255),
                    LineKind::Level => egui::Color32::from_rgb(220, 220, 220),
                    LineKind::Target => egui::Color32::from_rgb(80, 220, 120),
                    LineKind::Invalidation => egui::Color32::from_rgb(230, 80, 80),
                    LineKind::Guide => egui::Color32::from_rgb(200, 180, 255),
                };
                (c, 1.8)
            }
        };

        painter.line_segment(
            [egui::pos2(x0, y0), egui::pos2(x1, y1)],
            egui::Stroke::new(width, color),
        );

        if !s.label.is_empty() {
            let y = y1.clamp(inner.top() + 2.0, inner.bottom() - 2.0);
            painter.text(
                egui::pos2(inner.right() - 4.0, y),
                egui::Align2::RIGHT_CENTER,
                &s.label,
                egui::FontId::monospace(10.0),
                color,
            );
        }
    }

    // Draw overlay lines (EMA + pattern levels)
    for l in &pb.lines {
        if l.pts.len() < 2 {
            continue;
        }

        let (color, width) = match l.kind {
            LineKind::Overlay => (egui::Color32::from_rgb(120, 170, 255), 1.5),
            LineKind::Level => (egui::Color32::from_rgb(220, 220, 220), 1.2),
            LineKind::Target => (egui::Color32::from_rgb(80, 220, 120), 1.8),
            LineKind::Invalidation => (egui::Color32::from_rgb(230, 80, 80), 1.8),
            LineKind::Guide => (egui::Color32::from_rgb(200, 180, 255), 1.1),
        };

        for w2 in l.pts.windows(2) {
            let (t0, p0) = w2[0];
            let (t1, p1) = w2[1];
            painter.line_segment(
                [egui::pos2(tx(t0), py(p0)), egui::pos2(tx(t1), py(p1))],
                egui::Stroke::new(width, color),
            );
        }

        // Label on the right edge (for quick audit)
        let (_lt, lp) = l.pts[l.pts.len() - 1];
        let y = py(lp).clamp(inner.top() + 2.0, inner.bottom() - 2.0);

        painter.text(
            egui::pos2(inner.right() - 4.0, y),
            egui::Align2::RIGHT_CENTER,
            &l.label,
            egui::FontId::monospace(10.0),
            color,
        );
    }

    // Draw markers (fills)
    for m in &pb.markers {
        let x = tx(m.t);
        let y = py(m.p);

        let (color, up) = match m.kind {
            MarkerKind::Buy => (egui::Color32::from_rgb(80, 220, 120), true),
            MarkerKind::Sell => (egui::Color32::from_rgb(230, 80, 80), false),
        };

        // Triangle marker
        let size = 6.0_f32;
        let pts = if up {
            vec![
                egui::pos2(x, y - size),
                egui::pos2(x - size, y + size),
                egui::pos2(x + size, y + size),
            ]
        } else {
            vec![
                egui::pos2(x, y + size),
                egui::pos2(x - size, y - size),
                egui::pos2(x + size, y - size),
            ]
        };

        painter.add(egui::Shape::convex_polygon(
            pts,
            color,
            egui::Stroke::new(1.0, egui::Color32::BLACK),
        ));
    }

    // Border
    painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0, border_color));
}