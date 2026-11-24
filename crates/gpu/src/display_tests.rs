//! Composite in Linear Color off on the GPU ([`FramePlan::Display`]): the compositor mixes
//! display-encoded code values as the CPU reference does (`filmcraft_render::plan::execute_cpu`,
//! itself `render_sequence` of such a sequence), through the 8-bit export encode, the float
//! read-back and the monitor resolve. Inputs drawn 1:1 agree within one 8-bit code value.

use super::blend_tests::{device, ramp_layer};
use super::*;
use filmcraft_geom::Affine;
use filmcraft_render::plan::execute_cpu;

const W: usize = 96;
const H: usize = 64;

/// A frame of one premultiplied linear colour, the output's size.
fn solid(c: [f32; 4]) -> Arc<VideoFrame> {
    Arc::new(VideoFrame::rgba_f32(W as u32, H as u32, (0..W * H).flat_map(|_| c).collect()))
}

fn layer(frame: Arc<VideoFrame>, opacity: f32, blend: Blend) -> PlanLayer {
    let m = Affine::scale(W as f64 / frame.width as f64, H as f64 / frame.height as f64);
    PlanLayer::new(frame, m, opacity, blend)
}

fn display(plan: FramePlan) -> FramePlan {
    FramePlan::Display(Box::new(plan))
}

fn max_rgb_diff(a: &[u8], b: &[u8]) -> u32 {
    a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).map(|(a, b)| (0..3).map(|k| a[k].abs_diff(b[k]) as u32).max().unwrap_or(0)).max().unwrap_or(0)
}

/// The plan through the GPU's 8-bit export, float read-back and monitor resolve, each against the
/// CPU executor's output: the largest 8-bit difference of each.
fn parity(c: &mut GpuCompositor, plan: &FramePlan) -> [u32; 3] {
    let cpu = execute_cpu(plan);
    let cpu8 = cpu.over_black_rgba8();
    let (_, _, export8) = c.render_export_rgba8_prepared(plan, Some(&prepare(plan))).expect("export rgba8");
    let (fw, fh, f) = c.render_export_prepared(plan, Some(&prepare(plan))).expect("export f32");
    let float8 = filmcraft_render::Image { w: fw as usize, h: fh as usize, px: f }.over_black_rgba8();
    c.composite_prepared(plan, Some(&prepare(plan)));
    let (_, _, monitor) = c.read_output().expect("monitor readback");
    [max_rgb_diff(&cpu8, &export8), max_rgb_diff(&cpu8, &float8), max_rgb_diff(&cpu8, &monitor)]
}

/// Helper E's case: a 50 % black layer over white is 128 with the setting off (188 in linear
/// light), on the GPU's export, float read-back and monitor alike.
#[test]
fn half_black_over_white_is_128_on_the_gpu() {
    let Some((dev, q)) = device() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let mut c = GpuCompositor::new(&dev, &q);
    let layers = vec![layer(solid([1.0, 1.0, 1.0, 1.0]), 1.0, Blend::Normal), layer(solid([0.0, 0.0, 0.0, 1.0]), 0.5, Blend::Normal)];
    for (coded, want) in [(true, 128u8), (false, 188u8)] {
        let plan = FramePlan::Layers { width: W, height: H, layers: layers.clone() };
        let plan = if coded { display(plan) } else { plan };
        let (_, _, export8) = c.render_export_rgba8_prepared(&plan, Some(&prepare(&plan))).expect("export");
        assert!(export8[0].abs_diff(want) <= 1, "display={coded}: {} (want {want})", export8[0]);
        let d = parity(&mut c, &plan);
        assert!(d.iter().all(|v| *v <= 1), "display={coded}: export / float / monitor differ by {d:?} codes");
    }
}

