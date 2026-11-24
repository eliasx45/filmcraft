//! Interpret Footage ▸ Assume this frame rate (`clip.interpretFootage {frameRate}`): an overlay
//! rendered at one rate plays at another (24 → 24.096 fps), its clips keep their frames, and the
//! change is one undo step.

use filmcraft_project::{ClipId, ItemId};
use filmcraft_time::{FrameRate, TICKS_PER_SECOND, Tick};
use serde_json::json;

use crate::Session;
use crate::media_test_util::{make_movie, session_with, tmp_dir};

fn clip(s: &Session) -> (ClipId, Tick, Tick, Tick) {
    let q = s.active_sequence().unwrap();
    let it = &q.video_tracks[0].items[0];
    (it.id, it.start, it.duration, it.source_in)
}

fn media_duration(s: &Session, item: ItemId) -> Tick {
    s.project.item(item).unwrap().duration()
}

/// A 48-frame, 24 fps movie on V1/A1 of a 24 fps sequence.
fn overlay() -> (Session, ItemId) {
    let dir = tmp_dir("interpret-rate");
    let path = dir.join("overlay.mov");
    make_movie(&path, filmcraft_media::DemoScene::Aurora, 64, 36, 48);
    let (s, items, _) = session_with(&[&path]);
    (s, items[0])
}

#[test]
fn a_faster_assumed_rate_shortens_the_footage_and_its_clips_and_undoes() {
    let (mut s, item) = overlay();
    let (id, start, dur, _) = clip(&s);
    let file = media_duration(&s, item);
    assert_eq!(dur, file);
    let r = s.execute("clip.interpretFootage", json!({"items": [item.0], "frameRate": 24.096})).unwrap();
    assert!((r["frameRate"].as_f64().unwrap() - 24.096).abs() < 1e-9, "{r}");
    assert!((r["fileFrameRate"].as_f64().unwrap() - 24.0).abs() < 1e-9, "{r}");
    // 48 frames at 24.096 fps: shorter than 2 s, still 48 frames
    let conformed = media_duration(&s, item);
    assert!(conformed < file, "{conformed:?} < {file:?}");
    assert_eq!(FrameRate::from_f64(24.096).frame_at(conformed - Tick(1)), 47);
    // the clip on the timeline keeps its start and shows the same frames in less time; its sound
    // (linked, same media) follows
    let (id2, start2, dur2, _) = clip(&s);
    assert_eq!((id2, start2), (id, start));
    assert!(dur2 <= dur && dur2 >= dur - s.sequence_rate().frame_duration(), "{dur2:?} vs {dur:?}");
    let a = &s.active_sequence().unwrap().audio_tracks[0].items[0];
    assert_eq!(a.duration, dur2, "the linked sound keeps in step");
    // the pool plays the file at the assumed rate
    let src = s.media.source_for(&s.project, item, &*s.services).unwrap();
    assert_eq!(src.info().frame_rate(), FrameRate::from_f64(24.096));
    assert_eq!(src.info().duration, conformed);
    s.render_program(0.25).unwrap();
    // undo: back to the file's rate, the clip as it was
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!((media_duration(&s, item), clip(&s).2), (file, dur));
    assert_eq!(s.media.source_for(&s.project, item, &*s.services).unwrap().info().frame_rate(), FrameRate::FPS_24);
}

#[test]
fn a_slower_rate_keeps_the_in_point_frame_and_stops_at_the_next_clip() {
    let (mut s, item) = overlay();
    // a second copy right after the first: the first can't grow into it
    let (_, _, dur, _) = clip(&s);
    s.execute("timeline.razor", json!({"time": TICKS_PER_SECOND / 2, "track": "V1"})).unwrap();
    let q = s.active_sequence().unwrap();
    let (first, second) = (q.video_tracks[0].items[0].clone(), q.video_tracks[0].items[1].clone());
    assert_eq!(first.end(), second.start);
    s.execute("clip.interpretFootage", json!({"items": [item.0], "frameRate": [12, 1]})).unwrap();
    let q = s.active_sequence().unwrap();
    let (a, b) = (&q.video_tracks[0].items[0], &q.video_tracks[0].items[1]);
    assert_eq!(a.end(), b.start, "the first clip stops at the second, which is not moved");
    assert_eq!(b.start, second.start);
    // the second clip's first frame is still frame 12: at 12 fps it is 1 s into the media
    assert_eq!(b.source_in, Tick(TICKS_PER_SECOND));
    assert!(b.duration > second.duration && b.duration <= dur * 2, "the last clip shows its frames for longer");
    // back to the file's rate: the in-point is frame 12 at 24 fps again
    s.execute("clip.interpretFootage", json!({"items": [item.0], "frameRate": "file"})).unwrap();
    assert_eq!(s.active_sequence().unwrap().video_tracks[0].items[1].source_in, Tick(TICKS_PER_SECOND / 2));
}

#[test]
fn rates_that_cannot_apply_are_refused_and_change_nothing() {
    let (mut s, item) = overlay();
    let rev = s.revision;
    for bad in [json!(0), json!(-24), json!(1e9), json!(f64::MAX), json!([24, 0]), json!([0, 1]), json!("fast"), json!({"fps": 24}), json!([24])] {
        assert!(s.execute("clip.interpretFootage", json!({"items": [item.0], "frameRate": bad})).is_err(), "{bad}");
    }
    // within 1/100x of the file's rate
    assert!(s.execute("clip.interpretFootage", json!({"items": [item.0], "frameRate": 0.2})).is_err());
    assert_eq!(s.revision, rev);
    assert_eq!(s.project.item(item).unwrap().as_media().unwrap().interpret.frame_rate, None);
}
