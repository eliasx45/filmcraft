use super::{Dialog, FilmcraftApp, PanelKind, dock, dock_ui, json, menus, panels};

impl FilmcraftApp {
    /// Per-pass shortcut handling: reset the pasted image, rebuild bindings only when the shortcut revision or workspace set changes, and leave unmodified keys
    /// to a focused text field except dock dividers.
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // A paste image payload belongs to the paste event in this pass only.
        self.pasted_image = None;
        let workspaces = (dock::names(&self.workspaces), self.ui.workspace.clone());
        if self.bindings_rev != self.session.shortcuts.revision || workspaces != self.menu_workspaces {
            self.menu_workspaces = workspaces;
            self.bindings = menus::bindings(self);
            self.bindings_rev = self.session.shortcuts.revision;
        }
        // Esc exits cinema mode unconditionally, even when a dialog or text field has focus.
        if self.ui.fullscreen_program && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.ui.fullscreen_program = false;
            let restore = self.ui.cinema_was_fullscreen;
            if let Some(prev) = self.ui.cinema_prev_focus.take() {
                self.ui.focused = prev;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(restore));
            return;
        }
        // A focused dock divider or floating-window grip takes the arrow keys to nudge it, but no
        // other key: Space and the other shortcuts keep working (#1482).
        let divider_focused = self.divider_focused(ctx);
        if (ctx.egui_wants_keyboard_input() && !divider_focused) || self.dialog == Some(Dialog::Shortcuts) || self.ui.clip_dialog.is_some() {
            return;
        }
        // A focused text field takes every unmodified key, including the ones our shortest
        // shortcuts use, so an input method can compose there (Vietnamese Telex, Korean, …; #243).
        // `egui_wants_keyboard_input` above is not enough: it is read before this pass lays the UI
        // out, so it still reports the previous pass, and it is true for any focused widget, which
        // would leave the editor without its single-key tool shortcuts while a slider has focus.
        let text_focused = ctx.text_edit_focused();
        // read before `input_mut`: the plugin lock must not be taken inside the input lock
        let label_selected = ctx.with_plugin(|s: &mut egui::text_selection::LabelSelectionState| s.has_selection()).unwrap_or(false);
        // Esc cancels a dynamic trim in progress
        if self.session.trim_play.dynamic.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            let _ = self.session.execute("trim.cancelDynamic", json!({}));
        }
        panels::masks::pen_take_back(self, ctx, text_focused);
        let fire = ctx.input_mut(|i| self.match_shortcuts(i, text_focused, divider_focused, label_selected));
        self.fire_shortcuts(ctx, fire);
    }

    /// Key, text and clipboard events that a floating panel in its own OS window left over
    /// (`DockOutput::forwarded_events`): they run the main window's bindings in the frame they
    /// arrive, so shortcuts work while a floating window has focus. craft-ui forwards nothing
    /// while that window's text field has focus.
    pub(crate) fn handle_forwarded_keys(&mut self, ctx: &egui::Context, events: Vec<egui::Event>) {
        if events.is_empty() || self.dialog == Some(Dialog::Shortcuts) {
            return;
        }
        let mut input = egui::InputState::default();
        input.modifiers = self.floating_window_modifiers(ctx);
        input.events = events;
        if self.session.trim_play.dynamic.is_some() && input.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
            let _ = self.session.execute("trim.cancelDynamic", json!({}));
        }
        let fire = self.match_shortcuts(&mut input, false, false, false);
        self.fire_shortcuts(ctx, fire);
    }

    /// The modifiers held in the focused native floating window. Copy, Cut and Paste events
    /// carry none, and egui-winit drops the key press they stand for.
    fn floating_window_modifiers(&self, ctx: &egui::Context) -> egui::Modifiers {
        self.ui
            .dock
            .floating
            .iter()
            .filter(|window| window.native.is_some())
            .map(|window| craft_ui::docking::DockArea::<PanelKind>::window_viewport(dock_ui::area_id(), window.id))
            .find_map(|viewport| ctx.input_for(viewport, |i| (i.viewport().focused == Some(true)).then_some(i.modifiers)))
            .unwrap_or_default()
    }

    /// The binding ids the key presses in `i` fire, consuming those presses.
    fn match_shortcuts(&mut self, i: &mut egui::InputState, text_focused: bool, divider_focused: bool, label_selected: bool) -> Vec<String> {
        // Panel shortcuts of the focused panel override application shortcuts on the same chord.
        // A chord fires only with exactly its modifiers held (`menus::chord_held`), except that a
        // punctuation or digit key may carry the Shift or Alt a layout needs to type it, so the
        // most specific chords still go first across both scopes (the sort is stable, so the
        // panel still wins a tie). Before matching was exact, the Timeline's `Delete` (Clear)
        // swallowed the app-wide `Shift+Delete` (Ripple Delete) this way (#680).
        let focused = self.ui.focused.title();
        // Ease In / Ease Out (1 / 2 with Effect Controls focused) need selected keyframes; without
        // any, the key goes on to its next binding (camera select, step back…)
        let has_keyframes = !self.ui.keyframe_selection.is_empty();
        let modifiers = i.modifiers;
        // With no text on the system clipboard, egui-winit drops the Ctrl+V press but still
        // passes its release: put the press back, so Paste can paste files or an image (#611).
        let mut swallowed = None;
        for e in &i.events {
            match e {
                egui::Event::Key { key: egui::Key::V, pressed, modifiers: m, .. } => {
                    if !pressed && !self.v_down {
                        swallowed = Some(*m);
                    }
                    self.v_down = *pressed;
                }
                egui::Event::PasteImage(image) => {
                    // Keep the delivered pixels; re-reading the OS clipboard later is racy and
                    // the web host has no clipboard-media hook at all.
                    self.pasted_image = Some(image.clone());
                    if modifiers.command {
                        self.v_down = true;
                    }
                }
                egui::Event::Paste(_) if modifiers.command => self.v_down = true,
                _ => {}
            }
        }
        if let Some(m) = swallowed {
            i.events.push(egui::Event::Key {
                key: egui::Key::V,
                physical_key: Some(egui::Key::V),
                pressed: true,
                repeat: false,
                modifiers: m | egui::Modifiers::COMMAND,
            });
        }
        clipboard_events_as_keys(&mut i.events, modifiers, label_selected);
        let panel = self.bindings.iter().filter(|b| b.3.as_deref() == Some(focused));
        let app_wide = self.bindings.iter().filter(|b| b.3.is_none());
        let mut candidates: Vec<&menus::KeyBinding> = panel.chain(app_wide).collect();
        // a binding to a key position (`Physical+`, the fork's AZERTY digit row) goes before a
        // binding to the same chord by character
        candidates.sort_by_key(|b| std::cmp::Reverse((menus::specificity(b.0), b.4)));
        // The presses this pass consumed, and where in the pass each fired binding's first press
        // was: bindings run in the order their keys were pressed, not in binding order, so two
        // quick shortcuts that land in one slow frame (⌥⇧é then ⌥⇧&, Workspace 2 then 1) still
        // end where the last key says.
        let mut taken = vec![false; i.events.len()];
        let mut fired: Vec<(usize, String)> = Vec::new();
        for (m, k, id, _, physical) in candidates {
            if !has_keyframes && crate::panels::effect_controls::eases_keyframes(id) {
                continue;
            }
            // With a text field focused, an unmodified key belongs to the field (and to the input
            // method composing in it), not to a tool shortcut: `J`, `Z`, `R`, `A`… are the keys
            // Vietnamese Telex combines into diacritics (#243). Chords with a modifier stay:
            // Ctrl+S and friends are not something a text field or an IME consumes.
            if lets_text_field_keep(*m, text_focused) {
                continue;
            }
            // The focused divider consumes the arrows itself, with or without Shift/Alt.
            if divider_focused && matches!(k, egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::ArrowUp | egui::Key::ArrowDown) {
                continue;
            }
            for at in consume_chord(&i.events, &mut taken, *m, *k, repeats_when_held(id), *physical) {
                fired.push((at, id.clone()));
            }
        }
        let mut n = 0;
        i.events.retain(|_| {
            let keep = !taken.get(n).copied().unwrap_or(false);
            n += 1;
            keep
        });
        fired.sort_by_key(|(at, _)| *at);
        fired.into_iter().map(|(_, id)| id).collect()
    }

    /// Run the commands of the bindings `match_shortcuts` fired, as the focused panel scopes them.
    fn fire_shortcuts(&mut self, ctx: &egui::Context, fire: Vec<String>) {
        for id in fire {
            // Clear in the Project panel removes the selected bin when no item is selected (#587).
            let clear = if self.ui.focused == PanelKind::Project && id == "project.delete" {
                self.ui.project_panel.rename = None;
                crate::panels::project_views::clear_params(&self.session.state.project_selection, self.ui.project_panel.selected_bin)
            } else {
                None
            };
            // Clear and Ripple Delete in Effect Controls never reach the clip (#1354). They remove the
            // selected effect, or the selected mask when no effect is selected; Motion and the other
            // fixed effects cannot be removed. A selection made on a clip the panel no longer shows
            // (clip A's effect selected, clip B selected in the Timeline) is stale and removes
            // nothing (#1400 review). With nothing removable selected the key is consumed and does
            // nothing, so a repeated Backspace cannot fall through to `edit.clear` and delete the
            // timeline clip. A transition shown in the panel is the exception: `edit.clear` removes
            // it, as it does from the Timeline, and Ripple Delete is consumed.
            if self.ui.focused == PanelKind::EffectControls && matches!(id.as_str(), "edit.clear" | "edit.rippleDelete") {
                // fork: the selected keyframes go first, then several effects selected together
                if let Some((cmd, params)) = crate::panels::effect_controls::delete_selection(self) {
                    if let Err(e) = menus::invoke(self, ctx, cmd, params) {
                        self.ui.status = e;
                    }
                    continue;
                }
                // the clips the panel shows: the selected video clip and its linked audio clip, so a
                // selection on any row the panel displays is removable
                let shown = crate::panels::effect_controls::selected_clips(self);
                let remove = match (&self.session.state.selected_effect, &self.session.state.selected_mask) {
                    (Some(e), _) if shown.iter().any(|(c, _, _)| *c == e.clip) => self.session.active_sequence().and_then(|s| {
                        let (_, it) = s.find_item(e.clip)?;
                        let idx = e.index(&it.effects)?;
                        if it.effects.get(idx)?.def().is_some_and(|d| d.intrinsic) {
                            None
                        } else {
                            Some(("effects.remove", json!({"clip": e.clip.0, "index": idx})))
                        }
                    }),
                    (None, Some(m)) if shown.iter().any(|(c, _, _)| *c == m.clip) => {
                        Some(("masks.remove", json!({"clip": m.clip.0, "effect": m.effect, "mask": m.mask})))
                    }
                    _ => None,
                };
                // no clip shown: the panel displays a selected transition (#430), and `edit.clear`
                // removes it exactly as from the Timeline; Ripple Delete stays consumed
                let remove = remove.or_else(|| {
                    (id == "edit.clear" && shown.is_empty() && crate::panels::transition_controls::selected(self).is_some()).then(|| ("edit.clear", json!({})))
                });
                if let Some((cmd, params)) = remove
                    && let Err(e) = menus::invoke(self, ctx, cmd, params)
                {
                    self.ui.status = e;
                }
                continue;
            }
            // Mark In/Out in the Source monitor when it has focus.
            let params = if let Some(p) = clear {
                p
            } else if self.ui.focused == PanelKind::Source
                && (matches!(id.as_str(), "markers.markIn" | "markers.markOut" | "markers.clearInOut")
                    || id.starts_with("markers.markSplit")
                    || id.starts_with("markers.goToSplit"))
            {
                json!({"target": "source"})
            } else {
                json!({})
            };
            let before = self.session.playhead();
            if let Err(e) = menus::invoke(self, ctx, &id, params) {
                self.ui.status = e;
            }
            if self.session.playhead() != before {
                self.playhead_moved_by_shortcut(ctx, &id);
            }
        }
        // Only the paste action of this pass may consume the event's image.
        self.pasted_image = None;
    }
}