/// Every blend mode at 60 % over a backdrop with opaque, partly transparent and empty pixels, and
/// a partly transparent picture over nothing (a fade over black): the GPU's code-value mix matches
/// the CPU within one code value. Color Burn (and Vivid Light, which burns below 0.5) divides by
/// the layer's value, so the half-float accumulator's step near white is amplified: within 4
/// there (the compositor's linear-light blend tests allow 6 for the same reason); Hard Mix, a step
/// at 0.5, may flip a pixel on its threshold.
#[test]
fn display_blend_modes_and_alpha_match_the_cpu() {
    let Some((dev, q)) = device() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let mut c = GpuCompositor::new(&dev, &q);
    let base = ramp_layer(W as u32, H as u32, 3);
    let top = ramp_layer(W as u32, H as u32, 5);
    let mut report = Vec::new();
    for mode in Blend::ALL {
        let plan = display(FramePlan::Layers { width: W, height: H, layers: vec![layer(base.clone(), 1.0, Blend::Normal), layer(top.clone(), 0.6, mode)] });
        report.push((mode, parity(&mut c, &plan)));
    }
    eprintln!("display blend modes (export, float, monitor max diff): {report:?}");
    let mut worst = 0;
    for (mode, d) in report {
        let band = match mode {
            Blend::HardMix => continue,
            Blend::ColorBurn | Blend::VividLight => 4,
            _ => 1,
        };
        assert!(d.iter().all(|v| *v <= band), "{mode:?}: export / float / monitor differ by {d:?} codes");
        if band == 1 {
            worst = worst.max(d.into_iter().max().unwrap_or(0));
        }
    }
    let alone = display(FramePlan::Layers { width: W, height: H, layers: vec![layer(top.clone(), 0.7, Blend::Normal)] });
    let d = parity(&mut c, &alone);
    assert!(d.iter().all(|v| *v <= 1), "a picture over nothing: {d:?}");
    eprintln!("display blend modes: worst {worst} code(s)");
}

