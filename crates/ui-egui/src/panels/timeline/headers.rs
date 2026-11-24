use super::layout::Row;
use super::menus::{run_track_menu, track_column_menu, track_header_popup};
use super::{
    Align2, Color32, CursorIcon, FilmcraftApp, Icon, MASTER_H, Rect, Sense, Sequence, Stroke, StrokeKind, TRACK_HEADER_TINT, Tokens, TrackKind, Value, json,
    label_color, pos2, vec2,
};

/// A Premiere track-header button (patch / target): highlight-blue fill when on, full track height.
struct PatchButton<'a> {
    rect: Rect,
    clip: Rect,
    label: &'a str,
    active: bool,
    show_inactive: bool,
    id: egui::Id,
    tokens: &'a Tokens,
}

fn patch_button(ui: &mut egui::Ui, button: PatchButton<'_>) -> egui::Response {
    let PatchButton { rect: r, clip, label, active: on, show_inactive: show_off, id, tokens: t } = button;
    let resp = ui.interact(r.intersect(clip), id, Sense::click());
    let p = ui.painter().with_clip_rect(clip);
    if on {
        p.rect_filled(r, 2.0, t.track_target);
        p.text(r.center(), Align2::CENTER_CENTER, label, Tokens::semibold(10.0), Color32::from_rgb(0xeb, 0xeb, 0xeb));
    } else if show_off {
        if resp.hovered() {
            p.rect_filled(r, 2.0, t.hover);
        }
        p.text(r.center(), Align2::CENTER_CENTER, label, Tokens::semibold(10.0), t.text_dim);
    } else if resp.hovered() {
        p.rect_stroke(r, 2.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
    }
    resp
}

/// Draw only the visible track headers, including colour label, targeting, lock and header controls clipped to each row.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_headers(app: &mut FilmcraftApp, ui: &mut egui::Ui, seq: &Sequence, rows: &[Row], rect: Rect, vclip: Rect, aclip: Rect, t: &Tokens) {
    let hw = app.ui.timeline.header_w;
    let tg = app.session.targeting();
    let mut actions: Vec<(String, Value)> = Vec::new();
    let mut vo_action = None;
    // a command picked in a track header's menu, run after the headers are drawn
    let mut header_menu: Option<(String, Value)> = None;
    // right-click on the empty part of the header column (above the top video track, below the last
    // audio track) offers the dialogs; each track's header, added after it, keeps its own menu
    let column = Rect::from_min_max(pos2(rect.min.x, vclip.min.y), pos2(rect.min.x + hw, aclip.max.y));
    let column_resp = ui.interact(column, egui::Id::unique("hdr-column-menu"), Sense::click());
    column_resp.context_menu(|ui| track_column_menu(app, ui, &mut header_menu));
    for r in rows {
        let Some(tr) = seq.track(r.track) else { continue };
        let clip_rect = if r.kind == TrackKind::Video { vclip } else { aclip };
        let hrect = Rect::from_min_max(pos2(rect.min.x, r.rect.min.y), pos2(rect.min.x + hw, r.rect.max.y));
        let visible = hrect.intersect(clip_rect);
        if visible.height() <= 0.0 {
            continue;
        }
        let p = ui.painter().with_clip_rect(visible);
        p.rect_filled(hrect, 0.0, t.tl_header_bg);
        let label = format!("{}{}", if r.kind == TrackKind::Video { "V" } else { "A" }, r.index + 1);
        // right-click anywhere on the header: add or delete tracks, here or through the dialogs of
        // Sequence ▸ Add Tracks… / Delete Tracks… (#1117). Added before the colour strip and the
        // buttons so they win where they overlap; a right-click on one still opens the menu, since it
        // takes only the click. Automation ids `timeline.track.<V1|A1…>.menu.<item>`.
        track_header_popup(app, ui, visible, &label, r.track, r.kind == TrackKind::Video, &mut header_menu);
        // 0. colour label (#1186): a tint over the header, and the strip at its left edge, which
        // opens the colour menu
        let strip = Rect::from_min_max(hrect.min, pos2(hrect.min.x + 9.0, hrect.max.y));
        if let Some(l) = tr.label {
            let c = label_color(app, l);
            p.rect_filled(hrect, 0.0, c.gamma_multiply(TRACK_HEADER_TINT));
            p.rect_filled(Rect::from_min_max(strip.min, pos2(strip.min.x + 5.0, strip.max.y)), 0.0, c);
        }
        let cresp = ui.interact(strip.intersect(visible), egui::Id::unique(("trackColor", r.track.0)), Sense::click()).on_hover_text(tl!("Track Color"));
        app.auto.add(&format!("timeline.track.{}{}.color", if r.kind == TrackKind::Video { "V" } else { "A" }, r.index + 1), strip, "Track Color");
        if cresp.hovered() && tr.label.is_none() {
            p.rect_filled(Rect::from_min_max(strip.min, pos2(strip.min.x + 5.0, strip.max.y)), 0.0, t.hover);
        }
        egui::Popup::menu(&cresp).show(|ui| {
            let prefix = format!("timeline.track.{}{}.color", if r.kind == TrackKind::Video { "V" } else { "A" }, r.index + 1);
            let none = ui.selectable_label(tr.label.is_none(), tl!("None"));
            app.auto.add(&format!("{prefix}.None"), none.rect, "None");
            if none.clicked() {
                actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "label": ""})));
                ui.close();
            }
            // the user's label names and colours, as in Edit ▸ Label
            let labels = app.session.prefs.labels.clone();
            for l in filmcraft_project::Label::ALL {
                if crate::menus::label_choice(ui, &mut app.auto, &labels, l, &prefix).clicked() {
                    actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "label": l.name()})));
                    ui.close();
                }
            }
        });
        p.line_segment([pos2(hrect.min.x, hrect.max.y - 0.5), pos2(hrect.max.x, hrect.max.y - 0.5)], Stroke::new(1.0, t.separator));
        if r.kind == TrackKind::Video && r.index + 1 == seq.video_tracks.len() {
            p.line_segment([pos2(hrect.min.x, hrect.min.y + 0.5), pos2(hrect.max.x, hrect.min.y + 0.5)], Stroke::new(1.0, t.separator));
        }
        let btn_rect = |x0: f32| Rect::from_min_max(pos2(hrect.min.x + x0, hrect.min.y + 1.0), pos2(hrect.min.x + x0 + 24.0, hrect.max.y - 2.0));
        // 1. source patch (absent when unpatched)
        let patched = if r.kind == TrackKind::Video { tg.video_dest == Some(r.track) } else { tg.audio_dest == Some(r.track) };
        let pr = btn_rect(13.0);
        app.auto.add(&format!("timeline.track.{label}.sourcePatch"), pr, "Source patch");
        if patch_button(
            ui,
            PatchButton {
                rect: pr,
                clip: visible,
                label: &label,
                active: patched,
                show_inactive: false,
                id: egui::Id::unique(("patch", r.track.0)),
                tokens: t,
            },
        )
        .clicked()
        {
            actions.push(("timeline.setTargeting".into(), json!({"track": r.track.0, "sourcePatch": !patched})));
        }
        // 2. track lock
        let small = |x: f32, y: f32| Rect::from_center_size(pos2(hrect.min.x + x, y), vec2(18.0, 18.0));
        let lock_r = small(49.0, hrect.center().y);
        let lresp = crate::widgets::icon_toggle(
            ui,
            lock_r.intersect(visible),
            if tr.locked { Icon::Lock } else { Icon::Unlock },
            true,
            t,
            egui::Id::unique(("locked", r.track.0)),
            Some(if tr.locked { t.icon_active } else { t.text_dim }),
        );
        app.auto.add(&format!("timeline.track.{label}.locked"), lock_r, "Toggle Track Lock");
        if lresp.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "locked": !tr.locked})));
        }
        if tr.locked {
            // diagonal hatch over locked lanes is drawn by the lane painter; here a subtle tint
            p.rect_filled(Rect::from_min_max(pos2(hrect.max.x - 4.0, hrect.min.y), hrect.max), 0.0, t.pressed);
        }
        // 3. target
        let targeted = tg.targeted.contains(&r.track);
        let trr = btn_rect(61.0);
        app.auto.add(&format!("timeline.track.{label}.target"), trr, "Toggle track targeting");
        if patch_button(
            ui,
            PatchButton {
                rect: trr,
                clip: visible,
                label: &label,
                active: targeted,
                show_inactive: true,
                id: egui::Id::unique(("target", r.track.0)),
                tokens: t,
            },
        )
        .clicked()
        {
            actions.push(("timeline.setTargeting".into(), json!({"track": r.track.0, "targeted": !targeted})));
        }
        // 4. upper line icons
        header_line_buttons(app, ui, seq, r, tr, visible, hrect, &label, t, &mut actions, &mut vo_action);
        // resize track height by dragging the header's bottom edge, or the outer edge of the top video
        // track or the last audio track, which also reaches into the empty space past it
        let header_column = Rect::from_min_max(pos2(hrect.min.x, clip_rect.min.y), pos2(hrect.max.x, clip_rect.max.y));
        let last_audio = r.kind == TrackKind::Audio && r.index + 1 == seq.audio_tracks.len();
        let bottom = Rect::from_min_max(pos2(hrect.min.x, hrect.max.y - 3.0), pos2(hrect.max.x, hrect.max.y + 2.0));
        let top = (r.kind == TrackKind::Video && r.index + 1 == seq.video_tracks.len())
            .then(|| ("resizeTop", Rect::from_min_max(pos2(hrect.min.x, hrect.min.y - 2.0), pos2(hrect.max.x, hrect.min.y + 3.0)).intersect(header_column)));
        for (name, edge) in std::iter::once(("resize", bottom.intersect(if last_audio { header_column } else { visible }))).chain(top) {
            if edge.height() <= 0.0 {
                continue;
            }
            app.auto.add(&format!("timeline.track.{label}.{name}"), edge, "Drag to change the track height");
            let eresp = ui.interact(edge, egui::Id::unique(("trackh", name, r.track.0)), Sense::drag());
            if eresp.hovered() || eresp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
            }
            if eresp.dragged() {
                let d = eresp.drag_delta().y * if r.kind == TrackKind::Video { -1.0 } else { 1.0 };
                let h = if r.kind == TrackKind::Video { &mut app.ui.timeline.video_track_h } else { &mut app.ui.timeline.audio_track_h };
                *h = (*h + d).clamp(22.0, 220.0);
            }
        }
        let resp = ui.interact(
            Rect::from_min_max(pos2(hrect.min.x + 90.0, hrect.min.y + 26.0), hrect.max).intersect(visible),
            egui::Id::unique(("hdr", r.track.0)),
            Sense::click(),
        );
        // (a double-click on the name renames the track instead, see `track_name`)
        if resp.double_clicked() && !name_double_clicked(ui, hrect, visible, r.kind) {
            let h = if r.kind == TrackKind::Video { &mut app.ui.timeline.video_track_h } else { &mut app.ui.timeline.audio_track_h };
            *h = if *h < 50.0 { 64.0 } else { 30.0 };
        }
        // 5. the track name, after the header's own double-click area, so a double-click on the
        // name renames instead of toggling the height
        track_name(app, ui, r, tr, (hrect, visible), &label, &mut actions);
    }
    // a rename whose track went away (deleted, undone, another sequence opened) ends
    if app.ui.timeline.rename_track.as_ref().is_some_and(|rn| seq.track(filmcraft_project::TrackId(rn.track)).is_none()) {
        app.ui.timeline.rename_track = None;
    }
    // column separator
    ui.painter().line_segment([pos2(rect.min.x + hw - 0.5, vclip.min.y), pos2(rect.min.x + hw - 0.5, aclip.max.y + MASTER_H)], Stroke::new(1.0, t.separator));
    for (cmd, params) in actions {
        if let Err(e) = app.session.execute(&cmd, params) {
            app.ui.status = e.to_string();
        }
    }
    run_track_menu(app, ui, header_menu);
    if let Some(a) = vo_action {
        crate::panels::voiceover::run(app, &ui.ctx().clone(), a);
    }
}

