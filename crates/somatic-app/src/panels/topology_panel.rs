use crate::state::{SomaticApp, TopologySubTab};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, ACCENT_VIOLET, BG_CANVAS, BG_SURFACE,
    BORDER_HAIRLINE, TEXT_MUTED, TEXT_PRIMARY,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use somatic_core::{
    BusDefinition, BusId, BusProtocol, ChainId, DaisyChainConfig, DaisyChainKind, DiodeDirection,
    ElectricalConfig, HardwareNode, HardwareNodeId, HardwareNodeRole, MatrixConfig, MatrixId,
    MatrixKind, PinAssignment, PinCapability, PullMode,
};
use std::collections::{BTreeMap, BTreeSet};

pub fn show_topology_panel(app: &mut SomaticApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for (tab, label) in [
            (TopologySubTab::Schematic, "Schematic Graph"),
            (TopologySubTab::Pins, "Pins & Nodes"),
            (TopologySubTab::Buses, "Buses (I2C/SPI)"),
            (TopologySubTab::Matrices, "Matrices"),
            (TopologySubTab::DaisyChains, "Daisy Chains"),
        ] {
            if ui
                .selectable_label(app.topology_subtab == tab, label)
                .clicked()
            {
                app.topology_subtab = tab;
            }
        }

        ui.separator();

        ui.menu_button("+ Add IC / Node", |ui| {
            let offset = app.project.topology.nodes.len() as f32 * 40.0;
            if ui.button("RP2040 MCU").clicked() {
                let id = HardwareNodeId::generate();
                app.apply_mutation("Add RP2040 MCU", |p| {
                    p.topology.nodes.push(HardwareNode::rp2040(
                        id,
                        "RP2040 MCU",
                        None,
                        [220.0 + offset, 140.0],
                    ));
                });
                ui.close_menu();
            }
            if ui.button("CD74HC4067 16-Ch Mux").clicked() {
                let id = HardwareNodeId::generate();
                app.apply_mutation("Add CD74HC4067 Mux", |p| {
                    p.topology.nodes.push(HardwareNode::cd74hc4067(
                        id,
                        "CD74HC4067 Mux",
                        None,
                        [480.0 + offset, 100.0],
                    ));
                });
                ui.close_menu();
            }
            if ui.button("74HC165 Input Shift Reg").clicked() {
                let id = HardwareNodeId::generate();
                app.apply_mutation("Add 74HC165 Shift Reg", |p| {
                    p.topology.nodes.push(HardwareNode::sr_74hc165(
                        id,
                        "74HC165 Shift Reg",
                        None,
                        [480.0 + offset, 260.0],
                    ));
                });
                ui.close_menu();
            }
            if ui.button("IS31FL3731 LED Driver").clicked() {
                let id = HardwareNodeId::generate();
                app.apply_mutation("Add IS31FL3731 Driver", |p| {
                    p.topology.nodes.push(HardwareNode::is31fl3731(
                        id,
                        "IS31FL3731 Driver",
                        None,
                        [480.0 + offset, 360.0],
                    ));
                });
                ui.close_menu();
            }
        });
    });

    ui.separator();

    match app.topology_subtab {
        TopologySubTab::Schematic => show_schematic_graph(app, ui),
        TopologySubTab::Pins => show_pins_and_nodes(app, ui),
        TopologySubTab::Buses => show_buses_editor(app, ui),
        TopologySubTab::Matrices => show_matrices_editor(app, ui),
        TopologySubTab::DaisyChains => show_chains_editor(app, ui),
    }
}