impl FilmcraftApp {
    /// A shortcut moved the playhead (fork). During playback it must win over the clock, which
    /// would pull it straight back: like Premiere, going to an edit point (Up / Down, Shift+Up /
    /// Shift+Down) stops on it; other jumps keep playing from the new spot.
    pub(crate) fn playhead_moved_by_shortcut(&mut self, ctx: &egui::Context, id: &str) {
        if !self.playback.playing {
            return;
        }
        if stops_playback_on_jump(id) {
            self.stop();
        } else {
            self.reanchor_playback(ctx);
        }
    }
}

/// Whether a shortcut that moves the playhead while playing stops playback there (going to an
/// edit point) instead of playing on from the new spot.
fn stops_playback_on_jump(id: &str) -> bool {
    matches!(id, "playhead.nextEdit" | "playhead.prevEdit" | "playhead.nextEditAnyTrack" | "playhead.prevEditAnyTrack")
}

/// The windowing layer (egui-winit, and egui's web backend) reports the clipboard shortcuts as
/// `Event::Copy` / `Event::Cut` / `Event::Paste` instead of key presses: Ctrl+C/X/V on Windows and
/// Linux, plus Ctrl+Insert, Shift+Insert and Shift+Delete on Windows. The shortcut bindings only
/// match key presses, so Copy, Cut, Paste, Paste Insert, Paste Attributes and (on Windows) Ripple
/// Delete never fired from the keyboard (#199). macOS was unaffected because its native menu bar
/// takes the key equivalents first.
///
/// Add the key press each event stands for, with the modifiers held, so the bindings see it. The
/// original event stays for anything else that reads it. Only called when no text field has
/// keyboard focus; text fields keep handling the clipboard themselves. Selected label text (a
/// status bar message, #2295) keeps Copy and Cut the same way: Ctrl+C copies the text, not the
/// selected clips.
fn clipboard_events_as_keys(events: &mut Vec<egui::Event>, modifiers: egui::Modifiers, label_selected: bool) {
    use egui::{Event, Key};
    let keys: Vec<Key> = events
        .iter()
        .filter_map(|e| match e {
            Event::Copy | Event::Cut if label_selected => None,
            Event::Copy if modifiers.command => Some(Key::C),
            Event::Copy => Some(Key::Copy),
            Event::Cut if modifiers.command => Some(Key::X),
            Event::Cut if modifiers.shift => Some(Key::Delete),
            Event::Cut => Some(Key::Cut),
            Event::Paste(_) | Event::PasteImage(_) if modifiers.command => Some(Key::V),
            Event::Paste(_) | Event::PasteImage(_) if modifiers.shift => Some(Key::Insert),
            Event::Paste(_) | Event::PasteImage(_) => Some(Key::Paste),
            _ => None,
        })
        .collect();
    events.extend(keys.into_iter().map(|key| Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }));
}