/// A track header's name (#654): on the lower line of a tall header, after the buttons of a short
/// one when there is room, cut with "…" and whole on hover. A double-click on it, or the header
/// menu's Rename…, edits it in place ([`rename_field`]).
fn track_name(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    r: &Row,
    tr: &filmcraft_project::Track,
    (hrect, visible): (Rect, Rect),
    label: &str,
    actions: &mut Vec<(String, Value)>,
) {
    let name_rect = track_name_rect(hrect, r.kind);
    if app.ui.timeline.rename_track.as_ref().is_some_and(|rn| rn.track == r.track.0) {
        // a short header without room for the name edits it over its upper line
        let field = name_rect.unwrap_or_else(|| Rect::from_min_max(pos2(hrect.min.x + 90.0, hrect.min.y), pos2(hrect.max.x - 4.0, hrect.max.y)));
        rename_field(app, ui, field.intersect(visible), r.track, label, actions);
        return;
    }
    let Some(nr) = name_rect.map(|nr| nr.intersect(visible)).filter(|nr| nr.width() > 0.0 && nr.height() > 0.0) else { return };
    let dim = app.tokens.text_dim;
    let galley = elided(ui, &tr.name, Tokens::ui(11.0), dim, nr.width());
    let cut = galley.size().x + 0.5 < ui.fonts_mut(|f| f.layout_no_wrap(tr.name.clone(), Tokens::ui(11.0), dim)).size().x;
    ui.painter().with_clip_rect(visible).galley(pos2(nr.min.x, nr.center().y - galley.size().y / 2.0), galley, dim);
    app.auto.add(&format!("timeline.track.{label}.name"), nr, &tr.name);
    let nresp = crate::widgets::accessible_name(
        ui.interact(nr, egui::Id::unique(("trackName", r.track.0)), Sense::click()),
        format!("{} {}", tl!("Track name"), tr.name),
    );
    let nresp = if cut { nresp.on_hover_text(&tr.name) } else { nresp.on_hover_text(tl!("Double-click to rename the track")) };
    if nresp.double_clicked() || name_double_clicked(ui, hrect, visible, r.kind) {
        app.ui.timeline.rename_track = Some(crate::state::TrackRename { track: r.track.0, text: tr.name.clone(), focused: false });
    }
}

