//! Fork: tests of the Effect Controls and Project panel commands rescued from Elias's uncommitted
//! work of Oct 2026 (docs/fork/FEATURES.md): Copy / Paste Effect, Copy / Paste / Delete
//! Keyframes, Move Effect, Remove Effects and Paste in the Project panel (`edit.duplicate`
//! `keepNames`).

use super::*;
use serde_json::json;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

/// The first two clips of V1.
fn v1_pair(s: &Session) -> (ClipId, ClipId) {
    let items = &s.active_sequence().unwrap().video_tracks[0].items;
    (items[0].id, items[1].id)
}

fn item(s: &Session, c: ClipId) -> filmcraft_project::TrackItem {
    s.active_sequence().unwrap().find_item(c).unwrap().1.clone()
}

fn index_of(s: &Session, c: ClipId, effect: &str) -> usize {
    item(s, c).effects.iter().position(|e| e.effect == effect).unwrap()
}

fn effect_ids(s: &Session, c: ClipId) -> Vec<String> {
    item(s, c).effects.iter().map(|e| e.effect.clone()).collect()
}

fn scale_keys(s: &Session, c: ClipId) -> Vec<filmcraft_project::Keyframe> {
    let it = item(s, c);
    it.effects[index_of(s, c, "motion")].params["scale"].keyframes.clone()
}

/// Copy Effect, then Paste Effect on another clip: an added effect is added, a fixed one (Motion)
/// replaces the target's instead of making a second Motion, the clip's linked audio is left
/// alone, and the paste is one undo step.
#[test]
fn copy_effect_pastes_onto_the_selected_clips_in_one_undo_step() {
    let mut s = demo();
    let (a, b) = v1_pair(&s);
    s.execute("effects.apply", json!({"clips": [a.0], "effect": "gaussian_blur"})).unwrap();
    s.execute("effects.setParam", json!({"clip": a.0, "effect": "motion", "param": "scale", "value": 50.0})).unwrap();
    let (blur, motion) = (index_of(&s, a, "gaussian_blur"), index_of(&s, a, "motion"));
    // indices are taken once each, in list order
    let r = s.execute("effects.copy", json!({"clip": a.0, "indices": [blur, motion, blur]})).unwrap();
    let mut want = vec!["motion".to_string(), "gaussian_blur".to_string()];
    if blur < motion {
        want.reverse();
    }
    assert_eq!(r["effects"], json!(want));
    let before = effect_ids(&s, b);
    assert!(!before.contains(&"gaussian_blur".to_string()));
    s.execute("timeline.select", json!({"clips": [b.0]})).unwrap();
    let undo = s.history.undo.len();
    let r = s.execute("effects.paste", json!({})).unwrap();
    assert_eq!(r["clips"], 1, "only the video clip takes video effects, not its linked audio");
    let after = effect_ids(&s, b);
    assert_eq!(after.iter().filter(|e| *e == "motion").count(), 1, "Motion replaced, not added: {after:?}");
    assert_eq!(after.iter().filter(|e| *e == "gaussian_blur").count(), 1);
    let it = item(&s, b);
    assert_eq!(it.effects[index_of(&s, b, "motion")].params["scale"].value, filmcraft_project::ParamValue::Float(50.0));
    assert_eq!(s.history.undo.len(), undo + 1, "one undo step");
    s.undo();
    assert_eq!(effect_ids(&s, b), before);
    // with nothing copied there is nothing to paste
    s.state.effect_clipboard = None;
    assert!(s.execute("effects.paste", json!({})).is_err());
}

/// Copy Effect with no `indices` copies the effect selected in Effect Controls.
#[test]
fn copy_effect_takes_the_selected_effect() {
    let mut s = demo();
    let (a, _) = v1_pair(&s);
    assert!(s.execute("effects.copy", json!({})).is_err(), "nothing selected");
    s.execute("effects.apply", json!({"clips": [a.0], "effect": "tint"})).unwrap();
    s.execute("effects.select", json!({"clip": a.0, "effect": "tint"})).unwrap();
    let r = s.execute("effects.copy", json!({})).unwrap();
    assert_eq!(r["effects"], json!(["tint"]));
    let (_, src, indices) = s.state.effect_clipboard.clone().unwrap();
    assert_eq!(src.id, a);
    assert_eq!(indices, vec![index_of(&s, a, "tint")]);
}

