//! Renaming a track in its Timeline header (#654): the header menu's Rename… or a double-click on
//! the name edits it in place; Enter applies it as one undo step, Escape keeps the old name. Short
//! video headers show the name after their buttons, so a timeline of many thin tracks stays
//! readable.

use std::sync::mpsc::{Sender, channel};

use egui_kittest::Harness;
use filmcraft_engine::Session;
use filmcraft_ui_egui::FilmcraftApp;
use filmcraft_ui_egui::control::ControlRequest;
use serde_json::{Value, json};

struct Driver {
    harness: Harness<'static, FilmcraftApp>,
    tx: Sender<ControlRequest>,
}

impl Driver {
    fn demo() -> Self {
        let mut session = Session::default();
        session.execute("file.openDemoProject", json!({})).expect("demo project");
        let (tx, rx) = channel();
        let app = FilmcraftApp::new(session).with_control(rx);
        let harness = Harness::builder().with_size(egui::vec2(1600.0, 980.0)).with_step_dt(1.0 / 60.0).with_max_steps(10_000).build_eframe(move |cc| {
            filmcraft_ui_egui::framework::install_headless(&cc.egui_ctx);
            app
        });
        let mut d = Driver { harness, tx };
        d.frames(4);
        d
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let ctx = self.harness.ctx.clone();
            let mut raw = std::mem::take(self.harness.input_mut());
            eframe::App::raw_input_hook(self.harness.state_mut(), &ctx, &mut raw);
            *self.harness.input_mut() = raw;
            self.harness.step();
        }
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let (req, reply) = ControlRequest::new(method, params.clone());
        self.tx.send(req).unwrap();
        for _ in 0..600 {
            self.frames(1);
            if let Ok(r) = reply.try_recv() {
                assert_eq!(r["ok"], true, "{method} {params}: {r}");
                self.frames(2);
                return r["result"].clone();
            }
        }
        panic!("no reply to {method} {params}");
    }
    fn has(&mut self, id: &str) -> bool {
        let v = self.ok("ui.elements", json!({"prefix": id}));
        v.as_array().unwrap().iter().any(|e| e["id"] == id)
    }
    fn rect(&mut self, id: &str) -> [f64; 4] {
        let v = self.ok("ui.elements", json!({"prefix": id}));
        let e = v.as_array().unwrap().iter().find(|e| e["id"] == id).unwrap_or_else(|| panic!("no element {id}")).clone();
        let r: Vec<f64> = e["rect"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        [r[0], r[1], r[2], r[3]]
    }
    fn video_name(&self, i: usize) -> String {
        self.harness.state().session.active_sequence().unwrap().video_tracks[i].name.clone()
    }
    fn renaming(&self) -> bool {
        self.harness.state().ui.timeline.rename_track.is_some()
    }
}

#[test]
fn the_header_menu_renames_a_track_in_place_as_one_undo_step() {
    let mut d = Driver::demo();
    let old = d.video_name(0);
    let patch = d.rect("timeline.track.V1.sourcePatch");
    d.ok("ui.click", json!({"x": patch[0] - 4.0, "y": patch[1] + patch[3] / 2.0, "button": "right"}));
    d.ok("ui.click", json!({"id": "timeline.track.V1.menu.rename"}));
    d.frames(3);
    assert!(d.has("timeline.track.V1.rename"), "the name field opens in the header");
    // the whole old name is selected: typing replaces it
    d.ok("ui.type", json!({"text": "screenfix circles (Claude)"}));
    d.ok("ui.key", json!({"key": "Enter"}));
    d.frames(2);
    assert_eq!(d.video_name(0), "screenfix circles (Claude)");
    assert!(!d.renaming(), "Enter ends the edit");
    assert!(d.has("timeline.track.V1.name"), "the header shows the new name");
    d.harness.state_mut().session.execute("edit.undo", json!({})).unwrap();
    assert_eq!(d.video_name(0), old, "one undo step");
}

#[test]
fn a_double_click_on_the_name_edits_it_and_escape_keeps_the_old_one() {
    let mut d = Driver::demo();
    let old = d.video_name(0);
    let rev = d.harness.state().session.revision;
    d.ok("ui.click", json!({"id": "timeline.track.V1.name", "count": 2}));
    d.frames(2);
    assert!(d.has("timeline.track.V1.rename"), "a double-click on the name opens the field");
    d.ok("ui.type", json!({"text": "Nope"}));
    d.ok("ui.key", json!({"key": "Escape"}));
    d.frames(2);
    assert!(!d.renaming());
    assert_eq!(d.video_name(0), old);
    assert_eq!(d.harness.state().session.revision, rev, "nothing was edited");
    // an empty name is not applied either
    d.ok("ui.click", json!({"id": "timeline.track.V1.name", "count": 2}));
    d.ok("ui.key", json!({"key": "Backspace"}));
    d.ok("ui.key", json!({"key": "Enter"}));
    d.frames(2);
    assert_eq!(d.video_name(0), old);
}

#[test]
fn thin_video_tracks_still_show_their_names() {
    let mut d = Driver::demo();
    d.harness.state_mut().session.execute("timeline.setTrack", json!({"track": "V1", "name": "Cam A"})).unwrap();
    d.harness.state_mut().ui.timeline.video_track_h = 24.0;
    d.frames(3);
    let name = d.rect("timeline.track.V1.name");
    let eye = d.rect("timeline.track.V1.enabled");
    assert!(name[0] >= eye[0] + eye[2], "the name sits after the header's buttons");
    assert!(name[2] > 0.0 && name[3] > 0.0);
    // and it can be renamed from there too
    d.ok("ui.click", json!({"id": "timeline.track.V1.name", "count": 2}));
    d.ok("ui.type", json!({"text": "Cam B"}));
    d.ok("ui.key", json!({"key": "Enter"}));
    d.frames(2);
    assert_eq!(d.video_name(0), "Cam B");
}