/// Whether a double-click happened on the name of the header at `hrect`. Read from the pointer
/// rather than a widget, as the name sits inside the header's own double-click area (which
/// toggles the track height) and the two clicks may arrive in one frame.
fn name_double_clicked(ui: &egui::Ui, hrect: Rect, visible: Rect, kind: TrackKind) -> bool {
    let Some(nr) = track_name_rect(hrect, kind).map(|nr| nr.intersect(visible)) else { return false };
    ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary) && i.pointer.interact_pos().is_some_and(|p| nr.contains(p)))
}

/// Where a track header shows its name: the lower line of a tall header, else the rest of the
/// upper line after the buttons, if at least a short word fits there.
fn track_name_rect(hrect: Rect, kind: TrackKind) -> Option<Rect> {
    if hrect.height() >= 40.0 {
        return Some(Rect::from_min_max(pos2(hrect.min.x + 94.0, hrect.min.y + 26.0), pos2(hrect.max.x - 6.0, (hrect.min.y + 42.0).min(hrect.max.y - 2.0))));
    }
    // past the last upper-line button: output toggle (video) or automation (audio)
    let x0 = hrect.min.x + if kind == TrackKind::Video { 140.0 } else { 204.0 };
    (hrect.max.x - 6.0 - x0 >= 24.0).then(|| Rect::from_min_max(pos2(x0, hrect.min.y + 2.0), pos2(hrect.max.x - 6.0, hrect.max.y - 2.0)))
}

