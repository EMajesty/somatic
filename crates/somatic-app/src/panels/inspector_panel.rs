use crate::state::{DockTab, SomaticApp};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_VIOLET, BG_SURFACE, BORDER_HAIRLINE,
    TEXT_MUTED,
};
use egui::{Color32, CornerRadius, Frame, RichText, Stroke, Ui};
use somatic_core::{
    CcMode, ComponentBinding, ComponentId, FeedbackRule, FeedbackSource, FeedbackTargetMode,
    LayerDefinition, LayerId, LayerSwitchMode, MidiAction, ModifierDefinition, ModifierId,
    ParamType, ParamValue, TriggerMode,
};

pub fn show_inspector_panel(app: &mut SomaticApp, ui: &mut Ui) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        if app.selected_components.is_empty() {
            show_project_and_enclosure_inspector(app, ui);
        } else if app.selected_components.len() == 1 {
            let cid = app.selected_components[0].clone();
            show_single_component_inspector(app, ui, &cid);
        } else {
            show_multi_selection_inspector(app, ui);
        }
    });
}

fn show_project_and_enclosure_inspector(app: &mut SomaticApp, ui: &mut Ui) {
    ui.label(
        RichText::new("Project & Enclosure")
            .strong()
            .color(ACCENT_CYAN),
    );
    ui.separator();

    let before = app.project.clone();
    let mut changed = false;

    egui::Grid::new("proj_meta_grid")
        .num_columns(2)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            ui.label("Project");
            changed |= ui
                .text_edit_singleline(&mut app.project.metadata.name)
                .changed();
            ui.end_row();

            ui.label("Author");
            changed |= ui
                .text_edit_singleline(&mut app.project.metadata.author)
                .changed();
            ui.end_row();

            ui.label("Material");
            changed |= ui
                .text_edit_singleline(&mut app.project.layout.enclosure.material)
                .changed();
            ui.end_row();

            ui.label("Width (mm)");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut app.project.layout.enclosure.width_mm)
                        .range(40.0..=1000.0)
                        .speed(1.0)
                        .suffix(" mm"),
                )
                .changed();
            ui.end_row();

            ui.label("Height (mm)");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut app.project.layout.enclosure.height_mm)
                        .range(40.0..=800.0)
                        .speed(1.0)
                        .suffix(" mm"),
                )
                .changed();
            ui.end_row();

            ui.label("Corner R");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut app.project.layout.enclosure.corner_radius_mm)
                        .range(0.0..=30.0)
                        .speed(0.5)
                        .suffix(" mm"),
                )
                .changed();
            ui.end_row();

            ui.label("Grid Pitch");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut app.project.layout.grid_pitch_mm)
                        .range(0.5..=25.0)
                        .speed(0.5)
                        .suffix(" mm"),
                )
                .changed();
            ui.end_row();
        });

    if changed {
        app.record_edit("Update enclosure / project", before);
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("MIDI Layers").strong().color(ACCENT_CYAN));
        if ui.small_button("+ Add Layer").clicked() {
            let n = app.project.behaviour.layers.len() + 1;
            app.apply_mutation("Add layer", |p| {
                p.behaviour.layers.push(LayerDefinition {
                    id: LayerId::generate(),
                    name: format!("Layer {n}"),
                    color: [120, 190, 255],
                    description: String::new(),
                });
            });
        }
    });
    ui.separator();

    let layer_count = app.project.behaviour.layers.len();
    let mut remove_layer_idx = None;
    for i in 0..layer_count {
        let lid = app.project.behaviour.layers[i].id.clone();
        let is_active = app.active_layer == lid;
        ui.horizontal(|ui| {
            if ui.selectable_label(is_active, "●").clicked() {
                app.active_layer = lid.clone();
                app.led_runtime.active_layer = lid;
            }
            let before_l = app.project.clone();
            if ui
                .text_edit_singleline(&mut app.project.behaviour.layers[i].name)
                .changed()
            {
                app.record_edit("Rename layer", before_l);
            }
            if layer_count > 1 && ui.small_button("×").clicked() {
                remove_layer_idx = Some(i);
            }
        });
    }
    if let Some(idx) = remove_layer_idx {
        app.apply_mutation("Remove layer", |p| {
            p.behaviour.layers.remove(idx);
        });
        if let Some(first) = app.project.behaviour.layers.first() {
            app.active_layer = first.id.clone();
        }
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Modifiers").strong().color(ACCENT_AMBER));
        if ui.small_button("+ Add").clicked() {
            let n = app.project.behaviour.modifiers.len() + 1;
            app.apply_mutation("Add modifier", |p| {
                p.behaviour.modifiers.push(ModifierDefinition {
                    id: ModifierId::generate(),
                    name: format!("Fn{n}"),
                    description: "Custom modifier".to_owned(),
                });
            });
        }
    });
    ui.separator();
    for i in 0..app.project.behaviour.modifiers.len() {
        let before_m = app.project.clone();
        if ui
            .text_edit_singleline(&mut app.project.behaviour.modifiers[i].name)
            .changed()
        {
            app.record_edit("Rename modifier", before_m);
        }
    }
}

