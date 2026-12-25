use crate::state::{BulkMidiKind, BulkSortOrder, DockTab, SomaticApp};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, ACCENT_VIOLET, BG_SURFACE,
    BORDER_HAIRLINE, TEXT_MUTED,
};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use somatic_core::{
    CcMode, ComponentBinding, ComponentId, FeedbackRule, FeedbackSource, FeedbackTargetMode,
    LayerDefinition, LayerId, LayerSwitchMode, MidiAction, ModifierDefinition, ModifierId,
    ParamType, ParamValue, PlacementSource, TriggerMode,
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
        let is_active = app.engine.active_layer == lid;
        ui.horizontal(|ui| {
            if ui.selectable_label(is_active, "●").clicked() {
                app.engine.set_active_layer(lid);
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
            app.engine.set_active_layer(first.id.clone());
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

    let elec_count = app
        .selected_components
        .iter()
        .filter(|id| app.resolved.hardware.component(id).is_some())
        .count();

    ui.horizontal_wrapped(|ui| {
        if ui.small_button("Rot 90°").clicked() {
            app.rotate_selection(90.0);
        }
        if ui.small_button("Group").clicked() {
            let ids = app.selected_components.clone();
            let idx = app.project.layout.groups.len() + 1;
            app.apply_mutation("Group components", |p| {
                p.layout.group_components(&ids, format!("Group {idx}"));
            });
        }
        let all_locked = app
            .selected_components
            .iter()
            .all(|id| app.project.layout.placement(id).is_some_and(|p| p.locked));
        if ui
            .small_button(if all_locked { "Unlock All" } else { "Lock All" })
            .clicked()
        {
            let ids = app.selected_components.clone();
            let next_lock = !all_locked;
            app.apply_mutation(
                if next_lock {
                    "Lock selected placements"
                } else {
                    "Unlock selected placements"
                },
                |p| {
                    for id in &ids {
                        if let Some(pl) = p.layout.placement_mut(id) {
                            pl.locked = next_lock;
                        }
                    }
                },
            );
        }
        if ui.small_button("Unplace").clicked() {
            app.unplace_selection();
        }
    });

    // Inline Composite creation directly from multi-selection
    if elec_count >= 2 {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.composite_name_input)
                    .hint_text("Composite name")
                    .desired_width(125.0),
            );
            if ui
                .small_button("Link Composite")
                .on_hover_text("Link selected electrical parts (e.g. Encoder + RGB LEDs) into one Composite Control")
                .clicked()
            {
                let name = app.composite_name_input.trim().to_owned();
                let sel = app.selected_components.clone();
                let reg = app.registry.clone();
                let hw_snap = app.resolved.hardware.clone();
                let final_name = if name.is_empty() {
                    format!("Composite {}", app.project.layout.composites.len() + 1)
                } else {
                    name
                };
                app.apply_mutation(format!("Create composite '{final_name}'"), |p| {
                    p.layout
                        .create_composite_from_electrical(&sel, final_name, &hw_snap, &reg);
                });
            }
        });
    }

    // Bulk & Sequential MIDI Assignment
    let targets = app.ordered_bulk_midi_targets();
    if !targets.is_empty() {
        ui.add_space(8.0);
        Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(6.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Bulk & Sequential MIDI ({} controls)",
                        targets.len()
                    ))
                    .strong()
                    .color(ACCENT_CYAN),
                );
                ui.add_space(2.0);

                // Active Layer / Modifier target selector
                ui.horizontal(|ui| {
                    ui.label("Layer:");
                    let active_layer = app.active_layer_id();
                    let active_name = app
                        .project
                        .behaviour
                        .layers
                        .iter()
                        .find(|l| l.id == active_layer)
                        .map(|l| l.name.clone())
                        .unwrap_or_else(|| "Main".to_owned());
                    let layers_snap = app.project.behaviour.layers.clone();
                    egui::ComboBox::from_id_salt("bulk_layer_cb")
                        .selected_text(active_name)
                        .width(95.0)
                        .show_ui(ui, |ui| {
                            for layer in &layers_snap {
                                if ui
                                    .selectable_label(active_layer == layer.id, &layer.name)
                                    .clicked()
                                {
                                    app.engine.set_active_layer(layer.id.clone());
                                }
                            }
                        });
                    ui.label("Mod:");
                    let cur_mod = app.engine.active_modifier().cloned();
                    let mod_name = cur_mod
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
                    let mods_snap = app.project.behaviour.modifiers.clone();
                    egui::ComboBox::from_id_salt("bulk_mod_cb")
                        .selected_text(mod_name)
                        .width(65.0)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(cur_mod.is_none(), "None").clicked() {
                                app.engine.active_modifiers.clear();
                            }
                            for m in &mods_snap {
                                if ui
                                    .selectable_label(cur_mod.as_ref() == Some(&m.id), &m.name)
                                    .clicked()
                                {
                                    app.engine.active_modifiers.clear();
                                    app.engine.active_modifiers.insert(m.id.clone());
                                }
                            }
                        });
                });

                egui::Grid::new("bulk_midi_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Order");
                        egui::ComboBox::from_id_salt("bulk_order_cb")
                            .selected_text(app.bulk_midi.sort_order.label())
                            .show_ui(ui, |ui| {
                                for opt in [
                                    BulkSortOrder::LeftToRight,
                                    BulkSortOrder::TopToBottom,
                                    BulkSortOrder::Reference,
                                    BulkSortOrder::SelectionOrder,
                                ] {
                                    ui.selectable_value(
                                        &mut app.bulk_midi.sort_order,
                                        opt,
                                        opt.label(),
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label("Action");
                        egui::ComboBox::from_id_salt("bulk_kind_cb")
                            .selected_text(app.bulk_midi.kind.label())
                            .show_ui(ui, |ui| {
                                for opt in [
                                    BulkMidiKind::Note,
                                    BulkMidiKind::ControlChange,
                                    BulkMidiKind::ProgramChange,
                                    BulkMidiKind::Clear,
                                ] {
                                    ui.selectable_value(&mut app.bulk_midi.kind, opt, opt.label());
                                }
                            });
                        ui.end_row();

                        if app.bulk_midi.kind != BulkMidiKind::Clear {
                            ui.label("Ch / Start / Step");
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut app.bulk_midi.channel)
                                        .range(1..=16)
                                        .prefix("Ch"),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut app.bulk_midi.start_number)
                                        .range(0..=127)
                                        .prefix("#"),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut app.bulk_midi.step)
                                        .range(-12..=12)
                                        .prefix("Δ"),
                                );
                            });
                            ui.end_row();
                        }

                        match app.bulk_midi.kind {
                            BulkMidiKind::Note => {
                                ui.label("Vel / Mode");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut app.bulk_midi.velocity)
                                            .range(1..=127),
                                    );
                                    ui.selectable_value(
                                        &mut app.bulk_midi.trigger_mode,
                                        TriggerMode::Momentary,
                                        "Mom",
                                    );
                                    ui.selectable_value(
                                        &mut app.bulk_midi.trigger_mode,
                                        TriggerMode::Toggle,
                                        "Tog",
                                    );
                                });
                                ui.end_row();
                            }
                            BulkMidiKind::ControlChange => {
                                ui.label("Range / Mode");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut app.bulk_midi.cc_min)
                                            .range(0..=127),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut app.bulk_midi.cc_max)
                                            .range(0..=127),
                                    );
                                    egui::ComboBox::from_id_salt("bulk_cc_mode")
                                        .width(85.0)
                                        .selected_text(format!("{:?}", app.bulk_midi.cc_mode))
                                        .show_ui(ui, |ui| {
                                            for m in [
                                                CcMode::Absolute,
                                                CcMode::RelativeTwosComp,
                                                CcMode::RelativeBinaryOffset,
                                                CcMode::MomentaryToggle,
                                            ] {
                                                ui.selectable_value(
                                                    &mut app.bulk_midi.cc_mode,
                                                    m,
                                                    format!("{m:?}"),
                                                );
                                            }
                                        });
                                });
                                ui.end_row();
                            }
                            _ => {}
                        }
                    });

                if matches!(
                    app.bulk_midi.kind,
                    BulkMidiKind::Note | BulkMidiKind::ControlChange
                ) {
                    ui.horizontal(|ui| {
                        ui.checkbox(
                            &mut app.bulk_midi.attach_feedback,
                            "Match MIDI LED Feedback",
                        );
                        if app.bulk_midi.attach_feedback {
                            ui.color_edit_button_srgb(&mut app.bulk_midi.fb_on_color);
                            ui.color_edit_button_srgb(&mut app.bulk_midi.fb_off_color);
                        }
                    });
                }

                // Live sequence preview
                let last_num = (app.bulk_midi.start_number as i32
                    + (targets.len().saturating_sub(1)) as i32 * app.bulk_midi.step as i32)
                    .clamp(0, 127);
                let preview = match app.bulk_midi.kind {
                    BulkMidiKind::Note => format!(
                        "Ch {} Note {} → {} ({} → {})",
                        app.bulk_midi.channel,
                        app.bulk_midi.start_number,
                        last_num,
                        targets.first().map(|t| t.2.as_str()).unwrap_or(""),
                        targets.last().map(|t| t.2.as_str()).unwrap_or("")
                    ),
                    BulkMidiKind::ControlChange => format!(
                        "Ch {} CC {} → {} ({} → {})",
                        app.bulk_midi.channel,
                        app.bulk_midi.start_number,
                        last_num,
                        targets.first().map(|t| t.2.as_str()).unwrap_or(""),
                        targets.last().map(|t| t.2.as_str()).unwrap_or("")
                    ),
                    BulkMidiKind::ProgramChange => format!(
                        "Ch {} Prog {} → {}",
                        app.bulk_midi.channel, app.bulk_midi.start_number, last_num
                    ),
                    BulkMidiKind::Clear => {
                        format!("Remove {} binding(s) on active layer/mod", targets.len())
                    }
                };
                ui.label(
                    RichText::new(preview)
                        .monospace()
                        .size(10.0)
                        .color(ACCENT_EMERALD),
                );
                let btn_col = if app.bulk_midi.kind == BulkMidiKind::Clear {
                    ACCENT_ROSE
                } else {
                    ACCENT_CYAN
                };
                if ui
                    .button(
                        RichText::new(format!("Apply to {} Control(s)", targets.len()))
                            .color(btn_col),
                    )
                    .clicked()
                {
                    app.apply_bulk_midi_assignment();
                }
            });
    }

    ui.add_space(6.0);
    for id in app.selected_components.clone() {
        let label = app
            .project
            .layout
            .resolve_label(&id, &app.resolved.hardware);
        ui.horizontal(|ui| {
            if ui.small_button(&label).clicked() {
                app.selected_components = vec![id.clone()];
            }
            if let Some(pl) = app.project.layout.placement(&id) {
                ui.label(
                    RichText::new(format!(
                        "({:.1}, {:.1} mm)",
                        pl.position_mm.x, pl.position_mm.y
                    ))
                    .monospace()
                    .size(10.5)
                    .color(TEXT_MUTED),
                );
            }
        });
    }
}

