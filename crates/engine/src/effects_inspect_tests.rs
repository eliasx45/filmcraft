//! `effects.inspect` is how an agent reads back the keyframes it wrote: a zoom ramp on an
//! adjustment layer and a volume fade must come back with their values, their sequence times
//! and their interpolation, in the forms the writing commands take.

use serde_json::{Value, json};

use crate::Session;

const SEC: i64 = 254_016_000_000;

fn session_with_adjustment_layer() -> (Session, u64, u64) {
    let mut s = Session::default();
    s.execute("file.newSequence", json!({"name": "Inspect", "fps": 59.94, "video": 2, "audio": 1})).unwrap();
    let item = s.execute("file.newAdjustmentLayer", json!({"seconds": 20})).unwrap()["item"].as_u64().unwrap();
    // the layer is trimmed at its head, so media time and sequence time differ
    let clip = s.execute("timeline.place", json!({"item": item, "track": "V2", "time": 10 * SEC, "sourceIn": 2 * SEC, "duration": 4 * SEC})).unwrap()["clips"]
        [0]
    .as_u64()
    .unwrap();
    let fx = s.execute("effects.apply", json!({"clips": [clip], "effect": "transform"})).unwrap()["applied"][0]["index"].as_u64().unwrap();
    (s, clip, fx)
}

fn param<'a>(js: &'a Value, effect: &str, param: &str) -> &'a Value {
    let e = js["effects"].as_array().unwrap().iter().find(|e| e["effect"] == effect).unwrap_or_else(|| panic!("no {effect} in {js}"));
    &e["params"][param]
}

#[test]
fn effects_inspect_reads_back_a_zoom_ramp_with_times_values_and_interpolation() {
    let (mut s, clip, fx) = session_with_adjustment_layer();
    s.execute("effects.setParam", json!({"clip": clip, "effect": fx, "param": "anchor", "value": [960, 25]})).unwrap();
    let k0 =
        s.execute("effects.setParam", json!({"clip": clip, "effect": fx, "param": "scale_height", "value": 100, "time": 11 * SEC, "keyframe": true})).unwrap();
    let k1 = s
        .execute("effects.setParam", json!({"clip": clip, "effect": fx, "param": "scale_height", "value": 108.5, "time": 13 * SEC, "keyframe": true}))
        .unwrap();
    assert_eq!((k0["keyframes"].as_u64(), k1["keyframes"].as_u64()), (Some(1), Some(2)));

    let js = s.execute("effects.inspect", json!({"clip": clip})).unwrap();
    assert_eq!(js["clip"], clip);
    assert_eq!(js["track"], "V2");
    // a static point comes back as [x, y], not as a debug string
    assert_eq!(param(&js, "transform", "anchor")["value"], json!([960.0, 25.0]));
    let keys = param(&js, "transform", "scale_height")["keyframes"].as_array().unwrap().clone();
    assert_eq!(keys.len(), 2, "{js}");
    // each key lands back on the sequence time it was written at, and its media time is offset by
    // the trimmed head (the time effects.setKeyframe / setInterpolation take)
    assert_eq!(keys[0]["time"].as_i64(), Some(11 * SEC), "{js}");
    assert_eq!(keys[1]["time"].as_i64(), Some(13 * SEC), "{js}");
    assert!(keys[0]["mediaTime"].as_i64() > keys[0]["time"].as_i64().map(|t| t - 10 * SEC), "media time includes the source in: {js}");
    assert_eq!(keys[1]["value"], json!(108.5));
    assert_eq!(keys[0]["interpolation"], "linear");

    // what effects.inspect reports is what the keyframe commands address
    let mt = keys[0]["mediaTime"].as_i64().unwrap();
    s.execute("effects.setInterpolation", json!({"clip": clip, "effect": fx, "param": "scale_height", "mediaTime": mt, "interpolation": "bezier"})).unwrap();
    s.execute("effects.setKeyframe", json!({"clip": clip, "effect": fx, "param": "scale_height", "mediaTime": mt, "outInfluence": 0.6})).unwrap();
    let js = s.execute("effects.inspect", json!({"clip": clip})).unwrap();
    let k = &param(&js, "transform", "scale_height")["keyframes"][0];
    assert_eq!(k["interpolation"], "bezier", "{js}");
    assert!((k["outInfluence"].as_f64().unwrap() - 0.6).abs() < 1e-9, "{js}");
}

#[test]
fn effects_inspect_reads_back_a_volume_fade_in_db() {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let clip = s.active_sequence().unwrap().audio_tracks[0].items[0].clone();
    let at = |f: f64| clip.start.0 + (clip.duration.0 as f64 * f) as i64;
    s.execute("effects.setParam", json!({"clip": clip.id.0, "effect": "volume", "param": "level", "value": -31.8, "time": at(0.25), "keyframe": true}))
        .unwrap();
    s.execute("effects.setParam", json!({"clip": clip.id.0, "effect": "volume", "param": "level", "value": -52.6, "time": at(0.75), "keyframe": true}))
        .unwrap();
    let js = s.execute("effects.inspect", json!({"clip": clip.id.0})).unwrap();
    let keys = param(&js, "volume", "level")["keyframes"].as_array().unwrap().clone();
    let values: Vec<f64> = keys.iter().filter_map(|k| k["value"].as_f64()).collect();
    assert_eq!(values, vec![-31.8, -52.6], "{js}");
    assert!(keys[0]["time"].as_i64() < keys[1]["time"].as_i64());
}

#[test]
fn effects_inspect_names_a_missing_clip() {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let e = s.execute("effects.inspect", json!({"clip": 987_654})).unwrap_err().to_string();
    assert!(e.contains("987654"), "{e}");
    let e = s.execute("effects.inspect", json!({})).unwrap_err().to_string();
    assert!(e.contains("clip"), "{e}");
}
