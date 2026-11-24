//! User profiles (fork): one person's keyboard shortcut preset, workspaces and settings, applied
//! together from Window ▸ User Profiles (`profile.<id>`), so FilmCraft works the way that person
//! worked in Premiere. A profile writes only that user's own settings: the shortcut set in use,
//! their saved workspaces and their preferences. FilmCraft's defaults stay as they are for
//! everyone else.
//!
//! **Elias Premiere (AZERTY)** (`profile.elias`) is a translation of Elias's own Premiere files
//! (docs/fork/elias-shortcuts.md): his keyboard (the preset of the same name), his workspace
//! "MY WORKSPACE 1" in its desktop (1920 × 774 and 3440 × 1410 windows) and laptop (1238 × 822)
//! versions, his Window ▸ Workspaces order (so ⌥⇧1…9 reach the same places), and his timeline,
//! playback, trim, audio and label settings. No Adobe file is read or shipped: the layout is
//! FilmCraft's own panels at the proportions he set, and the values are plain numbers.

use craft_ui::layout::SplitSize;
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::dock::{self, Layout, PanelKind, hsplit, tabs, vsplit};

/// A user profile.
pub struct Profile {
    /// The command id is `profile.<id>`.
    pub id: &'static str,
    pub name: &'static str,
    /// The keyboard shortcut preset it makes active.
    pub preset: &'static str,
    /// Its workspaces, saved as the user's own; the first is the desktop one.
    pub workspaces: fn() -> Vec<(&'static str, Layout)>,
    /// The workspace for a window narrower than [`Self::narrow_below`] points, if it has one.
    pub narrow: Option<&'static str>,
    pub narrow_below: f32,
    /// Window ▸ Workspaces order (the slots ⌥⇧1…9); the other workspaces follow alphabetically.
    pub order: &'static [&'static str],
    /// `prefs.set` values.
    pub prefs: fn() -> Value,
    /// The default video and audio transitions (`effects.setDefaultTransition`).
    pub transitions: &'static [&'static str],
}

pub const DESKTOP: &str = "MY WORKSPACE 1";
pub const LAPTOP: &str = "MY WORKSPACE 1 (laptop)";

/// Elias's MY WORKSPACE 1, desktop: the Program monitor a full-height column on the right
/// (31.09 % of the window); on the left, Effect Controls | Essential Graphics | Project group over
/// Tools | Timeline | Audio Meters (58.94 % / 41.06 %). Premiere Composer (a third-party template
/// library) held the middle top frame; FilmCraft has no such panel, and Essential Graphics, whose
/// templates are dragged onto the timeline the same way, takes its place.
pub fn elias_desktop() -> Layout {
    use PanelKind::*;
    use SplitSize::{FixedFirst, FixedSecond, Ratio};
    let top = hsplit(
        Ratio(0.35),
        tabs(&[EffectControls, Text], 0),
        hsplit(Ratio(0.3094), tabs(&[EssentialGraphics], 0), tabs(&[Project, Effects, Properties, EssentialSound], 1)),
    );
    let bottom = hsplit(FixedFirst(86.0), tabs(&[Tools], 0), hsplit(FixedSecond(88.0), tabs(&[Timeline], 0), tabs(&[AudioMeters], 0)));
    Layout { root: Some(hsplit(Ratio(0.6891), vsplit(Ratio(0.5894), top, bottom), tabs(&[Program], 0))), floating: vec![] }
}

/// Elias's MY WORKSPACE 1, laptop (1238 × 822): Tools and the Timeline on the left (49.65 %), one
/// tab group on the right showing the Program monitor. His own Motion Library panel (a Premiere
/// extension) sat between Effects and Effect Controls; Essential Graphics takes that tab, and his
/// three bin panels are the Project panel.
pub fn elias_laptop() -> Layout {
    use PanelKind::*;
    use SplitSize::{FixedFirst, Ratio};
    let left = hsplit(FixedFirst(51.0), tabs(&[Tools], 0), tabs(&[Timeline], 0));
    Layout { root: Some(hsplit(Ratio(0.4965), left, tabs(&[Properties, Effects, EssentialGraphics, EffectControls, Program, Project], 4))), floating: vec![] }
}

