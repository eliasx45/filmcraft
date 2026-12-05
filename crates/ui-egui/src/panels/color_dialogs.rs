//! Colour dialogs: Clip ▸ Modify ▸ Interpret Footage… (Frame Rate, Color Management) and Sequence ▸
//! Color Management… (working space, wide gamut, Auto Tone Map Media). Each applies one engine
//! command on OK, so it is a single undo step. Automation ids: `colorDialog.frameRate.file`,
//! `colorDialog.frameRate.assume`, `colorDialog.frameRate.value`, `colorDialog.space.<id>`,
//! `colorDialog.working.<id>`, `colorDialog.wideGamut`, `colorDialog.autoToneMap`,
//! `colorDialog.ok`, `colorDialog.cancel`.

use filmcraft_color::{ColorSpace, WorkingSpace};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::state::ColorDialog;

pub fn open_interpret(app: &mut FilmcraftApp, params: &Value) {
    let items: Vec<u64> = match params.get("items").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_u64).collect(),
        None => {
            let s = &app.session;
            let mut v: Vec<u64> = s.state.project_selection.iter().map(|i| i.0).collect();
            if v.is_empty()
                && let Some(q) = s.active_sequence()
            {
                v = s.state.selection.iter().filter_map(|c| q.find_item(*c).map(|(_, it)| it.item.0)).collect();
                v.dedup();
            }
            v
        }
    };
    let current = items
        .first()
        .and_then(|i| app.session.execute("media.colorInfo", json!({"item": i})).ok())
        .and_then(|v| v["override"].as_str().map(str::to_string))
        .unwrap_or_else(|| "auto".into());
    // the first item's assumed frame rate, if it has one
    let rate = items
        .first()
        .and_then(|i| app.session.project.item(filmcraft_project::ItemId(*i)))
        .and_then(|it| it.as_media())
        .and_then(|m| m.conform_rate())
        .map(|r| fps_text(r.as_f64()));
    app.ui.color_dialog = Some(ColorDialog::Interpret { items, color_space: current, frame_rate: rate.clone(), opened_rate: rate });
}

/// Frames per second as typed in the dialog: up to three decimals, no trailing zeros.
fn fps_text(fps: f64) -> String {
    let s = format!("{fps:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The Frame Rate section of Interpret Footage: the file's rate, or one to assume instead
/// (`colorDialog.frameRate.file`, `colorDialog.frameRate.assume`, `colorDialog.frameRate.value`).
/// Greyed out when none of the items has a picture whose rate can change.
fn frame_rate_section(app: &mut FilmcraftApp, ui: &mut egui::Ui, items: &[u64], frame_rate: &mut Option<String>) {
    let (movable, file_rate) = {
        let media: Vec<&filmcraft_project::MediaClip> =
            items.iter().filter_map(|i| app.session.project.item(filmcraft_project::ItemId(*i))).filter_map(|it| it.as_media()).collect();
        (
            media.iter().any(|m| filmcraft_media::conform::can_conform(&m.info, m.info.frame_rate())),
            media.first().filter(|m| m.info.video.is_some()).map(|m| fps_text(m.info.frame_rate().as_f64())),
        )
    };
    ui.label(egui::RichText::new(tl!("Frame Rate")).strong());
    ui.add_enabled_ui(movable, |ui| {
        let file_label = match &file_rate {
            Some(r) => tlf!("Use frame rate from file: {r} fps", r),
            None => tl!("Use frame rate from file").to_string(),
        };
        if radio(app, ui, "colorDialog.frameRate.file", frame_rate.is_none(), &file_label) {
            *frame_rate = None;
        }
        ui.horizontal(|ui| {
            if radio(app, ui, "colorDialog.frameRate.assume", frame_rate.is_some(), tl!("Assume this frame rate:")) && frame_rate.is_none() {
                *frame_rate = Some(file_rate.clone().unwrap_or_else(|| "24".into()));
            }
            let mut text = frame_rate.clone().unwrap_or_else(|| file_rate.clone().unwrap_or_default());
            let r = crate::widgets::accessible_name(ui.add(egui::TextEdit::singleline(&mut text).desired_width(70.0)), tl!("Assumed frame rate"));
            app.auto.add("colorDialog.frameRate.value", r.rect, "Assumed frame rate");
            if r.changed() {
                *frame_rate = Some(text);
            }
            ui.label(tl!("fps"));
        });
    });
    if !movable {
        ui.label(egui::RichText::new(tl!("Only video footage can play at another frame rate.")).small());
    }
    ui.add_space(6.0);
}

pub fn open_sequence(app: &mut FilmcraftApp) {
    let c = app.session.active_sequence().map(|q| q.settings.color).unwrap_or(filmcraft_color::ColorPipeline::REC709);
    app.ui.color_dialog = Some(ColorDialog::Sequence {
        working_space: c.working.id().into(),
        wide_gamut: c.wide_gamut,
        auto_tone_map: c.auto_tone_map,
        hlg_sdr: c.hlg_sdr.id().into(),
    });
}

fn radio(app: &mut FilmcraftApp, ui: &mut egui::Ui, id: &str, selected: bool, label: &str) -> bool {
    let r = ui.radio(selected, label);
    app.auto.add(id, r.rect, label);
    r.clicked()
}

fn buttons(app: &mut FilmcraftApp, ui: &mut egui::Ui) -> (bool, bool) {
    let mut out = (false, false);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let c = ui.button(tl!("Cancel"));
        app.auto.add("colorDialog.cancel", c.rect, "Cancel");
        let o = ui.button(tl!("OK"));
        app.auto.add("colorDialog.ok", o.rect, "OK");
        out = (o.clicked(), c.clicked());
    });
    out
}

pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Some(mut d) = app.ui.color_dialog.clone() else { return };
    let mut open = true;
    let mut apply: Option<(&'static str, Value)> = None;
    let mut close = false;
    match &mut d {
        ColorDialog::Interpret { items, color_space, frame_rate, opened_rate } => {
            let detected = items
                .first()
                .and_then(|i| app.session.execute("media.colorInfo", json!({"item": i})).ok())
                .and_then(|v| v["detectedLabel"].as_str().map(str::to_string))
                .unwrap_or_else(|| "—".into());
            let n = items.len();
            egui::Window::new(tl!("Interpret Footage"))
                .id(egui::Id::unique("Interpret Footage"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(380.0)
                .show(ctx, |ui| {
                    frame_rate_section(app, ui, items, frame_rate);
                    ui.label(
                        egui::RichText::new(if n == 1 { tlf!("Color Management · {n} item", n) } else { tlf!("Color Management · {n} items", n) }).strong(),
                    );
                    ui.label(tlf!("Media colour space (from file metadata): {detected}", detected));
                    ui.add_space(4.0);
                    ui.label(tl!("Override media colour space:"));
                    if radio(app, ui, "colorDialog.space.auto", color_space == "auto", tl!("Use file metadata")) {
                        *color_space = "auto".into();
                    }
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for cs in ColorSpace::ALL {
                            if radio(app, ui, &format!("colorDialog.space.{}", cs.id()), color_space == cs.id(), cs.label()) {
                                *color_space = cs.id().into();
                            }
                        }
                    });
                    let (ok, cancel) = buttons(app, ui);
                    let mut params = json!({"items": items, "colorSpace": color_space});
                    // the frame rate only when it changed: footage that can't change rate still
                    // takes the colour space
                    let rate_ok = match frame_rate.as_deref() {
                        _ if frame_rate == opened_rate => true,
                        None => {
                            params["frameRate"] = json!("file");
                            true
                        }
                        Some(text) => match text.trim().replace(',', ".").parse::<f64>() {
                            Ok(fps) if fps.is_finite() && fps > 0.0 => {
                                params["frameRate"] = json!(fps);
                                true
                            }
                            _ => false,
                        },
                    };
                    if ok && !rate_ok {
                        app.ui.status = tl!("Type a frame rate in frames per second, for example 24.096").to_string();
                    } else if ok {
                        apply = Some(("clip.interpretFootage", params));
                    }
                    close = (ok && rate_ok) || cancel;
                });
        }
        ColorDialog::Sequence { working_space, wide_gamut, auto_tone_map, hlg_sdr } => {
            egui::Window::new(tl!("Sequence Color Management"))
                .id(egui::Id::unique("Sequence Color Management"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(340.0)
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new(tl!("Working Color Space")).strong());
                    for w in WorkingSpace::ALL {
                        if radio(app, ui, &format!("colorDialog.working.{}", w.id()), working_space == w.id(), w.label()) {
                            *working_space = w.id().into();
                        }
                    }
                    ui.add_space(4.0);
                    let r = ui.checkbox(wide_gamut, tl!("Wide gamut color (composite in BT.2020)"));
                    app.auto.add("colorDialog.wideGamut", r.rect, "Wide gamut");
                    let r = ui.checkbox(auto_tone_map, tl!("Auto tone map media (HDR and log into SDR)"));
                    app.auto.add("colorDialog.autoToneMap", r.rect, "Auto tone map");
                    ui.add_space(4.0);
                    ui.label(tl!("HLG to SDR conversion:"));
                    for h in filmcraft_color::HlgSdr::ALL {
                        if radio(app, ui, &format!("colorDialog.hlgSdr.{}", h.id()), hlg_sdr == h.id(), h.label()) {
                            *hlg_sdr = h.id().into();
                        }
                    }
                    let (ok, cancel) = buttons(app, ui);
                    if ok {
                        apply = Some((
                            "sequence.colorSettings",
                            json!({"workingSpace": working_space, "wideGamut": *wide_gamut, "autoToneMap": *auto_tone_map, "hlgSdr": hlg_sdr}),
                        ));
                    }
                    close = ok || cancel;
                });
        }
    }
    app.ui.color_dialog = if close || !open { None } else { Some(d) };
    if let Some((cmd, p)) = apply
        && let Err(e) = app.session.execute(cmd, p)
    {
        app.ui.status = e.to_string();
    }
}
