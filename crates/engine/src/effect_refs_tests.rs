//! Agents that come from another editor's project files name effects and parameters the way
//! Effect Controls shows them (`Transform`, `Scale Height`). The effect commands take those names
//! as well as the ids, and a miss says what the clip has instead of only "no such effect".

use serde_json::json;

use crate::Session;

fn clip_with_transform() -> (Session, u64) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id.0;
    s.execute("effects.apply", json!({"clips": [clip], "effect": "transform"})).unwrap();
    (s, clip)
}

#[test]
fn effect_and_param_are_found_by_their_shown_names() {
    let (mut s, clip) = clip_with_transform();
    let r = s.execute("effects.setParam", json!({"clip": clip, "effect": "Transform", "param": "Scale Height", "value": 113.49})).unwrap();
    // the reply names the parameter by its id, the form effects.inspect and the keyframe commands use
    assert_eq!(r["param"], "scale_height", "{r}");
    let q = s.active_sequence().unwrap();
    let it = q.find_item(filmcraft_project::ClipId(clip)).unwrap().1;
    assert_eq!(it.effect("transform").unwrap().params["scale_height"].value, filmcraft_project::ParamValue::Float(113.49));
    // the keyframe commands take the same names
    let added = s.execute("effects.addKeyframe", json!({"clip": clip, "effect": "transform", "param": "Scale Height", "time": it.start.0})).unwrap();
    assert_eq!(added["added"], true, "{added}");
    s.execute("effects.toggleAnimation", json!({"clip": clip, "effect": "Transform", "param": "Rotation"})).unwrap();
    s.execute("effects.resetParam", json!({"clip": clip, "effect": "TRANSFORM", "param": "rotation"})).unwrap();
}

#[test]
fn a_missing_effect_or_param_lists_what_the_clip_has() {
    let (mut s, clip) = clip_with_transform();
    let before = s.project.clone();
    let e = s.execute("effects.setParam", json!({"clip": clip, "effect": "gaussian_blur", "param": "blurriness", "value": 5})).unwrap_err().to_string();
    assert!(e.contains("transform (Transform)") && e.contains("opacity") && e.contains("effects.apply"), "{e}");
    let e = s.execute("effects.setParam", json!({"clip": clip, "effect": "transform", "param": "scale", "value": 110})).unwrap_err().to_string();
    assert!(e.contains("scale_height (Scale Height)") && e.contains("position"), "{e}");
    let e = s.execute("effects.setKeyframe", json!({"clip": clip, "effect": 99, "param": "scale", "mediaTime": 0})).unwrap_err().to_string();
    assert!(e.contains("no effect 99"), "{e}");
    assert!(std::sync::Arc::ptr_eq(&before, &s.project), "a refused call edits nothing");
}