fn show_schematic_graph(app: &mut SomaticApp, ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BG_CANVAS);

    if response.dragged_by(egui::PointerButton::Middle)
        || response.dragged_by(egui::PointerButton::Secondary)
    {
        app.topology_pan += response.drag_delta();
    }

    // Subtle schematic grid
    let step = 24.0;
    let ox = app.topology_pan.x.rem_euclid(step);
    let oy = app.topology_pan.y.rem_euclid(step);
    let mut gx = rect.min.x + ox;
    while gx < rect.max.x {
        painter.line_segment(
            [Pos2::new(gx, rect.min.y), Pos2::new(gx, rect.max.y)],
            Stroke::new(1.0_f32, Color32::from_rgb(22, 27, 36)),
        );
        gx += step;
    }
    let mut gy = rect.min.y + oy;
    while gy < rect.max.y {
        painter.line_segment(
            [Pos2::new(rect.min.x, gy), Pos2::new(rect.max.x, gy)],
            Stroke::new(1.0_f32, Color32::from_rgb(22, 27, 36)),
        );
        gy += step;
    }

    let origin = rect.min + app.topology_pan;
    let node_size = Vec2::new(178.0, 94.0);

    // Compute screen positions for hardware nodes
    let mut node_centers: BTreeMap<HardwareNodeId, Pos2> = BTreeMap::new();
    for node in &app.project.topology.nodes {
        let p = origin + Vec2::new(node.diagram_pos[0], node.diagram_pos[1]);
        node_centers.insert(node.id.clone(), p);
    }

    // Draw logical subsystem boxes (Buses, Matrices, Daisy Chains) connected to their host MCU
    let mut sub_y = 65.0;
    for bus in &app.project.topology.buses {
        let box_pos = origin + Vec2::new(40.0, sub_y);
        let box_rect = Rect::from_min_size(box_pos, Vec2::new(165.0, 62.0));
        if let Some(&host_p) = node_centers.get(&bus.host_node) {
            painter.line_segment(
                [box_rect.right_center(), host_p],
                Stroke::new(2.0_f32, ACCENT_CYAN),
            );
        }
        draw_subsystem_card(
            &painter,
            box_rect,
            ACCENT_CYAN,
            &bus.name,
            &format!("{} • {} device(s)", bus.protocol.label(), bus.devices.len()),
        );
        sub_y += 82.0;
    }

    for mtx in &app.project.topology.matrices {
        let box_pos = origin + Vec2::new(40.0, sub_y);
        let box_rect = Rect::from_min_size(box_pos, Vec2::new(165.0, 62.0));
        if let Some(&host_p) = node_centers.get(&mtx.host_node) {
            painter.line_segment(
                [box_rect.right_center(), host_p],
                Stroke::new(2.0_f32, ACCENT_AMBER),
            );
        }
        draw_subsystem_card(
            &painter,
            box_rect,
            ACCENT_AMBER,
            &mtx.name,
            &format!(
                "{}x{} Matrix • {} cells",
                mtx.row_pins.len(),
                mtx.col_pins.len(),
                mtx.cells.len()
            ),
        );
        sub_y += 82.0;
    }

    for ch in &app.project.topology.daisy_chains {
        let box_pos = origin + Vec2::new(40.0, sub_y);
        let box_rect = Rect::from_min_size(box_pos, Vec2::new(165.0, 62.0));
        if let Some(&host_p) = node_centers.get(&ch.host_node) {
            let col = match ch.kind {
                DaisyChainKind::AddressableLedWs2812 => ACCENT_VIOLET,
                _ => ACCENT_EMERALD,
            };
            painter.line_segment([box_rect.right_center(), host_p], Stroke::new(2.0_f32, col));
            draw_subsystem_card(
                &painter,
                box_rect,
                col,
                &ch.name,
                &format!(
                    "Pin {} • {}/{} slots",
                    ch.data_pin,
                    ch.entries.len(),
                    ch.chain_length
                ),
            );
        }
        sub_y += 82.0;
    }

    // Draw edges between expander nodes and MCU via shared pin assignments
    for node in &app.project.topology.nodes {
        if let Some(ref cid) = node.component_id {
            let host_ids: BTreeSet<HardwareNodeId> = app
                .project
                .topology
                .pin_assignments
                .iter()
                .filter(|pa| &pa.component_id == cid)
                .map(|pa| pa.target_node.clone())
                .collect();
            if let Some(&from_p) = node_centers.get(&node.id) {
                for hid in host_ids {
                    if let Some(&to_p) = node_centers.get(&hid) {
                        painter.line_segment([from_p, to_p], Stroke::new(2.0_f32, ACCENT_EMERALD));
                    }
                }
            }
        }
    }

    // Draw interactive draggable Hardware Nodes
    let node_ids: Vec<HardwareNodeId> = app
        .project
        .topology
        .nodes
        .iter()
        .map(|n| n.id.clone())
        .collect();

    for nid in node_ids {
        let Some(node_snap) = app.project.topology.node(&nid).cloned() else {
            continue;
        };
        let center = origin + Vec2::new(node_snap.diagram_pos[0], node_snap.diagram_pos[1]);
        let card_rect = Rect::from_center_size(center, node_size);

        let accent = match node_snap.role {
            HardwareNodeRole::Mcu => ACCENT_AMBER,
            HardwareNodeRole::Multiplexer => ACCENT_EMERALD,
            HardwareNodeRole::ShiftRegisterIn | HardwareNodeRole::ShiftRegisterOut => ACCENT_CYAN,
            HardwareNodeRole::LedDriver => ACCENT_VIOLET,
        };
        let is_selected = app.selected_topology_node.as_ref() == Some(&nid);

        let pin_use_count = app
            .project
            .topology
            .pin_assignments
            .iter()
            .filter(|pa| pa.target_node == nid)
            .count();

        painter.rect_filled(card_rect, CornerRadius::same(4), BG_SURFACE);
        painter.rect_stroke(
            card_rect,
            CornerRadius::same(4),
            Stroke::new(if is_selected { 2.0_f32 } else { 1.2_f32 }, accent),
            egui::StrokeKind::Inside,
        );
        // Header strip
        let header_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_rect.width(), 22.0));
        painter.rect_filled(
            header_rect,
            CornerRadius {
                nw: 4,
                ne: 4,
                sw: 0,
                se: 0,
            },
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36),
        );
        painter.text(
            Pos2::new(header_rect.min.x + 6.0, header_rect.center().y),
            Align2::LEFT_CENTER,
            &node_snap.name,
            FontId::proportional(11.5),
            TEXT_PRIMARY,
        );
        painter.text(
            Pos2::new(card_rect.min.x + 8.0, card_rect.min.y + 34.0),
            Align2::LEFT_TOP,
            format!("{} • {}", node_snap.role.label(), node_snap.part_model),
            FontId::monospace(10.0),
            accent,
        );
        painter.text(
            Pos2::new(card_rect.min.x + 8.0, card_rect.min.y + 54.0),
            Align2::LEFT_TOP,
            format!(
                "{} pins total • {} direct signals",
                node_snap.pins.len(),
                pin_use_count
            ),
            FontId::monospace(9.5),
            TEXT_MUTED,
        );
        painter.text(
            Pos2::new(card_rect.min.x + 8.0, card_rect.max.y - 14.0),
            Align2::LEFT_BOTTOM,
            format!("ID: {}", node_snap.id),
            FontId::monospace(8.5),
            TEXT_MUTED,
        );

        let node_resp = ui.interact(card_rect, ui.id().with(&nid), Sense::click_and_drag());
        if node_resp.clicked() {
            app.selected_topology_node = Some(nid.clone());
        }
        if node_resp.dragged() {
            app.selected_topology_node = Some(nid.clone());
            let d = node_resp.drag_delta();
            if let Some(n) = app.project.topology.node_mut(&nid) {
                n.diagram_pos[0] += d.x;
                n.diagram_pos[1] += d.y;
            }
        }
    }

    painter.text(
        Pos2::new(rect.min.x + 8.0, rect.max.y - 8.0),
        Align2::LEFT_BOTTOM,
        "Drag IC blocks to arrange • Middle/Right-drag to pan • Switch tabs above to edit pins, buses, matrices & chains",
        FontId::monospace(9.5),
        TEXT_MUTED,
    );
}