/// Whether holding a shortcut's key repeats the command. Transport commands start, stop or
/// toggle playback, so the OS key repeats of a held Space would flip Play/Stop many times a
/// second; they run once per press. Stepping, nudging and the rest keep repeating.
fn repeats_when_held(id: &str) -> bool {
    !(id.starts_with("playback.") || id.starts_with("source.playback."))
}

/// Like `InputState::consume_key`, but the held modifiers must be exactly the chord's
/// (`menus::chord_held`): egui's `consume_key` ignores extra modifiers, so Ctrl+Alt+Cmd+N ran
/// File ▸ New ▸ Project (Cmd+Alt+N). Every press of the chord not `taken` yet is marked taken.
/// Returns where in `events` the binding fires: once for every fresh press, so quick taps that
/// land in one slow frame are not lost (three taps of D step three frames); with none, once for
/// the OS key repeats of a held key when `repeats`. Repeats that don't fire are still taken so
/// they can't reach a less specific binding.
///
/// A `physical` binding (`Physical+…` in a shortcut set) names the key's position, not its
/// character: the event's physical key must be `key`, with exactly the chord's modifiers (the
/// AZERTY digit row sends `&`, `é`, `"`… for 1, 2, 3).
fn consume_chord(events: &[egui::Event], taken: &mut [bool], modifiers: egui::Modifiers, key: egui::Key, repeats: bool, physical: bool) -> Vec<usize> {
    let mut presses = Vec::new();
    let mut first_repeat = None;
    let chord = |k: egui::Key, physical_key: Option<egui::Key>, m: egui::Modifiers| {
        if physical { physical_key.unwrap_or(k) == key && m.matches_exact(modifiers) } else { k == key && menus::chord_held(m, k, modifiers) }
    };
    for (at, e) in events.iter().enumerate() {
        let Some(slot) = taken.get_mut(at) else { break };
        if *slot {
            continue;
        }
        if let egui::Event::Key { key: k, physical_key, modifiers: m, pressed: true, repeat, .. } = e
            && chord(*k, *physical_key, *m)
        {
            *slot = true;
            if !repeat {
                presses.push(at);
            } else if first_repeat.is_none() {
                first_repeat = Some(at);
            }
        }
    }
    if presses.is_empty()
        && repeats
        && let Some(at) = first_repeat
    {
        presses.push(at);
    }
    presses
}