/// An adjustment layer's effects run on linear light under display-space mixing (the canvas is
/// decoded for them and encoded back), and a Push transition mixes code values: both match the
/// CPU; a Cross Dissolve midpoint (drawn by the CPU fallback) averages the code values.
#[test]
fn display_adjustments_and_transitions_match_the_cpu() {
    let Some((dev, q)) = device() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let mut c = GpuCompositor::new(&dev, &q);
    if !c.caps().adjusts(W, H) {
        eprintln!("no effect stage; skipping");
        return;
    }
    let base = ramp_layer(W as u32, H as u32, 1);
    let top = ramp_layer(W as u32, H as u32, 4);
    let tint = filmcraft_render::gpufx::FxOp::Tint { black: [0.05, 0.1, 0.3], white: [1.0, 0.9, 0.8], amount: 0.8 };
    let plan = display(FramePlan::Composite {
        width: W,
        height: H,
        steps: vec![
            PlanStep::Layers(vec![layer(base.clone(), 1.0, Blend::Normal), layer(top.clone(), 0.5, Blend::Normal)]),
            PlanStep::Adjust { ops: vec![tint] },
            PlanStep::Layers(vec![layer(top.clone(), 0.4, Blend::Screen)]),
        ],
    });
    let d = parity(&mut c, &plan);
    assert!(d.iter().all(|v| *v <= 1), "adjustment layer in display space: {d:?}");
    assert!(c.gpu_adjustments > 0, "drawn by the effect stage");
    // Push on the GPU (its moving edges are resampled: the compositor's push band applies there)
    let push = display(FramePlan::Composite {
        width: W,
        height: H,
        steps: vec![
            PlanStep::Layers(vec![layer(base.clone(), 1.0, Blend::Normal)]),
            PlanStep::Transition {
                inputs: [vec![layer(top.clone(), 0.8, Blend::Normal)], vec![layer(base.clone(), 0.6, Blend::Normal)]],
                effect: filmcraft_project::find_effect("push").unwrap().instance(),
                progress: 0.37,
                scale: 1.0,
            },
        ],
    });
    let cpu = execute_cpu(&push).over_black_rgba8();
    let (_, _, gpu) = c.render_export_rgba8_prepared(&push, Some(&prepare(&push))).expect("push");
    let mut diffs: Vec<u32> =
        cpu.as_chunks::<4>().0.iter().zip(gpu.as_chunks::<4>().0).map(|(a, b)| (0..3).map(|k| a[k].abs_diff(b[k]) as u32).max().unwrap()).collect();
    diffs.sort_unstable();
    assert!(diffs[diffs.len() * 99 / 100] <= 6, "push p99 {}", diffs[diffs.len() * 99 / 100]);
    // Cross Dissolve midpoint: red → blue averages the code values (128 / 0 / 128)
    let dissolve = display(FramePlan::Composite {
        width: W,
        height: H,
        steps: vec![PlanStep::Transition {
            inputs: [vec![layer(solid([1.0, 0.0, 0.0, 1.0]), 1.0, Blend::Normal)], vec![layer(solid([0.0, 0.0, 1.0, 1.0]), 1.0, Blend::Normal)]],
            effect: filmcraft_project::find_effect("cross_dissolve").unwrap().instance(),
            progress: 0.5,
            scale: 1.0,
        }],
    });
    let (_, _, mid) = c.render_export_rgba8_prepared(&dissolve, Some(&prepare(&dissolve))).expect("dissolve");
    assert!(mid[0].abs_diff(128) <= 1 && mid[1] == 0 && mid[2].abs_diff(128) <= 1, "{:?}", &mid[..4]);
    assert!(parity(&mut c, &dissolve).iter().all(|v| *v <= 1));
    // a linear plan drawn after a display one is linear again
    let linear = FramePlan::Layers {
        width: W,
        height: H,
        layers: vec![layer(solid([1.0, 1.0, 1.0, 1.0]), 1.0, Blend::Normal), layer(solid([0.0, 0.0, 0.0, 1.0]), 0.5, Blend::Normal)],
    };
    let (_, _, lin) = c.render_export_rgba8_prepared(&linear, Some(&prepare(&linear))).expect("linear");
    assert!(lin[0].abs_diff(188) <= 1, "{}", lin[0]);
}

