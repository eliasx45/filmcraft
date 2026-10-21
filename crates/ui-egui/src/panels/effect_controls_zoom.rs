//! Effect Controls zoom, as in Premiere and After Effects' Graph Editor:
//!
//! - the keyframe area's **time** zoom, shared by the ruler, the keyframe lanes and the value /
//!   velocity graphs: Cmd/Ctrl + wheel or a pinch over the keyframe area zooms about the pointer,
//!   a sideways swipe scrolls it;
//! - each graph's **value** zoom: Option/Alt + wheel over a graph zooms its value axis about the
//!   pointer (otherwise the graph fits the curve);
//! - the graphs' **height**: drag the line under a velocity graph.
//!
//! Double-clicking empty graph space, or `effectControls.graphZoomToFit` (`\` in the panel),
//! fits everything again. The state is [`GraphView`] in the serde UI state (`ec_graph`), so the
//! control channel can read and set it; every number in it is treated as hostile.

use std::collections::BTreeMap;

use egui::{Rect, pos2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// 1 = the whole clip fills the keyframe area.
pub const MIN_TIME_ZOOM: f64 = 1.0;
pub const MAX_TIME_ZOOM: f64 = 1024.0;
/// Below 1 the fitted curve shrinks to a part of the graph's height.
pub const MIN_VALUE_ZOOM: f64 = 1.0 / 64.0;
pub const MAX_VALUE_ZOOM: f64 = 1.0e6;
/// Value graph height in points (the velocity graph is [`VELOCITY_SHARE`] of it).
pub const DEFAULT_GRAPH_H: f32 = 110.0;
pub const MIN_GRAPH_H: f32 = 48.0;
pub const MAX_GRAPH_H: f32 = 800.0;
const VELOCITY_SHARE: f32 = 64.0 / 110.0;
/// One step of the zoom commands (and of `=` / `-` in the panel).
pub const ZOOM_STEP: f64 = 1.6;
/// Value graphs keep at most this many value views (one per graph ever zoomed).
const MAX_VALUE_VIEWS: usize = 256;

/// One graph's value axis: `zoom` 1 shows the fitted range, `center` None centres it on the fit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueView {
    pub zoom: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<f64>,
}

impl Default for ValueView {
    fn default() -> Self {
        Self { zoom: 1.0, center: None }
    }
}

/// Effect Controls zoom state (`UiState::ec_graph`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphView {
    /// Time zoom of the keyframe area (1 = the whole clip).
    pub time_zoom: f64,
    /// The left edge of the keyframe area as a fraction of the clip (0 … 1 − 1/`time_zoom`).
    pub time_start: f64,
    /// Value axis of each graph zoomed with Alt + wheel or the zoom commands, by [`value_key`].
    pub values: BTreeMap<String, ValueView>,
    /// Height of the value graphs, in points.
    pub height: f32,
    /// Bumped by every fit, so the graphs refit to their curves (not saved).
    #[serde(skip)]
    pub refits: u64,
}

impl Default for GraphView {
    fn default() -> Self {
        Self { time_zoom: 1.0, time_start: 0.0, values: BTreeMap::new(), height: DEFAULT_GRAPH_H, refits: 0 }
    }
}

/// Key of one graph's value view: the parameter's twirl key, plus the mask for mask parameters.
pub fn value_key(graph_key: &str, mask: Option<usize>) -> String {
    match mask {
        Some(m) => format!("{graph_key}:m{m}"),
        None => graph_key.to_string(),
    }
}

fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

impl GraphView {
    /// The time zoom, sanitised.
    pub fn time_zoom(&self) -> f64 {
        finite_or(self.time_zoom, 1.0).clamp(MIN_TIME_ZOOM, MAX_TIME_ZOOM)
    }

    /// The keyframe area's left edge (fraction of the clip), sanitised for the current zoom.
    pub fn time_start(&self) -> f64 {
        let last = (1.0 - 1.0 / self.time_zoom()).max(0.0);
        finite_or(self.time_start, 0.0).clamp(0.0, last)
    }

    /// Whether anything is zoomed.
    pub fn is_fit(&self) -> bool {
        self.time_zoom() == 1.0 && self.values.is_empty()
    }