/// Whether a shortcut chord must be left alone because a text field is focused.
///
/// A focused text field owns every unmodified key: an input method composes there from plain
/// letters (Vietnamese Telex builds `á` from `a` + `s`, `ả` from `a` + `r`, `ạ` from `a` + `j`),
/// and our single-key tool shortcuts would swallow them before the field sees them (#243). Chords
/// with a modifier are not what a text field or an IME consumes, so they keep working.
fn lets_text_field_keep(modifiers: egui::Modifiers, text_focused: bool) -> bool {
    text_focused && menus::specificity(modifiers) == 0
}

#[cfg(test)]
mod clipboard_key_tests {
    use egui::{Event, Key, Modifiers};

    fn keys(events: Vec<Event>, m: Modifiers) -> Vec<(Key, Modifiers)> {
        let mut events = events;
        super::clipboard_events_as_keys(&mut events, m, false);
        events.into_iter().filter_map(|e| if let Event::Key { key, modifiers, pressed: true, .. } = e { Some((key, modifiers)) } else { None }).collect()
    }

    /// Clipboard Copy/Cut/Paste events become C/X/V key presses so they match the shortcut bindings.
    #[test]
    fn ctrl_c_x_v_become_key_presses() {
        let c = Modifiers::COMMAND;
        assert_eq!(keys(vec![Event::Copy], c), vec![(Key::C, c)]);
        assert_eq!(keys(vec![Event::Cut], c), vec![(Key::X, c)]);
        assert_eq!(keys(vec![Event::Paste("x".into())], c), vec![(Key::V, c)]);
        let image = || Event::PasteImage(std::sync::Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::RED)));
        assert_eq!(keys(vec![image()], c), vec![(Key::V, c)]);
        assert_eq!(keys(vec![image()], Modifiers::SHIFT), vec![(Key::Insert, Modifiers::SHIFT)]);
        assert_eq!(keys(vec![image()], Modifiers::NONE), vec![(Key::Paste, Modifiers::NONE)]);
    }

    #[test]
    fn extra_modifiers_are_kept() {
        // Paste Insert (Ctrl+Shift+V) and Paste Attributes (Ctrl+Alt+V) also arrive as Paste
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(keys(vec![Event::Paste("x".into())], cs), vec![(Key::V, cs)]);
        let ca = Modifiers::COMMAND | Modifiers::ALT;
        assert_eq!(keys(vec![Event::Paste("x".into())], ca), vec![(Key::V, ca)]);
    }

    #[test]
    fn windows_insert_and_delete_variants() {
        // Shift+Delete (Ripple Delete) arrives as Cut on Windows; Shift+Insert as Paste
        assert_eq!(keys(vec![Event::Cut], Modifiers::SHIFT), vec![(Key::Delete, Modifiers::SHIFT)]);
        assert_eq!(keys(vec![Event::Paste("x".into())], Modifiers::SHIFT), vec![(Key::Insert, Modifiers::SHIFT)]);
    }

    #[test]
    fn other_events_are_left_alone() {
        let mut events = vec![Event::Text("a".into()), Event::Copy];
        super::clipboard_events_as_keys(&mut events, Modifiers::COMMAND, false);
        assert_eq!(events.len(), 3);
        assert!(matches!(events[0], Event::Text(_)));
        assert!(matches!(events[1], Event::Copy));
    }

    #[test]
    fn selected_label_text_keeps_copy_and_cut() {
        let c = Modifiers::COMMAND;
        let mut events = vec![Event::Copy, Event::Cut, Event::Paste("x".into())];
        super::clipboard_events_as_keys(&mut events, c, true);
        let keys: Vec<Key> = events.iter().filter_map(|e| if let Event::Key { key, .. } = e { Some(*key) } else { None }).collect();
        assert_eq!(keys, vec![Key::V], "only Paste becomes a key press");
        assert!(matches!(events[0], Event::Copy), "the selection still gets the Copy event");
    }
}

#[cfg(test)]
mod forwarded_key_tests {
    use egui::{Event, Key, Modifiers};

    /// A key a floating native window left over runs the main window's bindings.
    #[test]
    fn forwarded_keys_fire_shortcuts() {
        let mut app = super::FilmcraftApp::new(filmcraft_engine::Session::default());
        app.bindings = super::menus::bindings(&app);
        app.ui.focused = crate::dock::PanelKind::Timeline;
        let shift_backtick = Event::Key { key: Key::Backtick, physical_key: Some(Key::Backtick), pressed: true, repeat: false, modifiers: Modifiers::SHIFT };
        app.handle_forwarded_keys(&egui::Context::default(), vec![Event::Text("~".into()), shift_backtick]);
        assert_eq!(app.ui.keys.maximized, Some(crate::dock::PanelKind::Timeline), "Shift+` maximizes the focused frame");
    }
}