/// Copy Keyframes keeps their spacing in timeline time; Paste Keyframes puts the earliest at the
/// playhead on the selected clip's same effect, with its values and interpolation, as one undo.
#[test]
fn copied_keyframes_paste_at_the_playhead_with_their_spacing() {
    let mut s = demo();
    let (a, b) = v1_pair(&s);
    let a_start = item(&s, a).start;
    for (sec, value) in [(0.5, 60.0), (1.0, 80.0)] {
        s.execute("playhead.set", json!({"time": (a_start + Tick::from_seconds_f64(sec)).0})).unwrap();
        s.execute("effects.setParam", json!({"clip": a.0, "effect": "motion", "param": "scale", "value": value, "keyframe": true})).unwrap();
    }
    let keys = scale_keys(&s, a);
    assert_eq!(keys.len(), 2);
    let motion = index_of(&s, a, "motion");
    let refs: Vec<Value> = keys.iter().map(|k| json!({"clip": a.0, "effect": motion, "param": "scale", "time": k.time.0})).collect();
    let r = s.execute("effects.copyKeyframes", json!({"keyframes": refs})).unwrap();
    assert_eq!(r["keyframes"], 2);
    // paste on B a quarter second in
    let b_it = item(&s, b);
    s.execute("timeline.select", json!({"clips": [b.0]})).unwrap();
    s.execute("playhead.set", json!({"time": (b_it.start + Tick::from_seconds_f64(0.25)).0})).unwrap();
    // (on a frame)
    let at = s.playhead();
    assert!(at > b_it.start && at < b_it.end());
    let undo = s.history.undo.len();
    let r = s.execute("effects.pasteKeyframes", json!({})).unwrap();
    assert_eq!(r["keyframes"], 2);
    assert_eq!(s.history.undo.len(), undo + 1, "one undo step");
    let pasted = scale_keys(&s, b);
    assert_eq!(pasted.len(), 2);
    let first = b_it.moving_source_time_at(at);
    assert_eq!(pasted[0].time, first, "the earliest key lands at the playhead");
    assert_eq!(pasted[1].time - pasted[0].time, keys[1].time - keys[0].time, "spacing kept");
    assert_eq!(pasted[0].value, keys[0].value);
    assert_eq!(pasted[1].value, keys[1].value);
    assert_eq!(pasted[1].interp, keys[1].interp);
    s.undo();
    assert!(scale_keys(&s, b).is_empty());
    // a reference to no keyframe copies nothing
    assert!(s.execute("effects.copyKeyframes", json!({"keyframes": [{"clip": a.0, "effect": motion, "param": "scale", "time": 1}]})).is_err());
}

/// Delete Keyframes removes the listed keyframes in one undo step and skips stale references.
#[test]
fn delete_keyframes_is_one_undo_step() {
    let mut s = demo();
    let (a, _) = v1_pair(&s);
    let a_start = item(&s, a).start;
    for sec in [0.5, 1.0, 1.5] {
        s.execute("playhead.set", json!({"time": (a_start + Tick::from_seconds_f64(sec)).0})).unwrap();
        s.execute("effects.addKeyframe", json!({"clip": a.0, "effect": "motion", "param": "scale"})).unwrap();
    }
    let keys = scale_keys(&s, a);
    let motion = index_of(&s, a, "motion");
    let undo = s.history.undo.len();
    let r = s
        .execute(
            "effects.deleteKeyframes",
            json!({"keyframes": [
                {"clip": a.0, "effect": motion, "param": "scale", "time": keys[0].time.0},
                {"clip": a.0, "effect": motion, "param": "scale", "time": keys[2].time.0},
                {"clip": a.0, "effect": motion, "param": "scale", "time": 7},
                {"clip": a.0, "effect": motion, "param": "nope", "time": keys[1].time.0},
            ]}),
        )
        .unwrap();
    assert_eq!(r["deleted"], 2);
    assert_eq!(scale_keys(&s, a).iter().map(|k| k.time).collect::<Vec<_>>(), vec![keys[1].time]);
    assert_eq!(s.history.undo.len(), undo + 1);
    s.undo();
    assert_eq!(scale_keys(&s, a).len(), 3);
}