    /// The rect the clip's whole duration is laid out over: `lane` itself when not zoomed, wider
    /// (and scrolled left) when zoomed. Map times with it; paint and clip with `lane`.
    pub fn time_rect(&self, lane: Rect) -> Rect {
        let w = lane.width();
        if !w.is_finite() || w <= 0.0 {
            return lane;
        }
        let full = (f64::from(w) * self.time_zoom()) as f32;
        let x0 = lane.min.x - (self.time_start() * f64::from(full)) as f32;
        Rect::from_min_max(pos2(x0, lane.min.y), pos2(x0 + full, lane.max.y))
    }

    /// Zoom time by `factor`, keeping the time under `anchor` (0 = the keyframe area's left
    /// edge, 1 = its right edge) where it is.
    pub fn zoom_time(&mut self, factor: f64, anchor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let a = finite_or(anchor, 0.5).clamp(0.0, 1.0);
        let z = self.time_zoom();
        let at = self.time_start() + a / z;
        let nz = (z * factor).clamp(MIN_TIME_ZOOM, MAX_TIME_ZOOM);
        self.time_zoom = nz;
        self.time_start = at - a / nz;
        self.time_start = self.time_start();
    }

    /// Scroll the zoomed keyframe area sideways by `points` (positive = content moves right).
    pub fn scroll_time(&mut self, points: f32, lane_width: f32) {
        let full = f64::from(lane_width) * self.time_zoom();
        if !points.is_finite() || !full.is_finite() || full <= 0.0 {
            return;
        }
        self.time_start = self.time_start() - f64::from(points) / full;
        self.time_start = self.time_start();
    }

    /// Graph `key`'s value view, sanitised.
    pub fn value(&self, key: &str) -> ValueView {
        let v = self.values.get(key).copied().unwrap_or_default();
        ValueView { zoom: finite_or(v.zoom, 1.0).clamp(MIN_VALUE_ZOOM, MAX_VALUE_ZOOM), center: v.center.filter(|c| c.is_finite()) }
    }

    /// The value range graph `key` shows, given the range that fits its curve.
    pub fn value_range(&self, key: &str, fit: (f64, f64)) -> (f64, f64) {
        let (lo, hi) = fit;
        if !lo.is_finite() || !hi.is_finite() || hi <= lo {
            return fit;
        }
        let v = self.value(key);
        let span = (hi - lo) / v.zoom;
        let c = v.center.unwrap_or((lo + hi) / 2.0);
        let (a, b) = (c - span / 2.0, c + span / 2.0);
        if a.is_finite() && b.is_finite() && b > a { (a, b) } else { fit }
    }

    /// Zoom graph `key`'s value axis by `factor`, keeping `anchor` (a value) where it is.
    pub fn zoom_value(&mut self, key: &str, fit: (f64, f64), factor: f64, anchor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let (lo, hi) = self.value_range(key, fit);
        let v = self.value(key);
        let nz = (v.zoom * factor).clamp(MIN_VALUE_ZOOM, MAX_VALUE_ZOOM);
        let real = nz / v.zoom;
        let a = finite_or(anchor, (lo + hi) / 2.0);
        let (nlo, nhi) = (a + (lo - a) / real, a + (hi - a) / real);
        let center = (nlo + nhi) / 2.0;
        if !center.is_finite() {
            return;
        }
        let fit_center = (fit.0 + fit.1) / 2.0;
        let span = (fit.1 - fit.0).abs().max(1e-12);
        if (nz - 1.0).abs() < 1e-9 && ((center - fit_center) / span).abs() < 1e-9 {
            self.values.remove(key);
        } else if self.values.len() < MAX_VALUE_VIEWS || self.values.contains_key(key) {
            self.values.insert(key.to_string(), ValueView { zoom: nz, center: Some(center) });
        }
    }

    /// Zoom graph `key`'s value axis about the middle of what it shows (the zoom commands, which
    /// don't know the fitted range: the centre stays as it is).
    pub fn zoom_value_centered(&mut self, key: &str, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let v = self.value(key);
        let nz = (v.zoom * factor).clamp(MIN_VALUE_ZOOM, MAX_VALUE_ZOOM);
        if (nz - 1.0).abs() < 1e-9 && v.center.is_none() {
            self.values.remove(key);
        } else if self.values.len() < MAX_VALUE_VIEWS || self.values.contains_key(key) {
            self.values.insert(key.to_string(), ValueView { zoom: nz, center: v.center });
        }
    }