#[cfg(test)]
mod text_focus_shortcut_tests {
    use super::lets_text_field_keep;
    use egui::{Key, Modifiers};

    /// Vietnamese Telex composes diacritics from unmodified letters (`a` + `s` → `á`, `a` + `r` →
    /// `ả`, `a` + `j` → `ạ`), and the editor binds `J`, `Z`, `R`, `A`, `C`, `T`, `K`, `L`, `B`, `N`,
    /// `P`, `V`, `Y`, `U`, `H` as single-key tool shortcuts. While a text field is focused those
    /// keys must reach the field, or no diacritic can ever be typed (#243).
    #[test]
    fn an_unmodified_key_reaches_a_focused_text_field() {
        assert!(lets_text_field_keep(Modifiers::NONE, true), "the IME needs the plain letter keys");
    }

    /// Without a text field the editor keeps its single-key tool shortcuts.
    #[test]
    fn an_unmodified_key_still_fires_without_a_text_field() {
        assert!(!lets_text_field_keep(Modifiers::NONE, false));
    }

    /// A modifier chord is not what a text field or an IME consumes, so it keeps firing either way.
    #[test]
    fn a_modified_chord_still_fires_while_text_is_focused() {
        for m in [Modifiers::COMMAND, Modifiers::CTRL, Modifiers::SHIFT, Modifiers::ALT, Modifiers::COMMAND | Modifiers::SHIFT] {
            assert!(!lets_text_field_keep(m, true), "{m:?} is not an IME key");
        }
    }

    /// The keys a Vietnamese Telex IME needs must be exactly the ones we now hand to the field.
    #[test]
    fn the_telex_trigger_keys_are_left_to_the_field() {
        // s=acute, f=grave, r=hook above, x=tilde, j=dot below, w=horn, z=remove diacritic
        for key in [Key::S, Key::F, Key::R, Key::X, Key::J, Key::W, Key::Z] {
            assert!(lets_text_field_keep(Modifiers::NONE, true), "{key:?} must reach the IME");
        }
        // The letters the editor binds as tools are the ones Telex composes with, so they must be
        // left to the field too: `A` (Track Select Forward), `R` (Rate Stretch), `J` (Shuttle Left),
        // `Z` (Zoom), `C` (Razor), `T` (Type).
        for key in [Key::A, Key::R, Key::J, Key::Z, Key::C, Key::T] {
            assert!(lets_text_field_keep(Modifiers::NONE, true), "{key:?} is a Telex key the tools stole");
        }
    }
}

#[cfg(test)]
mod key_repeat_tests {
    use egui::{Event, Key, Modifiers};

    fn space(repeat: bool, modifiers: Modifiers) -> Event {
        Event::Key { key: Key::Space, physical_key: Some(Key::Space), pressed: true, repeat, modifiers }
    }

    fn fired(events: Vec<Event>) -> Vec<String> {
        let mut app = super::FilmcraftApp::new(filmcraft_engine::Session::default());
        app.bindings = super::menus::bindings(&app);
        app.ui.focused = crate::dock::PanelKind::Timeline;
        let mut input = egui::InputState::default();
        input.events = events;
        app.match_shortcuts(&mut input, false, false, false)
    }

    /// Holding Space sends one press and then OS key repeats: Play/Stop runs once, not once per
    /// repeat, or playback flickers between playing and paused.
    #[test]
    fn held_space_toggles_playback_once() {
        assert_eq!(fired(vec![space(false, Modifiers::NONE), space(true, Modifiers::NONE), space(true, Modifiers::NONE)]), ["playback.toggle"]);
        assert!(fired(vec![space(true, Modifiers::NONE), space(true, Modifiers::NONE)]).is_empty(), "repeats alone start nothing");
    }

    /// A repeat of Shift+Space is swallowed, not handed down to the plain Space binding.
    #[test]
    fn held_shift_space_does_not_fall_through_to_play_stop() {
        assert!(fired(vec![space(true, Modifiers::SHIFT)]).is_empty());
    }

    /// Two shortcuts pressed in one (slow) frame run in the order they were pressed, whatever the
    /// order of their bindings: Shift+D then D ends on D's command last. Before, the more specific
    /// binding always ran first, so Workspace 6 then Workspace 1 in one frame ended on 6.
    #[test]
    fn shortcuts_in_one_frame_run_in_key_order() {
        let key = |k: Key, m: Modifiers| Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m };
        assert_eq!(fired(vec![key(Key::L, Modifiers::SHIFT), key(Key::L, Modifiers::NONE)]), ["playback.slowForward", "playback.forward"]);
        assert_eq!(fired(vec![key(Key::L, Modifiers::NONE), key(Key::L, Modifiers::SHIFT)]), ["playback.forward", "playback.slowForward"]);
    }

    /// Quick taps of one key that land in one slow frame each fire: three taps of → step three
    /// frames. Before, a chord fired once per frame, so on a busy machine taps were lost (15 quick
    /// presses of D in his preset moved the playhead 3 frames).
    #[test]
    fn quick_taps_in_one_frame_all_fire() {
        let right = Event::Key { key: Key::ArrowRight, physical_key: Some(Key::ArrowRight), pressed: true, repeat: false, modifiers: Modifiers::NONE };
        assert_eq!(fired(vec![right.clone(), right.clone(), right]), ["playhead.stepForward"; 3]);
    }

    /// Frame stepping is meant to be held: its repeats keep firing.
    #[test]
    fn held_arrow_keeps_stepping() {
        let right = |repeat| Event::Key { key: Key::ArrowRight, physical_key: Some(Key::ArrowRight), pressed: true, repeat, modifiers: Modifiers::NONE };
        assert_eq!(fired(vec![right(false), right(true)]).len(), 1, "one pass consumes every press of the chord");
        assert_eq!(fired(vec![right(true)]), ["playhead.stepForward"]);
    }
}

