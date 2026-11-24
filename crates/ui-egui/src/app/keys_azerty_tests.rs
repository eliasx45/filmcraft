//! Every key of the Elias Premiere (AZERTY) preset, pressed as macOS "ABC – AZERTY" delivers it,
//! fires the command the preset binds (fork, docs/fork/elias-shortcuts.md).
//!
//! The key events are modelled on what winit and egui-winit report on a Mac with that layout: the
//! physical key is the key's US position; the logical key is the character the layout types with
//! Shift and Option (no Command or Control), the layout's Command-table character (Command), or the
//! character with Shift only (Control); a dead key (`^`, `` ` ``, ⌥N, ⌥⇧1) and a character egui has
//! no key for leave only the physical key. The characters are the layout's own (UCKeyTranslate on
//! ABC – AZERTY, keyboard type 47): plain, Shift, Option, Option+Shift.

use egui::{Event, Key, Modifiers};
use filmcraft_engine::shortcut_presets::ELIAS;
use filmcraft_engine::shortcuts::{Chord, ELIAS_PRESET};

use super::FilmcraftApp;
use crate::dock::PanelKind;

/// ABC – AZERTY per key position (FilmCraft's US-position key names): plain, Shift, Option,
/// Option+Shift. `None` = a dead key there.
const LAYOUT: &[(&str, [Option<&str>; 4])] = &[
    ("A", [Some("q"), Some("Q"), Some("‡"), Some("Ω")]),
    ("B", [Some("b"), Some("B"), Some("ß"), Some("∫")]),
    ("C", [Some("c"), Some("C"), Some("©"), Some("¢")]),
    ("D", [Some("d"), Some("D"), Some("∂"), Some("∆")]),
    ("E", [Some("e"), Some("E"), Some("ê"), Some("Ê")]),
    ("F", [Some("f"), Some("F"), Some("ƒ"), Some("·")]),
    ("G", [Some("g"), Some("G"), Some("ﬁ"), Some("ﬂ")]),
    ("H", [Some("h"), Some("H"), Some("Ì"), Some("Î")]),
    ("I", [Some("i"), Some("I"), Some("î"), Some("ï")]),
    ("J", [Some("j"), Some("J"), Some("Ï"), Some("Í")]),
    ("K", [Some("k"), Some("K"), Some("È"), Some("Ë")]),
    ("L", [Some("l"), Some("L"), Some("¬"), Some("|")]),
    ("M", [Some(","), Some("?"), Some("∞"), Some("¿")]),
    ("N", [Some("n"), Some("N"), None, Some("ı")]),
    ("O", [Some("o"), Some("O"), Some("œ"), Some("Œ")]),
    ("P", [Some("p"), Some("P"), Some("π"), Some("∏")]),
    ("Q", [Some("a"), Some("A"), Some("æ"), Some("Æ")]),
    ("R", [Some("r"), Some("R"), Some("®"), Some("‚")]),
    ("S", [Some("s"), Some("S"), Some("Ò"), Some("∑")]),
    ("T", [Some("t"), Some("T"), Some("†"), Some("™")]),
    ("U", [Some("u"), Some("U"), Some("º"), Some("ª")]),
    ("V", [Some("v"), Some("V"), Some("◊"), Some("√")]),
    ("W", [Some("z"), Some("Z"), Some("Â"), Some("Å")]),
    ("X", [Some("x"), Some("X"), Some("≈"), Some("⁄")]),
    ("Y", [Some("y"), Some("Y"), Some("Ú"), Some("Ÿ")]),
    ("Z", [Some("w"), Some("W"), Some("‹"), Some("›")]),
    ("1", [Some("&"), Some("1"), Some("\u{f8ff}"), None]),
    ("2", [Some("é"), Some("2"), Some("ë"), Some("„")]),
    ("3", [Some("\""), Some("3"), Some("“"), Some("”")]),
    ("4", [Some("'"), Some("4"), Some("‘"), Some("’")]),
    ("5", [Some("("), Some("5"), Some("{"), Some("[")]),
    ("6", [Some("§"), Some("6"), Some("¶"), Some("å")]),
    ("7", [Some("è"), Some("7"), Some("«"), Some("»")]),
    ("8", [Some("!"), Some("8"), Some("¡"), Some("Û")]),
    ("9", [Some("ç"), Some("9"), Some("Ç"), Some("Á")]),
    ("0", [Some("à"), Some("0"), Some("ø"), Some("Ø")]),
    ("-", [Some(")"), Some("°"), Some("}"), Some("]")]),
    ("=", [Some("-"), Some("_"), Some("—"), Some("–")]),
    ("[", [None, None, Some("ô"), Some("Ô")]),
    ("]", [Some("$"), Some("*"), Some("€"), Some("¥")]),
    ("\\", [None, Some("£"), Some("@"), Some("#")]),
    (";", [Some("m"), Some("M"), Some("µ"), Some("Ó")]),
    ("'", [Some("ù"), Some("%"), Some("Ù"), Some("‰")]),
    (",", [Some(";"), Some("."), Some("…"), Some("•")]),
    (".", [Some(":"), Some("/"), Some("÷"), Some("\\")]),
    ("/", [Some("="), Some("+"), Some("≠"), Some("±")]),
    ("`", [Some("<"), Some(">"), Some("≤"), Some("≥")]),
    ("IntlBackslash", [Some("@"), Some("#"), Some("•"), Some("Ÿ")]),
];

