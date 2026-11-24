//! Atomic edits of keys across effect/mask parameters: movement, where the common timeline delta
//! keeps relative timing intact, including at the clip boundaries, and interpolation. Selection
//! itself is a UI concern.
//!
//! Also Ease In / Ease Out / Easy Ease (`keyframes.easeIn` / `easeOut` / `easyEase`, 1 / 2 in
//! Effect Controls and Shift+F9 / Cmd+Shift+F9 / F9 as in After Effects): ease one side (or both)
//! of the given keyframes, across parameters and clips, as one undo step.
use std::collections::{BTreeMap, HashSet};

use filmcraft_project::{ClipId, Interpolation, Keyframe, Param, Sequence, TrackItem};
use filmcraft_time::Tick;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Result, Session,
    commands::{CommandSpec, bad, has_seq},
};

const COMMAND: &str = "effects.moveKeyframes";
const MAX_KEYS: usize = 4096;

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
struct Key {
    clip: u64,
    effect: usize,
    param: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mask: Option<usize>,
    time: Tick,
}

type Lane = (u64, usize, Option<usize>, String);

fn param_mut<'a>(sequence: &'a mut Sequence, lane: &Lane, command: &str) -> Result<&'a mut Param> {
    let (_, it) = sequence.find_item_mut(ClipId(lane.0)).ok_or_else(|| bad(command, "clip does not exist"))?;
    let effect = it.effects.get_mut(lane.1).ok_or_else(|| bad(command, "effect does not exist"))?;
    match lane.2 {
        Some(mask) => effect.masks.get_mut(mask).and_then(|m| m.param_mut(&lane.3)),
        None => effect.params.get_mut(&lane.3),
    }
    .ok_or_else(|| bad(command, "parameter does not exist"))
}

fn direction(it: &TrackItem) -> f64 {
    it.speed.abs() * if it.reverse { -1.0 } else { 1.0 }
}

pub(crate) fn move_many(s: &mut Session, p: &Value) -> Result<Value> {
    let raw = p.get("keyframes").and_then(Value::as_array).ok_or_else(|| bad(COMMAND, "need keyframes"))?;
    if raw.is_empty() || raw.len() > MAX_KEYS {
        return Err(bad(COMMAND, "keyframe count must be between 1 and 4096"));
    }
    let requested = p.get("delta").and_then(Value::as_i64).ok_or_else(|| bad(COMMAND, "need an integer timeline delta"))?;
    let mut keys: Vec<Key> = serde_json::from_value(Value::Array(raw.clone())).map_err(|_| bad(COMMAND, "invalid keyframe reference"))?;
    let mut unique = HashSet::new();
    let mut saved = Vec::with_capacity(keys.len());
    let q = s.active_sequence().ok_or(crate::EngineError::NoSequence)?;
    let frame = q.settings.frame_rate.frame_duration();
    let (mut low, mut high) = (i64::MIN, i64::MAX);
    for key in &keys {
        if key.param.len() > 256 || !unique.insert(key.clone()) {
            return Err(bad(COMMAND, "duplicate or invalid keyframe reference"));
        }
        let (_, it) = q.find_item(ClipId(key.clip)).ok_or_else(|| bad(COMMAND, "clip does not exist"))?;
        let effect = it.effects.get(key.effect).ok_or_else(|| bad(COMMAND, "effect does not exist"))?;
        let param = match key.mask {
            Some(mask) => effect.masks.get(mask).and_then(|m| m.param(&key.param)),
            None => effect.params.get(&key.param),
        }
        .ok_or_else(|| bad(COMMAND, "parameter does not exist"))?;
        let k = param.keyframes.iter().find(|k| k.time == key.time).ok_or_else(|| bad(COMMAND, "keyframe does not exist"))?;
        let speed = direction(it);
        if !speed.is_finite() || speed == 0.0 || it.duration < frame {
            return Err(bad(COMMAND, "clip has no movable keyframe range"));
        }
        // A key outside the visible range (e.g. on the clip's out point, or left there by a trim)
        // may move anywhere between where it is and the visible range, never further out.
        let a = it.moving_source_time_at(it.start);
        let b = it.moving_source_time_at(it.end() - frame);
        let da = (a.min(b).min(key.time) - key.time).0 as f64 / speed;
        let db = (a.max(b).max(key.time) - key.time).0 as f64 / speed;
        low = low.max(da.min(db).ceil() as i64);
        high = high.min(da.max(db).floor() as i64);
        saved.push((k.clone(), speed));
    }
    if low > high {
        return Err(bad(COMMAND, "keyframes have no common movement range"));
    }
    let delta = requested.clamp(low, high);
    if delta == 0 {
        return Ok(json!({"delta":0,"keyframes":keys}));
    }
    let mut lanes: BTreeMap<Lane, Vec<(Tick, Keyframe)>> = BTreeMap::new();
    for (key, (mut k, speed)) in keys.iter_mut().zip(saved) {
        let from = key.time;
        k.time += Tick((delta as f64 * speed).round() as i64);
        key.time = k.time;
        lanes.entry((key.clip, key.effect, key.mask, key.param.clone())).or_default().push((from, k));
    }
    s.edit_sequence("Move Keyframes", |sequence, _, _| {
        for (lane, moved) in lanes {
            let param = param_mut(sequence, &lane, COMMAND)?;
            let from: HashSet<_> = moved.iter().map(|(t, _)| *t).collect();
            let to: HashSet<_> = moved.iter().map(|(_, k)| k.time).collect();
            // Remove all originals before inserting any destination: selected keys can move into
            // each other's old positions without overwriting a key still waiting to be moved.
            param.keyframes.retain(|k| !from.contains(&k.time) && !to.contains(&k.time));
            param.keyframes.extend(moved.into_iter().map(|(_, k)| k));
            param.keyframes.sort_by_key(|k| k.time);
        }
        Ok(())
    })?;
    Ok(json!({"delta":delta,"keyframes":keys}))
}

