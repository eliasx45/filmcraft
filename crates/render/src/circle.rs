//! The Circle effect (Video Effects ▸ Obsolete): a disc or ring with feathered edges, optionally
//! inverted, met with the clip through a Blending Mode. Stencil Alpha keeps the clip only inside
//! the circle (a round face-cam crop), Silhouette Alpha only outside it; None leaves the circle
//! alone, Normal draws it over the clip and the colour modes blend it like the Opacity blend modes.
//!
//! Geometry is in clip pixels scaled by `FxCtx::px_scale`. Each edge ramps alpha linearly across
//! its feather width, centred on the edge, so Radius stays the half-way line; a zero feather is a
//! one-pixel anti-aliased edge, the look Circle had before it had a feather.

use filmcraft_color::{linear_to_srgb, srgb_to_linear};
use filmcraft_project::EffectInstance;
use filmcraft_project::effect::{CIRCLE_BLEND_NONE, CIRCLE_BLEND_NORMAL, CIRCLE_BLEND_SILHOUETTE_ALPHA, CIRCLE_BLEND_STENCIL_ALPHA, circle_blend, circle_edge};
use rayon::prelude::*;

use crate::blend::{Blend, blend_rgb};
use crate::effects::{FxCtx, color, dec, f, point};
use crate::image::Image;

/// A length parameter in working pixels: finite and not negative (a hostile project can say anything).
fn len(v: f32, scale: f32) -> f32 {
    let v = v * scale;
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// Alpha across an edge: 1 at `x` ≥ `w` / 2 inside, 0 at `x` ≤ −`w` / 2, linear between; `w` is at
/// least one pixel (the anti-aliased edge).
#[inline]
fn ramp(x: f32, w: f32) -> f32 {
    let a = x / w.max(1.0) + 0.5;
    if a.is_finite() {
        a.clamp(0.0, 1.0)
    } else if a > 0.0 {
        1.0
    } else {
        0.0
    }
}

/// The circle's shape: outer and (for a ring) inner radius with their feather widths, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    pub outer: f32,
    pub inner: Option<f32>,
    pub feather_outer: f32,
    pub feather_inner: f32,
    pub invert: bool,
}

impl Shape {
    pub(crate) fn of(e: &EffectInstance, cx: &FxCtx) -> Shape {
        let s = cx.px_scale;
        let r = len(f(e, "radius", cx), s);
        let t = len(f(e, "thickness", cx), s);
        let (mut fo, mut fi) = (len(f(e, "feather_outer", cx), s), len(f(e, "feather_inner", cx), s));
        // `t` and the feathers are already in pixels; the * Radius modes read them as percentages
        let pct = |v: f32| if s > 0.0 { v / s / 100.0 * r } else { 0.0 };
        let (outer, inner) = match circle_edge(e) {
            1 => (r.max(t), Some(r.min(t))),
            2 => (r + t / 2.0, Some(r - t / 2.0)),
            3 | 4 => {
                let w = pct(t);
                (r + w / 2.0, Some(r - w / 2.0))
            }
            _ => (r, None),
        };
        if circle_edge(e) == 4 {
            fo = pct(fo);
            fi = pct(fi);
        }
        Shape { outer, inner, feather_outer: fo, feather_inner: fi, invert: e.param("invert").and_then(|p| p.value.as_bool()).unwrap_or(false) }
    }

    /// Coverage at distance `d` from the centre (0 outside, 1 inside, the feathers between).
    #[inline]
    pub(crate) fn alpha(&self, d: f32) -> f32 {
        let mut a = ramp(self.outer - d, self.feather_outer);
        if let Some(ri) = self.inner.filter(|ri| *ri > 0.0) {
            a *= ramp(d - ri, self.feather_inner);
        }
        if self.invert { 1.0 - a } else { a }
    }
}

