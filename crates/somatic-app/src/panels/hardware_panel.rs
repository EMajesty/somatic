use crate::state::{DockTab, SomaticApp};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, ACCENT_VIOLET, BG_SURFACE,
    BORDER_HAIRLINE, TEXT_MUTED,
};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use somatic_core::{CircuitIssueSeverity, ErcSeverity, HarnessVerificationStatus};

/// Read-only Derived Hardware Inspector.
///
/// KiCad defines the hardware; Somatic derives topology deterministically from the imported
/// schematic/netlist and surfaces all unsupported/ambiguous circuitry & ERC findings explicitly.
pub fn show_hardware_panel(app: &mut SomaticApp, ui: &mut Ui) {
    // Header status bar
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("DERIVED HARDWARE (READ-ONLY)")
                        .monospace()
                        .strong()
                        .color(ACCENT_CYAN),
                );
                ui.separator();
                let cli_str = app
                    .kicad_cli_version
                    .as_deref()
                    .map(|v| format!("kicad-cli: {v} (authoritative)"))
                    .unwrap_or_else(|| {
                        "kicad-cli: not in PATH (install KiCad 8+ to import .kicad_sch directly, or import .net)".to_owned()
                    });
                ui.label(
                    RichText::new(cli_str)
                        .monospace()
                        .size(10.0)
                        .color(TEXT_MUTED),
                );
            });

            if let Some(src) = app.resolved.hardware.sources.first() {
                let rev_str = src
                    .revision
                    .as_deref()
                    .map(|r| format!("  |  Rev {r}"))
                    .unwrap_or_default();
                ui.label(
                    RichText::new(format!(
                        "Source: {}{rev_str}  |  {} sheet(s)  |  Importer: {}  |  {} components, {} nets",
                        src.path,
                        src.sheet_count,
                        src.importer,
                        app.resolved.hardware.components.len(),
                        app.resolved.hardware.nets.len()
                    ))
                    .monospace()
                    .size(10.0)
                    .color(TEXT_MUTED),
                );
            } else {
                ui.label(
                    RichText::new(
                        "No KiCad schematic imported yet. Use File -> Import KiCad Schematic.",
                    )
                    .color(ACCENT_AMBER),
                );
            }
        });

    ui.add_space(6.0);

    // Quick summary badges
    let d = &app.derived;
    let total_pixels: usize = d.led_chains.iter().map(|c| c.pixels.len()).sum();
    ui.horizontal_wrapped(|ui| {
        metric_badge(ui, "MCUs", d.mcus.len(), ACCENT_AMBER);
        metric_badge(ui, "Digital In", d.direct_inputs.len(), ACCENT_CYAN);
        metric_badge(ui, "Matrices", d.matrices.len(), ACCENT_CYAN);
        metric_badge(ui, "Analog/ADC", d.analog_inputs.len(), ACCENT_EMERALD);
        metric_badge(ui, "Muxes", d.multiplexers.len(), ACCENT_EMERALD);
        metric_badge(ui, "Encoders", d.encoders.len(), ACCENT_CYAN);
        metric_badge(ui, "SR Chains", d.shift_chains.len(), ACCENT_EMERALD);
        metric_badge(ui, "PWM Drivers", d.pwm_led_drivers.len(), ACCENT_VIOLET);
        metric_badge(ui, "LED Pixels", total_pixels, ACCENT_VIOLET);
        metric_badge(ui, "Buses", d.buses.len(), ACCENT_CYAN);
        metric_badge(
            ui,
            "Issues",
            d.issues.len(),
            if d.issues.is_empty() {
                ACCENT_EMERALD
            } else {
                ACCENT_ROSE
            },
        );
    });
    ui.separator();

    let mut select_comp = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        // 1. Explicit Unsupported / Ambiguous / Hardware Circuit Issues
        if !app.derived.issues.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "Circuit Derivation Issues ({})",
                    app.derived.issues.len()
                ))
                .strong()
                .color(ACCENT_ROSE),
            )
            .default_open(true)
            .show(ui, |ui| {
                for issue in &app.derived.issues {
                    let (tag, col) = match issue.severity {
                        CircuitIssueSeverity::Error => ("ERROR", ACCENT_ROSE),
                        CircuitIssueSeverity::Unsupported => ("UNSUPPORTED", ACCENT_ROSE),
                        CircuitIssueSeverity::Ambiguous => ("AMBIGUOUS", ACCENT_AMBER),
                        CircuitIssueSeverity::Warning => ("WARN", ACCENT_AMBER),
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tag).monospace().strong().color(col));
                        ui.label(RichText::new(&issue.code).monospace().color(TEXT_MUTED));
                        ui.label(&issue.message);
                    });
                    if let Some(ref hint) = issue.hint {
                        ui.label(
                            RichText::new(format!("    Hint: {hint}"))
                                .size(10.0)
                                .color(TEXT_MUTED),
                        );
                    }
                }
            });
            ui.add_space(4.0);
        }

        // 1.5. Inter-Board Connector-to-Connector Harness Assignments
        egui::CollapsingHeader::new(
            RichText::new(format!(
                "Inter-Board Harness Assignments ({} links, {} board instances)",
                app.project.system.harness_links.len(),
                app.project.system.instances.len()
            ))
            .strong()
            .color(ACCENT_CYAN),
        )
        .default_open(app.project.system.is_multi_board())
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Explicit connector-to-connector cable links between board instances. Unverified assignments are flagged separately from KiCad schematic connectivity.",
                )
                .size(10.0)
                .color(TEXT_MUTED),
            );
            let links_snap = app.project.system.harness_links.clone();
            let mut remove_idx = None;
            for (idx, link) in links_snap.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    let mut en = link.enabled;
                    if ui.checkbox(&mut en, "").changed() {
                        app.apply_mutation("Toggle harness link", |p| {
                            if let Some(h) = p.system.harness_links.get_mut(idx) {
                                h.enabled = en;
                            }
                        });
                    }
                    let (badge, col) = match link.status {
                        HarnessVerificationStatus::Verified => ("VERIFIED", ACCENT_EMERALD),
                        HarnessVerificationStatus::Provisional => ("UNVERIFIED", ACCENT_AMBER),
                    };
                    if ui
                        .small_button(RichText::new(badge).monospace().color(col))
                        .on_hover_text("Toggle physical verification status")
                        .clicked()
                    {
                        app.apply_mutation("Toggle harness verification", |p| {
                            if let Some(h) = p.system.harness_links.get_mut(idx) {
                                h.status = match h.status {
                                    HarnessVerificationStatus::Provisional => {
                                        HarnessVerificationStatus::Verified
                                    }
                                    HarnessVerificationStatus::Verified => {
                                        HarnessVerificationStatus::Provisional
                                    }
                                };
                            }
                        });
                    }
                    ui.label(
                        RichText::new(format!(
                            "{}: {}.{} ↔ {}.{} [{}]",
                            link.name,
                            link.from_instance,
                            link.from_connector_ref,
                            link.to_instance,
                            link.to_connector_ref,
                            link.pin_mapping.summary()
                        ))
                        .monospace()
                        .size(10.5),
                    );
                    if ui.small_button("×").clicked() {
                        remove_idx = Some(idx);
                    }
                });
            }
            if let Some(i) = remove_idx {
                app.apply_mutation("Remove harness link", |p| {
                    p.system.harness_links.remove(i);
                });
            }

            if !app.project.system.instances.is_empty() {
                ui.add_space(4.0);
                let inst_list: Vec<_> = app
                    .project
                    .system
                    .instances
                    .iter()
                    .map(|i| (i.id.clone(), i.name.clone(), i.design_id.clone()))
                    .collect();
                if app
                    .harness_draft
                    .from_instance
                    .as_ref()
                    .is_none_or(|id| app.project.system.instance(id).is_none())
                {
                    app.harness_draft.from_instance = Some(inst_list[0].0.clone());
                }
                if app
                    .harness_draft
                    .to_instance
                    .as_ref()
                    .is_none_or(|id| app.project.system.instance(id).is_none())
                {
                    app.harness_draft.to_instance =
                        Some(inst_list.get(1).unwrap_or(&inst_list[0]).0.clone());
                }

                // Build connector lists (ref, pin_count, already_used) for From & To board instances
                let connectors_for = |inst_id: Option<&somatic_core::BoardInstanceId>|
                 -> Vec<(String, usize, bool)> {
                    let Some(iid) = inst_id else {
                        return Vec::new();
                    };
                    let Some(inst) = app.project.system.instance(iid) else {
                        return Vec::new();
                    };
                    let Some(design) = app.project.system.design(&inst.design_id) else {
                        return Vec::new();
                    };
                    let mut out: Vec<(String, usize, bool)> = design
                        .connectors()
                        .into_iter()
                        .map(|c| {
                            let used = app.project.system.harness_links.iter().any(|h| {
                                h.enabled
                                    && ((h.from_instance == *iid
                                        && h.from_connector_ref.eq_ignore_ascii_case(&c.reference))
                                        || (h.to_instance == *iid
                                            && h.to_connector_ref
                                                .eq_ignore_ascii_case(&c.reference)))
                            });
                            (c.reference.clone(), c.pins.len(), used)
                        })
                        .collect();
                    out.sort_by(|a, b| a.0.cmp(&b.0));
                    out
                };

                let from_conns = connectors_for(app.harness_draft.from_instance.as_ref());
                let to_conns = connectors_for(app.harness_draft.to_instance.as_ref());

                // Auto-select first unused connector if current draft connector isn't valid
                if !from_conns
                    .iter()
                    .any(|(r, _, _)| r == &app.harness_draft.from_connector)
                {
                    app.harness_draft.from_connector = from_conns
                        .iter()
                        .find(|(_, _, used)| !used)
                        .or_else(|| from_conns.first())
                        .map(|(r, _, _)| r.clone())
                        .unwrap_or_default();
                }
                if !to_conns
                    .iter()
                    .any(|(r, _, _)| r == &app.harness_draft.to_connector)
                {
                    app.harness_draft.to_connector = to_conns
                        .iter()
                        .find(|(_, _, used)| !used)
                        .or_else(|| to_conns.first())
                        .map(|(r, _, _)| r.clone())
                        .unwrap_or_default();
                }

                let from_pins = from_conns
                    .iter()
                    .find(|(r, _, _)| r == &app.harness_draft.from_connector)
                    .map(|(_, n, _)| *n);
                let to_pins = to_conns
                    .iter()
                    .find(|(r, _, _)| r == &app.harness_draft.to_connector)
                    .map(|(_, n, _)| *n);

                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.harness_draft.name)
                            .hint_text("Cable name (auto)")
                            .desired_width(100.0),
                    );
                    egui::ComboBox::from_id_salt("hrn_from_inst")
                        .selected_text(
                            app.harness_draft
                                .from_instance
                                .as_ref()
                                .and_then(|id| app.project.system.instance(id))
                                .map(|i| i.name.as_str())
                                .unwrap_or("From"),
                        )
                        .width(85.0)
                        .show_ui(ui, |ui| {
                            for (iid, iname, _) in &inst_list {
                                ui.selectable_value(
                                    &mut app.harness_draft.from_instance,
                                    Some(iid.clone()),
                                    iname,
                                );
                            }
                        });
                    egui::ComboBox::from_id_salt("hrn_from_conn")
                        .selected_text(if app.harness_draft.from_connector.is_empty() {
                            "No Conn".to_owned()
                        } else {
                            format!(
                                "{} ({}p)",
                                app.harness_draft.from_connector,
                                from_pins.unwrap_or(0)
                            )
                        })
                        .width(78.0)
                        .show_ui(ui, |ui| {
                            for (cref, pins, used) in &from_conns {
                                let lbl = if *used {
                                    format!("{cref} ({pins}p) [used]")
                                } else {
                                    format!("{cref} ({pins}p)")
                                };
                                ui.selectable_value(
                                    &mut app.harness_draft.from_connector,
                                    cref.clone(),
                                    lbl,
                                );
                            }
                        });
                    ui.label("↔");
                    egui::ComboBox::from_id_salt("hrn_to_inst")
                        .selected_text(
                            app.harness_draft
                                .to_instance
                                .as_ref()
                                .and_then(|id| app.project.system.instance(id))
                                .map(|i| i.name.as_str())
                                .unwrap_or("To"),
                        )
                        .width(85.0)
                        .show_ui(ui, |ui| {
                            for (iid, iname, _) in &inst_list {
                                ui.selectable_value(
                                    &mut app.harness_draft.to_instance,
                                    Some(iid.clone()),
                                    iname,
                                );
                            }
                        });
                    egui::ComboBox::from_id_salt("hrn_to_conn")
                        .selected_text(if app.harness_draft.to_connector.is_empty() {
                            "No Conn".to_owned()
                        } else {
                            format!(
                                "{} ({}p)",
                                app.harness_draft.to_connector,
                                to_pins.unwrap_or(0)
                            )
                        })
                        .width(78.0)
                        .show_ui(ui, |ui| {
                            for (cref, pins, used) in &to_conns {
                                let lbl = if *used {
                                    format!("{cref} ({pins}p) [used]")
                                } else {
                                    format!("{cref} ({pins}p)")
                                };
                                ui.selectable_value(
                                    &mut app.harness_draft.to_connector,
                                    cref.clone(),
                                    lbl,
                                );
                            }
                        });
                    if let (Some(fp), Some(tp)) = (from_pins, to_pins) {
                        let (txt, col) = if fp == tp && fp > 0 {
                            (format!("{fp}↔{tp}"), ACCENT_EMERALD)
                        } else {
                            (format!("{fp}≠{tp}"), ACCENT_ROSE)
                        };
                        ui.label(RichText::new(txt).monospace().size(10.0).color(col));
                    }
                    ui.checkbox(&mut app.harness_draft.reversed, "Rev");
                    let can_link = !app.harness_draft.from_connector.is_empty()
                        && !app.harness_draft.to_connector.is_empty();
                    if ui
                        .add_enabled(can_link, egui::Button::new("+ Link").small())
                        .clicked()
                    {
                        app.add_harness_from_draft();
                    }
                });
            }
        });
        ui.add_space(4.0);

        // 2. KiCad ERC Report
        egui::CollapsingHeader::new(
            RichText::new("KiCad ERC Report")
                .strong()
                .color(ACCENT_AMBER),
        )
        .default_open(
            app.resolved
                .hardware
                .erc_report
                .as_ref()
                .is_some_and(|e| !e.violations.is_empty()),
        )
        .show(ui, |ui| {
            if let Some(ref erc) = app.resolved.hardware.erc_report {
                if erc.violations.is_empty() {
                    ui.label(
                        RichText::new(format!("ERC clean (0 violations) — source: {}", erc.source))
                            .color(ACCENT_EMERALD),
                    );
                } else {
                    for v in &erc.violations {
                        let col = match v.severity {
                            ErcSeverity::Error => ACCENT_ROSE,
                            ErcSeverity::Warning => ACCENT_AMBER,
                            ErcSeverity::Exclusion => TEXT_MUTED,
                        };
                        ui.label(
                            RichText::new(format!(
                                "[{:?}] {} — {} ({})",
                                v.severity, v.violation_type, v.description, v.sheet
                            ))
                            .monospace()
                            .size(10.5)
                            .color(col),
                        );
                    }
                }
            } else {
                ui.label(
                    RichText::new(
                        "No ERC report loaded. Install kicad-cli or load a .erc.json report.",
                    )
                    .size(10.5)
                    .color(TEXT_MUTED),
                );
            }
        });

        // 3. MCU Pin Usage Map
        egui::CollapsingHeader::new(RichText::new("MCU Pin Usage").strong().color(ACCENT_CYAN))
            .default_open(true)
            .show(ui, |ui| {
                for mcu in &app.derived.mcus {
                    ui.label(
                        RichText::new(format!("{} — {}", mcu.reference, mcu.model))
                            .strong()
                            .color(ACCENT_AMBER),
                    );
                    egui::Grid::new(("mcu_pins", &mcu.component_id))
                        .striped(true)
                        .num_columns(5)
                        .spacing([12.0, 2.0])
                        .show(ui, |ui| {
                            ui.strong("Pin");
                            ui.strong("GPIO");
                            ui.strong("ADC");
                            ui.strong("KiCad Net");
                            ui.strong("Derived Role");
                            ui.end_row();
                            for p in &mcu.pin_usage {
                                ui.label(RichText::new(&p.physical_pin).monospace());
                                ui.label(
                                    RichText::new(&p.gpio_name).monospace().color(ACCENT_CYAN),
                                );
                                ui.label(
                                    RichText::new(
                                        p.adc_channel
                                            .map(|c| format!("ADC{c}"))
                                            .unwrap_or_else(|| "—".to_owned()),
                                    )
                                    .monospace()
                                    .color(ACCENT_EMERALD),
                                );
                                ui.label(RichText::new(&p.net_name).monospace().color(TEXT_MUTED));
                                ui.label(&p.assigned_role);
                                ui.end_row();
                            }
                        });
                }
            });

        // 4. Digital Inputs
        egui::CollapsingHeader::new(
            RichText::new(format!(
                "Digital Inputs ({})",
                app.derived.direct_inputs.len()
            ))
            .strong(),
        )
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("derived_dig_grid")
                .striped(true)
                .num_columns(5)
                .spacing([10.0, 2.0])
                .show(ui, |ui| {
                    ui.strong("Ref");
                    ui.strong("Source");
                    ui.strong("Active");
                    ui.strong("Pull");
                    ui.strong("Net");
                    ui.end_row();
                    for inp in &app.derived.direct_inputs {
                        if ui.link(&inp.reference).clicked() {
                            select_comp = Some(inp.component_id.clone());
                        }
                        ui.label(RichText::new(inp.source.summary()).monospace());
                        ui.label(if inp.active_low { "Low" } else { "High" });
                        ui.label(format!("{:?}", inp.pull_mode));
                        ui.label(RichText::new(&inp.net_name).monospace().color(TEXT_MUTED));
                        ui.end_row();
                    }
                });
        });

        // 5. Analog / ADC Inputs
        egui::CollapsingHeader::new(
            RichText::new(format!(
                "Analog / ADC Inputs ({})",
                app.derived.analog_inputs.len()
            ))
            .strong(),
        )
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("derived_adc_grid")
                .striped(true)
                .num_columns(5)
                .spacing([10.0, 2.0])
                .show(ui, |ui| {
                    ui.strong("Ref");
                    ui.strong("MCU Pin");
                    ui.strong("ADC Ch");
                    ui.strong("Mux / Divider");
                    ui.strong("Net");
                    ui.end_row();
                    for an in &app.derived.analog_inputs {
                        if ui.link(&an.reference).clicked() {
                            select_comp = Some(an.component_id.clone());
                        }
                        ui.label(
                            RichText::new(format!("{}.{}", an.mcu_ref, an.gpio_name)).monospace(),
                        );
                        ui.label(
                            RichText::new(format!("ADC{}", an.adc_channel))
                                .monospace()
                                .color(ACCENT_EMERALD),
                        );
                        let extra = match (&an.via_mux, &an.divider_resistor_ref) {
                            (Some((_, m, ch)), Some(r)) => format!("{m}.C{ch}, div {r}"),
                            (Some((_, m, ch)), None) => format!("{m}.C{ch}"),
                            (None, Some(r)) => format!("div {r}"),
                            (None, None) => "Direct".to_owned(),
                        };
                        ui.label(extra);
                        ui.label(RichText::new(&an.net_name).monospace().color(TEXT_MUTED));
                        ui.end_row();
                    }
                });
        });

        // 6. Quadrature Encoders
        if !app.derived.encoders.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "Quadrature Encoders ({})",
                    app.derived.encoders.len()
                ))
                .strong(),
            )
            .default_open(true)
            .show(ui, |ui| {
                for enc in &app.derived.encoders {
                    ui.horizontal(|ui| {
                        if ui.link(&enc.reference).clicked() {
                            select_comp = Some(enc.component_id.clone());
                        }
                        let sw_str = match (&enc.push_switch, enc.push_active_low) {
                            (Some(s), Some(true)) => format!("{} (active-low)", s.summary()),
                            (Some(s), Some(false)) => format!("{} (active-high)", s.summary()),
                            (Some(s), None) => s.summary(),
                            (None, _) => "—".to_owned(),
                        };
                        ui.label(
                            RichText::new(format!(
                                "A={}  |  B={}  |  SW={}",
                                enc.channel_a.summary(),
                                enc.channel_b.summary(),
                                sw_str
                            ))
                            .monospace()
                            .size(10.5),
                        );
                    });
                }
            });
        }

        // 6.5. Switch Matrices
        if !app.derived.matrices.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!("Switch Matrices ({})", app.derived.matrices.len()))
                    .strong()
                    .color(ACCENT_CYAN),
            )
            .default_open(true)
            .show(ui, |ui| {
                for m in &app.derived.matrices {
                    let diode_badge = if m.has_all_diodes {
                        "diode-isolated"
                    } else {
                        "missing diodes"
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} ({}×{} on {}, {}) — Rows: [{}] Cols: [{}]",
                            m.name,
                            m.row_pins.len(),
                            m.col_pins.len(),
                            m.mcu_ref,
                            diode_badge,
                            m.row_pins.join(", "),
                            m.col_pins.join(", ")
                        ))
                        .monospace()
                        .size(10.5),
                    );
                    for cell in &m.cells {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("    [R{},C{}]", cell.row, cell.col))
                                    .monospace()
                                    .size(10.0)
                                    .color(TEXT_MUTED),
                            );
                            if ui.link(&cell.reference).clicked() {
                                select_comp = Some(cell.component_id.clone());
                            }
                            if let Some(ref dref) = cell.diode_ref {
                                ui.label(
                                    RichText::new(format!("via {dref}"))
                                        .monospace()
                                        .size(10.0)
                                        .color(ACCENT_EMERALD),
                                );
                            }
                        });
                    }
                }
            });
        }

        // 6.75. Analog Multiplexers (CD74HC4067)
        if !app.derived.multiplexers.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "Analog Multiplexers ({})",
                    app.derived.multiplexers.len()
                ))
                .strong()
                .color(ACCENT_EMERALD),
            )
            .default_open(true)
            .show(ui, |ui| {
                for mux in &app.derived.multiplexers {
                    ui.label(
                        RichText::new(format!(
                            "{} → {}.{} ({}) | Select: [{}] | EN={} | {} active ch",
                            mux.reference,
                            mux.mcu_ref,
                            mux.sig_gpio,
                            mux.adc_channel
                                .map(|c| format!("ADC{c}"))
                                .unwrap_or_else(|| "digital".to_owned()),
                            mux.select_pins.join(", "),
                            if mux.enable_tied_low { "GND" } else { "GPIO" },
                            mux.connected_channels
                        ))
                        .monospace()
                        .size(10.5),
                    );
                }
            });
        }

        // 7. Shift Register Daisy Chains (74HC165 Input & 74HC595 Output)
        if !app.derived.shift_chains.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "Shift Register Chains ({})",
                    app.derived.shift_chains.len()
                ))
                .strong()
                .color(ACCENT_EMERALD),
            )
            .default_open(true)
            .show(ui, |ui| {
                for ch in &app.derived.shift_chains {
                    ui.label(
                        RichText::new(format!(
                            "{} [{:?}] ({}) — DATA={} CLK={} LATCH={} | Chips: {}",
                            ch.id,
                            ch.direction,
                            ch.mcu_ref,
                            ch.data_pin,
                            ch.clock_pin,
                            ch.latch_pin,
                            ch.chip_refs.join(" → ")
                        ))
                        .monospace()
                        .size(10.5),
                    );
                    for b in &ch.bits {
                        ui.label(
                            RichText::new(format!(
                                "    bit {:02} ({}.{}) ↔ {}.{} ({})",
                                b.bit_index,
                                b.chip_ref,
                                b.chip_pin,
                                b.component_ref,
                                b.pin_label,
                                b.net_name
                            ))
                            .monospace()
                            .size(10.0)
                            .color(TEXT_MUTED),
                        );
                    }
                }
            });
        }

        // 7.5. PWM LED Drivers (TLC5947)
        if !app.derived.pwm_led_drivers.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "PWM LED Drivers ({})",
                    app.derived.pwm_led_drivers.len()
                ))
                .strong()
                .color(ACCENT_VIOLET),
            )
            .default_open(true)
            .show(ui, |ui| {
                for drv in &app.derived.pwm_led_drivers {
                    ui.label(
                        RichText::new(format!(
                            "{} ({}) — SIN={} SCLK={} XLAT={} | Chips: {} | {} outputs",
                            drv.model,
                            drv.mcu_ref,
                            drv.data_pin,
                            drv.clock_pin,
                            drv.latch_pin,
                            drv.chip_refs.join(" → "),
                            drv.outputs.len()
                        ))
                        .monospace()
                        .size(10.5),
                    );
                    for out in &drv.outputs {
                        ui.horizontal(|ui| {
                            let ch_lbl = out
                                .channel_label
                                .as_deref()
                                .map(|c| format!(" [{c}]"))
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(format!(
                                    "    {}.OUT{}{}",
                                    out.chip_ref, out.channel, ch_lbl
                                ))
                                .monospace()
                                .size(10.0)
                                .color(TEXT_MUTED),
                            );
                            if ui.link(&out.reference).clicked() {
                                select_comp = Some(out.component_id.clone());
                            }
                        });
                    }
                }
            });
        }

        // 8. Addressable LED Chains
        if !app.derived.led_chains.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "Addressable LED Chains ({})",
                    app.derived.led_chains.len()
                ))
                .strong()
                .color(ACCENT_VIOLET),
            )
            .default_open(true)
            .show(ui, |ui| {
                for ch in &app.derived.led_chains {
                    let sh = ch
                        .level_shifter_ref
                        .as_deref()
                        .map(|s| format!(" via {s}"))
                        .unwrap_or_default();
                    let res = ch
                        .series_resistor_ref
                        .as_deref()
                        .map(|r| format!(" + {r}"))
                        .unwrap_or_default();
                    let tail = ch
                        .external_tail_connector
                        .as_deref()
                        .map(|t| format!(" → [ext {t}]"))
                        .unwrap_or_default();
                    let unv = if ch.via_unverified_harness {
                        " [UNVERIFIED HARNESS]"
                    } else {
                        ""
                    };
                    let order: Vec<String> = ch
                        .pixels
                        .iter()
                        .map(|p| format!("#{}:{}", p.pixel_index, p.reference))
                        .collect();
                    ui.label(
                        RichText::new(format!(
                            "{} ({}.{}{}{}) [{} px]{}{}: {}",
                            ch.protocol,
                            ch.mcu_ref,
                            ch.data_pin,
                            sh,
                            res,
                            ch.pixels.len(),
                            tail,
                            unv,
                            order.join(" → ")
                        ))
                        .monospace()
                        .size(10.5),
                    );
                }
            });
        }

        // 9. I2C / SPI Buses
        if !app.derived.buses.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!("Derived Buses ({})", app.derived.buses.len())).strong(),
            )
            .default_open(true)
            .show(ui, |ui| {
                for bus in &app.derived.buses {
                    let pins: Vec<String> = bus
                        .signal_pins
                        .iter()
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect();
                    let devs: Vec<String> = bus
                        .devices
                        .iter()
                        .map(|d| {
                            format!(
                                "{} ({})",
                                d.reference,
                                d.address_hint.as_deref().unwrap_or("?")
                            )
                        })
                        .collect();
                    ui.label(
                        RichText::new(format!(
                            "{} [{}] on {} ({}) — Devices: {}",
                            bus.name,
                            bus.protocol,
                            bus.mcu_ref,
                            pins.join(", "),
                            devs.join(", ")
                        ))
                        .monospace()
                        .size(10.5),
                    );
                }
            });
        }

        // 10. Raw KiCad Netlist Inspector
        egui::CollapsingHeader::new(
            RichText::new(format!(
                "Imported KiCad Nets ({})",
                app.resolved.hardware.nets.len()
            ))
            .color(TEXT_MUTED),
        )
        .default_open(false)
        .show(ui, |ui| {
            for net in &app.resolved.hardware.nets {
                let members: Vec<String> = net
                    .nodes
                    .iter()
                    .map(|n| format!("{}.{}", n.reference, n.pin_number))
                    .collect();
                ui.label(
                    RichText::new(format!("{:<16}  {}", net.name, members.join(", ")))
                        .monospace()
                        .size(9.5)
                        .color(TEXT_MUTED),
                );
            }
        });
    });

    if let Some(cid) = select_comp {
        app.selected_components = vec![cid];
        app.focus_tab(DockTab::Canvas);
    }
}

fn metric_badge(ui: &mut Ui, label: &str, count: usize, col: egui::Color32) {
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(10.0).color(TEXT_MUTED));
                ui.label(
                    RichText::new(count.to_string())
                        .monospace()
                        .strong()
                        .size(11.0)
                        .color(col),
                );
            });
        });
}
