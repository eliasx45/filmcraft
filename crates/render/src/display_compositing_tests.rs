//! Composite in Linear Color off ([`SequenceSettings::display_compositing`]): layers, Opacity, blend
//! modes, transitions and adjustment-layer opacity mix display-encoded values, as Premiere does with
//! the setting off, while opaque pictures come out the same in either space; the GPU plan hands
//! frames that mix pictures to this CPU path; projects saved before the setting composite in linear
//! light as they did.

use filmcraft_color::linear_to_srgb;
use filmcraft_media::generators::GeneratorSource;
use filmcraft_media::{Generator, MediaSource};
use filmcraft_project::{Label, MediaClip, MediaRef, SequenceSettings, TrackKind};
use filmcraft_time::{FrameRate, TICKS_PER_SECOND, TimeRange};

use super::*;

const R: FrameRate = FrameRate::FPS_24;

fn matte(p: &mut Project, map: &mut SourceMap, color: [f32; 4]) -> ItemId {
    let g = GeneratorSource::new(Generator::ColorMatte { color }, 64, 36, R, Tick(10 * TICKS_PER_SECOND));
    let info = g.info().clone();
    let id = p.add_item(
        "matte",
        Label::Iris,
        ItemKind::Media(Box::new(MediaClip {
            media: MediaRef::Generator(g.generator.clone()),
            info,
            interpret: Default::default(),
            mark_in: None,
            mark_out: None,
            markers: vec![],
            offline: false,
            proxy: None,
            identity: None,
        })),
        None,
    );
    map.0.insert(id, Arc::new(g) as SharedSource);
    id
}

fn place(p: &mut Project, seq: ItemId, track: usize, item: ItemId, start_f: i64, dur_f: i64) -> filmcraft_project::ClipId {
    let ti = p.make_track_item(item, TrackKind::Video, R.tick_of(start_f), TimeRange::new(Tick::ZERO, R.tick_of(dur_f)), R).unwrap();
    let id = ti.id;
    p.sequence_mut(seq).unwrap().video_tracks[track].items.push(ti);
    p.sequence_mut(seq).unwrap().video_tracks[track].sort();
    id
}

fn project(linear: bool) -> (Project, ItemId, SourceMap) {
    let mut p = Project::new("d");
    let st = SequenceSettings { width: 64, height: 36, frame_rate: R, linear_compositing: linear, ..Default::default() };
    let seq = p.new_sequence("s", st, 3, 1, None);
    (p, seq, SourceMap::default())
}

fn set_opacity(p: &mut Project, seq: ItemId, clip: filmcraft_project::ClipId, v: f64) {
    let (_, it) = p.sequence_mut(seq).unwrap().find_item_mut(clip).unwrap();
    it.effect_mut("opacity").unwrap().params.get_mut("opacity").unwrap().value = ParamValue::Float(v);
}

/// 8-bit code value of a linear channel.
fn code(v: f32) -> f32 {
    linear_to_srgb(v) * 255.0
}

/// A 50 % black layer over white: 128 with the setting off (the straight-alpha mix of code values,
/// Premiere's), 188 in linear light.
#[test]
fn half_black_over_white_is_128_with_linear_color_off() {
    for (linear, want) in [(false, 127.5), (true, 187.5)] {
        let (mut p, seq, mut map) = project(linear);
        let white = matte(&mut p, &mut map, [1.0, 1.0, 1.0, 1.0]);
        let black = matte(&mut p, &mut map, [0.0, 0.0, 0.0, 1.0]);
        place(&mut p, seq, 0, white, 0, 48);
        let top = place(&mut p, seq, 1, black, 0, 48);
        set_opacity(&mut p, seq, top, 50.0);
        let img = render_sequence(&p, seq, R.tick_of(5), RenderOptions::default(), &map);
        let c = img.get(10, 10);
        assert!((code(c[0]) - want).abs() < 0.6, "linear={linear}: {} (want {want})", code(c[0]));
        assert!((c[3] - 1.0).abs() < 1e-6);
    }
}

/// An opaque layer at 100 % comes out the same in either space; the setting changes only mixing.
#[test]
fn opaque_layers_are_the_same_in_either_space() {
    let render = |linear: bool| {
        let (mut p, seq, mut map) = project(linear);
        let a = matte(&mut p, &mut map, [0.2, 0.6, 0.9, 1.0]);
        let b = matte(&mut p, &mut map, [0.9, 0.3, 0.1, 1.0]);
        place(&mut p, seq, 0, a, 0, 48);
        place(&mut p, seq, 1, b, 0, 48);
        render_sequence(&p, seq, R.tick_of(5), RenderOptions::default(), &map)
    };
    assert_eq!(render(false).px, render(true).px);
}

