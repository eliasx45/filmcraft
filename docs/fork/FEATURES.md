# Fork features

Features of Elias's fork of storytold/filmcraft that upstream does not have. Each one names the
commands it adds or changes and the tests that cover it. The keyboard preset and user profile are
described in [elias-shortcuts.md](elias-shortcuts.md).

## Rescued work of 20–22 Oct 2026

These were never committed: they lived in the main worktree's uncommitted changes, from which the
FilmCraft.app build of 2 Nov 2026 was made. They were saved on `rescue/main-uncommitted-oct20-22`
and ported onto the integration branch (`fc/rescue-port`).

### Effect Controls

| Feature | How | Commands | Tests |
|---|---|---|---|
| Copy / Paste Effect | Select an effect (Cmd-click or Shift-click adds more) and Copy; Paste puts them on the selected clips, from the Timeline or Effect Controls. Fixed effects (Motion, Opacity, Volume…) replace the target's; other effects are added. Keyframes are retimed to the target as Paste Attributes does. Only clips on the same kind of track take them. One undo step. | `effects.copy`, `effects.paste` | `fork_rescue_tests::copy_effect_pastes_onto_the_selected_clips_in_one_undo_step`, `copy_effect_takes_the_selected_effect`; `fork_rescue_key_tests::copy_and_paste_go_to_effects_and_keyframes` |
| Copy / Paste Keyframes | With keyframes selected, Copy takes them (they win over the selected effect, as in Premiere). Paste puts the earliest at the playhead on the selected clips' same effect, keeping the spacing in timeline time, the values and the interpolation. | `effects.copyKeyframes`, `effects.pasteKeyframes` | `fork_rescue_tests::copied_keyframes_paste_at_the_playhead_with_their_spacing`; `fork_rescue_key_tests::copy_and_paste_go_to_effects_and_keyframes` |
| Delete Keyframes | Delete (Clear or Ripple Delete) with keyframes selected removes them, in one undo step, and never the clip. | `effects.deleteKeyframes` | `fork_rescue_tests::delete_keyframes_is_one_undo_step`; `fork_rescue_key_tests::delete_in_effect_controls_takes_keyframes_then_the_selected_effects` |
| Move Effect | Drag an added effect's header up or down to change the order effects apply in; a line shows where it lands. Fixed effects stay first and do not move. | `effects.reorder` | `fork_rescue_tests::move_effect_reorders_added_effects_only` |
| Remove several effects | Cmd-click / Shift-click selects several effects; Delete removes them in one undo step (fixed effects stay). | `effects.removeMany` | `fork_rescue_tests::remove_effects_keeps_the_fixed_ones`; `fork_rescue_key_tests::delete_in_effect_controls_takes_keyframes_then_the_selected_effects` |
| Moving keyframes left outside the clip | A keyframe outside the clip's visible range (on its Out point, or left there by a trim) can be dragged back into the range instead of refusing to move. | `effects.moveKeyframes` (changed) | `keyframe_move::tests::keys_past_the_visible_range_move_back_into_it` |

All seven new commands are covered by `fork_rescue_tests::effect_clipboard_commands_survive_hostile_parameters`.

### Timeline

| Feature | How | Commands | Tests |
|---|---|---|---|
| Trim several selected clips | Dragging an edge of one of several selected clips trims the same edge of all of them by one delta, as one undo step (a ripple trim stays on its edit point; Alt still leaves linked partners alone). | `timeline.trim` `clips` | `trim_tests::trim_with_clips_trims_every_selected_clip` |
| Nudge onto a new track | Alt+Up past the top video track, or Alt+Down past the bottom audio track, adds a track there for the clips, in one undo step. | `timeline.nudgeUp` / `timeline.nudgeDown` (changed) | `keyboard_tests::nudge_past_the_outermost_track_adds_one_in_one_undo_step` |
| Centred transitions stay centred | Dragging an end of a Center at Cut transition moves both ends, so it stays centred, in the Timeline and in Effect Controls. | `edit::transitions::drag_span` | `filmcraft-edit` `transitions::tests::dragging_a_transition`; `transitions_ui::dragging_a_transition_end_or_middle`, `transitions_ui::transition_timeline_in_effect_controls`; with upstream's snapping (#4328): `timeline_transition_snap_ui::dragging_a_transition_snaps_its_edges_to_the_playhead` |
| Marquee keeps its corner on zoom | Zooming out with `-` while dragging a selection box keeps its corner on the clips it began on. Upstream now anchors the box in time (#3563); the fork keeps the test and clips the box to the tracks. | — | `timeline_marquee_ui::zooming_out_mid_drag_keeps_the_clips_the_box_began_on` |
| Jumping while playing | A shortcut that moves the playhead during playback wins over the clock: going to an edit point (Up / Down, Shift+Up / Shift+Down) stops on it, other jumps play on from the new spot. | — | `fork_rescue_key_tests::a_shortcut_jump_while_playing_plays_on_from_there`, `going_to_an_edit_point_while_playing_stops_on_it` |

### Project panel

| Feature | How | Commands | Tests |
|---|---|---|---|
| Copy / Paste project items | Copy in the Project panel copies the selected items; Paste makes copies with the same names in the bins they are in (Duplicate adds " Copy"). Media copied to the system clipboard afterwards still wins. | `edit.duplicate` `keepNames` | `fork_rescue_tests::project_paste_keeps_names_and_bins`; `project_panel_ui::copy_and_paste_in_the_project_panel_copy_items` |
| Double-click renames | A double-click on an item's name renames it at once (like Enter); a double-click on its thumbnail or another column still opens it. The rename field's text is centred vertically like the name. | — | `project_panel_ui::double_clicking_a_name_renames_and_another_column_opens` |

### Keyboard (Elias Premiere (AZERTY) preset)

| Feature | Keys | Tests |
|---|---|---|
| Ease In / Ease Out on unshifted & / é too | `Physical+1` / `Physical+2` in Effect Controls, besides ⇧& / ⇧é | `shortcuts_tests::elias_preset_preserves_azerty_positions_and_windows_undo`, `keys_azerty_tests::every_elias_key_fires_its_command_on_abc_azerty` |
| Paste Attributes on ⌘⌥V too | `Cmd+Alt+V` besides his Shift+V | `shortcuts_tests::elias_preset_preserves_azerty_positions_and_windows_undo`, `fork_rescue_key_tests::cmd_alt_v_is_paste_attributes_not_paste` |
