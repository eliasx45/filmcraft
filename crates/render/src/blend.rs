//! Blend modes (Premiere's 27), composited on premultiplied linear-light images.
//!
//! Normal is computed in linear light. The other modes are defined on display-encoded values (as
//! artists expect from every editing app), so their math runs on sRGB-encoded straight colour and
//! the result is converted back to linear. Formulas follow the W3C Compositing and Blending spec.
//!
//! A sequence with Composite in Linear Color off ([`composite_in`] with `display`) mixes
//! display-encoded values instead, as Premiere does with that setting off: Normal is the
//! straight-alpha "over" on code values (50 % black over white is 128, not 188), and the other
//! modes mix their result by opacity and alpha in the same space. Opaque pixels come out the same
//! either way.

use filmcraft_color::{linear_to_srgb, srgb_to_linear};
use rayon::prelude::*;

use crate::image::Image;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Normal,
    Dissolve,
    Darken,
    Multiply,
    ColorBurn,
    LinearBurn,
    DarkerColor,
    Lighten,
    Screen,
    ColorDodge,
    LinearDodge,
    LighterColor,
    Overlay,
    SoftLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl Blend {
    pub const ALL: [Blend; 27] = [
        Blend::Normal,
        Blend::Dissolve,
        Blend::Darken,
        Blend::Multiply,
        Blend::ColorBurn,
        Blend::LinearBurn,
        Blend::DarkerColor,
        Blend::Lighten,
        Blend::Screen,
        Blend::ColorDodge,
        Blend::LinearDodge,
        Blend::LighterColor,
        Blend::Overlay,
        Blend::SoftLight,
        Blend::HardLight,
        Blend::VividLight,
        Blend::LinearLight,
        Blend::PinLight,
        Blend::HardMix,
        Blend::Difference,
        Blend::Exclusion,
        Blend::Subtract,
        Blend::Divide,
        Blend::Hue,
        Blend::Saturation,
        Blend::Color,
        Blend::Luminosity,
    ];
    /// Position in [`Blend::ALL`] (= `filmcraft_project::effect::BLEND_MODES`).
    pub fn index(self) -> u32 {
        Self::ALL.iter().position(|b| *b == self).unwrap_or(0) as u32
    }
    /// Whether compositing needs the destination colour (every mode but Normal and Dissolve,
    /// which are plain "over" per pixel).
    pub fn reads_destination(self) -> bool {
        !matches!(self, Blend::Normal | Blend::Dissolve)
    }
    /// Index into `filmcraft_project::effect::BLEND_MODES`.
    pub fn from_index(i: u32) -> Blend {
        Self::ALL.get(i as usize).copied().unwrap_or(Blend::Normal)
    }
}

#[inline]
fn sep(mode: Blend, b: f32, s: f32) -> f32 {
    match mode {
        Blend::Darken => b.min(s),
        Blend::Multiply => b * s,
        Blend::ColorBurn => {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - b) / s).min(1.0)
            }
        }
        Blend::LinearBurn => (b + s - 1.0).max(0.0),
        Blend::Lighten => b.max(s),
        Blend::Screen => b + s - b * s,
        Blend::ColorDodge => {
            if b <= 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        }
        Blend::LinearDodge => (b + s).min(1.0),
        Blend::Overlay => sep(Blend::HardLight, s, b),
        Blend::HardLight => {
            if s <= 0.5 {
                b * 2.0 * s
            } else {
                sep(Blend::Screen, b, 2.0 * s - 1.0)
            }
        }
        Blend::SoftLight => {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }
        Blend::VividLight => {
            if s <= 0.5 {
                sep(Blend::ColorBurn, b, 2.0 * s)
            } else {
                sep(Blend::ColorDodge, b, 2.0 * s - 1.0)
            }
        }
        Blend::LinearLight => (b + 2.0 * s - 1.0).clamp(0.0, 1.0),
        Blend::PinLight => {
            if s <= 0.5 {
                b.min(2.0 * s)
            } else {
                b.max(2.0 * s - 1.0)
            }
        }
        Blend::HardMix => {
            if sep(Blend::VividLight, b, s) >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        Blend::Difference => (b - s).abs(),
        Blend::Exclusion => b + s - 2.0 * b * s,
        Blend::Subtract => (b - s).max(0.0),
        Blend::Divide => {
            if s <= 0.0 {
                1.0
            } else {
                (b / s).min(1.0)
            }
        }
        _ => s,
    }
}