/// A Cross Dissolve's midpoint is the average of the two pictures' code values with the setting
/// off (red → blue: 128 / 0 / 128), the linear-light average otherwise (188 / 0 / 188). Film
/// Dissolve keeps its own curve in both.
#[test]
fn cross_dissolve_midpoint_averages_code_values() {
    let midpoint = |linear: bool, effect: &str| {
        let (mut p, seq, mut map) = project(linear);
        let red = matte(&mut p, &mut map, [1.0, 0.0, 0.0, 1.0]);
        let blue = matte(&mut p, &mut map, [0.0, 0.0, 1.0, 1.0]);
        let a = place(&mut p, seq, 0, red, 0, 24);
        let b = place(&mut p, seq, 0, blue, 24, 24);
        p.sequence_mut(seq).unwrap().video_tracks[0].transitions.push(filmcraft_project::Transition {
            id: filmcraft_project::TransitionId(1),
            effect: filmcraft_project::find_effect(effect).unwrap().instance(),
            start: R.tick_of(19),
            duration: R.tick_of(10),
            from: Some(a),
            to: Some(b),
            align: Default::default(),
            reverse: false,
        });
        render_sequence(&p, seq, R.tick_of(24), RenderOptions::default(), &map).get(5, 5)
    };
    let off = midpoint(false, "cross_dissolve");
    assert!((code(off[0]) - 127.5).abs() < 0.6 && (code(off[2]) - 127.5).abs() < 0.6 && off[1].abs() < 1e-6, "{off:?}");
    let on = midpoint(true, "cross_dissolve");
    assert!((code(on[0]) - 187.5).abs() < 0.6 && (code(on[2]) - 187.5).abs() < 0.6, "{on:?}");
    assert_eq!(midpoint(false, "film_dissolve"), midpoint(true, "film_dissolve"));
}

/// Opacity on a blend mode mixes the blended code values with the picture below by opacity (a
/// 20 % Screen grain plate), as Premiere does with the setting off.
#[test]
fn blend_mode_opacity_mixes_code_values() {
    let (mut p, seq, mut map) = project(false);
    // (a colour matte's colour is display-encoded)
    let base = matte(&mut p, &mut map, [0.4, 0.4, 0.4, 1.0]);
    let grain = matte(&mut p, &mut map, [0.6, 0.6, 0.6, 1.0]);
    place(&mut p, seq, 0, base, 0, 48);
    let top = place(&mut p, seq, 1, grain, 0, 48);
    set_opacity(&mut p, seq, top, 20.0);
    {
        let (_, it) = p.sequence_mut(seq).unwrap().find_item_mut(top).unwrap();
        it.effect_mut("opacity").unwrap().params.get_mut("blend").unwrap().value = ParamValue::Choice(Blend::Screen.index());
    }
    let c = render_sequence(&p, seq, R.tick_of(5), RenderOptions::default(), &map).get(3, 3);
    let screen = 0.4 + 0.6 - 0.4 * 0.6;
    let want = 0.8 * 0.4 + 0.2 * screen;
    assert!((linear_to_srgb(c[0]) - want).abs() < 2e-3, "{} vs {want}", linear_to_srgb(c[0]));
}

/// An adjustment layer at 50 % weighs the adjusted picture against the original in code values.
#[test]
fn adjustment_layer_opacity_mixes_code_values() {
    let render = |op: f64| {
        let (mut p, seq, mut map) = project(false);
        let red = matte(&mut p, &mut map, [1.0, 0.0, 0.0, 1.0]);
        place(&mut p, seq, 0, red, 0, 48);
        let adj = p.add_item(
            "Adjustment Layer",
            Label::Iris,
            ItemKind::AdjustmentLayer { width: 64, height: 36, rate: R, duration: Tick(10 * TICKS_PER_SECOND) },
            None,
        );
        let a = place(&mut p, seq, 1, adj, 0, 48);
        {
            let (_, it) = p.sequence_mut(seq).unwrap().find_item_mut(a).unwrap();
            it.effects.insert(0, filmcraft_project::find_effect("invert").unwrap().instance());
        }
        set_opacity(&mut p, seq, a, op);
        render_sequence(&p, seq, R.tick_of(5), RenderOptions::default(), &map).get(3, 3)
    };
    let (full, half) = (render(100.0), render(50.0));
    for k in 0..3 {
        let original = [1.0f32, 0.0, 0.0][k];
        let want = (linear_to_srgb(original) + linear_to_srgb(full[k])) / 2.0;
        assert!((linear_to_srgb(half[k]) - want).abs() < 2e-3, "channel {k}: {} vs {want}", linear_to_srgb(half[k]));
    }
}