fn show_single_component_inspector(app: &mut SomaticApp, ui: &mut Ui, cid: &ComponentId) {
    let Some(def) = app
        .project
        .layout
        .resolve_definition(cid, &app.resolved.hardware, &app.registry)
        .cloned()
    else {
        ui.label(RichText::new("Selected component no longer exists").color(ACCENT_AMBER));
        return;
    };

    let imp_snap = app.resolved.hardware.component(cid).cloned();
    let label = app
        .project
        .layout
        .resolve_label(cid, &app.resolved.hardware);

    // Component Header & KiCad Provenance
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&label).strong().color(ACCENT_CYAN));
                ui.label(
                    RichText::new(if def.is_virtual() {
                        "VIRTUAL"
                    } else {
                        &def.short_name
                    })
                    .monospace()
                    .size(9.5)
                    .color(if def.is_virtual() {
                        ACCENT_VIOLET
                    } else {
                        ACCENT_EMERALD
                    }),
                );
            });
            ui.label(
                RichText::new(format!("Stable ID: {cid}"))
                    .monospace()
                    .size(9.5)
                    .color(TEXT_MUTED),
            );
            if let Some(ref imp) = imp_snap {
                ui.label(
                    RichText::new(format!(
                        "KiCad Ref: {} | Symbol: {} | Value: {}",
                        imp.reference, imp.lib_id, imp.value
                    ))
                    .monospace()
                    .size(9.5)
                    .color(TEXT_MUTED),
                );
            }
        });

    ui.add_space(6.0);

    // Classification override for KiCad components
    if let Some(ref imp) = imp_snap {
        egui::CollapsingHeader::new(RichText::new("KiCad Classification & Metadata").strong())
            .default_open(imp.effective_definition_id().as_str() == "somatic.unclassified")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Definition:");
                    let cur_def = imp.effective_definition_id().clone();
                    let cur_name = app
                        .registry
                        .get(&cur_def)
                        .map(|d| d.name.clone())
                        .unwrap_or_else(|| cur_def.0.clone());
                    let hw_defs: Vec<_> = app
                        .registry
                        .classifiable_hardware_definitions()
                        .into_iter()
                        .cloned()
                        .collect();
                    egui::ComboBox::from_id_salt(("def_ovr", cid))
                        .selected_text(cur_name)
                        .show_ui(ui, |ui| {
                            for d in hw_defs {
                                if ui.selectable_label(cur_def == d.id, &d.name).clicked() {
                                    let new_id = d.id.clone();
                                    let target_cid = cid.clone();
                                    app.apply_mutation("Override KiCad classification", |p| {
                                        if let Some((inst_str, local_str)) =
                                            target_cid.split_board_qualified()
                                            && let Some(design_id) = p
                                                .system
                                                .instances
                                                .iter()
                                                .find(|i| i.id.0 == inst_str)
                                                .map(|i| i.design_id.clone())
                                            && let Some(design) = p.system.design_mut(&design_id)
                                            && let Some(c) = design
                                                .hardware
                                                .components
                                                .iter_mut()
                                                .find(|c| c.id.0 == local_str)
                                        {
                                            c.definition_override = Some(new_id);
                                        }
                                    });
                                }
                            }
                        });
                });
                if !imp.properties.is_empty() {
                    for (k, v) in &imp.properties {
                        if k.starts_with("Somatic_") || k == "I2C_Address" {
                            ui.label(
                                RichText::new(format!("  {k} = {v}"))
                                    .monospace()
                                    .size(10.0)
                                    .color(ACCENT_VIOLET),
                            );
                        }
                    }
                }
            });
    }

    // 1. Surface Placement (if placed)
    if let Some(pl_snap) = app.project.layout.placement(cid).cloned() {
        egui::CollapsingHeader::new(RichText::new("Surface Placement").strong())
            .default_open(true)
            .show(ui, |ui| {
                let src_lbl = match &pl_snap.source {
                    PlacementSource::PcbImported { assembly_id, .. } => {
                        format!("KiCad PCB ({assembly_id})")
                    }
                    PlacementSource::Manual => "Manual surface placement".to_owned(),
                    PlacementSource::Virtual => "Virtual-only control".to_owned(),
                };
                ui.label(
                    RichText::new(src_lbl)
                        .monospace()
                        .size(9.5)
                        .color(TEXT_MUTED),
                );

                let before = app.project.clone();
                let mut changed = false;
                if let Some((inst_str, local_str)) = cid.split_board_qualified()
                    && let Some(design_id) = app
                        .project
                        .system
                        .instances
                        .iter()
                        .find(|i| i.id.0 == inst_str)
                        .map(|i| i.design_id.clone())
                    && let Some(design) = app.project.system.design_mut(&design_id)
                    && let Some(comp) = design
                        .hardware
                        .components
                        .iter_mut()
                        .find(|c| c.id.0 == local_str)
                {
                    ui.horizontal(|ui| {
                        ui.label("Label");
                        changed |= ui.text_edit_singleline(&mut comp.display_name).changed();
                    });
                } else if let Some(vc) = app.project.layout.virtual_control_mut(cid) {
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        changed |= ui.text_edit_singleline(&mut vc.name).changed();
                    });
                }

                if let Some(pl) = app.project.layout.placement_mut(cid) {
                    egui::Grid::new("pl_transform_grid")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("Position X");
                            if ui
                                .add(
                                    egui::DragValue::new(&mut pl.position_mm.x)
                                        .speed(0.5)
                                        .suffix(" mm"),
                                )
                                .changed()
                            {
                                if matches!(pl.source, PlacementSource::PcbImported { .. }) {
                                    pl.source = PlacementSource::Manual;
                                }
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("Position Y");
                            if ui
                                .add(
                                    egui::DragValue::new(&mut pl.position_mm.y)
                                        .speed(0.5)
                                        .suffix(" mm"),
                                )
                                .changed()
                            {
                                if matches!(pl.source, PlacementSource::PcbImported { .. }) {
                                    pl.source = PlacementSource::Manual;
                                }
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("Rotation");
                            if ui
                                .add(
                                    egui::DragValue::new(&mut pl.rotation_deg)
                                        .speed(1.0)
                                        .range(0.0..=359.0)
                                        .suffix("°"),
                                )
                                .changed()
                            {
                                if matches!(pl.source, PlacementSource::PcbImported { .. }) {
                                    pl.source = PlacementSource::Manual;
                                }
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("Locked");
                            changed |= ui.checkbox(&mut pl.locked, "Lock placement").changed();
                            ui.end_row();
                        });
                }
                if changed {
                    app.record_edit("Edit surface placement", before);
                }
            });
    }

    // 2. Read-Only Derived Electrical Wiring (from KiCad!)
    if imp_snap.is_some() {
        egui::CollapsingHeader::new(
            RichText::new("Derived KiCad Connectivity (Read-Only)").strong(),
        )
        .default_open(true)
        .show(ui, |ui| {
            let wiring_lines = app.derived.describe_component_wiring(cid);
            if wiring_lines.is_empty() {
                ui.label(
                    RichText::new(
                        "No derived control circuit yet (check Derived Hardware / Diagnostics).",
                    )
                    .size(10.5)
                    .color(ACCENT_AMBER),
                );
            } else {
                for line in wiring_lines {
                    ui.label(
                        RichText::new(line)
                            .monospace()
                            .size(10.0)
                            .color(ACCENT_EMERALD),
                    );
                }
            }

            if let Some(composite) = app.project.layout.composite_for_member(cid) {
                ui.label(
                    RichText::new(format!(
                        "Composite: {} ({})",
                        composite.name,
                        composite.kind.label()
                    ))
                    .monospace()
                    .size(10.0)
                    .color(ACCENT_VIOLET),
                );
            }

            if ui.small_button("View Derived Hardware").clicked() {
                app.focus_tab(DockTab::Hardware);
            }
        });
    }

    // 3. Component Parameters (schema-driven)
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

                            ui.label(&schema.label).on_hover_text(&schema.description);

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

    // 4. MIDI Behaviour & Bidirectional Feedback (driven by capabilities)
    if def.has_midi_capabilities() {
        egui::CollapsingHeader::new(RichText::new("MIDI Behaviour & Feedback").strong())
            .default_open(true)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Layer:");
                    let active_layer = app.active_layer_id();
                    let active_name = app
                        .project
                        .behaviour
                        .layers
                        .iter()
                        .find(|l| l.id == active_layer)
                        .map(|l| l.name.clone())
                        .unwrap_or_else(|| "Main".to_owned());
                    egui::ComboBox::from_id_salt("insp_layer_cb")
                        .selected_text(active_name)
                        .width(105.0)
                        .show_ui(ui, |ui| {
                            for layer in &app.project.behaviour.layers {
                                if ui
                                    .selectable_label(active_layer == layer.id, &layer.name)
                                    .clicked()
                                {
                                    app.engine.set_active_layer(layer.id.clone());
                                }
                            }
                        });

                    ui.label("Mod:");
                    let cur_mod = app.engine.active_modifier().cloned();
                    let mod_name = cur_mod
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
                            if ui.selectable_label(cur_mod.is_none(), "None").clicked() {
                                app.engine.active_modifiers.clear();
                            }
                            for m in &app.project.behaviour.modifiers {
                                if ui
                                    .selectable_label(cur_mod.as_ref() == Some(&m.id), &m.name)
                                    .clicked()
                                {
                                    app.engine.active_modifiers.clear();
                                    app.engine.active_modifiers.insert(m.id.clone());
                                }
                            }
                        });
                });

                ui.add_space(4.0);
                for slot in &def.capabilities {
                    if slot.kind.supports_midi_action() {
                        show_capability_midi_editor(app, ui, cid, &slot.id, &slot.label);
                    }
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
    let layer_id = app.active_layer_id();
    let modifier_id = app.engine.active_modifier().cloned();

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
    binding.layer_id = layer_id;
    binding.modifier_id = modifier_id;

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

            ui.add_space(4.0);
            let mut has_fb = binding.feedback.is_some();
            ui.horizontal(|ui| {
                if ui.checkbox(&mut has_fb, "MIDI / LED Feedback").changed() {
                    binding.feedback = if has_fb {
                        let source = match &binding.action {
                            MidiAction::Note { channel, note, .. } => {
                                FeedbackSource::IncomingMidiNote {
                                    channel: *channel,
                                    note: *note,
                                }
                            }
                            MidiAction::ControlChange { channel, cc, .. } => {
                                FeedbackSource::IncomingMidiCc {
                                    channel: *channel,
                                    cc: *cc,
                                }
                            }
                            _ => FeedbackSource::LocalControlValue,
                        };
                        Some(FeedbackRule {
                            source,
                            ..FeedbackRule::default()
                        })
                    } else {
                        None
                    };
                    edited = true;
                }
                if has_fb
                    && ui
                        .small_button("Match Action")
                        .on_hover_text("Sync feedback channel & note/CC with outgoing MIDI action")
                        .clicked()
                    && let Some(ref mut fb) = binding.feedback
                {
                    match &binding.action {
                        MidiAction::Note { channel, note, .. } => {
                            fb.source = FeedbackSource::IncomingMidiNote {
                                channel: *channel,
                                note: *note,
                            };
                            edited = true;
                        }
                        MidiAction::ControlChange { channel, cc, .. } => {
                            fb.source = FeedbackSource::IncomingMidiCc {
                                channel: *channel,
                                cc: *cc,
                            };
                            edited = true;
                        }
                        _ => {}
                    }
                }
            });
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
                                let (ch, cc) = match &binding.action {
                                    MidiAction::ControlChange { channel, cc, .. } => {
                                        (*channel, *cc)
                                    }
                                    _ => (1, 16),
                                };
                                fb.source = FeedbackSource::IncomingMidiCc { channel: ch, cc };
                                edited = true;
                            }
                            if ui
                                .selectable_label(src_lbl == "MIDI Note", "Incoming Note")
                                .clicked()
                            {
                                let (ch, note) = match &binding.action {
                                    MidiAction::Note { channel, note, .. } => (*channel, *note),
                                    _ => (1, 36),
                                };
                                fb.source = FeedbackSource::IncomingMidiNote { channel: ch, note };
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

                // Editable Channel & Note/CC parameters for Incoming MIDI Feedback!
                match &mut fb.source {
                    FeedbackSource::IncomingMidiCc { channel, cc } => {
                        ui.horizontal(|ui| {
                            ui.label("Rx Ch");
                            edited |= ui
                                .add(egui::DragValue::new(channel).range(1..=16))
                                .changed();
                            ui.label("CC");
                            edited |= ui.add(egui::DragValue::new(cc).range(0..=127)).changed();
                        });
                    }
                    FeedbackSource::IncomingMidiNote { channel, note } => {
                        ui.horizontal(|ui| {
                            ui.label("Rx Ch");
                            edited |= ui
                                .add(egui::DragValue::new(channel).range(1..=16))
                                .changed();
                            ui.label("Note");
                            edited |= ui.add(egui::DragValue::new(note).range(0..=127)).changed();
                        });
                    }
                    _ => {}
                }

                let mode_lbl = match fb.target_mode {
                    FeedbackTargetMode::LedBrightness => "LED Brightness",
                    FeedbackTargetMode::LedColorSwitch => "LED Color Switch",
                    FeedbackTargetMode::EncoderRingMeter => "Encoder Ring",
                    FeedbackTargetMode::DisplayReadout { .. } => "Display Readout",
                    FeedbackTargetMode::TriggerSpatialEffect { .. } => "Trigger Spatial FX",
                };
                let effects_snap: Vec<_> = app
                    .project
                    .runtime
                    .effects
                    .iter()
                    .map(|e| (e.id.clone(), e.name.clone()))
                    .collect();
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
                        if let Some((first_eid, _)) = effects_snap.first()
                            && ui
                                .selectable_label(
                                    mode_lbl == "Trigger Spatial FX",
                                    "Trigger Spatial FX",
                                )
                                .clicked()
                        {
                            fb.target_mode = FeedbackTargetMode::TriggerSpatialEffect {
                                effect_id: first_eid.clone(),
                            };
                            edited = true;
                        }
                    });
                if let FeedbackTargetMode::TriggerSpatialEffect { ref mut effect_id } =
                    fb.target_mode
                {
                    let fx_name = effects_snap
                        .iter()
                        .find(|(id, _)| id == effect_id)
                        .map(|(_, n)| n.as_str())
                        .unwrap_or("Select FX");
                    egui::ComboBox::from_id_salt(("fb_fx_id", cid, slot_id))
                        .selected_text(fx_name)
                        .show_ui(ui, |ui| {
                            for (eid, ename) in &effects_snap {
                                if ui.selectable_value(effect_id, eid.clone(), ename).changed() {
                                    edited = true;
                                }
                            }
                        });
                }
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