/// Move Effect reorders added effects; the fixed ones neither move nor are moved past, and the
/// selection follows the moved effect.
#[test]
fn move_effect_reorders_added_effects_only() {
    let mut s = demo();
    let (a, _) = v1_pair(&s);
    for e in ["gaussian_blur", "tint", "transform"] {
        s.execute("effects.apply", json!({"clips": [a.0], "effect": e})).unwrap();
    }
    let before = effect_ids(&s, a);
    let (blur, transform) = (index_of(&s, a, "gaussian_blur"), index_of(&s, a, "transform"));
    s.execute("effects.select", json!({"clip": a.0, "effect": "transform"})).unwrap();
    let r = s.execute("effects.reorder", json!({"clip": a.0, "from": transform, "before": blur})).unwrap();
    assert_eq!(r["moved"], true);
    let ids = effect_ids(&s, a);
    assert_eq!(&ids[blur..blur + 3], ["transform", "gaussian_blur", "tint"]);
    let effects = item(&s, a).effects;
    assert_eq!(s.state.selected_effect.as_ref().and_then(|e| e.index(&effects)), Some(blur), "the selection follows it");
    // to the end (no `before`)
    s.execute("effects.reorder", json!({"clip": a.0, "from": blur})).unwrap();
    assert_eq!(effect_ids(&s, a).last().map(String::as_str), Some("transform"));
    // a fixed effect does not move, and nothing goes before one
    let motion = index_of(&s, a, "motion");
    assert_eq!(s.execute("effects.reorder", json!({"clip": a.0, "from": motion, "before": blur})).unwrap()["moved"], false);
    assert_eq!(s.execute("effects.reorder", json!({"clip": a.0, "from": blur, "before": motion})).unwrap()["moved"], false);
    s.undo();
    s.undo();
    assert_eq!(effect_ids(&s, a), before, "each move is one undo step");
}

/// Remove Effects removes several added effects in one undo step; Motion and the other fixed
/// effects stay.
#[test]
fn remove_effects_keeps_the_fixed_ones() {
    let mut s = demo();
    let (a, _) = v1_pair(&s);
    for e in ["gaussian_blur", "tint"] {
        s.execute("effects.apply", json!({"clips": [a.0], "effect": e})).unwrap();
    }
    let before = effect_ids(&s, a);
    let (blur, tint, motion) = (index_of(&s, a, "gaussian_blur"), index_of(&s, a, "tint"), index_of(&s, a, "motion"));
    let undo = s.history.undo.len();
    let r = s.execute("effects.removeMany", json!({"clip": a.0, "indices": [blur, motion, tint, tint]})).unwrap();
    assert_eq!(r["removed"], 2);
    let ids = effect_ids(&s, a);
    assert!(ids.contains(&"motion".to_string()) && !ids.contains(&"tint".to_string()) && !ids.contains(&"gaussian_blur".to_string()));
    assert_eq!(s.history.undo.len(), undo + 1);
    s.undo();
    assert_eq!(effect_ids(&s, a), before);
}