/// Every frame of a display-space sequence plans for the GPU as a [`plan::FramePlan::Display`]
/// plan, and the CPU executor of that plan (the GPU compositor's reference) gives the CPU render's
/// picture: two mixed pictures, one picture over nothing, and in linear light the same as before.
#[test]
fn display_frames_plan_for_the_gpu_and_execute_like_the_render() {
    for linear in [false, true] {
        let (mut p, seq, mut map) = project(linear);
        let white = matte(&mut p, &mut map, [1.0, 1.0, 1.0, 1.0]);
        let black = matte(&mut p, &mut map, [0.0, 0.0, 0.0, 1.0]);
        place(&mut p, seq, 0, white, 0, 48);
        let top = place(&mut p, seq, 1, black, 24, 24);
        set_opacity(&mut p, seq, top, 50.0);
        for f in [5, 30] {
            let plan = plan::plan_frame(&p, seq, R.tick_of(f), RenderOptions::default(), plan::DeviceCaps::ALL, &map);
            assert_eq!(matches!(plan, plan::FramePlan::Display(_)), !linear, "linear={linear} frame {f}");
            assert!(!matches!(plan, plan::FramePlan::Image(_)), "linear={linear} frame {f}: planned for the GPU");
            let cpu = render_sequence(&p, seq, R.tick_of(f), RenderOptions::default(), &map);
            let planned = plan::execute_cpu(&plan);
            for (a, b) in cpu.px.iter().zip(&planned.px) {
                assert!((a - b).abs() < 2e-3, "linear={linear} frame {f}: plan {b} vs render {a}");
            }
        }
    }
}

/// Projects saved before the setting existed composite in linear light; an HDR sequence stays
/// linear whatever the setting says.
#[test]
fn old_projects_and_hdr_stay_linear() {
    let mut v = serde_json::to_value(SequenceSettings::default()).unwrap();
    v.as_object_mut().unwrap().remove("linear_compositing");
    let old: SequenceSettings = serde_json::from_value(v).unwrap();
    assert!(old.linear_compositing && !old.display_compositing());
    let mut hdr = SequenceSettings { linear_compositing: false, ..Default::default() };
    assert!(hdr.display_compositing());
    hdr.color.working = filmcraft_color::WorkingSpace::Rec2100Pq;
    assert!(!hdr.display_compositing());
}

/// The display-space helpers: a round trip is exact to float precision, and hostile values never
/// produce NaN from the transparent pixels.
#[test]
fn display_round_trip_and_transparent_pixels() {
    let mut img = Image { w: 3, h: 1, px: vec![0.2, 0.5, 0.9, 1.0, 0.1, 0.05, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0] };
    let orig = img.clone();
    blend::to_display(&mut img);
    assert!((img.px[0] - linear_to_srgb(0.2)).abs() < 1e-6 && img.px[3] == 1.0);
    assert!((img.px[4] - linear_to_srgb(0.2) * 0.5).abs() < 1e-6, "premultiplied in code values");
    blend::from_display(&mut img);
    for (a, b) in img.px.iter().zip(&orig.px) {
        assert!((a - b).abs() < 1e-5);
    }
    let mut d = Image::filled(2, 1, [0.0; 4]);
    let s = Image { w: 2, h: 1, px: vec![f32::NAN, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5] };
    blend::composite_in(&mut d, &s, 1.0, Blend::Normal, true);
    assert_eq!(d.get(0, 0), [0.0; 4], "a transparent pixel adds nothing");
    assert!(d.get(1, 0).iter().all(|v| v.is_finite()));
}

/// A picture faded over nothing (a fade from black, a one-sided dissolve at the sequence's start or
/// end, an overlay over an empty track) shows over black in code values: white at 50 % is 128 with
/// the setting off, 188 on, its alpha kept for exports with alpha; with the setting off such a
/// frame plans on the CPU.
#[test]
fn a_fade_over_nothing_is_the_code_value_times_alpha() {
    for (linear, want) in [(false, 127.5f32), (true, 187.5)] {
        let (mut p, seq, mut map) = project(linear);
        let white = matte(&mut p, &mut map, [1.0, 1.0, 1.0, 1.0]);
        let c = place(&mut p, seq, 0, white, 0, 48);
        set_opacity(&mut p, seq, c, 50.0);
        let (w, _, px) = render_sequence_rgba8(&p, seq, R.tick_of(5), RenderOptions::default(), &map);
        let at = (10 * w + 10) * 4;
        assert!((px[at] as f32 - want).abs() <= 1.0, "linear={linear}: {} (want {want})", px[at]);
        assert!((127..=128).contains(&px[at + 3]), "alpha kept: {}", px[at + 3]);
        let plan = plan::plan_frame(&p, seq, R.tick_of(5), RenderOptions::default(), plan::DeviceCaps::ALL, &map);
        assert_eq!(matches!(plan, plan::FramePlan::Display(_)), !linear, "linear={linear}");
        let planned = plan::execute_cpu(&plan).over_black_with_alpha_rgba8();
        assert!(planned.iter().zip(&px).all(|(a, b)| a.abs_diff(*b) <= 1), "linear={linear}: the plan gives the render's bytes");
    }
}

