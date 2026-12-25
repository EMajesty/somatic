use crate::state::{DockTab, SomaticApp};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, ACCENT_VIOLET, TEXT_MUTED,
};
use egui::{RichText, Ui};
use somatic_core::{DiagnosticTarget, Severity};
use somatic_midi::{MidiDirection, MidiMessage};

pub fn show_diagnostics_panel(app: &mut SomaticApp, ui: &mut Ui) {
    let err_n = app.validation.error_count();
    let warn_n = app.validation.warning_count();
    let erc_n = app.validation.erc_count();
    let unv_n = app.validation.unverified_harness_count();
    let info_n = app
        .validation
        .diagnostics
        .len()
        .saturating_sub(err_n + warn_n);

    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(
            &mut app.diag_show_errors,
            RichText::new(format!("Errors ({err_n})")).color(if err_n > 0 {
                ACCENT_ROSE
            } else {
                TEXT_MUTED
            }),
        );
        ui.toggle_value(
            &mut app.diag_show_warnings,
            RichText::new(format!("Warnings ({warn_n})")).color(if warn_n > 0 {
                ACCENT_AMBER
            } else {
                TEXT_MUTED
            }),
        );
        ui.toggle_value(
            &mut app.diag_show_info,
            RichText::new(format!("Info ({info_n})")).color(ACCENT_CYAN),
        );
        ui.separator();
        ui.label(
            RichText::new(format!("KiCad ERC: {erc_n}"))
                .monospace()
                .size(10.5)
                .color(if erc_n > 0 {
                    ACCENT_AMBER
                } else {
                    ACCENT_EMERALD
                }),
        );
        if unv_n > 0 {
            ui.label(
                RichText::new(format!("Provisional Harnesses: {unv_n}"))
                    .monospace()
                    .size(10.5)
                    .color(ACCENT_AMBER),
            );
        }
        if ui.small_button("Re-check").clicked() {
            app.revalidate();
        }
        if err_n == 0 && warn_n == 0 {
            ui.label(
                RichText::new("All ERC, circuit, harness, layout & behaviour checks passed.")
                    .color(ACCENT_EMERALD),
            );
        }
    });
    ui.separator();

    let mut jump_target: Option<DiagnosticTarget> = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        for diag in &app.validation.diagnostics {
            let visible = match diag.severity {
                Severity::Error => app.diag_show_errors,
                Severity::Warning => app.diag_show_warnings,
                Severity::Info => app.diag_show_info,
            };
            if !visible {
                continue;
            }

            let (badge, col) = match diag.severity {
                Severity::Error => ("ERR", ACCENT_ROSE),
                Severity::Warning => ("WRN", ACCENT_AMBER),
                Severity::Info => ("INF", ACCENT_CYAN),
            };

            ui.horizontal(|ui| {
                ui.label(RichText::new(badge).monospace().strong().color(col));
                ui.label(
                    RichText::new(format!("[{}]", diag.domain.label()))
                        .monospace()
                        .size(10.0)
                        .color(ACCENT_VIOLET),
                );
                ui.label(RichText::new(&diag.code).monospace().color(TEXT_MUTED));
                if ui
                    .link(&diag.message)
                    .on_hover_text(diag.hint.as_deref().unwrap_or("Click to locate target"))
                    .clicked()
                {
                    jump_target = Some(diag.target.clone());
                }
            });
        }
    });

    if let Some(target) = jump_target {
        match target {
            DiagnosticTarget::Component(cid) => {
                app.selected_components = vec![cid];
                app.focus_tab(DockTab::Canvas);
            }
            DiagnosticTarget::Composite(comp_id) => {
                if let Some(c) = app
                    .project
                    .layout
                    .composites
                    .iter()
                    .find(|c| c.id == comp_id)
                {
                    app.selected_components = c.member_components.clone();
                }
                app.focus_tab(DockTab::Canvas);
            }
            DiagnosticTarget::HardwarePanel => {
                app.focus_tab(DockTab::Hardware);
            }
            DiagnosticTarget::Effect(eid) => {
                app.selected_effect = Some(eid);
                app.focus_tab(DockTab::SpatialLed);
            }
            DiagnosticTarget::Project => {
                app.selected_components.clear();
            }
        }
    }
}