// ------------------------------------------------------------------ Ease In / Ease Out / Easy Ease

pub(crate) const EASE_IN: &str = "keyframes.easeIn";
pub(crate) const EASE_OUT: &str = "keyframes.easeOut";
pub(crate) const EASY_EASE: &str = "keyframes.easyEase";
/// The influence an eased side gets, with a flat (speed 0) handle: After Effects' Easy Ease 33.33 %.
pub const EASE_INFLUENCE: f64 = 1.0 / 3.0;
const EASE_PARAMS: &str = r#"{"keyframes":[{"clip":id,"effect":index,"param":str,"mask":n?,"time":mediaTicks}]?}"#;

/// Which sides of a keyframe its interpolation eases: (incoming, outgoing). Hold and Linear ease
/// neither; the Bezier kinds ease both.
fn eased_sides(i: Interpolation) -> (bool, bool) {
    match i {
        Interpolation::Linear | Interpolation::Hold => (false, false),
        Interpolation::EaseIn => (true, false),
        Interpolation::EaseOut => (false, true),
        Interpolation::Bezier | Interpolation::AutoBezier | Interpolation::ContinuousBezier => (true, true),
    }
}

/// The interpolation that eases exactly these sides.
fn easing(incoming: bool, outgoing: bool) -> Interpolation {
    match (incoming, outgoing) {
        (false, false) => Interpolation::Linear,
        (true, false) => Interpolation::EaseIn,
        (false, true) => Interpolation::EaseOut,
        (true, true) => Interpolation::Bezier,
    }
}

/// `k` with its incoming (`ease_in`) and/or outgoing (`ease_out`) side eased; the other side keeps
/// its ease (Ease In on an Ease Out keyframe makes it Bezier, eased both ways). A Hold keyframe
/// stops holding: FilmCraft's interpolation is one per keyframe, and an ease is not a hold.
pub fn eased(k: &Keyframe, ease_in: bool, ease_out: bool) -> Keyframe {
    let (i, o) = eased_sides(k.interp);
    let mut out = k.clone();
    out.interp = easing(i || ease_in, o || ease_out);
    if ease_in {
        out.in_influence = EASE_INFLUENCE;
    }
    if ease_out {
        out.out_influence = EASE_INFLUENCE;
    }
    out
}