/// Adjustment layers plan for the GPU in display space too (a zoom, and a faded one), and the plan
/// executes like the render: the effects run on linear light, the mixing on code values.
#[test]
fn adjustment_layers_plan_for_the_gpu_in_display_space() {
    let (mut p, seq, mut map) = project(false);
    let cam = matte(&mut p, &mut map, [0.3, 0.5, 0.7, 1.0]);
    place(&mut p, seq, 0, cam, 0, 48);
    let adj =
        p.add_item("Adjustment Layer", Label::Iris, ItemKind::AdjustmentLayer { width: 64, height: 36, rate: R, duration: Tick(10 * TICKS_PER_SECOND) }, None);
    let a = place(&mut p, seq, 1, adj, 0, 48);
    {
        let (_, it) = p.sequence_mut(seq).unwrap().find_item_mut(a).unwrap();
        let mut tf = filmcraft_project::find_effect("transform").unwrap().instance();
        tf.params.get_mut("scale_height").unwrap().value = ParamValue::Float(80.0);
        it.effects.insert(0, tf);
    }
    for op in [100.0, 50.0] {
        set_opacity(&mut p, seq, a, op);
        let plan = plan::plan_frame(&p, seq, R.tick_of(5), RenderOptions::default(), plan::DeviceCaps::ALL, &map);
        let cpu = render_sequence(&p, seq, R.tick_of(5), RenderOptions::default(), &map);
        let planned = plan::execute_cpu(&plan);
        let worst = cpu.px.iter().zip(&planned.px).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
        if op >= 100.0 {
            assert!(matches!(plan, plan::FramePlan::Display(_)), "the zoom plans for the GPU");
        }
        assert!(worst < 2e-3, "opacity {op}: plan vs render {worst}");
    }
}

/// Transform with a 180° shutter (his zoom punches with motion blur) plans for the GPU, on a clip
/// and on an adjustment layer, in either compositing space, and the plan executes like the render.
#[test]
fn transform_motion_blur_plans_for_the_gpu() {
    use filmcraft_project::Keyframe;
    for linear in [false, true] {
        for on_adjustment in [false, true] {
            let (mut p, seq, mut map) = project(linear);
            let cam = matte(&mut p, &mut map, [0.3, 0.5, 0.7, 1.0]);
            let c = place(&mut p, seq, 0, cam, 0, 48);
            let target = if on_adjustment {
                let adj = p.add_item(
                    "Adjustment Layer",
                    Label::Iris,
                    ItemKind::AdjustmentLayer { width: 64, height: 36, rate: R, duration: Tick(10 * TICKS_PER_SECOND) },
                    None,
                );
                place(&mut p, seq, 1, adj, 0, 48)
            } else {
                c
            };
            {
                let (_, it) = p.sequence_mut(seq).unwrap().find_item_mut(target).unwrap();
                let mut tf = filmcraft_project::find_effect("transform").unwrap().instance();
                tf.params.get_mut("shutter_override").unwrap().value = ParamValue::Bool(true);
                tf.params.get_mut("shutter_angle").unwrap().value = ParamValue::Float(180.0);
                tf.params.get_mut("scale_height").unwrap().keyframes =
                    vec![Keyframe::new(Tick::ZERO, ParamValue::Float(100.0)), Keyframe::new(R.tick_of(48), ParamValue::Float(160.0))];
                it.effects.insert(0, tf);
            }
            let plan = plan::plan_frame(&p, seq, R.tick_of(20), RenderOptions::default(), plan::DeviceCaps::ALL, &map);
            assert!(!matches!(plan, plan::FramePlan::Image(_)), "linear={linear} adjustment={on_adjustment}: planned for the GPU");
            let cpu = render_sequence(&p, seq, R.tick_of(20), RenderOptions::default(), &map);
            let planned = plan::execute_cpu(&plan);
            let worst = cpu.px.iter().zip(&planned.px).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
            assert!(worst < 2e-3, "linear={linear} adjustment={on_adjustment}: plan vs render {worst}");
        }
    }
}