#[cfg(test)]
mod exact_modifier_tests {
    use crate::dock::PanelKind;
    use egui::{Event, Key, Modifiers};

    /// What the window reports for Cmd: `mac_cmd` too on a Mac; off a Mac the Ctrl key, which
    /// carries `ctrl` as well (#245).
    fn cmd() -> Modifiers {
        if cfg!(target_os = "macos") { Modifiers::MAC_CMD | Modifiers::COMMAND } else { Modifiers::CTRL | Modifiers::COMMAND }
    }

    /// The binding ids one fresh press of `key` with `modifiers` fires, `panel` focused.
    fn fired(panel: PanelKind, key: Key, modifiers: Modifiers) -> Vec<String> {
        let mut app = super::FilmcraftApp::new(filmcraft_engine::Session::default());
        app.bindings = super::menus::bindings(&app);
        app.ui.focused = panel;
        let mut input = egui::InputState::default();
        input.modifiers = modifiers;
        input.events = vec![Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }];
        app.match_shortcuts(&mut input, false, false, false)
    }

    /// The bug: on a Mac, Ctrl+Opt+Cmd+N ran File ▸ New ▸ Project (Cmd+Opt+N) and its "discard
    /// the open project" path, because egui ignores an extra Control when matching a Cmd chord.
    /// The native menu bar matches key equivalents exactly, so the press reached these bindings.
    #[test]
    fn ctrl_alt_cmd_n_does_not_run_new_project() {
        if cfg!(target_os = "macos") {
            assert!(fired(PanelKind::Timeline, Key::N, cmd() | Modifiers::ALT | Modifiers::CTRL).is_empty());
        }
        assert!(fired(PanelKind::Timeline, Key::N, cmd() | Modifiers::ALT | Modifiers::SHIFT).is_empty(), "nor Cmd+Alt+Shift+N");
    }

    #[test]
    fn cmd_alt_n_still_runs_new_project() {
        assert_eq!(fired(PanelKind::Timeline, Key::N, cmd() | Modifiers::ALT), ["file.newProject"]);
        assert_eq!(fired(PanelKind::Timeline, Key::N, cmd()), ["file.newSequence"]);
    }

    /// An unbound chord with an extra modifier runs nothing instead of a shorter binding.
    #[test]
    fn an_extra_modifier_does_not_fall_through_to_a_shorter_chord() {
        assert!(fired(PanelKind::Timeline, Key::N, cmd() | Modifiers::SHIFT).is_empty(), "Cmd+Shift+N is not New Sequence");
        assert!(fired(PanelKind::Timeline, Key::Space, Modifiers::ALT).is_empty(), "Alt+Space is not Play/Stop");
    }

    /// Chords that name more modifiers still win over the shorter ones on the same key.
    #[test]
    fn specific_chords_still_win() {
        assert_eq!(fired(PanelKind::Timeline, Key::Delete, Modifiers::SHIFT), ["edit.rippleDelete"], "not the Timeline's Clear (#680)");
        assert_eq!(fired(PanelKind::Timeline, Key::Delete, Modifiers::NONE), ["edit.clear"]);
        assert_eq!(fired(PanelKind::Timeline, Key::L, Modifiers::SHIFT), ["playback.slowForward"], "Shift+L shuttles slowly");
        assert_eq!(fired(PanelKind::Timeline, Key::Space, Modifiers::SHIFT), ["playback.inToOutPreroll"]);
    }

    /// Shifted punctuation keeps working: Shift+; arrives as `:`, and Cmd+Shift+= (the `+` key on
    /// US layouts) does what Cmd+= does (#2253).
    #[test]
    fn shifted_punctuation_still_matches() {
        assert_eq!(fired(PanelKind::Timeline, Key::Colon, Modifiers::SHIFT), ["sequence.goToNextGap"]);
        let equals = fired(PanelKind::Timeline, Key::Equals, cmd());
        assert_eq!(equals, ["timeline.increaseVideoHeight"]);
        assert_eq!(fired(PanelKind::Timeline, Key::Plus, cmd() | Modifiers::SHIFT), equals);
        assert_eq!(fired(PanelKind::Timeline, Key::Plus, cmd()), equals);
    }
}

#[cfg(test)]
#[path = "keys_azerty_tests.rs"]
mod keys_azerty_tests;

#[cfg(test)]
mod fork_rescue_key_tests {
    //! Fork: shortcut and clipboard handling rescued from Elias's uncommitted work of Oct 2026
    //! (docs/fork/FEATURES.md).
    use super::FilmcraftApp;
    use crate::dock::PanelKind;
    use crate::menus::{self, ForkClipboard};
    use crate::state::KeyframeRef;
    use egui::{Event, Key, Modifiers};
    use filmcraft_engine::Session;
    use filmcraft_project::ClipId;
    use filmcraft_time::Tick;
    use serde_json::json;