/// `text` on one line, cut to `max_width` with a trailing "…".
fn elided(ui: &egui::Ui, text: &str, font: egui::FontId, color: Color32, max_width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap.max_width = max_width.max(0.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The in-place track name field (automation id `timeline.track.<V1|A1…>.rename`). It takes the
/// keyboard focus with its text selected; Enter or a click elsewhere renames the track with
/// `timeline.setTrack` (one undo step), Escape or an empty name keeps the old one.
fn rename_field(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, track: filmcraft_project::TrackId, label: &str, actions: &mut Vec<(String, Value)>) {
    let Some((mut text, focused)) = app.ui.timeline.rename_track.as_ref().map(|rn| (rn.text.clone(), rn.focused)) else { return };
    let rect = if rect.height() < 18.0 { Rect::from_center_size(rect.center(), vec2(rect.width(), 18.0)) } else { rect };
    let id = egui::Id::unique(("trackRenameField", track.0));
    let resp = crate::widgets::accessible_name(
        ui.put(rect, egui::TextEdit::singleline(&mut text).id(id).font(Tokens::ui(11.0)).margin(vec2(3.0, 1.0))),
        tl!("Rename track"),
    );
    app.auto.add(&format!("timeline.track.{label}.rename"), rect, "Rename track");
    // the first frame: take the focus and select the whole name, so typing replaces it
    if !focused {
        if let Some(rn) = app.ui.timeline.rename_track.as_mut() {
            rn.focused = true;
        }
        resp.request_focus();
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
        state.store(ui.ctx(), id);
        ui.ctx().request_repaint();
    }
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    // a field that never got the focus still ends at a click elsewhere
    let clicked_elsewhere = focused && !resp.has_focus() && !resp.hovered() && ui.input(|i| i.pointer.any_pressed());
    let done = escape || resp.lost_focus() || clicked_elsewhere;
    if !done {
        if let Some(rn) = app.ui.timeline.rename_track.as_mut() {
            rn.text = text;
        }
        return;
    }
    app.ui.timeline.rename_track = None;
    let name = text.trim();
    let old = app.session.active_sequence().and_then(|q| q.track(track)).map(|tr| tr.name.clone());
    if !escape && !name.is_empty() && old.as_deref() != Some(name) {
        actions.push(("timeline.setTrack".into(), json!({"track": track.0, "name": name})));
    }
}

/// A track header's upper line: sync-lock, then output enable for a video track, or mute,
/// solo, voiceover and automation for an audio track.
#[allow(clippy::too_many_arguments)]
fn header_line_buttons(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    seq: &Sequence,
    r: &Row,
    tr: &filmcraft_project::Track,
    visible: Rect,
    hrect: Rect,
    label: &str,
    t: &Tokens,
    actions: &mut Vec<(String, Value)>,
    vo_action: &mut Option<crate::panels::voiceover::Action>,
) {
    let upper_y = hrect.min.y + (16.0f32).min(hrect.height() / 2.0);
    let small = |x: f32, y: f32| Rect::from_center_size(pos2(hrect.min.x + x, y), vec2(18.0, 18.0));
    let mut x = 102.0;
    let sr = small(x, upper_y);
    let sresp =
        crate::widgets::icon_toggle(ui, sr.intersect(visible), Icon::SyncLock, tr.sync_lock, t, egui::Id::unique(("syncLock", r.track.0)), Some(t.text_dim));
    app.auto.add(&format!("timeline.track.{label}.syncLock"), sr, "Toggle Sync Lock");
    if sresp.clicked() {
        actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "syncLock": !tr.sync_lock})));
    }
    x += 24.0;
    if r.kind == TrackKind::Video {
        let er = small(x, upper_y);
        let eresp = crate::widgets::icon_toggle(
            ui,
            er.intersect(visible),
            if tr.enabled { Icon::Eye } else { Icon::EyeOff },
            true,
            t,
            egui::Id::unique(("enabled", r.track.0)),
            Some(t.text_dim),
        );
        app.auto.add(&format!("timeline.track.{label}.enabled"), er, "Toggle Track Output");
        if eresp.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "enabled": !tr.enabled})));
        }
    } else {
        let mr = Rect::from_center_size(pos2(hrect.min.x + x, upper_y), vec2(14.0, 14.0));
        let mresp = crate::widgets::letter_toggle_clipped(
            ui,
            mr,
            visible,
            "M",
            tr.muted,
            Color32::from_rgb(0x2d, 0x9d, 0x78),
            t,
            egui::Id::unique(("mute", r.track.0)),
        );
        app.auto.add(&format!("timeline.track.{label}.muted"), mr, "Mute Track");
        if mresp.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "muted": !tr.muted})));
        }
        let s2 = Rect::from_center_size(pos2(hrect.min.x + x + 20.0, upper_y), vec2(14.0, 14.0));
        let so =
            crate::widgets::letter_toggle_clipped(ui, s2, visible, "S", tr.solo, Color32::from_rgb(0xf0, 0xf0, 0x4f), t, egui::Id::unique(("solo", r.track.0)));
        app.auto.add(&format!("timeline.track.{label}.solo"), s2, "Solo Track");
        if so.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "solo": !tr.solo})));
        }
        let vr = small(x + 42.0, upper_y);
        if let Some(a) = crate::panels::voiceover::header_button(app, ui, r.track, vr, visible, label, t) {
            *vo_action = Some(a);
        }
        let kr = small(x + 64.0, upper_y);
        crate::panels::timeline_automation::header_button(app, ui, seq, r, kr, visible, label, t);
    }
}