/// The characters ABC – AZERTY types at `position`, if it is a character key.
fn layout(position: &str) -> Option<[Option<&'static str>; 4]> {
    LAYOUT.iter().find(|(p, _)| *p == position).map(|(_, c)| *c)
}

/// The key position (US name) whose unshifted character is `ch`: where an AZERTY typist finds a
/// key bound by its character.
fn position_typing(ch: &str) -> Option<&'static str> {
    LAYOUT.iter().find(|(_, c)| c[0].is_some_and(|plain| plain.eq_ignore_ascii_case(ch))).map(|(p, _)| *p)
}

/// The egui key of a FilmCraft key name.
fn egui_key(name: &str) -> Key {
    crate::menus::parse_shortcut(name).map(|(_, k)| k).unwrap_or_else(|| panic!("no egui key for `{name}`"))
}

/// The key event egui-winit reports on a Mac with ABC – AZERTY for `position` (a US key name) with
/// `chord`'s modifiers held.
fn azerty_event(position: &str, chord: &Chord) -> Event {
    let physical = egui_key(position);
    let m = chord.mods;
    let modifiers = Modifiers { alt: m.alt, ctrl: m.ctrl, shift: m.shift, mac_cmd: m.cmd, command: m.cmd };
    let key = match layout(position) {
        // named keys (arrows, F-keys, Space, Enter…) are the same on every layout
        None => physical,
        Some(chars) => {
            let typed = |shift: bool, alt: bool| chars[usize::from(shift) + 2 * usize::from(alt)];
            // winit: the text with Shift and Option; with Command its Command table (Shift only),
            // with Control the character with Shift only
            let logical = if !m.cmd && !m.ctrl { typed(m.shift, m.alt) } else { typed(m.shift, false) };
            let logical = logical.and_then(Key::from_name);
            // egui-winit: with Command held a letter of the Command table (unshifted) wins
            let latin = m.cmd.then(|| typed(false, false).and_then(Key::from_name)).flatten();
            let is_letter = |k: &Key| k.name().len() == 1 && k.name().as_bytes()[0].is_ascii_alphabetic();
            let translated = if m.cmd { latin.filter(is_letter).or(logical).or(latin) } else { logical };
            translated.unwrap_or(physical)
        }
    };
    Event::Key { key, physical_key: Some(physical), pressed: true, repeat: false, modifiers }
}

/// The panel the preset entry is pressed in: its own, or (application-wide) a panel without panel
/// shortcuts of its own.
fn panel_of(panel: &str) -> PanelKind {
    if panel.is_empty() { PanelKind::Info } else { PanelKind::from_name(panel).unwrap_or_else(|| panel_not_found(panel)) }
}

fn panel_not_found(panel: &str) -> PanelKind {
    panic!("the preset names an unknown panel `{panel}`")
}

/// One row of the table check: what pressing the entry's key fired.
struct Row {
    command: &'static str,
    keys: &'static str,
    panel: &'static str,
    fired: Vec<String>,
}

fn press_every_entry() -> Vec<Row> {
    let mut app = FilmcraftApp::new(filmcraft_engine::Session::default());
    app.session.shortcuts.load_preset(ELIAS_PRESET).expect("the Elias preset loads");
    app.bindings = crate::menus::bindings(&app);
    let mut rows = Vec::new();
    for (command, keys, panel) in ELIAS {
        let chord = Chord::parse(keys).unwrap_or_else(|e| panic!("{command}: `{keys}` does not parse: {e}"));
        let position = if chord.physical || layout(chord.key).is_none() { Some(chord.key) } else { position_typing(chord.key) };
        let fired = match position {
            Some(position) => {
                app.ui.focused = panel_of(panel);
                // Ease In / Ease Out act on selected keyframes; without any the key goes on
                app.ui.keyframe_selection = if crate::panels::effect_controls::eases_keyframes(command) {
                    vec![crate::state::KeyframeRef { clip: 1, effect: 0, param: "scale".into(), mask: None, time: filmcraft_time::Tick(0) }]
                } else {
                    Vec::new()
                };
                let event = azerty_event(position, &chord);
                let mut input = egui::InputState::default();
                if let Event::Key { modifiers, .. } = &event {
                    input.modifiers = *modifiers;
                }
                input.events = vec![event];
                app.match_shortcuts(&mut input, false, false, false)
            }
            None => vec![format!("<no key types `{}` on ABC-AZERTY>", chord.key)],
        };
        rows.push(Row { command, keys, panel, fired });
    }
    rows
}