    /// Fit everything: the whole clip, every graph's curve.
    pub fn fit(&mut self) {
        self.time_zoom = 1.0;
        self.time_start = 0.0;
        self.values.clear();
        self.refits = self.refits.wrapping_add(1);
    }

    /// The value graphs' height, sanitised.
    pub fn graph_height(&self) -> f32 {
        let h = if self.height.is_finite() { self.height } else { DEFAULT_GRAPH_H };
        h.clamp(MIN_GRAPH_H, MAX_GRAPH_H)
    }

    /// The velocity graphs' height (in proportion to the value graphs').
    pub fn velocity_height(&self) -> f32 {
        (self.graph_height() * VELOCITY_SHARE).round()
    }

    /// Make the graphs taller (or shorter) by `dy` points.
    pub fn resize(&mut self, dy: f32) {
        if dy.is_finite() {
            self.height = (self.graph_height() + dy).clamp(MIN_GRAPH_H, MAX_GRAPH_H);
        }
    }

    /// The state as the zoom commands report it.
    pub fn to_json(&self) -> Value {
        json!({
            "timeZoom": self.time_zoom(),
            "timeStart": self.time_start(),
            "values": self.values.keys().map(|k| (k.clone(), json!({"zoom": self.value(k).zoom, "center": self.value(k).center}))).collect::<serde_json::Map<String, Value>>(),
            "height": self.graph_height(),
        })
    }
}

/// The modifiers of this frame's wheel events (a script's wheel carries its own) and of the
/// keyboard.
pub(crate) fn wheel_modifiers(ctx: &egui::Context) -> egui::Modifiers {
    ctx.input(|i| {
        i.events.iter().fold(i.modifiers, |m, e| match e {
            egui::Event::MouseWheel { modifiers, .. } => m | *modifiers,
            _ => m,
        })
    })
}

/// The keyframe area's wheel: Cmd/Ctrl + wheel or a pinch zooms time about the pointer, a
/// sideways swipe scrolls the zoomed area. Returns whether the plain wheel may still scroll the
/// rows (not while Cmd or Alt is held over the keyframe area: Alt + wheel zooms a graph's values).
pub(crate) fn wheel(app: &mut FilmcraftApp, ui: &egui::Ui, lane: Rect) -> bool {
    let Some(p) = ui.ctx().pointer_hover_pos().filter(|_| ui.rect_contains_pointer(lane)) else { return true };
    let w = crate::panels::timeline::wheel_input(ui.ctx());
    let mods = wheel_modifiers(ui.ctx());
    let command = mods.command || mods.mac_cmd || mods.ctrl;
    let anchor = f64::from((p.x - lane.min.x) / lane.width().max(1.0));
    if (w.pinch - 1.0).abs() > 1e-4 {
        app.ui.ec_graph.zoom_time(f64::from(w.pinch), anchor);
    } else if command && w.delta.y != 0.0 {
        app.ui.ec_graph.zoom_time((1.0 + f64::from(w.delta.y) * 0.01).clamp(0.5, 2.0), anchor);
    } else if !mods.alt && w.delta.x.abs() > w.delta.y.abs() {
        app.ui.ec_graph.scroll_time(w.delta.x, lane.width());
    }
    !(command || mods.alt)
}

/// Alt + wheel over graph `key` (drawn in `area`, showing `range` of the `fit` range): zoom its
/// value axis about the value under the pointer. Returns whether it zoomed.
pub(crate) fn value_wheel(app: &mut FilmcraftApp, ui: &egui::Ui, area: Rect, key: &str, fit: (f64, f64), range: (f64, f64)) -> bool {
    let Some(p) = ui.ctx().pointer_hover_pos().filter(|_| ui.rect_contains_pointer(area)) else { return false };
    if !wheel_modifiers(ui.ctx()).alt {
        return false;
    }
    let w = crate::panels::timeline::wheel_input(ui.ctx());
    // a trackpad may report Alt + swipe sideways
    let d = if w.delta.y != 0.0 { w.delta.y } else { w.delta.x };
    if d == 0.0 || !d.is_finite() || area.height() <= 0.0 {
        return false;
    }
    let (lo, hi) = range;
    let anchor = lo + f64::from((area.max.y - p.y) / area.height()) * (hi - lo);
    app.ui.ec_graph.zoom_value(key, fit, (1.0 + f64::from(d) * 0.01).clamp(0.5, 2.0), anchor);
    true
}