fn draw_subsystem_card(
    painter: &egui::Painter,
    rect: Rect,
    accent: Color32,
    title: &str,
    subtitle: &str,
) {
    painter.rect_filled(rect, CornerRadius::same(4), BG_SURFACE);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.2_f32, accent),
        egui::StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(rect.min.x + 8.0, rect.min.y + 10.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(11.0),
        TEXT_PRIMARY,
    );
    painter.text(
        Pos2::new(rect.min.x + 8.0, rect.min.y + 32.0),
        Align2::LEFT_TOP,
        subtitle,
        FontId::monospace(9.5),
        accent,
    );
}

fn show_pins_and_nodes(app: &mut SomaticApp, ui: &mut Ui) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        // Node selector & pin bank overview
        ui.horizontal(|ui| {
            ui.label(RichText::new("Hardware Node Pin Bank:").strong());
            for node in &app.project.topology.nodes {
                let sel = app.selected_topology_node.as_ref() == Some(&node.id);
                if ui.selectable_label(sel, &node.name).clicked() {
                    app.selected_topology_node = Some(node.id.clone());
                }
            }
        });

        if let Some(ref sel_nid) = app.selected_topology_node.clone()
            && let Some(node) = app.project.topology.node(sel_nid).cloned()
        {
            ui.add_space(4.0);
            Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for pin in &node.pins {
                            let assigned_to: Vec<String> = app
                                .project
                                .topology
                                .pin_assignments
                                .iter()
                                .filter(|pa| pa.target_node == node.id && pa.target_pin == pin.name)
                                .map(|pa| {
                                    app.project
                                        .layout
                                        .component(&pa.component_id)
                                        .map(|c| format!("{}.{}", c.name, pa.terminal))
                                        .unwrap_or_else(|| pa.terminal.clone())
                                })
                                .collect();
                            let in_bus = app.project.topology.buses.iter().any(|b| {
                                b.host_node == node.id
                                    && b.host_pins.values().any(|p| p == &pin.name)
                            });
                            let in_mtx = app.project.topology.matrices.iter().any(|m| {
                                m.host_node == node.id
                                    && (m.row_pins.contains(&pin.name)
                                        || m.col_pins.contains(&pin.name))
                            });
                            let in_chain = app.project.topology.daisy_chains.iter().any(|c| {
                                c.host_node == node.id
                                    && (c.data_pin == pin.name
                                        || c.clock_pin.as_deref() == Some(pin.name.as_str())
                                        || c.latch_pin.as_deref() == Some(pin.name.as_str()))
                            });

                            let total_uses = assigned_to.len()
                                + usize::from(in_bus)
                                + usize::from(in_mtx)
                                + usize::from(in_chain);

                            let col = if total_uses > 1 {
                                ACCENT_ROSE
                            } else if !assigned_to.is_empty() {
                                ACCENT_EMERALD
                            } else if in_bus {
                                ACCENT_CYAN
                            } else if in_mtx {
                                ACCENT_AMBER
                            } else if in_chain {
                                ACCENT_VIOLET
                            } else {
                                TEXT_MUTED
                            };

                            let adc_tag = if pin.has(PinCapability::Adc) { "*" } else { "" };
                            let label = format!("{}{}", pin.name, adc_tag);
                            let hover = if !assigned_to.is_empty() {
                                format!("{} -> {}", pin.name, assigned_to.join(", "))
                            } else if in_bus {
                                format!("{} (Bus signal)", pin.name)
                            } else if in_mtx {
                                format!("{} (Matrix scan)", pin.name)
                            } else if in_chain {
                                format!("{} (Daisy chain)", pin.name)
                            } else {
                                format!("{} (Free; * = ADC capable)", pin.name)
                            };
                            ui.label(
                                RichText::new(label)
                                    .monospace()
                                    .size(10.5)
                                    .color(col)
                                    .background_color(Color32::from_rgba_unmultiplied(
                                        col.r(),
                                        col.g(),
                                        col.b(),
                                        24,
                                    )),
                            )
                            .on_hover_text(hover);
                        }
                    });
                });
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Direct Pin Assignments")
                    .strong()
                    .color(ACCENT_CYAN),
            );
            if ui.small_button("+ Add Assignment").clicked()
                && let (Some(comp), Some(node)) = (
                    app.project.layout.components.first().cloned(),
                    app.project.topology.nodes.first().cloned(),
                )
            {
                let pin_name = node
                    .pins
                    .first()
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "GP0".to_owned());
                let idx = app.project.topology.pin_assignments.len() + 1;
                app.apply_mutation("Add pin assignment", |p| {
                    p.topology.pin_assignments.push(PinAssignment {
                        id: format!("pa_custom_{idx}"),
                        component_id: comp.id,
                        terminal: "SIG".to_owned(),
                        target_node: node.id,
                        target_pin: pin_name,
                        electrical: ElectricalConfig {
                            pull: PullMode::PullUp,
                            active_low: true,
                            adc_bits: None,
                        },
                    });
                });
            }
        });

        let mut remove_idx = None;
        let count = app.project.topology.pin_assignments.len();
        egui::Grid::new("pin_assign_table")
            .striped(true)
            .num_columns(6)
            .spacing([8.0, 3.0])
            .show(ui, |ui| {
                ui.strong("Component");
                ui.strong("Terminal");
                ui.strong("Target IC / Node");
                ui.strong("Pin");
                ui.strong("Pull / Low");
                ui.strong("");
                ui.end_row();

                for i in 0..count {
                    let pa = app.project.topology.pin_assignments[i].clone();
                    let comp_name = app
                        .project
                        .layout
                        .component(&pa.component_id)
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| pa.component_id.0.clone());

                    let mut new_cid = pa.component_id.clone();
                    egui::ComboBox::from_id_salt(("pa_c", i))
                        .selected_text(&comp_name)
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for c in &app.project.layout.components {
                                ui.selectable_value(&mut new_cid, c.id.clone(), &c.name);
                            }
                        });
                    if new_cid != pa.component_id {
                        app.apply_mutation("Change pin assignment component", |p| {
                            p.topology.pin_assignments[i].component_id = new_cid;
                        });
                    }

                    let mut term_txt = pa.terminal.clone();
                    if ui
                        .add(egui::TextEdit::singleline(&mut term_txt).desired_width(60.0))
                        .changed()
                    {
                        app.apply_mutation("Edit terminal name", |p| {
                            p.topology.pin_assignments[i].terminal = term_txt;
                        });
                    }

                    let node_name = app
                        .project
                        .topology
                        .node(&pa.target_node)
                        .map(|n| n.name.clone())
                        .unwrap_or_else(|| pa.target_node.0.clone());
                    let mut new_nid = pa.target_node.clone();
                    egui::ComboBox::from_id_salt(("pa_n", i))
                        .selected_text(&node_name)
                        .width(140.0)
                        .show_ui(ui, |ui| {
                            for n in &app.project.topology.nodes {
                                ui.selectable_value(&mut new_nid, n.id.clone(), &n.name);
                            }
                        });
                    if new_nid != pa.target_node {
                        app.apply_mutation("Change target node", |p| {
                            p.topology.pin_assignments[i].target_node = new_nid;
                        });
                    }

                    let mut new_pin = pa.target_pin.clone();
                    let pins_for_node: Vec<String> = app
                        .project
                        .topology
                        .node(&pa.target_node)
                        .map(|n| n.pins.iter().map(|p| p.name.clone()).collect())
                        .unwrap_or_default();
                    egui::ComboBox::from_id_salt(("pa_p", i))
                        .selected_text(&new_pin)
                        .width(68.0)
                        .show_ui(ui, |ui| {
                            for pn in &pins_for_node {
                                ui.selectable_value(&mut new_pin, pn.clone(), pn);
                            }
                        });
                    if new_pin != pa.target_pin {
                        app.apply_mutation("Reassign pin", |p| {
                            p.topology.pin_assignments[i].target_pin = new_pin;
                        });
                    }

                    let mut pull = pa.electrical.pull;
                    egui::ComboBox::from_id_salt(("pa_pull", i))
                        .selected_text(format!("{pull:?}"))
                        .width(75.0)
                        .show_ui(ui, |ui| {
                            for m in [PullMode::None, PullMode::PullUp, PullMode::PullDown] {
                                ui.selectable_value(&mut pull, m, format!("{m:?}"));
                            }
                        });
                    if pull != pa.electrical.pull {
                        app.apply_mutation("Change pull mode", |p| {
                            p.topology.pin_assignments[i].electrical.pull = pull;
                        });
                    }

                    if ui.small_button("×").clicked() {
                        remove_idx = Some(i);
                    }
                    ui.end_row();
                }
            });

        if let Some(idx) = remove_idx {
            app.apply_mutation("Remove pin assignment", |p| {
                p.topology.pin_assignments.remove(idx);
            });
        }
    });
}