#[inline]
fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut o = c;
    if n < 0.0 {
        for v in &mut o {
            *v = l + (*v - l) * l / (l - n).max(1e-6);
        }
    }
    if x > 1.0 {
        for v in &mut o {
            *v = l + (*v - l) * (1.0 - l) / (x - l).max(1e-6);
        }
    }
    o
}
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    if mx - mn <= 1e-6 {
        return [0.0; 3];
    }
    let mut o = [0.0; 3];
    for k in 0..3 {
        o[k] = (c[k] - mn) * s / (mx - mn);
    }
    o
}

/// Blend function B(Cb, Cs) on straight, display-encoded colour.
pub fn blend_rgb(mode: Blend, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    match mode {
        Blend::Hue => set_lum(set_sat(s, sat(b)), lum(b)),
        Blend::Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        Blend::Color => set_lum(s, lum(b)),
        Blend::Luminosity => set_lum(b, lum(s)),
        Blend::DarkerColor => {
            if lum(s) < lum(b) {
                s
            } else {
                b
            }
        }
        Blend::LighterColor => {
            if lum(s) > lum(b) {
                s
            } else {
                b
            }
        }
        m => [sep(m, b[0], s[0]), sep(m, b[1], s[1]), sep(m, b[2], s[2])],
    }
}

fn hash2(x: usize, y: usize) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Composite `src` over `dst` (same size) with `opacity` and `mode`.
pub fn composite(dst: &mut Image, src: &Image, opacity: f32, mode: Blend) {
    debug_assert_eq!((dst.w, dst.h), (src.w, src.h));
    composite_at(dst, src, 0, 0, opacity, mode);
}

/// [`composite`] in the space a sequence composites in: linear light, or display-encoded values
/// when `display` ([`filmcraft_project::SequenceSettings::display_compositing`]).
pub fn composite_in(dst: &mut Image, src: &Image, opacity: f32, mode: Blend, display: bool) {
    composite_at_in(dst, src, 0, 0, opacity, mode, display);
}

/// [`composite`] for a `src` that is only a rectangle of its layer, with its top-left corner at
/// (`x0`, `y0`) of `dst`. The rest of the layer is transparent, which leaves `dst` as it is, so only
/// the rectangle is visited; its pixels are mixed exactly as [`composite`] mixes them (the dissolve
/// pattern follows the pixel's place in `dst`). The part of the rectangle outside `dst` is ignored.
pub fn composite_at(dst: &mut Image, src: &Image, x0: usize, y0: usize, opacity: f32, mode: Blend) {
    composite_at_in(dst, src, x0, y0, opacity, mode, false);
}

/// Display-encoded straight colour of premultiplied linear `c` at alpha `a` (> 0).
#[inline]
fn enc3(c: &[f32], a: f32) -> [f32; 3] {
    [linear_to_srgb(c[0] / a), linear_to_srgb(c[1] / a), linear_to_srgb(c[2] / a)]
}

/// [`composite_at`] in linear light or, with `display`, on display-encoded values.
pub fn composite_at_in(dst: &mut Image, src: &Image, x0: usize, y0: usize, opacity: f32, mode: Blend, display: bool) {
    let (cw, ch) = (src.w.min(dst.w.saturating_sub(x0)), src.h.min(dst.h.saturating_sub(y0)));
    if cw == 0 || ch == 0 || src.px.len() != src.w * src.h * 4 {
        return;
    }
    let dw = dst.w;
    dst.px.par_chunks_mut(dw * 4).skip(y0).take(ch).zip(src.px.par_chunks(src.w * 4)).enumerate().for_each(|(ry, (d, s))| {
        let y = y0 + ry;
        for rx in 0..cw {
            let x = x0 + rx;
            let (i, j) = (x * 4, rx * 4);
            let mut sp = [s[j] * opacity, s[j + 1] * opacity, s[j + 2] * opacity, s[j + 3] * opacity];
            let sa = sp[3];
            if sa <= 0.0 {
                continue;
            }
            if mode == Blend::Dissolve {
                if hash2(x, y) >= sa {
                    continue;
                }
                sp = [sp[0] / sa, sp[1] / sa, sp[2] / sa, 1.0];
            }
            let da = d[i + 3];
            let sa = sp[3];
            // over transparency, or an opaque pixel drawn Normal: the same in either space
            let plain = da <= 0.0 || ((mode == Blend::Normal || mode == Blend::Dissolve) && (!display || sa >= 1.0));
            if plain {
                let k = 1.0 - sa;
                for c in 0..4 {
                    d[i + c] = sp[c] + d[i + c] * k;
                }
                continue;
            }
            let oa = sa + da - sa * da;
            let cs = enc3(&sp, sa);
            let cb = enc3(&d[i..i + 3], da);
            if display {
                // premultiplied display-encoded values mixed as W3C composites them, back to linear
                let bl = if mode == Blend::Normal || mode == Blend::Dissolve { cs } else { blend_rgb(mode, cb, cs) };
                for c in 0..3 {
                    let e = cs[c] * sa * (1.0 - da) + cb[c] * da * (1.0 - sa) + sa * da * bl[c].clamp(0.0, 1.0);
                    d[i + c] = srgb_to_linear(e / oa) * oa;
                }
                d[i + 3] = oa;
                continue;
            }
            let bl = blend_rgb(mode, cb, cs);
            for c in 0..3 {
                let mixed = srgb_to_linear(bl[c].clamp(0.0, 1.0));
                d[i + c] = sp[c] * (1.0 - da) + d[i + c] * (1.0 - sa) + sa * da * mixed;
            }
            d[i + 3] = oa;
        }
    });
}

