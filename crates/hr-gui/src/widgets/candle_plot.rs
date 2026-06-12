use eframe::egui;
use hr_core::Candle;

#[derive(Clone, Copy)]
pub struct PlotOpts {
    pub height: f32,
    pub pad_px: f32,
    pub clipped_left: bool,
    pub clipped_right: bool,
    pub at_latest: bool,
    pub history_offset_bars: usize,
}

impl Default for PlotOpts {
    fn default() -> Self {
        Self {
            height: 260.0,
            pad_px: 10.0,
            clipped_left: false,
            clipped_right: false,
            at_latest: true,
            history_offset_bars: 0,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct PlotInteraction {
    /// Positive = pan older (left in time), negative = pan newer.
    pub pan_bars: i32,
    /// Positive = zoom in, negative = zoom out.
    pub zoom_steps: i32,
    /// Double-click convenience.
    pub reset_to_latest: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct PlotHover {
    pub candle_index: usize,
    pub ts_epoch_secs: u64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub pointer_price: f64,
}

#[derive(Debug, Clone)]
pub struct PlotFocus {
    pub title: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct PlotResponse {
    pub interaction: PlotInteraction,
    pub hover: Option<PlotHover>,
    pub focus: Option<PlotFocus>,
}

/// Overlay line category (lets us style pattern levels differently than EMA).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Overlay,      // EMA, etc.
    Level,        // generic support/resistance/neckline
    Target,       // target line / target cone
    Invalidation, // invalidation line
    Guide,        // extra guide lines (BB bands etc)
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
    cones: Vec<Cone>,
}

#[derive(Clone)]
struct Marker {
    t: u64,
    p: f64,
    kind: MarkerKind,
    title: String,
    detail: Vec<String>,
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
    title: String,
    detail: Vec<String>,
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

#[derive(Clone)]
struct Cone {
    t0: u64,
    p0: f64,
    t1: u64,
    lo1: f64,
    hi1: f64,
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
    pub fn hline(
        &mut self,
        kind: LineKind,
        label: impl Into<String>,
        t0: u64,
        t1: u64,
        price: f64,
    ) {
        self.lines.push(Line {
            label: label.into(),
            pts: vec![(t0, price), (t1, price)],
            kind,
        });
    }

    pub fn marker_buy(&mut self, t: u64, price: f64) {
        self.marker_buy_labeled(t, price, "BUY fill", Vec::new());
    }

    pub fn marker_sell(&mut self, t: u64, price: f64) {
        self.marker_sell_labeled(t, price, "SELL fill", Vec::new());
    }

    pub fn marker_buy_labeled(
        &mut self,
        t: u64,
        price: f64,
        title: impl Into<String>,
        detail: Vec<String>,
    ) {
        self.markers.push(Marker {
            t,
            p: price,
            kind: MarkerKind::Buy,
            title: title.into(),
            detail,
        });
    }

    pub fn marker_sell_labeled(
        &mut self,
        t: u64,
        price: f64,
        title: impl Into<String>,
        detail: Vec<String>,
    ) {
        self.markers.push(Marker {
            t,
            p: price,
            kind: MarkerKind::Sell,
            title: title.into(),
            detail,
        });
    }

    /// Draw a trade segment from entry -> exit (you supply timestamps + prices).
    pub fn segment_trade(&mut self, t0: u64, p0: f64, t1: u64, p1: f64) {
        self.segment_trade_labeled(t0, p0, t1, p1, "Trade", Vec::new());
    }

    pub fn segment_trade_labeled(
        &mut self,
        t0: u64,
        p0: f64,
        t1: u64,
        p1: f64,
        title: impl Into<String>,
        detail: Vec<String>,
    ) {
        self.segments.push(Segment {
            t0,
            p0,
            t1,
            p1,
            kind: SegmentKind::Trade,
            label: String::new(),
            title: title.into(),
            detail,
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
        let label = label.into();
        self.segments.push(Segment {
            t0,
            p0,
            t1,
            p1,
            kind: SegmentKind::Overlay(kind),
            title: label.clone(),
            label,
            detail: Vec::new(),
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

    /// Draw a target cone from a single anchor point to a future band.
    pub fn cone(
        &mut self,
        kind: LineKind,
        label: impl Into<String>,
        t0: u64,
        p0: f64,
        t1: u64,
        lo1: f64,
        hi1: f64,
    ) {
        self.cones.push(Cone {
            t0,
            p0,
            t1,
            lo1,
            hi1,
            kind,
            label: label.into(),
        });
    }
}

fn style_for_linekind(k: LineKind) -> (egui::Color32, f32) {
    match k {
        LineKind::Overlay => (egui::Color32::from_rgb(120, 170, 255), 1.5),
        LineKind::Level => (egui::Color32::from_rgb(220, 220, 220), 1.2),
        LineKind::Target => (egui::Color32::from_rgb(80, 220, 120), 1.8),
        LineKind::Invalidation => (egui::Color32::from_rgb(230, 80, 80), 1.8),
        LineKind::Guide => (egui::Color32::from_rgb(200, 180, 255), 1.1),
    }
}

fn format_span_secs(secs: u64) -> String {
    if secs >= 86_400 {
        let days = secs / 86_400;
        let rem = secs % 86_400;
        let hours = rem / 3_600;
        let mins = (rem % 3_600) / 60;
        format!("{}d {:02}h{:02}m", days, hours, mins)
    } else if secs >= 3_600 {
        let hours = secs / 3_600;
        let mins = (secs % 3_600) / 60;
        format!("{}h{:02}m", hours, mins)
    } else if secs >= 60 {
        let mins = secs / 60;
        let rem = secs % 60;
        format!("{}m{:02}s", mins, rem)
    } else {
        format!("{}s", secs)
    }
}

fn format_epoch_compact(ts: u64) -> String {
    let day = ts / 86_400;
    let sod = ts % 86_400;
    let h = sod / 3_600;
    let m = (sod % 3_600) / 60;
    let s = sod % 60;
    format!("d{} {:02}:{:02}:{:02}", day, h, m, s)
}

fn format_price(p: f64) -> String {
    let ap = p.abs();
    if ap >= 1_000.0 {
        format!("{:.2}", p)
    } else if ap >= 100.0 {
        format!("{:.2}", p)
    } else if ap >= 1.0 {
        format!("{:.4}", p)
    } else {
        format!("{:.6}", p)
    }
}

fn point_distance_sq(a: egui::Pos2, b: egui::Pos2) -> f32 {
    (a - b).length_sq()
}

fn point_segment_distance_sq(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let ab_len_sq = ab.length_sq();
    if ab_len_sq <= 1e-9 {
        return point_distance_sq(p, a);
    }

    let t = ((p - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0);
    let proj = a + ab * t;
    point_distance_sq(p, proj)
}

pub fn plot<F: FnOnce(&mut PlotBuilder)>(
    ui: &mut egui::Ui,
    candles: &[Candle],
    opts: PlotOpts,
    add_overlays: F,
) -> PlotResponse {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), opts.height),
        egui::Sense::click_and_drag(),
    );

    let painter = ui.painter_at(rect);

    // Capture visuals/colors BEFORE building PlotBuilder (prevents ui borrow conflicts)
    let bg = ui.visuals().extreme_bg_color;
    let text = ui.visuals().text_color();
    let weak_text = ui.visuals().weak_text_color();
    let wick_color = ui.visuals().widgets.inactive.fg_stroke.color;
    let border_color = ui.visuals().widgets.noninteractive.bg_stroke.color;

    // Background
    painter.rect_filled(rect, 6.0, bg);

    let mut out = PlotResponse::default();

    if resp.dragged() {
        ui.output_mut(|o| o.cursor_icon = egui::CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.output_mut(|o| o.cursor_icon = egui::CursorIcon::Grab);
    }

    if resp.double_clicked() {
        out.interaction.reset_to_latest = true;
    }

    if candles.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "no candles",
            egui::FontId::monospace(14.0),
            text,
        );
        painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0, border_color));
        return out;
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
        cones: Vec::new(),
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
    let price_at_y = |y: f32| -> f64 {
        let frac = ((inner.bottom() - y) / h).clamp(0.0, 1.0) as f64;
        pmin + frac * (pmax - pmin)
    };

    // Mouse/trackpad interaction
    let px_per_bar = (w / candles.len().max(1) as f32).max(1.0);

    if resp.dragged() {
        let dx = ui.input(|i| i.pointer.delta().x);
        if dx.abs() >= 0.25 {
            let bars = ((dx / px_per_bar) * 1.35).round() as i32;
            if bars != 0 {
                // Drag left => older data, drag right => newer data.
                out.interaction.pan_bars = -bars;
            }
        }
    }

    if resp.hovered() {
        let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
        if scroll_y.abs() >= 1.0 {
            let mut steps = (scroll_y / 60.0).round() as i32;
            if steps == 0 {
                steps = if scroll_y > 0.0 { 1 } else { -1 };
            }
            out.interaction.zoom_steps = steps;
        }
    }

    // Hover/crosshair
    let pointer_pos = resp.hover_pos().filter(|p| inner.contains(*p));

    if let Some(pos) = pointer_pos {
        let rel = ((pos.x - inner.left()) / w).clamp(0.0, 1.0);
        let idx = ((rel * (candles.len().saturating_sub(1) as f32)).round() as usize)
            .min(candles.len().saturating_sub(1));
        let c = &candles[idx];
        out.hover = Some(PlotHover {
            candle_index: idx,
            ts_epoch_secs: c.ts_epoch_secs,
            open: c.open,
            high: c.high,
            low: c.low,
            close: c.close,
            pointer_price: price_at_y(pos.y),
        });
    }

    let mut hovered_marker_idx: Option<usize> = None;
    let mut hovered_segment_idx: Option<usize> = None;

    if let Some(pos) = pointer_pos {
        let marker_threshold_sq = 12.0_f32 * 12.0_f32;
        let segment_threshold_sq = 8.0_f32 * 8.0_f32;

        let mut best_marker: Option<(usize, f32)> = None;
        for (idx, m) in pb.markers.iter().enumerate() {
            let mp = egui::pos2(tx(m.t), py(m.p));
            let d2 = point_distance_sq(pos, mp);
            if d2 <= marker_threshold_sq {
                match best_marker {
                    Some((_, best)) if d2 >= best => {}
                    _ => best_marker = Some((idx, d2)),
                }
            }
        }

        let mut best_segment: Option<(usize, f32)> = None;
        for (idx, s) in pb.segments.iter().enumerate() {
            let a = egui::pos2(tx(s.t0), py(s.p0));
            let b = egui::pos2(tx(s.t1), py(s.p1));
            let d2 = point_segment_distance_sq(pos, a, b);
            if d2 <= segment_threshold_sq {
                match best_segment {
                    Some((_, best)) if d2 >= best => {}
                    _ => best_segment = Some((idx, d2)),
                }
            }
        }

        if let Some((idx, _)) = best_marker {
            hovered_marker_idx = Some(idx);
            let m = &pb.markers[idx];

            let mut lines = vec![
                format!("time {}", format_epoch_compact(m.t)),
                format!("price {}", format_price(m.p)),
            ];
            lines.extend(m.detail.iter().cloned());

            out.focus = Some(PlotFocus {
                title: if m.title.is_empty() {
                    match m.kind {
                        MarkerKind::Buy => "BUY marker".to_string(),
                        MarkerKind::Sell => "SELL marker".to_string(),
                    }
                } else {
                    m.title.clone()
                },
                lines,
            });
        } else if let Some((idx, _)) = best_segment {
            hovered_segment_idx = Some(idx);
            let s = &pb.segments[idx];

            let mut lines = vec![
                format!(
                    "start {} @ {}",
                    format_epoch_compact(s.t0),
                    format_price(s.p0)
                ),
                format!(
                    "end   {} @ {}",
                    format_epoch_compact(s.t1),
                    format_price(s.p1)
                ),
            ];
            lines.extend(s.detail.iter().cloned());

            out.focus = Some(PlotFocus {
                title: if s.title.is_empty() {
                    match s.kind {
                        SegmentKind::Trade => "Trade".to_string(),
                        SegmentKind::Overlay(_) => {
                            if s.label.is_empty() {
                                "Overlay".to_string()
                            } else {
                                s.label.clone()
                            }
                        }
                    }
                } else {
                    s.title.clone()
                },
                lines,
            });
        }
    }

    // Draw subtle clipped-history shading
    if opts.clipped_left {
        let shade = egui::Color32::from_rgba_unmultiplied(200, 200, 255, 18);
        let left_rect = egui::Rect::from_min_max(
            egui::pos2(inner.left(), inner.top()),
            egui::pos2((inner.left() + 12.0).min(inner.right()), inner.bottom()),
        );
        painter.rect_filled(left_rect, 0.0, shade);
    }
    if opts.clipped_right && !opts.at_latest {
        let shade = egui::Color32::from_rgba_unmultiplied(255, 220, 120, 16);
        let right_rect = egui::Rect::from_min_max(
            egui::pos2((inner.right() - 12.0).max(inner.left()), inner.top()),
            egui::pos2(inner.right(), inner.bottom()),
        );
        painter.rect_filled(right_rect, 0.0, shade);
    }

    // Draw zones (behind candles)
    for z in &pb.zones {
        let (color, _width) = style_for_linekind(z.kind);
        let fill = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28);

        let x0 = tx(z.t0);
        let x1 = tx(z.t1);
        let left = x0.min(x1);
        let right = x0.max(x1);

        let y0 = py(z.lo);
        let y1 = py(z.hi);
        let top = y0.min(y1);
        let bot = y0.max(y1);

        let zr = egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bot))
            .intersect(inner);
        if zr.width() >= 1.0 && zr.height() >= 1.0 {
            painter.rect_filled(zr, 0.0, fill);
            painter.rect_stroke(zr, 0.0, egui::Stroke::new(1.0, color));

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

    // Draw cones (behind candles, above zones)
    for c in &pb.cones {
        let (color, _width) = style_for_linekind(c.kind);
        let fill = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 54);

        let x0 = tx(c.t0);
        let y0 = py(c.p0);
        let x1 = tx(c.t1);
        let y_lo = py(c.lo1);
        let y_hi = py(c.hi1);
        let y_mid = py((c.lo1 + c.hi1) * 0.5);

        let pts = vec![egui::pos2(x0, y0), egui::pos2(x1, y_hi), egui::pos2(x1, y_lo)];

        painter.add(egui::Shape::convex_polygon(
            pts.clone(),
            fill,
            egui::Stroke::new(1.2, color),
        ));

        // Cone edges
        painter.line_segment(
            [egui::pos2(x0, y0), egui::pos2(x1, y_hi)],
            egui::Stroke::new(1.2, color),
        );
        painter.line_segment(
            [egui::pos2(x0, y0), egui::pos2(x1, y_lo)],
            egui::Stroke::new(1.2, color),
        );
        painter.line_segment(
            [egui::pos2(x1, y_hi), egui::pos2(x1, y_lo)],
            egui::Stroke::new(1.2, color),
        );

        // Cone center guide
        painter.line_segment(
            [egui::pos2(x0, y0), egui::pos2(x1, y_mid)],
            egui::Stroke::new(1.0, color),
        );

        // Anchor + terminal center markers
        painter.circle_filled(egui::pos2(x0, y0), 3.0, color);
        painter.circle_filled(egui::pos2(x1, y_mid), 2.5, color);

        let y = y_mid.clamp(inner.top() + 2.0, inner.bottom() - 2.0);
        painter.text(
            egui::pos2(inner.right() - 4.0, y),
            egui::Align2::RIGHT_CENTER,
            &c.label,
            egui::FontId::monospace(10.0),
            color,
        );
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
        painter.rect_stroke(
            body_rect,
            0.0,
            egui::Stroke::new(1.0, egui::Color32::from_black_alpha(120)),
        );
    }

    // Draw segments (trades + pattern lines)
    for (idx, s) in pb.segments.iter().enumerate() {
        let x0 = tx(s.t0);
        let y0 = py(s.p0);
        let x1 = tx(s.t1);
        let y1 = py(s.p1);

        let hovered = hovered_segment_idx == Some(idx);

        let (color, width) = match s.kind {
            SegmentKind::Trade => {
                let c = if s.p1 >= s.p0 {
                    egui::Color32::from_rgb(80, 220, 120)
                } else {
                    egui::Color32::from_rgb(230, 80, 80)
                };
                (c, if hovered { 3.5 } else { 2.0 })
            }
            SegmentKind::Overlay(k) => {
                let (c, w) = style_for_linekind(k);
                (c, if hovered { w.max(1.8) + 1.0 } else { w.max(1.8) })
            }
        };

        if hovered {
            painter.line_segment(
                [egui::pos2(x0, y0), egui::pos2(x1, y1)],
                egui::Stroke::new(width + 2.0, egui::Color32::from_black_alpha(90)),
            );
        }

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

        let (color, width) = style_for_linekind(l.kind);

        for w2 in l.pts.windows(2) {
            let (t0, p0) = w2[0];
            let (t1, p1) = w2[1];
            painter.line_segment(
                [egui::pos2(tx(t0), py(p0)), egui::pos2(tx(t1), py(p1))],
                egui::Stroke::new(width, color),
            );
        }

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
    for (idx, m) in pb.markers.iter().enumerate() {
        let x = tx(m.t);
        let y = py(m.p);

        let hovered = hovered_marker_idx == Some(idx);

        let (color, up) = match m.kind {
            MarkerKind::Buy => (egui::Color32::from_rgb(80, 220, 120), true),
            MarkerKind::Sell => (egui::Color32::from_rgb(230, 80, 80), false),
        };

        let size = if hovered { 8.0_f32 } else { 6.0_f32 };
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

        if hovered {
            painter.add(egui::Shape::convex_polygon(
                pts.clone(),
                egui::Color32::from_black_alpha(110),
                egui::Stroke::new(2.0, egui::Color32::WHITE),
            ));
        }

        painter.add(egui::Shape::convex_polygon(
            pts,
            color,
            egui::Stroke::new(1.0, egui::Color32::BLACK),
        ));
    }

    // Crosshair and hover readout
    if let Some(h) = out.hover {
        let x = tx(h.ts_epoch_secs);
        let y = py(h.pointer_price);
        let cross = egui::Color32::from_rgba_unmultiplied(180, 180, 180, 110);
        painter.line_segment(
            [egui::pos2(x, inner.top()), egui::pos2(x, inner.bottom())],
            egui::Stroke::new(1.0, cross),
        );
        painter.line_segment(
            [egui::pos2(inner.left(), y), egui::pos2(inner.right(), y)],
            egui::Stroke::new(1.0, cross),
        );

        let mut bubble_lines = vec![
            format!("bar {}/{}", h.candle_index + 1, candles.len()),
            format!("{}", format_epoch_compact(h.ts_epoch_secs)),
            format!(
                "O {}  H {}  L {}  C {}",
                format_price(h.open),
                format_price(h.high),
                format_price(h.low),
                format_price(h.close)
            ),
            format!("cursor {}", format_price(h.pointer_price)),
        ];

        if let Some(focus) = out.focus.as_ref() {
            bubble_lines.push(String::new());
            bubble_lines.push(focus.title.clone());
            bubble_lines.extend(focus.lines.iter().take(8).cloned());
        }

        let max_chars = bubble_lines.iter().map(|s| s.len()).max().unwrap_or(18) as f32;
        let bubble_w = (max_chars * 7.2).max(180.0);
        let bubble_h = ((bubble_lines.len() as f32) * 12.5 + 14.0)
            .max(58.0)
            .min((inner.height() - 6.0).max(58.0));

        let bubble_x = if x + bubble_w + 8.0 <= inner.right() {
            x + 8.0
        } else {
            (x - bubble_w - 8.0).max(inner.left())
        };
        let bubble_y = (inner.top() + 8.0).min((inner.bottom() - bubble_h).max(inner.top() + 4.0));
        let bubble = egui::Rect::from_min_size(
            egui::pos2(bubble_x, bubble_y),
            egui::vec2(bubble_w, bubble_h),
        );

        painter.rect_filled(
            bubble,
            4.0,
            egui::Color32::from_rgba_unmultiplied(8, 10, 14, 220),
        );
        painter.rect_stroke(
            bubble,
            4.0,
            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(160, 170, 185, 180)),
        );

        let mut y_cursor = bubble.top() + 6.0;
        for (i, line) in bubble_lines.iter().enumerate() {
            if line.is_empty() {
                y_cursor += 4.0;
                continue;
            }

            let color = if out
                .focus
                .as_ref()
                .map(|f| i == 5 && line == &f.title)
                .unwrap_or(false)
            {
                egui::Color32::from_rgb(255, 230, 140)
            } else {
                egui::Color32::WHITE
            };

            painter.text(
                egui::pos2(bubble.left() + 6.0, y_cursor),
                egui::Align2::LEFT_TOP,
                line,
                egui::FontId::monospace(10.0),
                color,
            );
            y_cursor += 12.5;
        }
    }

    // Top-left range summary
    let range_summary = format!(
        "{} → {} | span={} | bars={}",
        format_epoch_compact(t0),
        format_epoch_compact(t1),
        format_span_secs(t1.saturating_sub(t0)),
        candles.len()
    );
    painter.text(
        egui::pos2(inner.left() + 4.0, inner.top() + 4.0),
        egui::Align2::LEFT_TOP,
        range_summary,
        egui::FontId::monospace(10.0),
        weak_text,
    );

    // Top-right latest / historical badge
    let badge_text = if opts.at_latest {
        "LATEST".to_string()
    } else {
        format!("HIST +{} bars", opts.history_offset_bars)
    };
    let badge_fill = if opts.at_latest {
        egui::Color32::from_rgba_unmultiplied(50, 170, 90, 160)
    } else {
        egui::Color32::from_rgba_unmultiplied(170, 120, 45, 160)
    };
    let badge_chars = badge_text.len() as f32;
    let badge_rect = egui::Rect::from_min_size(
        egui::pos2(inner.right() - (badge_chars * 7.2 + 14.0), inner.top() + 4.0),
        egui::vec2(badge_chars * 7.2 + 10.0, 16.0),
    );
    painter.rect_filled(badge_rect, 4.0, badge_fill);
    painter.text(
        badge_rect.center(),
        egui::Align2::CENTER_CENTER,
        badge_text,
        egui::FontId::monospace(10.0),
        egui::Color32::WHITE,
    );

    // Bottom axis labels
    let axis_y = inner.bottom() - 14.0;
    let mid_idx = candles.len() / 2;
    let axis_points = [
        (
            inner.left() + 2.0,
            candles.first().unwrap().ts_epoch_secs,
            egui::Align2::LEFT_BOTTOM,
        ),
        (
            inner.center().x,
            candles[mid_idx].ts_epoch_secs,
            egui::Align2::CENTER_BOTTOM,
        ),
        (
            inner.right() - 2.0,
            candles.last().unwrap().ts_epoch_secs,
            egui::Align2::RIGHT_BOTTOM,
        ),
    ];
    for (x, ts, align) in axis_points {
        painter.text(
            egui::pos2(x, axis_y),
            align,
            format_epoch_compact(ts),
            egui::FontId::monospace(10.0),
            weak_text,
        );
    }

    // Tiny control hint
    let hint =
        "drag=pan  scroll=zoom  double-click=latest  hover fills/trades=detail  wicks=high/low";
    painter.text(
        egui::pos2(inner.left() + 4.0, inner.bottom() - 2.0),
        egui::Align2::LEFT_BOTTOM,
        hint,
        egui::FontId::monospace(10.0),
        egui::Color32::from_gray(150),
    );

    // Border
    painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0, border_color));

    out
}