fn show_multi_selection_inspector(app: &mut SomaticApp, ui: &mut Ui) {
    let count = app.selected_components.len();
    ui.label(
        RichText::new(format!("{count} Components Selected"))
            .strong()
            .color(ACCENT_AMBER),
    );
    ui.separator();

    ui.horizontal_wrapped(|ui| {
        if ui.button("Duplicate").clicked() {
            app.duplicate_selection();
        }
        if ui.button("Rotate 90°").clicked() {
            app.rotate_selection(90.0);
        }
        if ui.button("Group").clicked() {
            let ids = app.selected_components.clone();
            let idx = app.project.layout.groups.len() + 1;
            app.apply_mutation("Group components", |p| {
                p.layout.group_components(&ids, format!("Group {idx}"));
            });
        }
        if ui.button("Save as Composite").clicked() {
            app.show_composite_modal = true;
            app.focus_tab(DockTab::Library);
        }
        if ui.button("Delete").clicked() {
            app.delete_selection();
        }
    });

    ui.add_space(6.0);
    for id in app.selected_components.clone() {
        if let Some(c) = app.project.layout.component(&id) {
            ui.horizontal(|ui| {
                if ui.small_button(&c.name).clicked() {
                    app.selected_components = vec![id.clone()];
                }
                ui.label(
                    RichText::new(format!(
                        "({:.1}, {:.1} mm)",
                        c.position_mm.x, c.position_mm.y
                    ))
                    .monospace()
                    .size(10.5)
                    .color(TEXT_MUTED),
                );
            });
        }
    }
}