fn show_buses_editor(app: &mut SomaticApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Hardware Buses").strong().color(ACCENT_CYAN));
        if ui.small_button("+ Add I2C Bus").clicked()
            && let Some(host) = app.project.topology.nodes.first().map(|n| n.id.clone())
        {
            let mut pins = BTreeMap::new();
            pins.insert("SDA".to_owned(), "GP0".to_owned());
            pins.insert("SCL".to_owned(), "GP1".to_owned());
            app.apply_mutation("Add I2C bus", |p| {
                p.topology.buses.push(BusDefinition {
                    id: BusId::generate(),
                    name: format!("I2C{}", p.topology.buses.len()),
                    protocol: BusProtocol::I2c { clock_khz: 400 },
                    host_node: host,
                    host_pins: pins,
                    devices: Vec::new(),
                });
            });
        }
        if ui.small_button("+ Add SPI Bus").clicked()
            && let Some(host) = app.project.topology.nodes.first().map(|n| n.id.clone())
        {
            let mut pins = BTreeMap::new();
            pins.insert("MOSI".to_owned(), "GP19".to_owned());
            pins.insert("SCK".to_owned(), "GP18".to_owned());
            app.apply_mutation("Add SPI bus", |p| {
                p.topology.buses.push(BusDefinition {
                    id: BusId::generate(),
                    name: format!("SPI{}", p.topology.buses.len()),
                    protocol: BusProtocol::Spi {
                        clock_mhz: 8.0,
                        mode: 0,
                    },
                    host_node: host,
                    host_pins: pins,
                    devices: Vec::new(),
                });
            });
        }
    });
    ui.separator();

    let mut remove_bus = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for i in 0..app.project.topology.buses.len() {
            let bus = app.project.topology.buses[i].clone();
            Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&bus.name).strong().color(ACCENT_CYAN));
                        ui.label(
                            RichText::new(bus.protocol.label())
                                .monospace()
                                .color(ACCENT_AMBER),
                        );
                        if ui.small_button("Delete").clicked() {
                            remove_bus = Some(i);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (sig, pin) in &bus.host_pins {
                            ui.label(RichText::new(format!("{sig}={pin}")).monospace().size(10.5));
                        }
                    });
                    for dev in &bus.devices {
                        ui.label(
                            RichText::new(format!("  • {}  @ {}", dev.label, dev.address_or_cs))
                                .monospace()
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                    }
                });
            ui.add_space(4.0);
        }
    });
    if let Some(idx) = remove_bus {
        app.apply_mutation("Delete bus", |p| {
            p.topology.buses.remove(idx);
        });
    }
}