/// The Circle's colour modes, as the Opacity blend mode each one uses.
fn colour_mode(blend: u32) -> Option<Blend> {
    Some(match blend {
        4 => Blend::LinearDodge,
        5 => Blend::Multiply,
        6 => Blend::Screen,
        7 => Blend::Overlay,
        8 => Blend::SoftLight,
        9 => Blend::HardLight,
        10 => Blend::ColorDodge,
        11 => Blend::ColorBurn,
        12 => Blend::Darken,
        13 => Blend::Lighten,
        14 => Blend::Difference,
        15 => Blend::Exclusion,
        16 => Blend::Hue,
        17 => Blend::Saturation,
        18 => Blend::Color,
        19 => Blend::Luminosity,
        _ => return None,
    })
}

/// Apply Circle to `img` (premultiplied linear RGBA).
pub(crate) fn apply(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let w = img.w;
    if w == 0 || img.px.len() != w * img.h * 4 {
        return;
    }
    let c = point(e, "center", cx, img);
    let (cx0, cy0) = (c.x as f32, c.y as f32);
    let shape = Shape::of(e, cx);
    let op = f(e, "opacity", cx) / 100.0;
    let op = if op.is_finite() { op.clamp(0.0, 1.0) } else { 1.0 };
    let col = color(e, "color", cx);
    let lc = dec([col[0], col[1], col[2]]);
    let blend = circle_blend(e);
    let mode = colour_mode(blend);
    // the circle's colour, display-encoded, for the colour modes
    let cs = [linear_to_srgb(lc[0]), linear_to_srgb(lc[1]), linear_to_srgb(lc[2])];
    img.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let dy = y as f32 + 0.5 - cy0;
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let d = (x as f32 + 0.5 - cx0).hypot(dy);
            let a = shape.alpha(d);
            // an off-frame or non-finite centre covers nothing
            let m = if a.is_finite() { a * op } else { 0.0 };
            match blend {
                CIRCLE_BLEND_NONE => {
                    for k in 0..3 {
                        p[k] = lc[k] * m;
                    }
                    p[3] = m;
                }
                CIRCLE_BLEND_STENCIL_ALPHA => {
                    if m < 1.0 {
                        p.iter_mut().for_each(|v| *v *= m);
                    }
                }
                CIRCLE_BLEND_SILHOUETTE_ALPHA => {
                    if m > 0.0 {
                        p.iter_mut().for_each(|v| *v *= 1.0 - m);
                    }
                }
                _ if m <= 0.0 => {}
                _ => {
                    let da = p[3];
                    match mode {
                        Some(mode) if da > 0.0 && blend != CIRCLE_BLEND_NORMAL => {
                            let cb = [linear_to_srgb(p[0] / da), linear_to_srgb(p[1] / da), linear_to_srgb(p[2] / da)];
                            let bl = blend_rgb(mode, cb, cs);
                            for k in 0..3 {
                                let mixed = srgb_to_linear(bl[k].clamp(0.0, 1.0));
                                p[k] = lc[k] * m * (1.0 - da) + p[k] * (1.0 - m) + m * da * mixed;
                            }
                        }
                        // Normal, and any mode over a transparent pixel: the circle over it
                        _ => {
                            for k in 0..3 {
                                p[k] = lc[k] * m + p[k] * (1.0 - m);
                            }
                        }
                    }
                    p[3] = m + da * (1.0 - m);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use filmcraft_project::{ParamValue, find_effect};
    use filmcraft_time::Tick;

    use super::*;

    fn cx() -> FxCtx<'static> {
        FxCtx {
            t: Tick::ZERO,
            px_scale: 1.0,
            mask_scale: 1.0,
            seconds: 0.0,
            timecode: "00:00:00:00",
            clip_name: "cam",
            project: None,
            env: None,
            frame_rate: 29.97,
            working: filmcraft_color::WorkingSpace::Rec709,
        }
    }

    fn circle(params: &[(&str, ParamValue)]) -> EffectInstance {
        let mut e = find_effect("circle").unwrap().instance();
        for (k, v) in params {
            e.params.get_mut(*k).unwrap_or_else(|| panic!("no param {k}")).value = v.clone();
        }
        e
    }

    /// An opaque horizontal ramp: red rises left to right, so every pixel is distinct.
    fn clip(w: usize, h: usize) -> Image {
        let mut img = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let v = (x as f32 + 0.5) / w as f32;
                img.px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[v, 0.25, 0.5, 1.0]);
            }
        }
        img
    }

    fn run(e: &EffectInstance, img: &Image) -> Image {
        let mut o = img.clone();
        crate::effects::apply(&mut o, e, &cx());
        o
    }

    const C: ParamValue = ParamValue::Choice(2);

    /// Stencil Alpha keeps the clip's own pixels inside the circle and makes everything outside
    /// transparent, whatever the circle's colour (Premiere's face-cam bubble). Before Blending Mode
    /// existed this drew an opaque white disc over the face.
    #[test]
    fn stencil_alpha_keeps_the_clip_inside_the_circle_only() {
        let img = clip(64, 48);
        // centred on pixel (32, 24)'s centre
        let e = circle(&[
            ("center", ParamValue::Vec2(filmcraft_geom::Vec2::new(32.5, 24.5))),
            ("radius", ParamValue::Float(10.0)),
            ("color", ParamValue::Color([0.0, 0.0, 0.0, 1.0])),
            ("blend", C),
        ]);
        let o = run(&e, &img);
        // inside: the clip unchanged (not the circle's black)
        assert_eq!(o.get(32, 24), img.get(32, 24));
        assert_eq!(o.get(36, 20), img.get(36, 20));
        // outside: fully transparent (premultiplied: every channel 0)
        assert_eq!(o.get(0, 0), [0.0; 4]);
        assert_eq!(o.get(32, 10), [0.0; 4]);
        // the edge is one anti-aliased pixel: d = 9 in, d = 10 half, d = 11 out
        assert_eq!(o.get(41, 24)[3], 1.0);
        assert_eq!(o.get(42, 24)[3], 0.5);
        assert_eq!(o.get(43, 24)[3], 0.0);
        // the alpha integral is the disc's area (π r²) within a pixel of the edge
        let area: f32 = (0..64 * 48).map(|i| o.px[i * 4 + 3]).sum();
        assert!((area - std::f32::consts::PI * 100.0).abs() < 3.0, "area {area}");
        // the half-covered edge pixel keeps the clip's colour (only its alpha changes)
        let (p, q) = (o.get(32, 14), img.get(32, 14));
        assert_eq!(p[3], 0.5);
        for k in 0..3 {
            assert!((p[k] / p[3] - q[k]).abs() < 1e-6);
        }
    }

    /// Silhouette Alpha is the opposite cut-out; Invert Circle turns Stencil into Silhouette.
    #[test]
    fn silhouette_alpha_and_invert_cut_the_circle_out() {
        let img = clip(40, 40);
        let at = ParamValue::Vec2(filmcraft_geom::Vec2::new(20.0, 20.0));
        let sil = run(&circle(&[("center", at.clone()), ("radius", ParamValue::Float(8.0)), ("blend", ParamValue::Choice(3))]), &img);
        assert_eq!(sil.get(20, 20), [0.0; 4]);
        assert_eq!(sil.get(2, 2), img.get(2, 2));
        let inv = run(&circle(&[("center", at), ("radius", ParamValue::Float(8.0)), ("blend", C), ("invert", ParamValue::Bool(true))]), &img);
        assert_eq!(inv.px, sil.px, "inverted stencil = silhouette");
    }

    /// Feather Outer Edge ramps alpha linearly across its width, centred on Radius.
    #[test]
    fn outer_feather_is_a_linear_ramp_centred_on_the_radius() {
        let img = Image::filled(200, 1, [1.0, 1.0, 1.0, 1.0]);
        let e = circle(&[
            ("center", ParamValue::Vec2(filmcraft_geom::Vec2::new(0.0, 0.5))),
            ("radius", ParamValue::Float(100.0)),
            ("feather_outer", ParamValue::Float(40.0)),
            ("blend", C),
        ]);
        let o = run(&e, &img);
        // pixel x has its centre at d = x + 0.5: alpha = (100 − d) / 40 + 0.5
        for x in [70usize, 79, 85, 99, 100, 110, 119, 125] {
            let d = x as f32 + 0.5;
            let want = ((100.0 - d) / 40.0 + 0.5).clamp(0.0, 1.0);
            assert!((o.get(x, 0)[3] - want).abs() < 1e-5, "x {x}: {} vs {want}", o.get(x, 0)[3]);
        }
        assert!((o.get(99, 0)[3] - 0.5125).abs() < 1e-5, "Radius stays the half-way line");
    }

    /// Edge: Thickness makes a ring centred on Radius with both feathers; Edge Radius a ring
    /// between the two radii; the * Radius modes scale with Radius.
    #[test]
    fn edges_make_rings() {
        let img = Image::filled(200, 1, [1.0, 1.0, 1.0, 1.0]);
        let at = ParamValue::Vec2(filmcraft_geom::Vec2::new(0.0, 0.5));
        let alpha = |edge: u32, r: f64, t: f64, fo: f64, fi: f64, x: usize| {
            let e = circle(&[
                ("center", at.clone()),
                ("radius", ParamValue::Float(r)),
                ("edge", ParamValue::Choice(edge)),
                ("thickness", ParamValue::Float(t)),
                ("feather_outer", ParamValue::Float(fo)),
                ("feather_inner", ParamValue::Float(fi)),
                ("blend", C),
            ]);
            run(&e, &img).get(x, 0)[3]
        };
        // Thickness 20 around 100: opaque from 90 to 110
        assert_eq!(alpha(2, 100.0, 20.0, 0.0, 0.0, 80), 0.0);
        assert_eq!(alpha(2, 100.0, 20.0, 0.0, 0.0, 95), 1.0);
        assert_eq!(alpha(2, 100.0, 20.0, 0.0, 0.0, 105), 1.0);
        assert_eq!(alpha(2, 100.0, 20.0, 0.0, 0.0, 115), 0.0);
        // the inner feather ramps the inner edge: at d = 90.5 (x 90), 10 px feather → 0.55
        assert!((alpha(2, 100.0, 20.0, 0.0, 10.0, 90) - 0.55).abs() < 1e-5);
        // Edge Radius 60 under Radius 100: opaque between 60 and 100
        assert_eq!(alpha(1, 100.0, 60.0, 0.0, 0.0, 50), 0.0);
        assert_eq!(alpha(1, 100.0, 60.0, 0.0, 0.0, 70), 1.0);
        assert_eq!(alpha(1, 100.0, 60.0, 0.0, 0.0, 110), 0.0);
        // Thickness * Radius: 20 % of 100 = the same 90..110 ring; of 50 it is 45..55
        assert_eq!(alpha(3, 100.0, 20.0, 0.0, 0.0, 95), 1.0);
        assert_eq!(alpha(3, 100.0, 20.0, 0.0, 0.0, 85), 0.0);
        assert_eq!(alpha(3, 50.0, 20.0, 0.0, 0.0, 52), 1.0);
        assert_eq!(alpha(3, 50.0, 20.0, 0.0, 0.0, 57), 0.0);
        // Thickness & Feather * Radius: a 40 % outer feather of 50 is 20 px wide
        let a = alpha(4, 50.0, 20.0, 40.0, 0.0, 60);
        assert!((a - ((55.0 - 60.5) / 20.0 + 0.5)).abs() < 1e-5, "{a}");
    }

    /// Normal draws the colour over the clip at Opacity; None leaves only the circle; a colour
    /// mode blends it (Multiply by white keeps the clip).
    #[test]
    fn normal_none_and_colour_modes() {
        let img = clip(40, 40);
        let at = ParamValue::Vec2(filmcraft_geom::Vec2::new(20.0, 20.0));
        let base = [
            ("center", at.clone()),
            ("radius", ParamValue::Float(8.0)),
            ("color", ParamValue::Color([1.0, 0.0, 0.0, 1.0])),
            ("opacity", ParamValue::Float(50.0)),
        ];
        let normal = run(&circle(&base), &img);
        let (p, q) = (normal.get(20, 20), img.get(20, 20));
        assert!((p[0] - (0.5 + q[0] * 0.5)).abs() < 1e-6 && (p[1] - q[1] * 0.5).abs() < 1e-6 && p[3] == 1.0);
        assert_eq!(normal.get(1, 1), img.get(1, 1));
        let mut none = base.to_vec();
        none.push(("blend", ParamValue::Choice(0)));
        let none = run(&circle(&none), &img);
        assert_eq!(none.get(20, 20), [0.5, 0.0, 0.0, 0.5]);
        assert_eq!(none.get(1, 1), [0.0; 4]);
        let mul = run(
            &circle(&[
                ("center", at),
                ("radius", ParamValue::Float(8.0)),
                ("color", ParamValue::Color([1.0, 1.0, 1.0, 1.0])),
                ("blend", ParamValue::Choice(5)),
            ]),
            &img,
        );
        for k in 0..4 {
            assert!((mul.get(20, 20)[k] - img.get(20, 20)[k]).abs() < 1e-4, "Multiply by white");
        }
    }

    /// A Circle saved before Blending Mode / Edge / Feather existed renders as it did (a white
    /// disc over the clip); hostile values never panic or leave non-finite pixels.
    #[test]
    fn old_instances_and_hostile_values() {
        let img = clip(32, 32);
        let mut old = circle(&[("center", ParamValue::Vec2(filmcraft_geom::Vec2::new(16.0, 16.0))), ("radius", ParamValue::Float(6.0))]);
        for k in ["edge", "thickness", "feather_outer", "feather_inner", "invert", "blend"] {
            old.params.remove(k);
        }
        let o = run(&old, &img);
        assert_eq!(o.get(16, 16), [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(o.get(1, 1), img.get(1, 1));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1e30, 1e30] {
            for blend in [0u32, 1, 2, 3, 7, 99] {
                for edge in [0u32, 1, 2, 3, 4, 77] {
                    let e = circle(&[
                        ("center", ParamValue::Vec2(filmcraft_geom::Vec2::new(bad, bad))),
                        ("radius", ParamValue::Float(bad)),
                        ("thickness", ParamValue::Float(bad)),
                        ("feather_outer", ParamValue::Float(bad)),
                        ("feather_inner", ParamValue::Float(bad)),
                        ("opacity", ParamValue::Float(bad)),
                        ("edge", ParamValue::Choice(edge)),
                        ("blend", ParamValue::Choice(blend)),
                    ]);
                    let o = run(&e, &img);
                    assert!(o.px.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0 + 1e-5), "{bad} {blend} {edge}");
                }
            }
        }
        // an empty image is left alone
        let mut empty = Image::new(0, 0);
        crate::effects::apply(&mut empty, &circle(&[("blend", C)]), &cx());
    }

    /// px_scale: a half-resolution preview draws the same circle at half the size.
    #[test]
    fn px_scale_scales_the_geometry() {
        let img = clip(64, 64);
        let e = circle(&[
            ("center", ParamValue::Vec2(filmcraft_geom::Vec2::new(64.0, 65.0))),
            ("radius", ParamValue::Float(40.0)),
            ("feather_outer", ParamValue::Float(10.0)),
            ("blend", C),
        ]);
        let mut half = img.clone();
        crate::effects::apply(&mut half, &e, &FxCtx { px_scale: 0.5, ..cx() });
        // centre (32, 32.5), radius 20, feather 5: pixel (52, 32) is at d = 20.5
        let a = half.get(52, 32)[3];
        assert!((a - ((20.0 - 20.5) / 5.0 + 0.5)).abs() < 1e-5, "{a}");
    }
}