fn elias_workspaces() -> Vec<(&'static str, Layout)> {
    vec![(DESKTOP, elias_desktop()), (LAPTOP, elias_laptop())]
}

/// His Premiere settings that FilmCraft has (`monitor_timeline_prefs_25.txt` of the usage study).
fn elias_prefs() -> Value {
    let mut v = json!({
        // Timeline: snap the playhead off, Cross Dissolve 5 frames, Constant Power 3 frames, stills 5 s
        "timeline.snapPlayhead": false,
        "timeline.videoTransitionDuration": 5.0,
        "timeline.videoTransitionUnit": "frames",
        "timeline.audioTransitionDuration": 3.0,
        "timeline.audioTransitionUnit": "frames",
        "timeline.stillImageDuration": 5.0,
        "timeline.stillImageUnit": "seconds",
        "timeline.mouseScrolling": "vertical",
        "timeline.returnToBeginning": true,
        "timeline.focusTimelineOnEdit": false,
        // Shift-step five frames, pre-roll 3 s, post-roll 2 s
        "playback.stepManyFrames": 5,
        "playback.prerollSeconds": 3.0,
        "playback.postrollSeconds": 2.0,
        "trim.largeTrimOffset": 5,
        // the large volume step (Shift + volume keys) 6 dB
        "audio.largeVolumeAdjustment": 6.0,
        "audio.scrubAudio": true,
        "audio.autoTagAudioTypes": true,
        // Scale to Frame Size and Set to Frame Size off
        "media.defaultMediaScaling": "none",
    });
    // his 16 label colours (names as Premiere's), `#rrggbb`
    for (label, color) in [
        ("violet", "#3e0aae"),
        ("iris", "#004b67"),
        ("caribbean", "#2a5507"),
        ("lavender", "#751187"),
        ("cerulean", "#05555b"),
        ("forest", "#3d4a00"),
        ("rose", "#8c0235"),
        ("mango", "#893a04"),
        ("purple", "#6100b7"),
        ("blue", "#122d9a"),
        ("teal", "#014e45"),
        ("magenta", "#840d58"),
        ("tan", "#6f5a45"),
        ("green", "#0d5d27"),
        ("brown", "#5d3b06"),
        ("yellow", "#6f6619"),
    ] {
        if let Some(map) = v.as_object_mut() {
            map.insert(format!("labels.colors.{label}.color"), json!(color));
        }
    }
    v
}

pub const PROFILES: &[Profile] = &[Profile {
    id: "elias",
    name: "Elias Premiere (AZERTY)",
    preset: filmcraft_engine::shortcuts::ELIAS_PRESET,
    workspaces: elias_workspaces,
    narrow: Some(LAPTOP),
    narrow_below: 1500.0,
    // his Premiere workspaces bar: Starter, Essentials (Premiere's own, not in FilmCraft: his two
    // layouts take those places), Vertical, Learning, Assembly, Editing, Color, Effects, Audio…
    order: &[DESKTOP, LAPTOP, "Vertical", "Learning", "Assembly", "Editing", "Color", "Effects", "Audio", "Captions and Graphics", "Review", "All Panels"],
    prefs: elias_prefs,
    transitions: &["cross_dissolve", "constant_power"],
}];

/// The profile behind `profile.<id>`.
pub fn find(id: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == id)
}

/// `profile.<id>` `{workspace?}`: make the profile's preset active, save its workspaces as the
/// user's own (replacing earlier copies of them), order Window ▸ Workspaces, set its preferences
/// and switch to its workspace (`workspace`, else the narrow one in a small window). Each part is
/// independent: one that fails is reported and the others still apply.
pub fn route(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    let profile = find(id.strip_prefix("profile.")?)?;
    Some(apply(app, ctx, profile, params.get("workspace").and_then(Value::as_str)))
}