fn show_single_component_inspector(app: &mut SomaticApp, ui: &mut Ui, cid: &ComponentId) {
    let Some(comp_snapshot) = app.project.layout.component(cid).cloned() else {
        return;
    };
    let Some(def) = app.registry.get(&comp_snapshot.definition_id).cloned() else {
        ui.label(RichText::new("Unknown component definition").color(Color32::RED));
        return;
    };

    // Component Header
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&def.name).strong().color(ACCENT_CYAN));
                if def.is_composite() {
                    ui.label(
                        RichText::new("COMPOSITE")
                            .monospace()
                            .size(9.5)
                            .color(ACCENT_VIOLET),
                    );
                }
            });
            ui.label(
                RichText::new(format!("ID: {}  |  Def: {}", comp_snapshot.id, def.id))
                    .monospace()
                    .size(10.0)
                    .color(TEXT_MUTED),
            );
            ui.horizontal_wrapped(|ui| {
                for cap in &def.capabilities {
                    ui.label(
                        RichText::new(format!("{}: {}", cap.id, cap.kind.short_badge()))
                            .monospace()
                            .size(9.5)
                            .color(ACCENT_EMERALD),
                    );
                }
            });
        });

    ui.add_space(6.0);

    // 1. Physical Transform
    egui::CollapsingHeader::new(RichText::new("Physical Layout").strong())
        .default_open(true)
        .show(ui, |ui| {
            let before = app.project.clone();
            let mut changed = false;
            if let Some(comp) = app.project.layout.component_mut(cid) {
                egui::Grid::new("comp_transform_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Name");
                        changed |= ui.text_edit_singleline(&mut comp.name).changed();
                        ui.end_row();

                        ui.label("Position X");
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut comp.position_mm.x)
                                    .speed(0.5)
                                    .suffix(" mm"),
                            )
                            .changed();
                        ui.end_row();

                        ui.label("Position Y");
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut comp.position_mm.y)
                                    .speed(0.5)
                                    .suffix(" mm"),
                            )
                            .changed();
                        ui.end_row();

                        ui.label("Rotation");
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut comp.rotation_deg)
                                    .speed(1.0)
                                    .range(0.0..=359.0)
                                    .suffix("°"),
                            )
                            .changed();
                        ui.end_row();

                        ui.label("Locked");
                        changed |= ui.checkbox(&mut comp.locked, "Lock transform").changed();
                        ui.end_row();

                        ui.label("Notes");
                        changed |= ui.text_edit_singleline(&mut comp.notes).changed();
                        ui.end_row();
                    });
            }
            if changed {
                app.record_edit("Edit component transform", before);
            }
        });

    // 2. Definition-Driven Component Parameters (NO hardcoded per-part UI!)
    if !def.params.is_empty() {
        egui::CollapsingHeader::new(RichText::new("Component Parameters").strong())
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("comp_params_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        for schema in &def.params {
                            let current = app
                                .project
                                .behaviour
                                .get_param(cid, &schema.key)
                                .cloned()
                                .unwrap_or_else(|| schema.default.clone());

                            let label_resp = ui.label(&schema.label);
                            label_resp.on_hover_text(&schema.description);

                            let mut updated: Option<ParamValue> = None;
                            match (&schema.param_type, current) {
                                (ParamType::Float { min, max, step }, ParamValue::Float(mut v)) => {
                                    let mut dv = egui::DragValue::new(&mut v)
                                        .range(*min..=*max)
                                        .speed(*step);
                                    if let Some(ref u) = schema.unit {
                                        dv = dv.suffix(format!(" {u}"));
                                    }
                                    if ui.add(dv).changed() {
                                        updated = Some(ParamValue::Float(v));
                                    }
                                }
                                (ParamType::Int { min, max }, ParamValue::Int(mut v)) => {
                                    let mut dv = egui::DragValue::new(&mut v).range(*min..=*max);
                                    if let Some(ref u) = schema.unit {
                                        dv = dv.suffix(format!(" {u}"));
                                    }
                                    if ui.add(dv).changed() {
                                        updated = Some(ParamValue::Int(v));
                                    }
                                }
                                (ParamType::Bool, ParamValue::Bool(mut v)) => {
                                    if ui.checkbox(&mut v, "").changed() {
                                        updated = Some(ParamValue::Bool(v));
                                    }
                                }
                                (ParamType::Enum { options }, ParamValue::Enum(mut v)) => {
                                    let prev = v.clone();
                                    egui::ComboBox::from_id_salt(("param", cid, &schema.key))
                                        .selected_text(&v)
                                        .show_ui(ui, |ui| {
                                            for opt in options {
                                                ui.selectable_value(&mut v, opt.clone(), opt);
                                            }
                                        });
                                    if v != prev {
                                        updated = Some(ParamValue::Enum(v));
                                    }
                                }
                                (ParamType::Text, ParamValue::Text(mut v)) => {
                                    if ui.text_edit_singleline(&mut v).changed() {
                                        updated = Some(ParamValue::Text(v));
                                    }
                                }
                                (ParamType::ColorRgb, ParamValue::ColorRgb(mut c)) => {
                                    if ui.color_edit_button_srgb(&mut c).changed() {
                                        updated = Some(ParamValue::ColorRgb(c));
                                    }
                                }
                                _ => {
                                    ui.label(RichText::new("—").color(TEXT_MUTED));
                                }
                            }
                            if let Some(val) = updated {
                                let key = schema.key.clone();
                                app.apply_mutation(format!("Set parameter {key}"), |p| {
                                    p.behaviour.set_param(cid.clone(), key, val);
                                });
                            }
                            ui.end_row();
                        }
                    });
            });
    }

    // 3. Hardware Topology Binding Summary
    egui::CollapsingHeader::new(RichText::new("Hardware Wiring").strong())
        .default_open(true)
        .show(ui, |ui| {
            let direct = app.project.topology.assignments_for_component(cid);
            let matrix_cells = app.project.topology.matrix_cells_for_component(cid);
            let chains = app.project.topology.chain_entries_for_component(cid);

            if direct.is_empty() && matrix_cells.is_empty() && chains.is_empty() {
                ui.label(
                    RichText::new("Not yet bound to pins, matrices, or daisy chains.")
                        .size(11.0)
                        .color(ACCENT_AMBER),
                );
            } else {
                for pa in direct {
                    let node_name = app
                        .project
                        .topology
                        .node(&pa.target_node)
                        .map(|n| n.name.as_str())
                        .unwrap_or(pa.target_node.as_str());
                    ui.label(
                        RichText::new(format!(
                            "PIN  .{}  →  {}.{}",
                            pa.terminal, node_name, pa.target_pin
                        ))
                        .monospace()
                        .size(10.5),
                    );
                }
                for (m, cell) in matrix_cells {
                    ui.label(
                        RichText::new(format!(
                            "MTX  .{}  →  {} [R{}, C{}]",
                            cell.terminal, m.name, cell.row, cell.col
                        ))
                        .monospace()
                        .size(10.5),
                    );
                }
                for (ch, entry) in chains {
                    ui.label(
                        RichText::new(format!(
                            "CHN  .{}  →  {} [#{}]",
                            entry.slot_or_terminal, ch.name, entry.index
                        ))
                        .monospace()
                        .size(10.5),
                    );
                }
            }

            ui.horizontal(|ui| {
                if ui.small_button("Open Topology").clicked() {
                    app.focus_tab(DockTab::Topology);
                }
                if ui.small_button("Hardware Learn").clicked() {
                    let slot = def
                        .capabilities
                        .first()
                        .map(|c| c.id.clone())
                        .unwrap_or_else(|| "main".to_owned());
                    app.learn_session.start_listening(cid.clone(), slot);
                    app.focus_tab(DockTab::Integrations);
                }
            });
        });

    // 4. MIDI Behaviour & Bidirectional Feedback (driven by capability slots!)
    if def.has_midi_capabilities() {
        egui::CollapsingHeader::new(RichText::new("MIDI Behaviour & Feedback").strong())
            .default_open(true)
            .show(ui, |ui| {
                // Active Layer & Modifier selector bar
                ui.horizontal(|ui| {
                    ui.label("Layer:");
                    let active_name = app
                        .project
                        .behaviour
                        .layers
                        .iter()
                        .find(|l| l.id == app.active_layer)
                        .map(|l| l.name.clone())
                        .unwrap_or_else(|| "Main".to_owned());
                    egui::ComboBox::from_id_salt("insp_layer_cb")
                        .selected_text(active_name)
                        .width(105.0)
                        .show_ui(ui, |ui| {
                            for layer in &app.project.behaviour.layers {
                                if ui
                                    .selectable_label(app.active_layer == layer.id, &layer.name)
                                    .clicked()
                                {
                                    app.active_layer = layer.id.clone();
                                    app.led_runtime.active_layer = layer.id.clone();
                                }
                            }
                        });

                    ui.label("Mod:");
                    let mod_name = app
                        .active_modifier
                        .as_ref()
                        .and_then(|mid| {
                            app.project
                                .behaviour
                                .modifiers
                                .iter()
                                .find(|m| &m.id == mid)
                                .map(|m| m.name.clone())
                        })
                        .unwrap_or_else(|| "None".to_owned());
                    egui::ComboBox::from_id_salt("insp_mod_cb")
                        .selected_text(mod_name)
                        .width(70.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(app.active_modifier.is_none(), "None")
                                .clicked()
                            {
                                app.active_modifier = None;
                            }
                            for m in &app.project.behaviour.modifiers {
                                if ui
                                    .selectable_label(
                                        app.active_modifier.as_ref() == Some(&m.id),
                                        &m.name,
                                    )
                                    .clicked()
                                {
                                    app.active_modifier = Some(m.id.clone());
                                }
                            }
                        });
                });

                ui.add_space(4.0);

                for slot in &def.capabilities {
                    if !slot.kind.supports_midi_action() {
                        continue;
                    }
                    show_capability_midi_editor(app, ui, cid, &slot.id, &slot.label);
                }
            });
    }
}