/// The preset's entries that a later entry replaces on the same key in the same panel: Elias's
/// Premiere file binds both to one key, and the later one is kept (see the preset's comments).
fn shadowed() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (i, (command, keys, panel)) in ELIAS.iter().enumerate() {
        let Ok(chord) = Chord::parse(keys) else { continue };
        let later = ELIAS.iter().skip(i + 1).any(|(c, k, p)| p == panel && c != command && Chord::parse(k).is_ok_and(|k| k == chord));
        if later {
            out.push((*command, *keys, *panel));
        }
    }
    out
}

/// The full table: every mapped key of the preset, pressed the ABC – AZERTY way in its panel, runs
/// exactly its command. Run with `--nocapture` to print the table.
#[test]
fn every_elias_key_fires_its_command_on_abc_azerty() {
    let rows = press_every_entry();
    let shadowed = shadowed();
    let mut failures = Vec::new();
    for r in &rows {
        let ok = r.fired.len() == 1 && r.fired[0] == r.command;
        let expected_shadow = shadowed.contains(&(r.command, r.keys, r.panel));
        println!(
            "{:<5} {:<38} {:<28} {:<20} -> {:?}",
            if ok {
                "ok"
            } else if expected_shadow {
                "shadw"
            } else {
                "FAIL"
            },
            r.command,
            r.keys,
            r.panel,
            r.fired
        );
        if !ok && !expected_shadow {
            failures.push(format!("{} `{}` ({}) fired {:?}", r.command, r.keys, if r.panel.is_empty() { "application" } else { r.panel }, r.fired));
        }
    }
    println!("{} entries, {} shadowed, {} failing", rows.len(), shadowed.len(), failures.len());
    assert!(failures.is_empty(), "{} Elias keys do not fire their command on ABC-AZERTY:\n{}", failures.len(), failures.join("\n"));
}

/// Punctuation and the number row are bound by key position: on ABC – AZERTY their characters move
/// with Shift and Option (`;` is the `,` key, ⌥, types `∞`), and `^` and `` ` `` are dead keys, so a
/// binding by character would fire on another key or none.
#[test]
fn elias_punctuation_and_digits_are_bound_by_position() {
    for (command, keys, panel) in ELIAS {
        let Ok(chord) = Chord::parse(keys) else { continue };
        let letter = chord.key.len() == 1 && chord.key.as_bytes()[0].is_ascii_alphabetic();
        let character_key = layout(chord.key).is_some() || position_typing(chord.key).is_some();
        if character_key && !letter {
            assert!(chord.physical, "{command} `{keys}` ({panel}) is a punctuation or number-row key bound by character");
        }
    }
}

/// A key position in the preset takes the key from a FilmCraft default on the same key name:
/// ⌥⇧1…9 are his workspace slots, not also Editing, Assembly… (FilmCraft Default's ⌥⇧1…6).
#[test]
fn elias_slots_replace_the_default_workspace_keys() {
    let mut app = FilmcraftApp::new(filmcraft_engine::Session::default());
    app.session.shortcuts.load_preset(ELIAS_PRESET).expect("the Elias preset loads");
    let shortcuts = &app.session.shortcuts;
    for n in 1..=9 {
        assert!(!shortcuts.bindings.iter().any(|b| b.keys == format!("Alt+Shift+{n}") && b.panel.is_none()), "⌥⇧{n} is only Workspace {n}");
        assert_eq!(shortcuts.primary(&format!("window.workspace.slot{n}")), Some(format!("Physical+Alt+Shift+{n}")));
    }
    assert_eq!(shortcuts.primary("window.workspace.editing"), None);
    // FilmCraft Default keeps them
    let default = FilmcraftApp::new(filmcraft_engine::Session::default());
    assert_eq!(default.session.shortcuts.primary("window.workspace.editing").as_deref(), Some("Alt+Shift+1"));
}