/// The value graphs open in Effect Controls (twirled open), by their [`value_key`]-compatible
/// twirl keys.
fn open_graphs(app: &FilmcraftApp) -> Vec<String> {
    app.ui.expanded_fx.iter().filter(|k| k.starts_with("graph:")).cloned().collect()
}

/// `effectControls.graphZoomIn` / `graphZoomOut` / `graphZoomToFit`. `axis` is `"time"` (the
/// default: the keyframe area, as `=` / `-` in the panel), `"value"` (every open graph's value
/// axis, or only `graph`, a value key) or `"both"`; `factor` overrides the step.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Result<Value, String> {
    let factor = match params.get("factor") {
        None | Some(Value::Null) => ZOOM_STEP,
        Some(v) => v.as_f64().filter(|f| f.is_finite() && *f > 0.0 && (1.0e-3..=1.0e3).contains(f)).ok_or("`factor` must be a number from 0.001 to 1000")?,
    };
    let factor = match id {
        "effectControls.graphZoomIn" => factor,
        "effectControls.graphZoomOut" => 1.0 / factor,
        "effectControls.graphZoomToFit" => {
            app.ui.ec_graph.fit();
            return Ok(app.ui.ec_graph.to_json());
        }
        _ => return Err(format!("unknown command `{id}`")),
    };
    let axis = params.get("axis").and_then(Value::as_str).unwrap_or("time");
    let (time, value) = match axis {
        "time" => (true, false),
        "value" => (false, true),
        "both" => (true, true),
        other => return Err(format!("`axis` must be time, value or both, not `{other}`")),
    };
    if time {
        app.ui.ec_graph.zoom_time(factor, 0.5);
    }
    if value {
        let keys = match params.get("graph").and_then(Value::as_str) {
            Some(g) if g.len() <= 256 => vec![g.to_string()],
            Some(_) => return Err("`graph` is too long".into()),
            None => open_graphs(app),
        };
        for k in keys {
            app.ui.ec_graph.zoom_value_centered(&k, factor);
        }
    }
    Ok(app.ui.ec_graph.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_zoom_keeps_the_anchor_and_stays_inside_the_clip() {
        let mut v = GraphView::default();
        let lane = Rect::from_min_max(pos2(100.0, 0.0), pos2(500.0, 10.0));
        assert_eq!(v.time_rect(lane), lane);
        // the time under three quarters of the lane stays there
        let before = v.time_start() + 0.75 / v.time_zoom();
        v.zoom_time(4.0, 0.75);
        assert_eq!(v.time_zoom(), 4.0);
        assert!((v.time_start() + 0.75 / v.time_zoom() - before).abs() < 1e-12);
        let r = v.time_rect(lane);
        assert!((r.width() - 1600.0).abs() < 1e-3 && r.min.x < lane.min.x && r.max.x >= lane.max.x - 1e-3);
        // zooming out past the whole clip stops there
        v.zoom_time(1.0e-6, 0.0);
        assert_eq!((v.time_zoom(), v.time_start()), (1.0, 0.0));
        // scrolling stops at the clip's ends
        v.zoom_time(2.0, 0.5);
        v.scroll_time(-1.0e9, 400.0);
        assert_eq!(v.time_start(), 0.5);
    }

    #[test]
    fn value_zoom_keeps_the_anchor_value_and_fit_resets() {
        let mut v = GraphView::default();
        let fit = (0.0, 100.0);
        v.zoom_value("graph:1:0:scale", fit, 2.0, 75.0);
        let (lo, hi) = v.value_range("graph:1:0:scale", fit);
        assert!((hi - lo - 50.0).abs() < 1e-9);
        // 75 was three quarters up the graph and still is
        assert!(((75.0 - lo) / (hi - lo) - 0.75).abs() < 1e-9);
        // another graph is untouched
        assert_eq!(v.value_range("graph:1:0:rotation", fit), fit);
        v.fit();
        assert_eq!(v.value_range("graph:1:0:scale", fit), fit);
        assert!(v.is_fit());
    }

    /// `effectControls.graphZoomIn` / `Out` / `ToFit` change the zoom state the control channel
    /// reads (`ec_graph`); bad parameters change nothing.
    #[test]
    fn the_graph_zoom_state_changes_with_the_zoom_commands() {
        let mut app = crate::FilmcraftApp::new(filmcraft_engine::Session::default());
        let ctx = egui::Context::default();
        let run = |app: &mut FilmcraftApp, id: &str, p: Value| crate::menus::invoke(app, &ctx, id, p);
        let r = run(&mut app, "effectControls.graphZoomIn", json!({})).unwrap();
        assert!((app.ui.ec_graph.time_zoom() - ZOOM_STEP).abs() < 1e-9);
        assert!((r["timeZoom"].as_f64().unwrap() - ZOOM_STEP).abs() < 1e-9);
        // the value axis of every open graph, or of one
        app.ui.expanded_fx.push("graph:7:0:scale".into());
        run(&mut app, "effectControls.graphZoomIn", json!({"axis": "value"})).unwrap();
        assert!((app.ui.ec_graph.value("graph:7:0:scale").zoom - ZOOM_STEP).abs() < 1e-9);
        assert!((app.ui.ec_graph.time_zoom() - ZOOM_STEP).abs() < 1e-9, "the time axis stays");
        run(&mut app, "effectControls.graphZoomIn", json!({"axis": "value", "graph": "graph:7:0:rotation", "factor": 4.0})).unwrap();
        assert!((app.ui.ec_graph.value("graph:7:0:rotation").zoom - 4.0).abs() < 1e-9);
        run(&mut app, "effectControls.graphZoomOut", json!({"axis": "both"})).unwrap();
        assert!((app.ui.ec_graph.time_zoom() - 1.0).abs() < 1e-9);
        assert!((app.ui.ec_graph.value("graph:7:0:scale").zoom - 1.0).abs() < 1e-9);
        // the state is serde UI state: what `ui.inspect` returns and `ui.set` merges
        let saved = serde_json::to_value(&app.ui).unwrap();
        assert!(saved["ec_graph"]["values"]["graph:7:0:rotation"]["zoom"].as_f64().is_some(), "{}", saved["ec_graph"]);
        let before = app.ui.ec_graph.clone();
        for (id, p) in [
            ("effectControls.graphZoomIn", json!({"axis": "sideways"})),
            ("effectControls.graphZoomIn", json!({"factor": -2})),
            ("effectControls.graphZoomOut", json!({"factor": "big"})),
            ("effectControls.graphZoomIn", json!({"factor": 1.0e300})),
        ] {
            assert!(run(&mut app, id, p.clone()).is_err(), "{id} {p}");
            assert_eq!(app.ui.ec_graph, before);
        }
        run(&mut app, "effectControls.graphZoomIn", json!({"axis": "both"})).unwrap();
        run(&mut app, "effectControls.graphZoomToFit", json!({})).unwrap();
        assert!(app.ui.ec_graph.is_fit());
    }

    #[test]
    fn hostile_numbers_are_sanitised() {
        let v = GraphView { time_zoom: f64::NAN, time_start: f64::INFINITY, height: f32::NAN, ..Default::default() };
        assert_eq!((v.time_zoom(), v.time_start(), v.graph_height()), (1.0, 0.0, DEFAULT_GRAPH_H));
        let mut v = GraphView { time_zoom: -3.0, time_start: -9.0, height: 1.0e9, ..Default::default() };
        assert_eq!((v.time_zoom(), v.time_start(), v.graph_height()), (1.0, 0.0, MAX_GRAPH_H));
        v.values.insert("g".into(), ValueView { zoom: f64::NAN, center: Some(f64::NAN) });
        assert_eq!(v.value_range("g", (0.0, 1.0)), (0.0, 1.0));
        v.zoom_value("g", (f64::NAN, 1.0), f64::INFINITY, 0.0);
        v.zoom_time(0.0, f64::NAN);
        v.resize(f32::NAN);
        let lane = Rect::from_min_max(pos2(0.0, 0.0), pos2(f32::NAN, 1.0));
        let _ = v.time_rect(lane);
    }
}
