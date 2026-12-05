//! The Elias Premiere (AZERTY) user profile (fork, docs/fork/elias-shortcuts.md): Window ▸ User
//! Profiles applies his keyboard, his two MY WORKSPACE 1 layouts at his proportions, the order of
//! Window ▸ Workspaces behind ⌥⇧1…9 and his settings. His keys added after the upstream sync are
//! pressed as macOS "ABC – AZERTY" sends them: the key position, and the character the layout
//! types with the modifiers held (none egui knows, for most).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use filmcraft_engine::Session;
use filmcraft_ui_egui::FilmcraftApp;
use filmcraft_ui_egui::control::ControlRequest;
use filmcraft_ui_egui::dock::PanelKind;
use filmcraft_ui_egui::profiles::{DESKTOP, LAPTOP};
use serde_json::{Value, json};

struct Driver {
    harness: Harness<'static, FilmcraftApp>,
    tx: Sender<ControlRequest>,
}

fn data_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("filmcraft-elias-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

impl Driver {
    /// The demo project in a window of `w` × `h` points, preferences and workspaces in `data`.
    fn launch(w: f32, h: f32, data: &Path) -> Self {
        let mut session = Session::default();
        session.execute("file.openDemoProject", json!({})).expect("demo project");
        session.prefs_path = Some(data.join("preferences.json"));
        let (tx, rx) = channel();
        let app = FilmcraftApp::new(session).with_control(rx);
        let harness = Harness::builder().with_size(egui::vec2(w, h)).with_max_steps(10_000).build_eframe(move |cc| {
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
            if let Ok(v) = reply.try_recv() {
                assert_eq!(v["ok"], json!(true), "{method} {params} failed: {v}");
                return v["result"].clone();
            }
        }
        panic!("no reply to {method} {params}");
    }

    fn menu(&mut self, id: &str, params: Value) -> Value {
        self.ok("ui.menu.invoke", json!({"id": id, "params": params}))
    }

    fn exec(&mut self, command: &str, params: Value) -> Value {
        self.ok("engine.execute", json!({"command": command, "params": params}))
    }

    fn app(&mut self) -> &mut FilmcraftApp {
        self.harness.state_mut()
    }

    fn focus(&mut self, panel: &str) {
        self.ok("ui.set", json!({"focused": panel}));
        self.frames(2);
    }

    /// One press and release, `key` being what egui-winit reports for the character typed and
    /// `physical` the key's position.
    fn press(&mut self, key: Key, physical: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.harness.event(Event::Key { key, physical_key: Some(physical), pressed, repeat: false, modifiers });
            self.frames(1);
        }
        self.frames(1);
    }

    /// The panel's area on screen: x, y, width, height.
    fn rect(&mut self, p: PanelKind) -> [f64; 4] {
        let id = format!("panel.{}", p.id());
        let v = self.ok("ui.elements", json!({"prefix": id}));
        let e = v.as_array().unwrap().iter().find(|e| e["id"] == json!(id)).unwrap_or_else(|| panic!("{id} is not on screen"));
        let r: Vec<f64> = e["rect"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        [r[0], r[1], r[2], r[3]]
    }

    /// The rects (x, y, width, height) of the elements whose id starts with `prefix`.
    fn rects(&mut self, prefix: &str) -> Vec<[f64; 4]> {
        let v = self.ok("ui.elements", json!({"prefix": prefix}));
        let rect = |e: &Value| -> Option<[f64; 4]> {
            let r: Vec<f64> = e["rect"].as_array()?.iter().filter_map(Value::as_f64).collect();
            Some([*r.first()?, *r.get(1)?, *r.get(2)?, *r.get(3)?])
        };
        v.as_array().unwrap().iter().filter_map(rect).collect()
    }

    fn has(&mut self, id: &str) -> bool {
        let v = self.ok("ui.elements", json!({"prefix": id}));
        v.as_array().unwrap().iter().any(|e| e["id"] == json!(id))
    }
}

const ALT_SHIFT: Modifiers = Modifiers { alt: true, ctrl: false, shift: true, mac_cmd: false, command: false };

fn close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!((actual - expected).abs() <= tolerance, "{what}: {actual:.4} is not {expected:.4} ± {tolerance}");
}

/// Applying the profile in a desktop window: his preset, both workspaces saved, the desktop one in
/// use at his proportions, the workspace order, his settings; Premiere Composer's frame holds
/// Essential Graphics.
#[test]
fn the_profile_brings_his_desktop_layout_keys_and_settings() {
    let data = data_dir("desktop");
    let mut d = Driver::launch(1920.0, 774.0, &data);
    let r = d.menu("profile.elias", json!({}));
    assert_eq!(r["workspace"], DESKTOP, "a wide window opens the desktop layout: {r}");
    assert_eq!(d.app().session.shortcuts.preset, filmcraft_engine::shortcuts::ELIAS_PRESET);
    assert_eq!(d.app().ui.workspace, DESKTOP);
    let order: Vec<String> = serde_json::from_value(r["order"].clone()).unwrap();
    assert_eq!(&order[..9], [DESKTOP, LAPTOP, "Vertical", "Learning", "Assembly", "Editing", "Color", "Effects", "Audio"]);
    // his settings, FilmCraft's own defaults elsewhere untouched
    let prefs = d.app().session.prefs.clone();
    assert!(!prefs.timeline.snap_playhead);
    assert_eq!((prefs.timeline.video_transition_duration, prefs.timeline.video_transition_unit.as_str()), (5.0, "frames"));
    assert_eq!((prefs.timeline.audio_transition_duration, prefs.timeline.audio_transition_unit.as_str()), (3.0, "frames"));
    assert_eq!(prefs.playback.step_many_frames, 5);
    assert_eq!(prefs.audio.large_volume_adjustment, 6.0);
    assert_eq!((prefs.playback.preroll_seconds, prefs.playback.postroll_seconds), (3.0, 2.0));
    // written to this profile's own files
    let saved: Value = serde_json::from_slice(&std::fs::read(data.join("workspaces.json")).unwrap()).unwrap();
    let names: Vec<&str> = saved["saved"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert!(names.contains(&DESKTOP) && names.contains(&LAPTOP), "{saved}");
    let prefs_file = std::fs::read_to_string(data.join("preferences.json")).unwrap();
    assert!(prefs_file.contains("\"snapPlayhead\": false"), "{prefs_file}");

    // geometry: his ratios of the 1920 × 774 window, within 3 %
    let program = d.rect(PanelKind::Program);
    let ec = d.rect(PanelKind::EffectControls);
    let eg = d.rect(PanelKind::EssentialGraphics);
    let fx = d.rect(PanelKind::Effects);
    let tools = d.rect(PanelKind::Tools);
    let timeline = d.rect(PanelKind::Timeline);
    let meters = d.rect(PanelKind::AudioMeters);
    let (left, right) = (ec[0], program[0] + program[2]);
    let width = right - left;
    close(program[2] / width, 0.3109, 0.03, "Program column");
    close(ec[2] / (program[0] - left), 0.35, 0.03, "Effect Controls of the left column");
    close(eg[2] / (program[0] - ec[0] - ec[2]), 0.3094, 0.03, "Essential Graphics (Premiere Composer's place)");
    // the frames' top (the tab strips) and the divider between the rows
    let top = d.rects("panel.tab.Program")[0][1];
    let divider = d.rects("dock.gutter.").into_iter().find(|g| g[2] > g[3] && g[1] > ec[1] && g[1] < timeline[1]).expect("the gutter between the rows");
    let middle = divider[1] + divider[3] / 2.0;
    close((middle - top) / (timeline[1] + timeline[3] - top), 0.5894, 0.03, "top row");
    // his fixed sizes are frame widths: since the craft-libs dock (upstream merge, Dec 2026) a fixed
    // split sizes the frame's cell, and the panel inside it is inset FRAME_INSET in all
    assert!((tools[2] - (86.0 - FRAME_INSET)).abs() <= 8.0, "Tools {tools:?}");
    assert!((meters[2] - (88.0 - FRAME_INSET)).abs() <= 8.0, "Audio Meters {meters:?}");
    assert!(program[3] > timeline[1] + timeline[3] - ec[1] - 40.0, "Program runs the full height: {program:?}");
    assert!(fx[0] > eg[0], "the Project group is right of Essential Graphics");
}

/// A panel's width inside its frame cell: 8 pt of frame on each side (craft-libs dock).
const FRAME_INSET: f64 = 16.0;

/// In a laptop-sized window the profile opens the laptop version: Tools and the Timeline left,
/// one group with the Program monitor shown on the right.
#[test]
fn a_laptop_window_gets_the_laptop_layout() {
    let data = data_dir("laptop");
    let mut d = Driver::launch(1238.0, 822.0, &data);
    let r = d.menu("profile.elias", json!({}));
    assert_eq!(r["workspace"], LAPTOP, "{r}");
    let program = d.rect(PanelKind::Program);
    let tools = d.rect(PanelKind::Tools);
    let timeline = d.rect(PanelKind::Timeline);
    let width = program[0] + program[2] - tools[0];
    close(program[2] / width, 0.5035, 0.03, "Program group");
    assert!((tools[2] - (51.0 - FRAME_INSET)).abs() <= 10.0, "Tools {tools:?}");
    assert!(timeline[0] > tools[0] && timeline[0] + timeline[2] <= program[0] + 1.0);
    assert!(!d.app().ui.dock.contains(&PanelKind::AudioMeters), "his laptop layout has no meters");
}

/// ⌥⇧1…9 (the AZERTY number row, by position) switch to the workspace at that place, also pressed
/// in quick succession, and come back.
#[test]
fn option_shift_number_row_switches_workspaces_by_place() {
    let data = data_dir("slots");
    let mut d = Driver::launch(1920.0, 774.0, &data);
    d.menu("profile.elias", json!({}));
    let expected = [DESKTOP, LAPTOP, "Vertical", "Learning", "Assembly", "Editing", "Color", "Effects", "Audio"];
    let digits = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
    for (i, physical) in digits.into_iter().enumerate() {
        // ⌥⇧( types `[`; the other ⌥⇧ digits type characters egui has no key for
        let key = if physical == Key::Num5 { Key::OpenBracket } else { physical };
        d.focus("Timeline");
        d.press(key, physical, ALT_SHIFT);
        assert_eq!(d.app().ui.workspace, expected[i], "⌥⇧ digit {}", i + 1);
    }
    // quick back-and-forth, one press a frame, as a hand does it
    for _ in 0..3 {
        for physical in [Key::Num6, Key::Num1, Key::Num2, Key::Num1] {
            for pressed in [true, false] {
                d.harness.event(Event::Key { key: physical, physical_key: Some(physical), pressed, repeat: false, modifiers: ALT_SHIFT });
                d.frames(1);
            }
        }
    }
    d.frames(2);
    assert_eq!(d.app().ui.workspace, DESKTOP);
    assert!(d.app().ui.dock.contains(&PanelKind::EssentialGraphics), "the desktop layout is back");
    // the menu shows the slot keys next to the workspaces
    let items = d.ok("ui.menu.list", json!({}));
    let mine = items.as_array().unwrap().iter().find(|i| i["label"] == DESKTOP).cloned().unwrap();
    assert!(mine["shortcut"].as_str().is_some_and(|s| s.contains('1')), "{mine}");
}

/// ⇧F9 shows only the keyframed properties in Effect Controls and back; ⌘T turns the Program
/// monitor's transform handles off and on; ⇧& eases the selected keyframes in; ⌥^ / ⌥$ set the
/// work area.
#[test]
fn filter_direct_manipulation_ease_and_work_area_keys() {
    use filmcraft_project::{ClipId, Interpolation};
    let data = data_dir("keys");
    let mut d = Driver::launch(1920.0, 774.0, &data);
    d.menu("profile.elias", json!({}));
    let seq = d.exec("sequence.inspect", json!({}));
    let clip = seq["video"][0]["items"][0]["clip"].as_u64().unwrap();
    d.exec("timeline.select", json!({"clips": [clip]}));
    let (start, duration) = {
        let it = d.app().session.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.clone();
        (it.start.0, it.duration.0)
    };
    for k in [1, 2] {
        d.exec("playhead.set", json!({"time": start + duration * k / 3}));
        d.exec("effects.addKeyframe", json!({"clip": clip, "effect": "motion", "param": "scale"}));
    }
    d.focus("Effect Controls");
    assert!(d.has("effectControls.motion.position.stopwatch"));
    d.press(Key::F9, Key::F9, Modifiers::SHIFT);
    assert!(d.app().ui.ec_keyframed_only);
    assert!(d.has("effectControls.motion.scale.stopwatch"), "the keyframed Scale stays");
    assert!(!d.has("effectControls.motion.position.stopwatch"), "Position has no keyframes");
    assert!(d.has("effectControls.filterKeyframed"), "the panel says rows are hidden");
    d.press(Key::F9, Key::F9, Modifiers::SHIFT);
    assert!(!d.app().ui.ec_keyframed_only);
    assert!(d.has("effectControls.motion.position.stopwatch"));

    // ⇧& with both keyframes selected: Ease In (⇧& types `1` on AZERTY)
    let effect = d.app().session.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effects.iter().position(|e| e.effect == "motion").unwrap();
    let keys = d.app().session.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effects[effect].params["scale"].keyframes.clone();
    let selection: Vec<Value> = keys.iter().map(|k| json!({"clip": clip, "effect": effect, "param": "scale", "time": k.time.0})).collect();
    d.ok("ui.set", json!({"keyframeSelection": selection}));
    d.press(Key::Num1, Key::Num1, Modifiers::SHIFT);
    let eased = d.app().session.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effects[effect].params["scale"].keyframes.clone();
    assert!(eased.iter().any(|k| k.interp != Interpolation::Linear), "⇧& eased the keyframes in: {eased:?}");
    assert_eq!(d.app().ui.workspace, DESKTOP, "not Window ▸ Project");

    // ⌘T: no transform handles while Motion is selected, then back
    d.exec("effects.select", json!({"clip": clip, "effect": effect}));
    d.frames(3);
    assert!(d.has("program.transform.box"), "Motion selected shows its box");
    let cmd = Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE };
    d.press(Key::T, Key::T, cmd);
    assert!(!d.app().ui.program.direct_manipulation);
    assert!(!d.has("program.transform.box"), "Direct Manipulation off hides it");
    d.press(Key::T, Key::T, cmd);
    assert!(d.app().ui.program.direct_manipulation);
    assert!(d.has("program.transform.box"));

    // ⌥^ / ⌥$ in the Timeline (⌥ on those keys types ô and €)
    d.focus("Timeline");
    d.exec("playhead.set", json!({"time": start + duration / 4}));
    let work_in = d.app().session.playhead();
    d.press(Key::OpenBracket, Key::OpenBracket, Modifiers::ALT);
    d.exec("playhead.set", json!({"time": start + duration / 2}));
    let work_out = d.app().session.playhead();
    d.press(Key::CloseBracket, Key::CloseBracket, Modifiers::ALT);
    let wa = d.app().session.active_sequence().unwrap().work_area.expect("a work area");
    assert_eq!((wa.start, wa.end()), (work_in, work_out), "work area {wa:?}");
}