fn ease_many(s: &mut Session, p: &Value, command: &str, label: &str, ease_in: bool, ease_out: bool) -> Result<Value> {
    let raw = match p.get("keyframes") {
        Some(Value::Array(a)) => a,
        None | Some(Value::Null) => return Err(bad(command, "no keyframes are selected")),
        Some(_) => return Err(bad(command, "`keyframes` must be a list")),
    };
    if raw.is_empty() {
        return Err(bad(command, "no keyframes are selected"));
    }
    if raw.len() > MAX_KEYS {
        return Err(bad(command, "keyframe count must be between 1 and 4096"));
    }
    let keys: Vec<Key> = serde_json::from_value(Value::Array(raw.clone())).map_err(|_| bad(command, "invalid keyframe reference"))?;
    // check every reference before changing anything: no partial edits
    let q = s.active_sequence().ok_or(crate::EngineError::NoSequence)?;
    let mut unique = HashSet::new();
    let mut changes = 0usize;
    for key in &keys {
        if key.param.len() > 256 || !unique.insert(key.clone()) {
            return Err(bad(command, "duplicate or invalid keyframe reference"));
        }
        let (_, it) = q.find_item(ClipId(key.clip)).ok_or_else(|| bad(command, "clip does not exist"))?;
        let effect = it.effects.get(key.effect).ok_or_else(|| bad(command, "effect does not exist"))?;
        let param = match key.mask {
            Some(mask) => effect.masks.get(mask).and_then(|m| m.param(&key.param)),
            None => effect.params.get(&key.param),
        }
        .ok_or_else(|| bad(command, "parameter does not exist"))?;
        let k = param.keyframes.iter().find(|k| k.time == key.time).ok_or_else(|| bad(command, "keyframe does not exist"))?;
        if eased(k, ease_in, ease_out) != *k {
            changes += 1;
        }
    }
    if changes == 0 {
        return Ok(json!({"eased": 0, "keyframes": keys}));
    }
    s.edit_sequence(label, |sequence, _, _| {
        for key in &keys {
            let param = param_mut(sequence, &(key.clip, key.effect, key.mask, key.param.clone()), command)?;
            let k = param.keyframes.iter_mut().find(|k| k.time == key.time).ok_or_else(|| bad(command, "keyframe does not exist"))?;
            *k = eased(k, ease_in, ease_out);
        }
        Ok(())
    })?;
    Ok(json!({"eased": changes, "keyframes": keys}))
}

fn ease_in(s: &mut Session, p: &Value) -> Result<Value> {
    ease_many(s, p, EASE_IN, "Ease In", true, false)
}

fn ease_out(s: &mut Session, p: &Value) -> Result<Value> {
    ease_many(s, p, EASE_OUT, "Ease Out", false, true)
}

fn easy_ease(s: &mut Session, p: &Value) -> Result<Value> {
    ease_many(s, p, EASY_EASE, "Easy Ease", true, true)
}

/// The keyframe easing commands. They take the keyframes to ease; from the UI (keys, menus) they
/// get the keyframes selected in Effect Controls.
pub(crate) fn commands() -> Vec<CommandSpec> {
    fn spec(id: &'static str, label: &'static str, shortcut: &'static str, run: fn(&mut Session, &Value) -> Result<Value>) -> CommandSpec {
        CommandSpec {
            id,
            label,
            menu: &[],
            shortcut: Some(shortcut),
            params: EASE_PARAMS,
            enabled: has_seq,
            run,
            journal: true,
            named: crate::commands::NamedKeys::NONE,
        }
    }
    vec![spec(EASE_IN, "Ease In", "Shift+F9", ease_in), spec(EASE_OUT, "Ease Out", "Cmd+Shift+F9", ease_out), spec(EASY_EASE, "Easy Ease", "F9", easy_ease)]
}