/// A display-space sequence end to end: `plan_frame` makes [`FramePlan::Display`] plans for this
/// device and the GPU export of each frame is the CPU render's within one code value: 50 % black
/// over white, a Cross Dissolve midpoint, an overlay with alpha, a Transform zoom on an adjustment
/// layer.
#[test]
fn display_sequence_exports_match_the_cpu_render() {
    use filmcraft_media::MediaSource;
    use filmcraft_media::generators::GeneratorSource;
    use filmcraft_project::{ItemKind, Label, MediaClip, MediaRef, ParamValue, Project, SequenceSettings, TrackKind};
    use filmcraft_time::{FrameRate, TICKS_PER_SECOND, Tick, TimeRange};
    let Some((dev, q)) = device() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let mut c = GpuCompositor::new(&dev, &q);
    let r = FrameRate::FPS_24;
    let mut p = Project::new("display");
    let mut map = filmcraft_render::SourceMap::default();
    let mut matte = |p: &mut Project, color: [f32; 4]| {
        let g = GeneratorSource::new(filmcraft_media::Generator::ColorMatte { color }, W as u32, H as u32, r, Tick(10 * TICKS_PER_SECOND));
        let info = g.info().clone();
        let media = MediaClip {
            media: MediaRef::Generator(g.generator.clone()),
            info,
            interpret: Default::default(),
            mark_in: None,
            mark_out: None,
            markers: vec![],
            offline: false,
            proxy: None,
            identity: None,
        };
        let id = p.add_item("matte", Label::Iris, ItemKind::Media(Box::new(media)), None);
        map.0.insert(id, Arc::new(g) as filmcraft_media::SharedSource);
        id
    };
    let settings = SequenceSettings { width: W as u32, height: H as u32, frame_rate: r, linear_compositing: false, ..Default::default() };
    let seq = p.new_sequence("s", settings, 4, 1, None);
    let white = matte(&mut p, [1.0, 1.0, 1.0, 1.0]);
    let black = matte(&mut p, [0.0, 0.0, 0.0, 1.0]);
    let red = matte(&mut p, [1.0, 0.0, 0.0, 1.0]);
    let blue = matte(&mut p, [0.0, 0.0, 1.0, 1.0]);
    let place = |p: &mut Project, track: usize, item, start: i64, dur: i64| {
        let ti = p.make_track_item(item, TrackKind::Video, r.tick_of(start), TimeRange::new(Tick::ZERO, r.tick_of(dur)), r).unwrap();
        let id = ti.id;
        p.sequence_mut(seq).unwrap().video_tracks[track].items.push(ti);
        p.sequence_mut(seq).unwrap().video_tracks[track].sort();
        id
    };
    let set_opacity = |p: &mut Project, clip, v: f64| {
        let (_, it) = p.sequence_mut(seq).unwrap().find_item_mut(clip).unwrap();
        it.effect_mut("opacity").unwrap().params.get_mut("opacity").unwrap().value = ParamValue::Float(v);
    };
    // frames 0..24: white + 50 % black; 24..48: red → blue dissolve on V1 at 36; 48..72: white +
    // a Transform zoom (120 %) on an adjustment layer over a 50 % red layer
    place(&mut p, 0, white, 0, 24);
    let b = place(&mut p, 1, black, 0, 24);
    set_opacity(&mut p, b, 50.0);
    let a = place(&mut p, 0, red, 24, 12);
    let z = place(&mut p, 0, blue, 36, 12);
    p.sequence_mut(seq).unwrap().video_tracks[0].transitions.push(filmcraft_project::Transition {
        id: filmcraft_project::TransitionId(1),
        effect: filmcraft_project::find_effect("cross_dissolve").unwrap().instance(),
        start: r.tick_of(31),
        duration: r.tick_of(10),
        from: Some(a),
        to: Some(z),
        align: Default::default(),
        reverse: false,
    });
    place(&mut p, 0, white, 48, 24);
    let overlay = place(&mut p, 1, red, 48, 24);
    set_opacity(&mut p, overlay, 50.0);
    let adj = p.add_item(
        "Adjustment Layer",
        Label::Iris,
        ItemKind::AdjustmentLayer { width: W as u32, height: H as u32, rate: r, duration: Tick(10 * TICKS_PER_SECOND) },
        None,
    );
    let al = place(&mut p, 2, adj, 48, 24);
    {
        let (_, it) = p.sequence_mut(seq).unwrap().find_item_mut(al).unwrap();
        let mut tf = filmcraft_project::find_effect("transform").unwrap().instance();
        tf.params.get_mut("scale_height").unwrap().value = ParamValue::Float(120.0);
        it.effects.insert(0, tf);
    }
    let opts = filmcraft_render::RenderOptions::default();
    for f in [5, 36, 60] {
        let plan = filmcraft_render::plan::plan_frame(&p, seq, r.tick_of(f), opts, c.caps(), &map);
        assert!(matches!(plan, FramePlan::Display(_)), "frame {f} planned for the GPU in display space");
        let want = filmcraft_render::render_sequence(&p, seq, r.tick_of(f), opts, &map).over_black_rgba8();
        let (_, _, got) = c.render_export_rgba8_prepared(&plan, Some(&prepare(&plan))).expect("export");
        let d = max_rgb_diff(&want, &got);
        assert!(d <= 1, "frame {f}: GPU export differs from the CPU render by {d} codes");
        if f == 5 {
            assert!(got[0].abs_diff(128) <= 1, "{}", got[0]);
        }
    }
}