    fn demo() -> FilmcraftApp {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        FilmcraftApp::new(s)
    }

    fn v1(app: &FilmcraftApp, n: usize) -> ClipId {
        app.session.active_sequence().unwrap().video_tracks[0].items[n].id
    }

    fn effects(app: &FilmcraftApp, c: ClipId) -> Vec<String> {
        app.session.active_sequence().unwrap().find_item(c).unwrap().1.effects.iter().map(|e| e.effect.clone()).collect()
    }

    fn index_of(app: &FilmcraftApp, c: ClipId, effect: &str) -> usize {
        effects(app, c).iter().position(|e| e == effect).unwrap()
    }

    /// The selection references of `c`'s Scale keyframes.
    fn scale_keys(app: &FilmcraftApp, c: ClipId) -> Vec<KeyframeRef> {
        let it = app.session.active_sequence().unwrap().find_item(c).unwrap().1;
        let motion = it.effects.iter().position(|e| e.effect == "motion").unwrap();
        let param = &it.effects[motion].params["scale"];
        param.keyframes.iter().map(|k| KeyframeRef { clip: c.0, effect: motion, param: "scale".into(), mask: None, time: k.time }).collect()
    }

    fn add_scale_keys(app: &mut FilmcraftApp, c: ClipId, seconds: &[f64]) {
        let start = app.session.active_sequence().unwrap().find_item(c).unwrap().1.start;
        for sec in seconds {
            app.session.execute("playhead.set", json!({"time": (start + Tick::from_seconds_f64(*sec)).0})).unwrap();
            app.session.execute("effects.addKeyframe", json!({"clip": c.0, "effect": "motion", "param": "scale"})).unwrap();
        }
    }

    fn cmd() -> Modifiers {
        if cfg!(target_os = "macos") { Modifiers::MAC_CMD | Modifiers::COMMAND } else { Modifiers::CTRL | Modifiers::COMMAND }
    }