/// Hostile parameters to the new commands are errors or no-ops, never panics.
#[test]
fn effect_clipboard_commands_survive_hostile_parameters() {
    let mut s = demo();
    let (a, b) = v1_pair(&s);
    s.execute("effects.apply", json!({"clips": [a.0], "effect": "tint"})).unwrap();
    let tint = index_of(&s, a, "tint");
    s.execute("effects.copy", json!({"clip": a.0, "indices": [tint]})).unwrap();
    s.execute("effects.addKeyframe", json!({"clip": a.0, "effect": "motion", "param": "scale"})).unwrap();
    let key = scale_keys(&s, a)[0].time;
    let motion = index_of(&s, a, "motion");
    s.execute("effects.copyKeyframes", json!({"keyframes": [{"clip": a.0, "effect": motion, "param": "scale", "time": key.0}]})).unwrap();
    s.execute("timeline.select", json!({"clips": [b.0]})).unwrap();
    let max = u64::MAX;
    for (cmd, p) in [
        ("effects.copy", json!({"clip": max})),
        ("effects.copy", json!({"clip": a.0, "indices": [max, -1, "x", null]})),
        ("effects.copy", json!({"clip": a.0, "indices": "all"})),
        ("effects.paste", json!({"clips": [max, -5, "x"]})),
        ("effects.paste", json!({"clips": "all", "scaleTimes": "yes"})),
        ("effects.copyKeyframes", json!({"keyframes": "all"})),
        ("effects.copyKeyframes", json!({"keyframes": [{"clip": a.0, "effect": max, "param": "scale", "time": i64::MIN}]})),
        ("effects.copyKeyframes", json!({"keyframes": [{"clip": a.0, "effect": motion, "param": "scale", "mask": max, "time": key.0}]})),
        ("effects.pasteKeyframes", json!({"time": i64::MAX})),
        ("effects.pasteKeyframes", json!({"time": i64::MIN})),
        ("effects.pasteKeyframes", json!({"clips": [max], "time": "now"})),
        ("effects.deleteKeyframes", json!({"keyframes": [{"clip": a.0, "effect": motion, "param": "scale", "mask": max, "time": 0}]})),
        ("effects.deleteKeyframes", json!({"keyframes": [{"clip": max, "effect": max, "param": "", "time": i64::MAX}]})),
        ("effects.reorder", json!({})),
        ("effects.reorder", json!({"clip": a.0, "from": max, "before": max})),
        ("effects.reorder", json!({"clip": a.0, "from": tint, "before": max})),
        ("effects.reorder", json!({"clip": max, "from": 0})),
        ("effects.removeMany", json!({"clip": a.0, "indices": [max, max, -1]})),
        ("effects.removeMany", json!({"clip": "x", "indices": "all"})),
    ] {
        let _ = s.execute(cmd, p);
    }
    // the speed of the target clip is hostile too: zero, NaN or huge speeds paste at the playhead
    for speed in [0.0, f64::NAN, f64::INFINITY, 1e300] {
        s.edit_sequence("test speed", |q, _, _| {
            if let Some((_, it)) = q.find_item_mut(b) {
                it.speed = speed;
            }
            Ok(())
        })
        .unwrap();
        let _ = s.execute("effects.pasteKeyframes", json!({}));
    }
}

/// Paste in the Project panel (`edit.duplicate` with `keepNames`) copies the items with their
/// names, in the bin they are in; Duplicate adds " Copy".
#[test]
fn project_paste_keeps_names_and_bins() {
    let mut s = demo();
    let item = s.project.items.values().find(|i| i.as_media().is_some()).unwrap().id;
    let name = s.project.item(item).unwrap().name.clone();
    s.execute("file.newBin", json!({"name": "Rescued"})).unwrap();
    let bin = s.project.root.children.iter().find_map(|c| match c {
        filmcraft_project::BinEntry::Bin(b) if b.name == "Rescued" => Some(b.id),
        _ => None,
    });
    let bin = bin.unwrap();
    s.execute("project.moveToBin", json!({"items": [item.0], "bin": bin.0})).unwrap();
    s.execute("project.select", json!({"items": [item.0]})).unwrap();
    let r = s.execute("edit.duplicate", json!({"keepNames": true})).unwrap();
    let copy = filmcraft_project::ItemId(r["items"][0].as_u64().unwrap());
    assert_ne!(copy, item);
    assert_eq!(s.project.item(copy).unwrap().name, name, "Paste keeps the name");
    assert_eq!(s.project.root.parent_of(copy), Some(bin), "in the original's bin");
    assert_eq!(s.history.undo.last().unwrap().0, "Paste");
    s.execute("project.select", json!({"items": [item.0]})).unwrap();
    let r = s.execute("edit.duplicate", json!({})).unwrap();
    let dup = filmcraft_project::ItemId(r["items"][0].as_u64().unwrap());
    assert_eq!(s.project.item(dup).unwrap().name, format!("{name} Copy"));
    assert_eq!(s.history.undo.last().unwrap().0, "Duplicate");
}