fn show_capability_midi_editor(
    app: &mut SomaticApp,
    ui: &mut Ui,
    cid: &ComponentId,
    slot_id: &str,
    slot_label: &str,
) {
    let layer_id = app.active_layer.clone();
    let modifier_id = app.active_modifier.clone();

    let exact = app
        .project
        .behaviour
        .find_binding(cid, slot_id, &layer_id, modifier_id.as_ref())
        .cloned();
    let inherited = if exact.is_none() {
        app.project
            .behaviour
            .resolve_binding(cid, slot_id, &layer_id, modifier_id.as_ref())
            .cloned()
    } else {
        None
    };

    let mut binding = exact.clone().unwrap_or_else(|| {
        inherited.clone().unwrap_or(ComponentBinding {
            component_id: cid.clone(),
            slot_id: slot_id.to_owned(),
            layer_id: layer_id.clone(),
            modifier_id: modifier_id.clone(),
            action: MidiAction::None,
            feedback: None,
        })
    });
    binding.layer_id = layer_id.clone();
    binding.modifier_id = modifier_id.clone();

    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(slot_label).strong());
                if exact.is_none() && inherited.is_some() {
                    ui.label(RichText::new("(inherited)").size(10.0).color(TEXT_MUTED));
                }
            });

            let mut edited = false;

            // Action kind selector
            let cur_kind = action_kind_label(&binding.action);
            egui::ComboBox::from_id_salt(("midi_kind", cid, slot_id))
                .selected_text(cur_kind)
                .show_ui(ui, |ui| {
                    let options: [(&str, MidiAction); 9] = [
                        ("None", MidiAction::None),
                        (
                            "MIDI Note",
                            MidiAction::Note {
                                channel: 1,
                                note: 60,
                                velocity: 100,
                                mode: TriggerMode::Momentary,
                            },
                        ),
                        (
                            "Control Change (CC)",
                            MidiAction::ControlChange {
                                channel: 1,
                                cc: 1,
                                min: 0,
                                max: 127,
                                mode: CcMode::Absolute,
                            },
                        ),
                        ("Pitch Bend", MidiAction::PitchBend { channel: 1 }),
                        (
                            "Program Change",
                            MidiAction::ProgramChange {
                                channel: 1,
                                program: 0,
                            },
                        ),
                        (
                            "Aftertouch",
                            MidiAction::Aftertouch {
                                channel: 1,
                                note: None,
                            },
                        ),
                        (
                            "SysEx Template",
                            MidiAction::SysEx {
                                hex_template: "F0 7D 01 $VAL F7".to_owned(),
                            },
                        ),
                        (
                            "Layer Switch",
                            MidiAction::LayerSwitch {
                                target_layer: app
                                    .project
                                    .behaviour
                                    .layers
                                    .first()
                                    .map(|l| l.id.clone())
                                    .unwrap_or_else(|| LayerId::new("layer_main")),
                                mode: LayerSwitchMode::Toggle,
                            },
                        ),
                        (
                            "Modifier",
                            MidiAction::ModifierAction {
                                modifier_id: app
                                    .project
                                    .behaviour
                                    .modifiers
                                    .first()
                                    .map(|m| m.id.clone())
                                    .unwrap_or_else(|| ModifierId::new("mod_shift")),
                                mode: TriggerMode::Momentary,
                            },
                        ),
                    ];
                    for (label, template) in options {
                        if ui.selectable_label(cur_kind == label, label).clicked()
                            && cur_kind != label
                        {
                            binding.action = template;
                            edited = true;
                        }
                    }
                });

            // Action parameters
            match &mut binding.action {
                MidiAction::Note {
                    channel,
                    note,
                    velocity,
                    mode,
                } => {
                    ui.horizontal(|ui| {
                        ui.label("Ch");
                        edited |= ui
                            .add(egui::DragValue::new(channel).range(1..=16))
                            .changed();
                        ui.label("Note");
                        edited |= ui.add(egui::DragValue::new(note).range(0..=127)).changed();
                        ui.label("Vel");
                        edited |= ui
                            .add(egui::DragValue::new(velocity).range(1..=127))
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        edited |= ui
                            .selectable_value(mode, TriggerMode::Momentary, "Momentary")
                            .changed();
                        edited |= ui
                            .selectable_value(mode, TriggerMode::Toggle, "Toggle")
                            .changed();
                    });
                }
                MidiAction::ControlChange {
                    channel,
                    cc,
                    min,
                    max,
                    mode,
                } => {
                    ui.horizontal(|ui| {
                        ui.label("Ch");
                        edited |= ui
                            .add(egui::DragValue::new(channel).range(1..=16))
                            .changed();
                        ui.label("CC");
                        edited |= ui.add(egui::DragValue::new(cc).range(0..=127)).changed();
                        ui.label("Range");
                        edited |= ui.add(egui::DragValue::new(min).range(0..=127)).changed();
                        edited |= ui.add(egui::DragValue::new(max).range(0..=127)).changed();
                    });
                    egui::ComboBox::from_id_salt(("cc_mode", cid, slot_id))
                        .selected_text(format!("{mode:?}"))
                        .show_ui(ui, |ui| {
                            for m in [
                                CcMode::Absolute,
                                CcMode::RelativeTwosComp,
                                CcMode::RelativeBinaryOffset,
                                CcMode::MomentaryToggle,
                            ] {
                                if ui.selectable_value(mode, m, format!("{m:?}")).changed() {
                                    edited = true;
                                }
                            }
                        });
                }
                MidiAction::PitchBend { channel } => {
                    ui.horizontal(|ui| {
                        ui.label("Channel");
                        edited |= ui
                            .add(egui::DragValue::new(channel).range(1..=16))
                            .changed();
                    });
                }
                MidiAction::ProgramChange { channel, program } => {
                    ui.horizontal(|ui| {
                        ui.label("Ch");
                        edited |= ui
                            .add(egui::DragValue::new(channel).range(1..=16))
                            .changed();
                        ui.label("Prog");
                        edited |= ui
                            .add(egui::DragValue::new(program).range(0..=127))
                            .changed();
                    });
                }
                MidiAction::Aftertouch { channel, .. } => {
                    ui.horizontal(|ui| {
                        ui.label("Ch");
                        edited |= ui
                            .add(egui::DragValue::new(channel).range(1..=16))
                            .changed();
                    });
                }
                MidiAction::SysEx { hex_template } => {
                    edited |= ui.text_edit_singleline(hex_template).changed();
                }
                MidiAction::LayerSwitch { target_layer, mode } => {
                    egui::ComboBox::from_id_salt(("lyr_sw", cid, slot_id))
                        .selected_text(target_layer.as_str())
                        .show_ui(ui, |ui| {
                            for l in &app.project.behaviour.layers {
                                if ui
                                    .selectable_value(target_layer, l.id.clone(), &l.name)
                                    .changed()
                                {
                                    edited = true;
                                }
                            }
                        });
                    ui.horizontal(|ui| {
                        for m in [
                            LayerSwitchMode::Momentary,
                            LayerSwitchMode::Toggle,
                            LayerSwitchMode::Set,
                        ] {
                            edited |= ui.selectable_value(mode, m, format!("{m:?}")).changed();
                        }
                    });
                }
                MidiAction::ModifierAction { modifier_id, mode } => {
                    egui::ComboBox::from_id_salt(("mod_sw", cid, slot_id))
                        .selected_text(modifier_id.as_str())
                        .show_ui(ui, |ui| {
                            for m in &app.project.behaviour.modifiers {
                                if ui
                                    .selectable_value(modifier_id, m.id.clone(), &m.name)
                                    .changed()
                                {
                                    edited = true;
                                }
                            }
                        });
                    ui.horizontal(|ui| {
                        edited |= ui
                            .selectable_value(mode, TriggerMode::Momentary, "Hold")
                            .changed();
                        edited |= ui
                            .selectable_value(mode, TriggerMode::Toggle, "Toggle")
                            .changed();
                    });
                }
                MidiAction::None => {}
            }

            // Bidirectional Feedback Rule section
            ui.add_space(4.0);
            let mut has_fb = binding.feedback.is_some();
            if ui.checkbox(&mut has_fb, "Bidirectional Feedback").changed() {
                binding.feedback = if has_fb {
                    Some(FeedbackRule::default())
                } else {
                    None
                };
                edited = true;
            }
            if let Some(ref mut fb) = binding.feedback {
                ui.horizontal(|ui| {
                    ui.label("On");
                    edited |= ui.color_edit_button_srgb(&mut fb.on_color).changed();
                    ui.label("Off");
                    edited |= ui.color_edit_button_srgb(&mut fb.off_color).changed();
                    let src_lbl = match fb.source {
                        FeedbackSource::LocalControlValue => "Local",
                        FeedbackSource::IncomingMidiCc { .. } => "MIDI CC",
                        FeedbackSource::IncomingMidiNote { .. } => "MIDI Note",
                        FeedbackSource::ActiveLayerIndicator => "Layer",
                    };
                    egui::ComboBox::from_id_salt(("fb_src", cid, slot_id))
                        .width(85.0)
                        .selected_text(src_lbl)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(src_lbl == "Local", "Local Control")
                                .clicked()
                            {
                                fb.source = FeedbackSource::LocalControlValue;
                                edited = true;
                            }
                            if ui
                                .selectable_label(src_lbl == "MIDI CC", "Incoming CC")
                                .clicked()
                            {
                                fb.source = FeedbackSource::IncomingMidiCc { channel: 1, cc: 16 };
                                edited = true;
                            }
                            if ui
                                .selectable_label(src_lbl == "MIDI Note", "Incoming Note")
                                .clicked()
                            {
                                fb.source = FeedbackSource::IncomingMidiNote {
                                    channel: 10,
                                    note: 36,
                                };
                                edited = true;
                            }
                            if ui
                                .selectable_label(src_lbl == "Layer", "Active Layer")
                                .clicked()
                            {
                                fb.source = FeedbackSource::ActiveLayerIndicator;
                                edited = true;
                            }
                        });
                });

                let mode_lbl = match fb.target_mode {
                    FeedbackTargetMode::LedBrightness => "LED Brightness",
                    FeedbackTargetMode::LedColorSwitch => "LED Color Switch",
                    FeedbackTargetMode::EncoderRingMeter => "Encoder Ring",
                    FeedbackTargetMode::DisplayReadout { .. } => "Display Readout",
                    FeedbackTargetMode::TriggerSpatialEffect { .. } => "Trigger Spatial FX",
                };
                egui::ComboBox::from_id_salt(("fb_mode", cid, slot_id))
                    .selected_text(mode_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(mode_lbl == "LED Brightness", "LED Brightness")
                            .clicked()
                        {
                            fb.target_mode = FeedbackTargetMode::LedBrightness;
                            edited = true;
                        }
                        if ui
                            .selectable_label(mode_lbl == "LED Color Switch", "LED Color Switch")
                            .clicked()
                        {
                            fb.target_mode = FeedbackTargetMode::LedColorSwitch;
                            edited = true;
                        }
                        if ui
                            .selectable_label(mode_lbl == "Encoder Ring", "Encoder Ring")
                            .clicked()
                        {
                            fb.target_mode = FeedbackTargetMode::EncoderRingMeter;
                            edited = true;
                        }
                    });
            }

            if edited {
                app.apply_mutation(format!("Update MIDI binding ({slot_label})"), |p| {
                    p.behaviour.upsert_binding(binding);
                });
            }
        });
}

fn action_kind_label(action: &MidiAction) -> &'static str {
    match action {
        MidiAction::None => "None",
        MidiAction::Note { .. } => "MIDI Note",
        MidiAction::ControlChange { .. } => "Control Change (CC)",
        MidiAction::PitchBend { .. } => "Pitch Bend",
        MidiAction::ProgramChange { .. } => "Program Change",
        MidiAction::Aftertouch { .. } => "Aftertouch",
        MidiAction::SysEx { .. } => "SysEx Template",
        MidiAction::LayerSwitch { .. } => "Layer Switch",
        MidiAction::ModifierAction { .. } => "Modifier",
    }
}