    fn fired(app: &mut FilmcraftApp, panel: PanelKind, key: Key, modifiers: Modifiers) -> Vec<String> {
        app.bindings = menus::bindings(app);
        app.ui.focused = panel;
        let mut input = egui::InputState::default();
        input.modifiers = modifiers;
        input.events = vec![Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }];
        app.match_shortcuts(&mut input, false, false, false)
    }

    /// Cmd+Alt+V is Paste Attributes, never Paste, in FilmCraft's keys and Elias's. The WIP fixed
    /// this with its own key matching (egui ignored the extra Alt); the exact chord matching
    /// upstream added since (`menus::chord_held`) does it now.
    #[test]
    fn cmd_alt_v_is_paste_attributes_not_paste() {
        let mut app = FilmcraftApp::new(Session::default());
        assert_eq!(fired(&mut app, PanelKind::Timeline, Key::V, cmd() | Modifiers::ALT), ["edit.pasteAttributes"]);
        assert_eq!(fired(&mut app, PanelKind::Timeline, Key::V, cmd()), ["edit.paste"]);
        app.session.shortcuts.load_preset(filmcraft_engine::shortcuts::ELIAS_PRESET).unwrap();
        for panel in [PanelKind::Timeline, PanelKind::Project, PanelKind::EffectControls] {
            assert_eq!(fired(&mut app, panel, Key::V, cmd() | Modifiers::ALT), ["edit.pasteAttributes"], "{panel:?}");
        }
        assert_eq!(fired(&mut app, PanelKind::Timeline, Key::V, Modifiers::SHIFT), ["edit.pasteAttributes"], "his Shift+V still works");
    }

    /// A shortcut that moves the playhead while playing wins over the clock, which used to pull
    /// it straight back: playback goes on from the new spot.
    #[test]
    fn a_shortcut_jump_while_playing_plays_on_from_there() {
        let ctx = egui::Context::default();
        let mut app = demo();
        app.session.set_playhead(Tick::from_seconds_f64(3.0));
        app.set_now_for_test(10.0);
        app.play(1.0);
        // the preroll is over and the clock runs
        app.playback.preroll = None;
        app.playback.anchor_time = 10.0;
        app.set_now_for_test(11.0);
        app.fire_shortcuts(&ctx, vec!["playhead.start".into()]);
        assert!(app.playback.playing, "it keeps playing");
        assert_eq!(app.session.playhead(), Tick::ZERO);
        assert_eq!(app.playback.anchor_tick, Tick::ZERO, "from the new spot");
        assert_eq!(app.playback.anchor_time, 11.0);
    }

    /// Going to an edit point (Up / Down) while playing stops on it, as in Premiere.
    #[test]
    fn going_to_an_edit_point_while_playing_stops_on_it() {
        let ctx = egui::Context::default();
        let mut app = demo();
        app.session.set_playhead(Tick::from_seconds_f64(0.5));
        app.set_now_for_test(10.0);
        app.play(1.0);
        app.playback.preroll = None;
        let before = app.session.playhead();
        app.fire_shortcuts(&ctx, vec!["playhead.nextEdit".into()]);
        let edit = app.session.playhead();
        assert!(edit > before, "it went to the next edit");
        assert!(!app.playback.playing, "and stopped there");
        assert_eq!(app.session.playhead(), edit);
    }

    /// Delete in Effect Controls removes the selected keyframes first, then several effects
    /// selected together (Cmd-click); Motion stays and the clip is never deleted.
    #[test]
    fn delete_in_effect_controls_takes_keyframes_then_the_selected_effects() {
        let ctx = egui::Context::default();
        let mut app = demo();
        let a = v1(&app, 0);
        app.session.execute("timeline.select", json!({"clips": [a.0]})).unwrap();
        add_scale_keys(&mut app, a, &[0.5, 1.0]);
        app.ui.focused = PanelKind::EffectControls;
        app.ui.keyframe_selection = scale_keys(&app, a);
        assert_eq!(app.ui.keyframe_selection.len(), 2);
        app.fire_shortcuts(&ctx, vec!["edit.clear".into()]);
        assert!(scale_keys(&app, a).is_empty(), "the keyframes went");
        assert!(app.ui.keyframe_selection.is_empty());
        assert!(app.session.active_sequence().unwrap().find_item(a).is_some(), "the clip stays");
        for e in ["gaussian_blur", "tint"] {
            app.session.execute("effects.apply", json!({"clips": [a.0], "effect": e})).unwrap();
        }
        app.session.execute("effects.select", json!({"clip": a.0, "effect": "gaussian_blur"})).unwrap();
        app.ui.effect_multi = (a.0, vec![index_of(&app, a, "tint")]);
        app.fire_shortcuts(&ctx, vec!["edit.clear".into()]);
        let left = effects(&app, a);
        assert!(!left.contains(&"gaussian_blur".to_string()) && !left.contains(&"tint".to_string()), "{left:?}");
        assert!(left.contains(&"motion".to_string()));
        assert!(app.session.active_sequence().unwrap().find_item(a).is_some(), "the clip stays");
        app.session.undo();
        assert!(effects(&app, a).contains(&"tint".to_string()), "one undo brings both back");
        assert!(effects(&app, a).contains(&"gaussian_blur".to_string()));
    }

    /// Copy in Effect Controls copies the selected effect (or the selected keyframes), Paste puts
    /// it on the selected clips; a timeline Copy goes back to copying clips. The menus enable Copy
    /// and Paste for these.
    #[test]
    fn copy_and_paste_go_to_effects_and_keyframes() {
        let ctx = egui::Context::default();
        let mut app = demo();
        let (a, b) = (v1(&app, 0), v1(&app, 1));
        app.session.execute("effects.apply", json!({"clips": [a.0], "effect": "tint"})).unwrap();
        app.session.execute("timeline.select", json!({"clips": [a.0]})).unwrap();
        app.session.execute("effects.select", json!({"clip": a.0, "effect": "tint"})).unwrap();
        app.ui.focused = PanelKind::EffectControls;
        assert_eq!(menus::fork_clipboard_route(&app, "edit.copy"), Some(ForkClipboard::CopyEffects));
        assert!(menus::menu_items(&app).iter().any(|i| i.id == "edit.copy" && i.enabled));
        menus::invoke(&mut app, &ctx, "edit.copy", json!({})).unwrap();
        assert!(app.session.state.effect_clipboard.is_some());
        app.session.execute("timeline.select", json!({"clips": [b.0]})).unwrap();
        app.ui.focused = PanelKind::Timeline;
        assert_eq!(menus::fork_clipboard_route(&app, "edit.paste"), Some(ForkClipboard::PasteEffects));
        assert!(menus::menu_items(&app).iter().any(|i| i.id == "edit.paste" && i.enabled));
        let clips = app.session.active_sequence().unwrap().video_tracks[0].items.len();
        menus::invoke(&mut app, &ctx, "edit.paste", json!({})).unwrap();
        assert!(effects(&app, b).contains(&"tint".to_string()), "Paste put the effect on B");
        assert_eq!(app.session.active_sequence().unwrap().video_tracks[0].items.len(), clips, "and pasted no clip");
        // selected keyframes win over the selected effect
        add_scale_keys(&mut app, a, &[0.5]);
        app.session.execute("timeline.select", json!({"clips": [a.0]})).unwrap();
        app.session.execute("effects.select", json!({"clip": a.0, "effect": "tint"})).unwrap();
        app.ui.focused = PanelKind::EffectControls;
        app.ui.keyframe_selection = scale_keys(&app, a);
        assert_eq!(menus::fork_clipboard_route(&app, "edit.copy"), Some(ForkClipboard::CopyKeyframes));
        menus::invoke(&mut app, &ctx, "edit.copy", json!({})).unwrap();
        assert_eq!(app.session.state.keyframe_clipboard.len(), 1);
        assert!(app.session.state.effect_clipboard.is_none());
        assert_eq!(menus::fork_clipboard_route(&app, "edit.paste"), Some(ForkClipboard::PasteKeyframes));
        // a timeline Copy copies clips again and forgets the effects and keyframes
        app.ui.focused = PanelKind::Timeline;
        app.ui.keyframe_selection.clear();
        menus::invoke(&mut app, &ctx, "edit.copy", json!({})).unwrap();
        assert!(app.session.state.keyframe_clipboard.is_empty() && app.session.state.effect_clipboard.is_none());
        assert!(!app.session.state.clipboard.is_empty(), "the clip is on the clipboard");
        assert_eq!(menus::fork_clipboard_route(&app, "edit.paste"), None);
        // automation's engine.execute keeps the engine's own Copy
        app.ui.focused = PanelKind::EffectControls;
        app.engine_call = true;
        menus::invoke_command(&mut app, &ctx, "edit.copy", json!({})).unwrap();
        app.engine_call = false;
        assert!(app.session.state.effect_clipboard.is_none());
    }
}