pub fn show_midi_monitor_panel(app: &mut SomaticApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.label("In:");
        let active_in = app.midi.active_input().unwrap_or("Disconnected").to_owned();
        let inputs = app.midi.inputs().to_vec();
        egui::ComboBox::from_id_salt("midi_in_cb")
            .selected_text(&active_in)
            .width(195.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(active_in == "Disconnected", "Disconnected")
                    .clicked()
                {
                    app.midi.disconnect_input();
                }
                for port in &inputs {
                    if ui
                        .selectable_label(active_in == port.name, &port.name)
                        .clicked()
                        && let Err(err) = app.midi.connect_input(&port.name)
                    {
                        app.status_banner = Some(format!("MIDI In error: {err}"));
                    }
                }
            });

        ui.label("Out:");
        let active_out = app
            .midi
            .active_output()
            .unwrap_or("Disconnected")
            .to_owned();
        let outputs = app.midi.outputs().to_vec();
        egui::ComboBox::from_id_salt("midi_out_cb")
            .selected_text(&active_out)
            .width(215.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(active_out == "Disconnected", "Disconnected")
                    .clicked()
                {
                    app.midi.disconnect_output();
                }
                for port in &outputs {
                    if ui
                        .selectable_label(active_out == port.name, &port.name)
                        .clicked()
                        && let Err(err) = app.midi.connect_output(&port.name)
                    {
                        app.status_banner = Some(format!("MIDI Out error: {err}"));
                    }
                }
            });

        if ui.small_button("Refresh").clicked() {
            app.midi.refresh_ports();
        }
        if ui
            .small_button(RichText::new("Panic").color(ACCENT_ROSE))
            .on_hover_text("Release all active controls and send CC 123 All Notes Off")
            .clicked()
        {
            app.panic_all_notes_off();
        }
        ui.toggle_value(&mut app.midi_monitor_paused, "Pause");
        if ui.small_button("Clear").clicked() {
            app.midi.clear_log();
        }
        ui.label(
            RichText::new(app.midi.backend_status())
                .size(10.0)
                .color(TEXT_MUTED),
        );
    });

    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut app.midi_test_as_incoming, "Inject Feedback")
            .on_hover_text(
                "Feed test messages directly as incoming MIDI to preview LED feedback even when connected to an external MIDI Out port",
            );
        ui.label("Ch:");
        ui.add(egui::DragValue::new(&mut app.midi_test_channel).range(1..=16));
        ui.label("Note:");
        ui.add(egui::DragValue::new(&mut app.midi_test_note).range(0..=127));
        if ui.small_button("Note On").clicked() {
            let msg = MidiMessage::NoteOn {
                channel: app.midi_test_channel,
                note: app.midi_test_note,
                velocity: 112,
            };
            if app.midi_test_as_incoming {
                app.midi.inject_incoming("Feedback Test", msg);
            } else {
                let _ = app.midi.send(msg);
            }
        }
        if ui.small_button("Note Off").clicked() {
            let msg = MidiMessage::NoteOff {
                channel: app.midi_test_channel,
                note: app.midi_test_note,
                velocity: 0,
            };
            if app.midi_test_as_incoming {
                app.midi.inject_incoming("Feedback Test", msg);
            } else {
                let _ = app.midi.send(msg);
            }
        }
        ui.separator();
        ui.label("CC:");
        ui.add(egui::DragValue::new(&mut app.midi_test_cc).range(0..=127));
        if ui
            .add(
                egui::Slider::new(&mut app.midi_test_val, 0..=127)
                    .show_value(true)
                    .max_decimals(0),
            )
            .changed()
        {
            let msg = MidiMessage::ControlChange {
                channel: app.midi_test_channel,
                cc: app.midi_test_cc,
                value: app.midi_test_val,
            };
            if app.midi_test_as_incoming {
                app.midi.inject_incoming("Feedback Test", msg);
            } else {
                let _ = app.midi.send(msg);
            }
        }
        ui.separator();
        ui.add(
            egui::TextEdit::singleline(&mut app.midi_filter_text)
                .hint_text("Filter log...")
                .desired_width(110.0),
        );
    });
    ui.separator();

    let filter = app.midi_filter_text.trim().to_ascii_lowercase();
    egui::ScrollArea::vertical()
        .stick_to_bottom(!app.midi_monitor_paused)
        .show(ui, |ui| {
            egui::Grid::new("midi_log_grid")
                .striped(true)
                .num_columns(5)
                .spacing([10.0, 2.0])
                .show(ui, |ui| {
                    ui.strong("#");
                    ui.strong("Time");
                    ui.strong("Dir");
                    ui.strong("Raw Hex");
                    ui.strong("Decoded MIDI");
                    ui.end_row();

                    for entry in app.midi.log_entries() {
                        let decoded = entry.message.to_string();
                        if !filter.is_empty()
                            && !decoded.to_ascii_lowercase().contains(&filter)
                            && !entry.raw_hex.to_ascii_lowercase().contains(&filter)
                        {
                            continue;
                        }
                        let dir_col = match entry.direction {
                            MidiDirection::Incoming => ACCENT_EMERALD,
                            MidiDirection::Outgoing => ACCENT_CYAN,
                            MidiDirection::Loopback => ACCENT_AMBER,
                        };
                        ui.label(
                            RichText::new(format!("{:04}", entry.seq))
                                .monospace()
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                        ui.label(
                            RichText::new(entry.timestamp.format("%H:%M:%S%.3f").to_string())
                                .monospace()
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                        ui.label(
                            RichText::new(entry.direction.badge())
                                .monospace()
                                .strong()
                                .size(10.5)
                                .color(dir_col),
                        );
                        ui.label(
                            RichText::new(&entry.raw_hex)
                                .monospace()
                                .size(10.5)
                                .color(ACCENT_VIOLET),
                        );
                        ui.label(RichText::new(decoded).monospace().size(10.5));
                        ui.end_row();
                    }
                });
        });
}
