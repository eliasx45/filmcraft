//! `effects.inspect`: one clip's effect stack as plain JSON, keyframes included, so an agent can
//! read back what it wrote. `sequence.inspect` reports each parameter as a debug string
//! (`"Float(113.49)"`) and only a keyframe count; a bot that writes a zoom ramp or a volume fade
//! needs the values and the keys (time, value, interpolation, influence) to check its edit.
//!
//! Reply: `{clip, name, track, start, end, sourceIn, speed, reverse, enabled, effects: [{index,
//! effect, name, enabled, masks, params: {id: {value, keyframes: [{mediaTime, time, value,
//! interpolation, inInfluence, outInfluence}]}}}]}`. `mediaTime` is the key's media time, the one
//! `effects.setKeyframe` / `deleteKeyframe` / `setInterpolation` take; `time` is the sequence time
//! it falls on (null when the clip holds a frame), the one `effects.setParam {time}` takes.
//! Values use the forms `effects.setParam` accepts: a number, `[x, y]`, a bool, a choice index,
//! `[r, g, b, a]`.

use filmcraft_project::{Interpolation, Keyframe, TrackItem};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad, clip_p, param_value_to_json};
use crate::{EngineError, Result, Session};

const CMD: &str = "effects.inspect";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: CMD,
        label: "Inspect Clip Effects",
        menu: &[],
        shortcut: None,
        params: r#"{"clip":id}"#,
        enabled: always,
        run: inspect,
        journal: false,
        named: NamedKeys::NONE,
    }]
}

/// The id `effects.setInterpolation` takes for `i`.
pub(crate) fn interpolation_id(i: Interpolation) -> &'static str {
    match i {
        Interpolation::Linear => "linear",
        Interpolation::Hold => "hold",
        Interpolation::Bezier => "bezier",
        Interpolation::AutoBezier => "autoBezier",
        Interpolation::ContinuousBezier => "continuousBezier",
        Interpolation::EaseIn => "easeIn",
        Interpolation::EaseOut => "easeOut",
    }
}

/// Sequence time at which `it` plays media time `media`, extended past the clip's ends (a key may
/// sit outside the clip, #1055). None while a frame hold freezes the clip.
fn sequence_time(it: &TrackItem, media: Tick) -> Option<Tick> {
    if it.frame_hold.is_some() {
        return None;
    }
    let speed = it.speed.abs();
    if !speed.is_finite() || speed <= 0.0 {
        return None;
    }
    let rel = if it.reverse { (it.source_out() - Tick(1) - media).0 } else { (media - it.source_in).0 };
    let t = it.start.0 as f64 + rel as f64 / speed;
    t.is_finite().then(|| Tick(t.round() as i64))
}

fn key_json(it: &TrackItem, k: &Keyframe) -> Value {
    json!({
        "mediaTime": k.time.0,
        "time": sequence_time(it, k.time).map(|t| t.0),
        "value": param_value_to_json(&k.value),
        "interpolation": interpolation_id(k.interp),
        "inInfluence": k.in_influence,
        "outInfluence": k.out_influence,
    })
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_p(p, "clip").ok_or_else(|| bad(CMD, "need `clip` (a clip id from sequence.inspect)"))?;
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (track, it) = q.find_item(c).ok_or_else(|| bad(CMD, format!("no clip {} in the active sequence", c.0)))?;
    let track_name = q
        .video_tracks
        .iter()
        .position(|t| t.id == track)
        .map(|i| format!("V{}", i + 1))
        .or_else(|| q.audio_tracks.iter().position(|t| t.id == track).map(|i| format!("A{}", i + 1)));
    let effects: Vec<Value> = it
        .effects
        .iter()
        .enumerate()
        .map(|(index, e)| {
            let params: serde_json::Map<String, Value> = e
                .params
                .iter()
                .map(|(id, prm)| {
                    let keys: Vec<Value> = prm.keyframes.iter().map(|k| key_json(it, k)).collect();
                    (id.clone(), json!({"value": param_value_to_json(&prm.value), "keyframes": keys}))
                })
                .collect();
            json!({
                "index": index,
                "effect": e.effect,
                "name": e.def().map(|d| d.name),
                "enabled": e.enabled,
                "masks": e.masks.len(),
                "params": params,
            })
        })
        .collect();
    Ok(json!({
        "clip": c.0,
        "name": it.name,
        "track": track_name,
        "start": it.start.0,
        "end": it.end().0,
        "sourceIn": it.source_in.0,
        "speed": it.speed,
        "reverse": it.reverse,
        "enabled": it.enabled,
        "effects": effects,
    }))
}
