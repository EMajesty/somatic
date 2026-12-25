use crate::state::{DockTab, SomaticApp, TopologySubTab};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, ACCENT_VIOLET, BG_SURFACE,
    BORDER_HAIRLINE, TEXT_MUTED,
};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use somatic_core::{DiagnosticTarget, Severity};
use somatic_integrations::{
    CadImporter, ControllerIr, FirmwareBackend, HardwareLearnEvent, HardwareLearnState,
    KiCadImporter, NeutralIrExportBackend,
};
use somatic_midi::{MidiDirection, MidiMessage};

pub fn show_diagnostics_panel(app: &mut SomaticApp, ui: &mut Ui) {
    let err_n = app.validation.error_count();
    let warn_n = app.validation.warning_count();
    let info_n = app
        .validation
        .diagnostics
        .len()
        .saturating_sub(err_n + warn_n);

    ui.horizontal(|ui| {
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
        if ui.small_button("Re-run Validation").clicked() {
            app.revalidate();
        }
        if err_n == 0 && warn_n == 0 {
            ui.label(
                RichText::new("Project passes all physical, topology & behaviour checks.")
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
            DiagnosticTarget::HardwareNode(nid) => {
                app.selected_topology_node = Some(nid);
                app.topology_subtab = TopologySubTab::Pins;
                app.focus_tab(DockTab::Topology);
            }
            DiagnosticTarget::Bus(_) => {
                app.topology_subtab = TopologySubTab::Buses;
                app.focus_tab(DockTab::Topology);
            }
            DiagnosticTarget::Matrix(_) => {
                app.topology_subtab = TopologySubTab::Matrices;
                app.focus_tab(DockTab::Topology);
            }
            DiagnosticTarget::Chain(_) => {
                app.topology_subtab = TopologySubTab::DaisyChains;
                app.focus_tab(DockTab::Topology);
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
    // Device selection row
    ui.horizontal_wrapped(|ui| {
        ui.label("MIDI In:");
        let active_in = app.midi.active_input().unwrap_or("Disconnected").to_owned();
        let inputs = app.midi.inputs().to_vec();
        egui::ComboBox::from_id_salt("midi_in_cb")
            .selected_text(&active_in)
            .width(175.0)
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

        ui.label("MIDI Out:");
        let active_out = app
            .midi
            .active_output()
            .unwrap_or("Disconnected")
            .to_owned();
        let outputs = app.midi.outputs().to_vec();
        egui::ComboBox::from_id_salt("midi_out_cb")
            .selected_text(&active_out)
            .width(175.0)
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
        ui.toggle_value(&mut app.midi_monitor_paused, "Pause");
        if ui.small_button("Clear").clicked() {
            app.midi.clear_log();
        }
        ui.label(
            RichText::new(app.midi.backend_status())
                .size(10.5)
                .color(TEXT_MUTED),
        );
    });

    // Quick Test Sender + Filter bar
    ui.horizontal_wrapped(|ui| {
        ui.label("Test Ch:");
        ui.add(egui::DragValue::new(&mut app.midi_test_channel).range(1..=16));
        ui.label("Note:");
        ui.add(egui::DragValue::new(&mut app.midi_test_note).range(0..=127));
        if ui.small_button("Send Note").clicked() {
            let msg = MidiMessage::NoteOn {
                channel: app.midi_test_channel,
                note: app.midi_test_note,
                velocity: 112,
            };
            app.emit_simulated_midi(msg, None);
        }
        ui.separator();
        ui.label("CC:");
        ui.add(egui::DragValue::new(&mut app.midi_test_cc).range(0..=127));
        ui.label("Val:");
        ui.add(egui::DragValue::new(&mut app.midi_test_val).range(0..=127));
        if ui.small_button("Send CC").clicked() {
            let msg = MidiMessage::ControlChange {
                channel: app.midi_test_channel,
                cc: app.midi_test_cc,
                value: app.midi_test_val,
            };
            app.emit_simulated_midi(msg, None);
        }
        ui.separator();
        ui.add(
            egui::TextEdit::singleline(&mut app.midi_filter_text)
                .hint_text("Filter log...")
                .desired_width(120.0),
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

pub fn show_integrations_panel(app: &mut SomaticApp, ui: &mut Ui) {
    ui.columns(3, |cols| {
        // Column 1: Neutral Firmware IR Export
        cols[0].vertical(|ui| {
            ui.label(RichText::new("Firmware IR (Framework-Agnostic)").strong().color(ACCENT_CYAN));
            ui.label(
                RichText::new("Compiles layout, topology, MIDI & LED map into neutral ControllerIr without committing to a firmware SDK.")
                    .size(10.5)
                    .color(TEXT_MUTED),
            );
            ui.horizontal(|ui| {
                if ui.button("Compile IR Preview").clicked() {
                    match ControllerIr::compile(&app.project, &app.registry, true) {
                        Ok((ir, _)) => {
                            let backend = NeutralIrExportBackend;
                            if let Ok(files) = backend.generate(&ir) {
                                app.ir_preview_cache = files.into_iter().next().map(|f| f.content);
                                app.status_banner = Some("Compiled neutral Controller IR".to_owned());
                            }
                        }
                        Err(e) => app.status_banner = Some(format!("IR error: {e}")),
                    }
                }
                if ui.button("Export IR JSON...").clicked()
                    && let Ok((ir, _)) = ControllerIr::compile(&app.project, &app.registry, true)
                    && let Ok(json) = ir.to_json_pretty()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("controller_ir.json")
                        .add_filter("Somatic IR JSON", &["json"])
                        .save_file()
                {
                    if let Err(e) = std::fs::write(&path, json) {
                        app.status_banner = Some(format!("Export failed: {e}"));
                    } else {
                        app.status_banner = Some(format!("Exported IR to {}", path.display()));
                    }
                }
            });
            if let Some(ref preview) = app.ir_preview_cache {
                egui::ScrollArea::vertical()
                    .id_salt("ir_preview_scroll")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        let snippet: String = preview.lines().take(40).collect::<Vec<_>>().join("\n");
                        ui.label(RichText::new(snippet).monospace().size(9.5));
                    });
            }
        });

        // Column 2: KiCad Schematic / PCB Importer Boundary
        cols[1].vertical(|ui| {
            ui.label(RichText::new("KiCad Import Boundary").strong().color(ACCENT_AMBER));
            ui.label(
                RichText::new("Inspects .kicad_pcb / .kicad_sch S-expressions through the CadImporter trait.")
                    .size(10.5)
                    .color(TEXT_MUTED),
            );
            if ui.button("Inspect KiCad File...").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("KiCad Files", &["kicad_pcb", "kicad_sch", "net"])
                    .pick_file()
            {
                let importer = KiCadImporter;
                match importer.preview_import(&path) {
                    Ok(preview) => app.kicad_preview = Some(preview),
                    Err(e) => app.status_banner = Some(format!("KiCad import error: {e}")),
                }
            }
            if let Some(ref prev) = app.kicad_preview {
                Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(5.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(format!("Format: {:?}", prev.source_format)).monospace().size(10.0));
                        for note in &prev.notes {
                            ui.label(RichText::new(note).size(10.0).color(TEXT_MUTED));
                        }
                    });
            }
        });

        // Column 3: Hardware Learning & Live Device Protocol
        cols[2].vertical(|ui| {
            ui.label(RichText::new("Hardware Learning & Live Protocol").strong().color(ACCENT_EMERALD));
            match app.learn_session.state.clone() {
                HardwareLearnState::Idle => {
                    ui.label(
                        RichText::new("Idle. Select a component in Inspector and click 'Hardware Learn', or start below:")
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                    if let Some(cid) = app.selected_components.first().cloned()
                        && ui.button(format!("Learn Selected ({cid})")).clicked()
                    {
                        app.learn_session.start_listening(cid, "main");
                    }
                }
                HardwareLearnState::Listening {
                    target_component,
                    target_slot,
                } => {
                    ui.label(
                        RichText::new(format!(
                            "LISTENING for {target_component}.{target_slot} — actuate hardware control or send MIDI..."
                        ))
                        .color(ACCENT_AMBER)
                        .strong(),
                    );
                    ui.horizontal(|ui| {
                        if ui.small_button("Simulate GPIO Pin GP14").clicked()
                            && let Some(mcu) = app.project.topology.nodes.first().map(|n| n.id.clone())
                        {
                            app.learn_session.feed_event(HardwareLearnEvent::GpioPinActivity {
                                node_id: mcu,
                                pin_name: "GP14".to_owned(),
                            });
                        }
                        if ui.small_button("Cancel").clicked() {
                            app.learn_session.cancel();
                        }
                    });
                }
                HardwareLearnState::Captured {
                    target_component,
                    target_slot,
                    event,
                } => {
                    ui.label(
                        RichText::new(format!("CAPTURED for {target_component}.{target_slot}: {event:?}"))
                            .monospace()
                            .size(10.0)
                            .color(ACCENT_EMERALD),
                    );
                    if ui.small_button("Reset Learn Session").clicked() {
                        app.learn_session.cancel();
                    }
                }
            }
        });
    });
}
