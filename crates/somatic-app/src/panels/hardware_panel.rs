use crate::state::{DockTab, SomaticApp};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, ACCENT_VIOLET, BG_SURFACE,
    BORDER_HAIRLINE, TEXT_MUTED,
};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use somatic_core::{CircuitIssueSeverity, ErcSeverity};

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
                    .map(|v| format!("kicad-cli: {v}"))
                    .unwrap_or_else(|| {
                        "kicad-cli: not in PATH (native .kicad_sch parser active)".to_owned()
                    });
                ui.label(
                    RichText::new(cli_str)
                        .monospace()
                        .size(10.0)
                        .color(TEXT_MUTED),
                );
            });

            if let Some(src) = app.project.hardware.sources.first() {
                ui.label(
                    RichText::new(format!(
                        "Source: {}  |  Importer: {}  |  {} components, {} nets",
                        src.path,
                        src.importer,
                        app.project.hardware.components.len(),
                        app.project.hardware.nets.len()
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
        metric_badge(ui, "Analog/ADC", d.analog_inputs.len(), ACCENT_EMERALD);
        metric_badge(ui, "Encoders", d.encoders.len(), ACCENT_CYAN);
        metric_badge(ui, "SR Chains", d.shift_chains.len(), ACCENT_EMERALD);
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

        // 2. KiCad ERC Report
        egui::CollapsingHeader::new(
            RichText::new("KiCad ERC Report")
                .strong()
                .color(ACCENT_AMBER),
        )
        .default_open(
            app.project
                .hardware
                .erc_report
                .as_ref()
                .is_some_and(|e| !e.violations.is_empty()),
        )
        .show(ui, |ui| {
            if let Some(ref erc) = app.project.hardware.erc_report {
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
                        ui.label(
                            RichText::new(format!(
                                "A={}  |  B={}  |  SW={}",
                                enc.channel_a.summary(),
                                enc.channel_b.summary(),
                                enc.push_switch
                                    .as_ref()
                                    .map(|s| s.summary())
                                    .unwrap_or_else(|| "—".to_owned())
                            ))
                            .monospace()
                            .size(10.5),
                        );
                    });
                }
            });
        }

        // 7. Shift Register Daisy Chains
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
                            "{} ({}) — DATA={} CLK={} LATCH={} | Chips: {}",
                            ch.id,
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
                                "    bit {:02} ({}.{}) ← {}.{} ({})",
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
                    let res = ch
                        .series_resistor_ref
                        .as_deref()
                        .map(|r| format!(" via {r}"))
                        .unwrap_or_default();
                    let order: Vec<String> = ch
                        .pixels
                        .iter()
                        .map(|p| format!("#{}:{}", p.pixel_index, p.reference))
                        .collect();
                    ui.label(
                        RichText::new(format!(
                            "{} ({}.{}{}) → {}",
                            ch.protocol,
                            ch.mcu_ref,
                            ch.data_pin,
                            res,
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
                app.project.hardware.nets.len()
            ))
            .color(TEXT_MUTED),
        )
        .default_open(false)
        .show(ui, |ui| {
            for net in &app.project.hardware.nets {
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