fn show_matrices_editor(app: &mut SomaticApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Scan Matrices").strong().color(ACCENT_AMBER));
        if ui.small_button("+ Add 2x2 Switch Matrix").clicked()
            && let Some(host) = app.project.topology.nodes.first().map(|n| n.id.clone())
        {
            app.apply_mutation("Add switch matrix", |p| {
                p.topology.matrices.push(MatrixConfig {
                    id: MatrixId::generate(),
                    name: format!("Matrix {}", p.topology.matrices.len() + 1),
                    kind: MatrixKind::SwitchMatrix,
                    host_node: host,
                    row_pins: vec!["GP20".to_owned(), "GP21".to_owned()],
                    col_pins: vec!["GP14".to_owned(), "GP15".to_owned()],
                    diode_direction: DiodeDirection::ColToRow,
                    cells: Vec::new(),
                });
            });
        }
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        for mtx in &app.project.topology.matrices {
            Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&mtx.name).strong().color(ACCENT_AMBER));
                        ui.label(
                            RichText::new(format!(
                                "Rows: [{}] | Cols: [{}] | Diode: {:?}",
                                mtx.row_pins.join(", "),
                                mtx.col_pins.join(", "),
                                mtx.diode_direction
                            ))
                            .monospace()
                            .size(10.5)
                            .color(TEXT_MUTED),
                        );
                    });

                    egui::Grid::new(("mtx_grid", &mtx.id))
                        .striped(true)
                        .spacing([6.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("");
                            for (c, cpin) in mtx.col_pins.iter().enumerate() {
                                ui.strong(format!("C{c} ({cpin})"));
                            }
                            ui.end_row();
                            for (r, rpin) in mtx.row_pins.iter().enumerate() {
                                ui.strong(format!("R{r} ({rpin})"));
                                for c in 0..mtx.col_pins.len() {
                                    let cell_lbl = mtx
                                        .cells
                                        .iter()
                                        .find(|cell| cell.row == r && cell.col == c)
                                        .map(|cell| {
                                            app.project
                                                .layout
                                                .component(&cell.component_id)
                                                .map(|comp| comp.name.clone())
                                                .unwrap_or_else(|| cell.component_id.0.clone())
                                        })
                                        .unwrap_or_else(|| "—".to_owned());
                                    ui.label(RichText::new(cell_lbl).monospace().size(10.5));
                                }
                                ui.end_row();
                            }
                        });
                });
            ui.add_space(6.0);
        }
    });
}