fn apply(app: &mut FilmcraftApp, ctx: &egui::Context, p: &Profile, workspace: Option<&str>) -> Result<Value, String> {
    let mut errors: Vec<String> = Vec::new();
    if let Err(e) = app.session.execute("shortcuts.loadPreset", json!({"name": p.preset})) {
        errors.push(format!("keyboard shortcuts: {e}"));
    }
    let mut next = app.workspaces.clone();
    let layouts = (p.workspaces)();
    for (name, layout) in &layouts {
        match dock::SavedWorkspace::new(name, layout) {
            Ok(entry) => match next.saved.iter_mut().find(|s| s.name == *name) {
                Some(s) => *s = entry,
                None => next.saved.push(entry),
            },
            Err(e) => errors.push(format!("workspace {name}: {e}")),
        }
        // the profile's layout is the one to open, not one remembered from an earlier session
        if next.last.as_ref().is_some_and(|l| l.name == *name) {
            next.last = None;
        }
    }
    next.order = p.order.iter().map(|s| s.to_string()).collect();
    if let Err(e) = app.set_workspaces(next) {
        errors.push(e);
    }
    if let Err(e) = app.session.execute("prefs.set", json!({"values": (p.prefs)()})) {
        errors.push(format!("settings: {e}"));
    }
    for t in p.transitions {
        if let Err(e) = app.session.execute("effects.setDefaultTransition", json!({"effect": t})) {
            errors.push(format!("default transition {t}: {e}"));
        }
    }
    // the window's width in screen points
    let width = ctx.content_rect().width() * ctx.zoom_factor();
    let desktop = layouts.first().map(|(n, _)| *n);
    let chosen = match workspace {
        Some(w) => Some(dock::find(&app.workspaces, w).ok_or_else(|| format!("unknown workspace `{w}`"))?),
        None => p.narrow.filter(|_| width < p.narrow_below).or(desktop).map(str::to_string),
    };
    if let Some(w) = &chosen {
        app.set_workspace(w);
    }
    let result = json!({
        "profile": p.name,
        "preset": app.session.shortcuts.preset,
        "workspace": chosen,
        "order": dock::ordered_names(&app.workspaces),
    });
    if errors.is_empty() {
        app.ui.status = format!("{} profile applied", p.name);
        Ok(result)
    } else {
        Err(format!("{} profile applied in part: {}", p.name, errors.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_ui::docking::Node;

    /// Both layouts are valid workspaces and hold each panel once.
    #[test]
    fn elias_layouts_validate() {
        for (name, layout) in elias_workspaces() {
            dock::SavedWorkspace::new(name, &layout).unwrap_or_else(|e| panic!("{name}: {e}"));
            let panels = layout.panels();
            let mut unique = panels.clone();
            unique.sort_by_key(|p| p.id());
            unique.dedup();
            assert_eq!(unique.len(), panels.len(), "{name} holds a panel twice");
        }
    }

    /// The desktop layout keeps his proportions: Program 31.09 % on the right, the top row 58.94 %.
    #[test]
    fn elias_desktop_has_his_ratios() {
        let Some(Node::Split { size: SplitSize::Ratio(left), second, first, .. }) = elias_desktop().root else { panic!("a split") };
        assert!((left - 0.6891).abs() < 1e-4);
        assert!(matches!(*second, Node::Tabs { ref panels, .. } if panels.as_slice() == [PanelKind::Program]));
        assert!(matches!(*first, Node::Split { size: SplitSize::Ratio(r), .. } if (r - 0.5894).abs() < 1e-4));
    }

    /// The profile's settings are all settings FilmCraft has (`prefs.set` takes them).
    #[test]
    fn elias_prefs_are_known_settings() {
        let mut s = filmcraft_engine::Session::default();
        s.execute("prefs.set", json!({"values": elias_prefs()})).unwrap();
        assert_eq!(s.execute("prefs.get", json!({"key": "timeline.snapPlayhead"})).unwrap(), json!(false));
        assert_eq!(s.execute("prefs.get", json!({"key": "timeline.videoTransitionDuration"})).unwrap(), json!(5.0));
        assert_eq!(s.execute("prefs.get", json!({"key": "timeline.audioTransitionUnit"})).unwrap(), json!("frames"));
        assert_eq!(s.execute("prefs.get", json!({"key": "labels.colors.violet.color"})).unwrap(), json!("#3e0aae"));
        // FilmCraft's own defaults are untouched
        let fresh = filmcraft_engine::Session::default();
        assert_eq!(fresh.prefs.timeline.video_transition_duration, 30.0);
        assert!(fresh.prefs.timeline.snap_playhead);
    }
}