/// Turn premultiplied linear pixels into premultiplied display-encoded ones (in place), so a
/// transition mixes code values on a sequence that composites in display space; [`from_display`]
/// turns them back.
pub fn to_display(img: &mut Image) {
    img.px.par_chunks_mut(4).for_each(|p| {
        let a = p[3];
        if a > 0.0 {
            for v in &mut p[..3] {
                *v = linear_to_srgb(*v / a) * a;
            }
        }
    });
}

/// The inverse of [`to_display`].
pub fn from_display(img: &mut Image) {
    img.px.par_chunks_mut(4).for_each(|p| {
        let a = p[3];
        if a > 0.0 {
            for v in &mut p[..3] {
                *v = srgb_to_linear(*v / a) * a;
            }
        }
    });
}

/// The top of a sequence that composites in display space: what is left partly transparent shows
/// over black as Premiere's display-space composite does (code value × alpha). Monitors and exports
/// flatten premultiplied linear values over black (the sRGB of the value), so each such pixel keeps
/// its alpha and stores the linear value of that code. Opaque and empty pixels are left alone.
pub fn display_over_black(img: &mut Image) {
    img.px.par_chunks_mut(4).for_each(|p| {
        let a = p[3];
        if a > 0.0 && a < 1.0 {
            for v in &mut p[..3] {
                *v = srgb_to_linear(linear_to_srgb(*v / a) * a);
            }
        }
    });
}

/// `img` weighed against `original` by coverage `cov` (out = original + (img − original) · cov) in
/// display-encoded values: [`crate::mask::mix`] for a sequence that composites in display space
/// (an adjustment layer's Opacity and masks). Coverage 0 or 1 leaves the pixel as the linear mix.
pub fn mix_display(img: &mut Image, original: &Image, cov: &[f32]) {
    img.px.par_chunks_mut(4).zip(original.px.par_chunks(4)).zip(cov.par_iter()).for_each(|((p, o), &c)| {
        if c >= 1.0 {
            return;
        }
        let a = o[3] + (p[3] - o[3]) * c;
        if c <= 0.0 || a <= 0.0 || p.len() < 4 || o.len() < 4 {
            for k in 0..p.len().min(o.len()) {
                p[k] = o[k] + (p[k] - o[k]) * c;
            }
            return;
        }
        let (pa, oa) = (p[3], o[3]);
        for k in 0..3 {
            let pe = if pa > 0.0 { linear_to_srgb(p[k] / pa) * pa } else { 0.0 };
            let oe = if oa > 0.0 { linear_to_srgb(o[k] / oa) * oa } else { 0.0 };
            p[k] = srgb_to_linear((oe + (pe - oe) * c) / a) * a;
        }
        p[3] = a;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_over() {
        let mut d = Image::filled(2, 1, [0.5, 0.0, 0.0, 1.0]);
        let s = Image::filled(2, 1, [0.0, 0.25, 0.0, 0.5]);
        composite(&mut d, &s, 1.0, Blend::Normal);
        assert_eq!(d.get(0, 0), [0.25, 0.25, 0.0, 1.0]);
    }

    #[test]
    fn multiply_white_is_identity() {
        let base = [0.2, 0.4, 0.6, 1.0];
        let mut d = Image::filled(1, 1, base);
        let s = Image::filled(1, 1, [1.0, 1.0, 1.0, 1.0]);
        composite(&mut d, &s, 1.0, Blend::Multiply);
        let p = d.get(0, 0);
        for k in 0..3 {
            assert!((p[k] - base[k]).abs() < 1e-4);
        }
    }

    #[test]
    fn all_modes_stay_in_range() {
        for m in Blend::ALL {
            let mut d = Image::filled(4, 4, [0.3, 0.1, 0.7, 1.0]);
            let s = Image::filled(4, 4, [0.4, 0.4, 0.1, 0.8]);
            composite(&mut d, &s, 0.9, m);
            for v in &d.px {
                assert!(v.is_finite() && *v >= -1e-5 && *v <= 1.0001, "{m:?} {v}");
            }
        }
    }
}