fn show_chains_editor(app: &mut SomaticApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Daisy Chains (Shift Registers & Addressable LEDs)")
                .strong()
                .color(ACCENT_VIOLET),
        );
        if ui.small_button("+ Add WS2812B Chain").clicked()
            && let Some(host) = app.project.topology.nodes.first().map(|n| n.id.clone())
        {
            app.apply_mutation("Add LED daisy chain", |p| {
                p.topology.daisy_chains.push(DaisyChainConfig {
                    id: ChainId::generate(),
                    name: format!("WS2812 Chain {}", p.topology.daisy_chains.len() + 1),
                    kind: DaisyChainKind::AddressableLedWs2812,
                    host_node: host,
                    data_pin: "GP3".to_owned(),
                    clock_pin: None,
                    latch_pin: None,
                    chain_length: 16,
                    entries: Vec::new(),
                });
            });
        }
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        for ch in &app.project.topology.daisy_chains {
            Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&ch.name).strong().color(ACCENT_VIOLET));
                        ui.label(
                            RichText::new(format!(
                                "{} | DATA={} CLK={} LATCH={} | {}/{}",
                                ch.kind.label(),
                                ch.data_pin,
                                ch.clock_pin.as_deref().unwrap_or("—"),
                                ch.latch_pin.as_deref().unwrap_or("—"),
                                ch.entries.len(),
                                ch.chain_length
                            ))
                            .monospace()
                            .size(10.5)
                            .color(TEXT_MUTED),
                        );
                    });
                    egui::CollapsingHeader::new(format!(
                        "Ordered Chain Slots ({})",
                        ch.entries.len()
                    ))
                    .id_salt(("chain_slots", &ch.id))
                    .default_open(false)
                    .show(ui, |ui| {
                        for entry in &ch.entries {
                            let cname = app
                                .project
                                .layout
                                .component(&entry.component_id)
                                .map(|c| c.name.as_str())
                                .unwrap_or(entry.component_id.as_str());
                            ui.label(
                                RichText::new(format!(
                                    "  #{:02}  {}.{}",
                                    entry.index, cname, entry.slot_or_terminal
                                ))
                                .monospace()
                                .size(10.5),
                            );
                        }
                    });
                });
            ui.add_space(6.0);
        }
    });
}