/// `effects.setInterpolation` given a `keyframes` list: every listed key changes in one undo step,
/// so a menu applies to the whole selection (#1916).
pub(crate) fn interpolate_many(s: &mut Session, p: &Value) -> Result<Value> {
    const SET: &str = "effects.setInterpolation";
    let raw = p.get("keyframes").and_then(Value::as_array).ok_or_else(|| bad(SET, "need keyframes"))?;
    if raw.is_empty() || raw.len() > MAX_KEYS {
        return Err(bad(SET, "keyframe count must be between 1 and 4096"));
    }
    let keys: Vec<Key> = serde_json::from_value(Value::Array(raw.clone())).map_err(|_| bad(SET, "invalid keyframe reference"))?;
    let kind = crate::commands::interpolation_p(p, SET)?;
    s.edit_sequence("Keyframe Interpolation", |sequence, _, _| {
        for key in &keys {
            let lane = (key.clip, key.effect, key.mask, key.param.clone());
            let param = param_mut(sequence, &lane, SET)?;
            let k = param.keyframes.iter_mut().find(|k| k.time == key.time).ok_or_else(|| bad(SET, "keyframe does not exist"))?;
            k.interp = kind;
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_project::Interpolation;
    use std::sync::Arc;

    fn fixture() -> (Session, Vec<Value>) {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id;
        let mut keys = Vec::new();
        for (param, seconds) in [("scale", 0.5), ("scale", 1.0), ("rotation", 1.5)] {
            s.execute("playhead.set", json!({"seconds":seconds})).unwrap();
            s.execute("effects.addKeyframe", json!({"clip":clip.0,"effect":"motion","param":param})).unwrap();
            let it = s.active_sequence().unwrap().find_item(clip).unwrap().1;
            let effect = it.effects.iter().position(|e| e.effect == "motion").unwrap();
            keys.push(json!({"clip":clip.0,"effect":effect,"param":param,"time":it.source_time_at(s.playhead()).0}));
        }
        (s, keys)
    }

    fn values(s: &Session, key: &Value) -> Vec<Keyframe> {
        let it = s.active_sequence().unwrap().find_item(ClipId(key["clip"].as_u64().unwrap())).unwrap().1;
        it.effects[key["effect"].as_u64().unwrap() as usize].params[key["param"].as_str().unwrap()].keyframes.clone()
    }

    #[test]
    fn movement_across_lanes_is_atomic_and_one_undo_step() {
        let (mut s, keys) = fixture();
        let project = s.project.clone();
        let before = values(&s, &keys[0]);
        let undo = s.history.undo.len();
        // Scale's first key moves into the second one's old position. Both must survive.
        let delta = before[1].time - before[0].time;
        let result = s.execute(COMMAND, json!({"keyframes":keys,"delta":delta.0})).unwrap();
        let after = values(&s, &keys[0]);
        assert_eq!(after.len(), 2);
        for (old, new) in before.iter().zip(&after) {
            assert_eq!(new.time, old.time + delta);
            assert_eq!(serde_json::to_value(&new.value).unwrap(), serde_json::to_value(&old.value).unwrap());
            assert_eq!(new.interp, old.interp);
            assert_eq!(new.in_influence, old.in_influence);
            assert_eq!(new.out_influence, old.out_influence);
        }
        assert_eq!(result["keyframes"][2]["time"].as_i64().unwrap(), keys[2]["time"].as_i64().unwrap() + delta.0);
        assert_eq!(s.history.undo.len(), undo + 1);
        let moved = serde_json::to_value(&s.project).unwrap();
        s.undo();
        assert_eq!(serde_json::to_value(&s.project).unwrap(), serde_json::to_value(project).unwrap());
        s.redo();
        assert_eq!(serde_json::to_value(&s.project).unwrap(), moved);
    }

    #[test]
    fn bounds_clamp_the_group_without_changing_its_spacing() {
        let (mut s, keys) = fixture();
        let undo = s.history.undo.len();
        let result = s.execute(COMMAND, json!({"keyframes":keys,"delta":i64::MAX})).unwrap();
        let delta = result["delta"].as_i64().unwrap();
        assert!(delta > 0 && delta < i64::MAX);
        for (old, new) in keys.iter().zip(result["keyframes"].as_array().unwrap()) {
            assert_eq!(new["time"].as_i64().unwrap() - old["time"].as_i64().unwrap(), delta);
        }
        assert_eq!(s.history.undo.len(), undo + 1);
        s.execute(COMMAND, json!({"keyframes":result["keyframes"],"delta":i64::MAX})).unwrap();
        assert_eq!(s.history.undo.len(), undo + 1, "a boundary no-op creates no edit");
    }

    #[test]
    fn invalid_references_and_hostile_requests_cannot_make_partial_edits() {
        let (mut s, keys) = fixture();
        let before = s.project.clone();
        let undo = s.history.undo.len();
        let mut invalid = keys[1].clone();
        invalid["param"] = json!("missing");
        for request in [
            json!({"keyframes":[keys[0],invalid],"delta":100}),
            json!({"keyframes":[keys[0],keys[0]],"delta":100}),
            json!({"keyframes":[],"delta":100}),
            json!({"keyframes":vec![keys[0].clone();MAX_KEYS+1],"delta":100}),
            json!({"keyframes":[{"clip":keys[0]["clip"],"effect":u64::MAX,"param":"scale","time":0}],"delta":i64::MIN}),
            json!({"keyframes":keys,"delta":"fast"}),
        ] {
            assert!(s.execute(COMMAND, request).is_err());
            assert!(Arc::ptr_eq(&before, &s.project));
            assert_eq!(s.history.undo.len(), undo);
        }
    }

    #[test]
    fn interpolation_of_listed_keys_across_lanes_is_one_undo_step() {
        const SET: &str = "effects.setInterpolation";
        let (mut s, keys) = fixture();
        let project = s.project.clone();
        let undo = s.history.undo.len();
        s.execute(SET, json!({"keyframes":[keys[0],keys[2]],"interpolation":"hold"})).unwrap();
        let interps = |s: &Session, key: &Value| values(s, key).iter().map(|k| k.interp).collect::<Vec<_>>();
        assert_eq!(interps(&s, &keys[0]), [Interpolation::Hold, Interpolation::Linear], "the unlisted Scale key stays linear");
        assert_eq!(interps(&s, &keys[2]), [Interpolation::Hold]);
        assert_eq!(s.history.undo.len(), undo + 1);
        s.undo();
        assert_eq!(serde_json::to_value(&s.project).unwrap(), serde_json::to_value(&project).unwrap());

        let before = s.project.clone();
        let mut invalid = keys[1].clone();
        invalid["time"] = json!(invalid["time"].as_i64().unwrap() + 1);
        for request in [
            json!({"keyframes":[keys[0],invalid],"interpolation":"hold"}),
            json!({"keyframes":[],"interpolation":"hold"}),
            json!({"keyframes":vec![keys[0].clone();MAX_KEYS+1],"interpolation":"hold"}),
            json!({"keyframes":[{"clip":keys[0]["clip"],"effect":u64::MAX,"param":"scale","time":0}],"interpolation":"hold"}),
            json!({"keyframes":[{"clip":keys[0]["clip"],"effect":0,"param":"scale","mask":3,"time":0}],"interpolation":"hold"}),
            json!({"keyframes":"all","interpolation":"hold"}),
            // an unknown mode is refused, not applied as linear
            json!({"keyframes":[keys[0]],"interpolation":"easyEase"}),
            json!({"keyframes":[keys[0]],"interpolation":3}),
        ] {
            assert!(s.execute(SET, request).is_err());
            assert!(Arc::ptr_eq(&before, &s.project));
        }
    }

    #[test]
    fn one_key_interpolation_refuses_unknown_modes_and_takes_shown_names() {
        const SET: &str = "effects.setInterpolation";
        let (mut s, keys) = fixture();
        let key = |k: &Value| json!({"clip": k["clip"], "effect": k["effect"], "param": k["param"], "mediaTime": k["time"]});
        let mut p = key(&keys[0]);
        p["interpolation"] = json!("easyEase");
        let before = s.project.clone();
        let e = s.execute(SET, p.clone()).unwrap_err().to_string();
        assert!(e.contains("easyEase") && e.contains("keyframes.easyEase"), "{e}");
        assert!(Arc::ptr_eq(&before, &s.project), "nothing changed");
        // the menu's label works as well as the id
        p["interpolation"] = json!("Ease In");
        s.execute(SET, p).unwrap();
        assert_eq!(values(&s, &keys[0])[0].interp, Interpolation::EaseIn);
    }

    #[test]
    fn keys_past_the_visible_range_move_back_into_it() {
        let (mut s, mut keys) = fixture();
        let clip = ClipId(keys[0]["clip"].as_u64().unwrap());
        // trim the clip so scale's 1 s key sits on its out point, past the last visible frame
        let out = Tick(keys[1]["time"].as_i64().unwrap());
        s.edit_sequence("test trim", |q, _, _| {
            let it = q.find_item_mut(clip).unwrap().1;
            it.duration = out - it.source_in;
            Ok(())
        })
        .unwrap();
        let key = keys.remove(1);
        let right = s.execute(COMMAND, json!({"keyframes":[key.clone()],"delta":i64::MAX})).unwrap();
        assert_eq!(right["delta"], 0, "it cannot move further out");
        let left = Tick::from_seconds_f64(0.25).0;
        let result = s.execute(COMMAND, json!({"keyframes":[key.clone()],"delta":-left})).unwrap();
        assert_eq!(result["keyframes"][0]["time"].as_i64().unwrap(), out.0 - left);
    }

    #[test]
    fn media_times_follow_clip_speed_and_reverse() {
        for reverse in [false, true] {
            let (mut s, keys) = fixture();
            let clip = ClipId(keys[0]["clip"].as_u64().unwrap());
            s.edit_sequence("test speed", |q, _, _| {
                let it = q.find_item_mut(clip).unwrap().1;
                it.speed = 2.0;
                it.reverse = reverse;
                Ok(())
            })
            .unwrap();
            let delta = Tick::from_seconds_f64(0.1);
            let result = s.execute(COMMAND, json!({"keyframes":keys,"delta":delta.0})).unwrap();
            for (old, new) in keys.iter().zip(result["keyframes"].as_array().unwrap()) {
                let diff = new["time"].as_i64().unwrap() - old["time"].as_i64().unwrap();
                assert_eq!(diff, delta.0 * 2 * if reverse { -1 } else { 1 });
            }
        }
    }

    fn keyframe(s: &Session, key: &Value) -> Keyframe {
        values(s, key).into_iter().find(|k| k.time.0 == key["time"].as_i64().unwrap()).unwrap()
    }

    /// Ease In / Ease Out / Easy Ease ease the given keyframes across parameters as one undo
    /// step: the eased side gets After Effects' 33.33 % influence (flat handle, speed 0) and the
    /// other side keeps its ease, so Ease In then Ease Out is Easy Ease.
    #[test]
    fn easing_selected_keyframes_changes_their_interpolation_in_one_undo_step() {
        let (mut s, keys) = fixture();
        let project = s.project.clone();
        let undo = s.history.undo.len();
        let r = s.execute(EASE_IN, json!({"keyframes":keys})).unwrap();
        assert_eq!(r["eased"], 3);
        assert_eq!(s.history.undo.len(), undo + 1, "one undo step for every parameter");
        for key in &keys {
            let k = keyframe(&s, key);
            assert_eq!(k.interp, Interpolation::EaseIn);
            assert!((k.in_influence - EASE_INFLUENCE).abs() < 1e-12);
        }
        s.execute(EASE_OUT, json!({"keyframes":[keys[0]]})).unwrap();
        assert_eq!(keyframe(&s, &keys[0]).interp, Interpolation::Bezier, "eased in and out");
        assert!((keyframe(&s, &keys[0]).out_influence - EASE_INFLUENCE).abs() < 1e-12);
        assert_eq!(keyframe(&s, &keys[1]).interp, Interpolation::EaseIn, "only the given keyframes change");
        s.undo();
        s.undo();
        assert_eq!(serde_json::to_value(&s.project).unwrap(), serde_json::to_value(&project).unwrap());

        // Easy Ease: both sides; the curve leaves the first scale keyframe with speed 0
        s.execute(EASY_EASE, json!({"keyframes":keys})).unwrap();
        for key in &keys {
            assert_eq!(keyframe(&s, key).interp, Interpolation::Bezier);
        }
        let it = s.active_sequence().unwrap().find_item(ClipId(keys[0]["clip"].as_u64().unwrap())).unwrap().1;
        let scale = &it.effects[keys[0]["effect"].as_u64().unwrap() as usize].params["scale"];
        let (a, b) = (&scale.keyframes[0], &scale.keyframes[1]);
        if let (Some(va), Some(vb)) = (a.value.as_f64(), b.value.as_f64())
            && (vb - va).abs() > 1e-9
        {
            let step = Tick((b.time - a.time).0 / 100);
            let near = scale.value_at(a.time + step).as_f64().unwrap();
            assert!(((near - va) / (vb - va)).abs() < 0.01, "flat start: {near} after {va}");
        }
        // already eased: no change, no undo step
        let n = s.history.undo.len();
        assert_eq!(s.execute(EASY_EASE, json!({"keyframes":keys})).unwrap()["eased"], 0);
        assert_eq!(s.history.undo.len(), n);
    }

    /// No keyframes, a missing or repeated one, or a hostile list: an error and no partial edit.
    #[test]
    fn easing_refuses_bad_keyframe_lists_without_partial_edits() {
        let (mut s, keys) = fixture();
        let before = s.project.clone();
        let undo = s.history.undo.len();
        let mut missing = keys[1].clone();
        missing["time"] = json!(-1);
        for request in [
            json!({}),
            json!({"keyframes":null}),
            json!({"keyframes":[]}),
            json!({"keyframes":"all"}),
            json!({"keyframes":[keys[0], missing]}),
            json!({"keyframes":[keys[0], keys[0]]}),
            json!({"keyframes":vec![keys[0].clone();MAX_KEYS+1]}),
            json!({"keyframes":[{"clip":u64::MAX,"effect":u64::MAX,"param":"scale","time":i64::MIN}]}),
        ] {
            for id in [EASE_IN, EASE_OUT, EASY_EASE] {
                assert!(s.execute(id, request.clone()).is_err(), "{id} {request}");
                assert!(Arc::ptr_eq(&before, &s.project));
                assert_eq!(s.history.undo.len(), undo);
            }
        }
    }
}
