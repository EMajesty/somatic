use crate::state::SomaticApp;
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_VIOLET, BG_SURFACE, BORDER_HAIRLINE,
    TEXT_MUTED,
};
use egui::{Color32, CornerRadius, Frame, RichText, Sense, Stroke, Ui};
use somatic_core::{
    BoardDesignId, BoardInstance, BoardInstanceId, BoardOrientation, ComponentClass, ComponentId,
    Vec2Mm,
};

/// Boards & Instances manager, Unplaced KiCad Parts, Placed Hardware browser,
/// Composite Controls (referencing existing electrical parts), and Virtual-Only Controls.
pub fn show_components_panel(app: &mut SomaticApp, ui: &mut Ui) {
    // Quick top action bar for starting / growing a project
    ui.horizontal(|ui| {
        if ui
            .small_button("+ Schematic")
            .on_hover_text("Import a KiCad schematic (.kicad_sch or .net) as a board design")
            .clicked()
        {
            app.action_import_schematic_for(None);
        }
        if !app.project.system.instances.is_empty()
            && ui
                .small_button("Fit Enclosure")
                .on_hover_text("Resize enclosure to fit all active board instances")
                .clicked()
        {
            app.apply_mutation("Fit enclosure to boards", |p| {
                p.fit_enclosure_to_boards(12.0);
            });
            app.viewport.fit_requested = true;
        }
    });

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.browser_search)
                .hint_text("Filter Ref / Value...")
                .desired_width(ui.available_width() - 26.0),
        );
        if ui.small_button("×").clicked() {
            app.browser_search.clear();
        }
    });
    ui.separator();

    let query = app.browser_search.trim().to_ascii_lowercase();
    let mut place_now: Option<ComponentId> = None;
    let mut select_now: Option<ComponentId> = None;
    let mut unplace_now: Option<ComponentId> = None;
    let mut attach_pcb_for: Option<BoardDesignId> = None;
    let mut reimport_for: Option<BoardDesignId> = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        // 1. BOARD DESIGNS & PHYSICAL INSTANCES (Primary Multi-Board Workflow)
        egui::CollapsingHeader::new(
            RichText::new(format!(
                "Boards ({}) & Instances ({})",
                app.project.system.designs.len(),
                app.project.system.instances.len()
            ))
            .strong()
            .color(ACCENT_EMERALD),
        )
        .default_open(true)
        .show(ui, |ui| {
            if app.project.system.designs.is_empty() {
                ui.label(
                    RichText::new("No KiCad boards yet. Click '+ Schematic' above to begin.")
                        .size(10.0)
                        .color(TEXT_MUTED),
                );
            } else {
                let designs_snap: Vec<_> = app
                    .project
                    .system
                    .designs
                    .iter()
                    .map(|d| {
                        (
                            d.id.clone(),
                            d.name.clone(),
                            d.pcb_templates.len(),
                            app.project.system.instances_of_design(&d.id).len(),
                        )
                    })
                    .collect();
                for (did, dname, pcb_n, inst_n) in designs_snap {
                    Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(
                            1.0_f32,
                            if app.selected_board_design.as_ref() == Some(&did) {
                                ACCENT_EMERALD
                            } else {
                                BORDER_HAIRLINE
                            },
                        ))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(4.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let is_sel = app.selected_board_design.as_ref() == Some(&did);
                                if ui
                                    .selectable_label(
                                        is_sel,
                                        RichText::new(format!("{dname} ({inst_n}×, {pcb_n} PCB)"))
                                            .size(10.5)
                                            .monospace(),
                                    )
                                    .clicked()
                                {
                                    app.selected_board_design = Some(did.clone());
                                }
                            });
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button("+ PCB")
                                    .on_hover_text("Attach optional .kicad_pcb footprint geometry")
                                    .clicked()
                                {
                                    attach_pcb_for = Some(did.clone());
                                }
                                if ui
                                    .small_button("Reimport")
                                    .on_hover_text("Reimport updated .kicad_sch / .net for this board")
                                    .clicked()
                                {
                                    reimport_for = Some(did.clone());
                                }
                                if ui
                                    .small_button("+ Inst")
                                    .on_hover_text("Add another physical instance of this board")
                                    .clicked()
                                {
                                    let next_num = inst_n + 1;
                                    let new_inst_id = BoardInstanceId::new(format!(
                                        "inst_{}_{}",
                                        did.0.strip_prefix("brd_").unwrap_or(&did.0),
                                        next_num
                                    ));
                                    let new_name = format!("{dname}-{next_num}");
                                    let next_x = app
                                        .project
                                        .system
                                        .rendered_boards()
                                        .iter()
                                        .map(|b| b.bounds_mm.max.x + 10.0)
                                        .fold(10.0_f32, f32::max);
                                    let reg = app.registry.clone();
                                    app.apply_mutation(format!("Add board instance {new_name}"), |p| {
                                        p.add_board_instance(
                                            BoardInstance {
                                                id: new_inst_id,
                                                name: new_name,
                                                design_id: did.clone(),
                                                enabled: true,
                                                origin_mm: Vec2Mm::new(next_x, 10.0),
                                                rotation_deg: 0.0,
                                                orientation: BoardOrientation::TopUp,
                                                visible: true,
                                                locked: false,
                                            },
                                            &reg,
                                        );
                                    });
                                }
                            });
                        });
                }

                ui.add_space(4.0);

                // Physical board instances with independent X, Y, rotation, orientation & enable toggle
                let inst_ids: Vec<_> = app
                    .project
                    .system
                    .instances
                    .iter()
                    .map(|i| i.id.clone())
                    .collect();
                let mut remove_inst: Option<BoardInstanceId> = None;
                for iid in inst_ids {
                    let Some(inst) = app.project.system.instance(&iid).cloned() else {
                        continue;
                    };
                    Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(4.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let mut en = inst.enabled;
                                if ui
                                    .checkbox(&mut en, "")
                                    .on_hover_text("Enable / disable physical board instance")
                                    .changed()
                                {
                                    app.apply_mutation("Toggle board instance enabled", |p| {
                                        if let Some(i) = p.system.instance_mut(&iid) {
                                            i.enabled = en;
                                        }
                                    });
                                }
                                let mut name_buf = inst.name.clone();
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut name_buf)
                                            .desired_width(110.0),
                                    )
                                    .changed()
                                    && !name_buf.trim().is_empty()
                                {
                                    app.apply_mutation("Rename board instance", |p| {
                                        if let Some(i) = p.system.instance_mut(&iid) {
                                            i.name = name_buf;
                                        }
                                    });
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if app.project.system.instances.len() > 1
                                            && ui
                                                .small_button("×")
                                                .on_hover_text("Remove instance")
                                                .clicked()
                                        {
                                            remove_inst = Some(iid.clone());
                                        }
                                        let mut vis = inst.visible;
                                        if ui
                                            .checkbox(&mut vis, "")
                                            .on_hover_text("Show / hide PCB outline")
                                            .changed()
                                        {
                                            app.apply_mutation("Toggle board visibility", |p| {
                                                if let Some(i) = p.system.instance_mut(&iid) {
                                                    i.visible = vis;
                                                }
                                            });
                                        }
                                    },
                                );
                            });

                            let mut ox = inst.origin_mm.x;
                            let mut oy = inst.origin_mm.y;
                            let mut rot = inst.rotation_deg;
                            let mut orient = inst.orientation;
                            let mut changed = false;
                            ui.horizontal(|ui| {
                                ui.label("X");
                                changed |= ui
                                    .add(egui::DragValue::new(&mut ox).speed(1.0).suffix("mm"))
                                    .changed();
                                ui.label("Y");
                                changed |= ui
                                    .add(egui::DragValue::new(&mut oy).speed(1.0).suffix("mm"))
                                    .changed();
                            });
                            ui.horizontal(|ui| {
                                ui.label("Rot");
                                changed |= ui
                                    .add(egui::DragValue::new(&mut rot).speed(1.0).suffix("°"))
                                    .changed();
                                if ui.small_button("+90°").clicked() {
                                    rot = (rot + 90.0).rem_euclid(360.0);
                                    changed = true;
                                }
                                egui::ComboBox::from_id_salt(("orient", &iid))
                                    .selected_text(orient.label())
                                    .width(92.0)
                                    .show_ui(ui, |ui| {
                                        for opt in [
                                            BoardOrientation::TopUp,
                                            BoardOrientation::BottomUpFlipX,
                                            BoardOrientation::BottomUpFlipY,
                                        ] {
                                            if ui
                                                .selectable_value(&mut orient, opt, opt.label())
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                            });
                            if changed {
                                app.apply_mutation("Transform board instance", |p| {
                                    p.transform_board_instance(
                                        &iid,
                                        Vec2Mm::new(ox, oy),
                                        rot,
                                        orient,
                                    );
                                });
                            }
                        });
                }
                if let Some(rem_id) = remove_inst {
                    app.apply_mutation("Remove board instance", |p| {
                        p.remove_board_instance(&rem_id);
                    });
                }
            }
        });

        ui.add_space(4.0);

        // 2. UNPLACED IMPORTED KICAD COMPONENTS
        let unplaced: Vec<_> = app
            .project
            .layout
            .unplaced_components(&app.resolved.hardware, &app.registry, false)
            .into_iter()
            .filter(|c| {
                query.is_empty()
                    || c.reference.to_ascii_lowercase().contains(&query)
                    || c.display_name.to_ascii_lowercase().contains(&query)
                    || c.value.to_ascii_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        if !unplaced.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!("Unplaced Controls ({})", unplaced.len()))
                    .strong()
                    .color(ACCENT_AMBER),
            )
            .default_open(true)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Drag onto canvas or:")
                            .size(10.0)
                            .color(TEXT_MUTED),
                    );
                    if unplaced.len() > 1
                        && ui
                            .small_button("Place All Grid")
                            .on_hover_text("Auto-arrange all unplaced controls in a clean grid")
                            .clicked()
                    {
                        let ids: Vec<_> = unplaced.iter().map(|c| c.id.clone()).collect();
                        app.apply_mutation("Auto-place controls in grid", |p| {
                            let cols = 8usize;
                            for (idx, cid) in ids.iter().enumerate() {
                                let col = (idx % cols) as f32;
                                let row = (idx / cols) as f32;
                                p.layout.place_imported_component(
                                    cid.clone(),
                                    Vec2Mm::new(24.0 + col * 22.0, 24.0 + row * 24.0),
                                );
                            }
                            p.fit_enclosure_to_boards(14.0);
                        });
                        app.viewport.fit_requested = true;
                    }
                });
                for comp in &unplaced {
                    let badge = app
                        .registry
                        .get(comp.effective_definition_id())
                        .map(|d| d.short_name.as_str())
                        .unwrap_or("UNK");
                    let card = Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, ACCENT_AMBER))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(4.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&comp.reference)
                                        .monospace()
                                        .strong()
                                        .color(ACCENT_AMBER),
                                );
                                ui.label(RichText::new(&comp.display_name).size(10.5));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("+")
                                            .on_hover_text("Place at enclosure center")
                                            .clicked()
                                        {
                                            place_now = Some(comp.id.clone());
                                        }
                                        ui.label(
                                            RichText::new(badge)
                                                .monospace()
                                                .size(9.5)
                                                .color(TEXT_MUTED),
                                        );
                                    },
                                );
                            });
                        })
                        .response;

                    let interact = card
                        .interact(Sense::click_and_drag())
                        .on_hover_text(format!("{} ({})", comp.lib_id, comp.value));
                    if interact.drag_started() {
                        app.dragging_unplaced_id = Some(comp.id.clone());
                    }
                    if interact.double_clicked() {
                        place_now = Some(comp.id.clone());
                    }
                }
            });
            ui.add_space(4.0);
        }

        // 3. PLACED & IMPORTED HARDWARE BROWSER
        let placed_items: Vec<_> = app
            .resolved
            .hardware
            .components
            .iter()
            .filter(|c| {
                let def = app.registry.get(c.effective_definition_id());
                if !app.browser_show_passives && def.is_some_and(|d| d.is_passive()) {
                    return false;
                }
                if app.project.layout.placement(&c.id).is_none()
                    && !def.is_some_and(|d| d.is_passive())
                {
                    return false;
                }
                query.is_empty()
                    || c.reference.to_ascii_lowercase().contains(&query)
                    || c.display_name.to_ascii_lowercase().contains(&query)
                    || c.value.to_ascii_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        egui::CollapsingHeader::new(
            RichText::new(format!("Placed Hardware ({})", placed_items.len()))
                .strong()
                .color(ACCENT_CYAN),
        )
        .default_open(true)
        .show(ui, |ui| {
            ui.checkbox(&mut app.browser_show_passives, "Show passives (R/C/D/J)");
            for comp in &placed_items {
                let is_sel = app.selected_components.contains(&comp.id);
                let def = app.registry.get(comp.effective_definition_id());
                let badge = def.map(|d| d.short_name.as_str()).unwrap_or("UNK");
                let is_placed = app.project.layout.placement(&comp.id).is_some();
                let accent = match def.map(|d| d.class) {
                    Some(ComponentClass::Mcu) => ACCENT_AMBER,
                    Some(ComponentClass::ControlOutput) => ACCENT_VIOLET,
                    Some(ComponentClass::Expander) => ACCENT_EMERALD,
                    Some(ComponentClass::Unclassified) => Color32::from_rgb(248, 113, 113),
                    _ => ACCENT_CYAN,
                };

                ui.horizontal(|ui| {
                    let lbl = if comp.display_name == comp.reference {
                        comp.reference.clone()
                    } else {
                        format!("{}  {}", comp.reference, comp.display_name)
                    };
                    if ui.selectable_label(is_sel, lbl).clicked() {
                        select_now = Some(comp.id.clone());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if is_placed
                            && ui
                                .small_button("×")
                                .on_hover_text("Unplace from surface (keeps KiCad hardware)")
                                .clicked()
                        {
                            unplace_now = Some(comp.id.clone());
                        }
                        ui.label(RichText::new(badge).monospace().size(9.5).color(accent));
                    });
                });
            }
        });

        ui.add_space(4.0);

        // 4. COMPOSITE CONTROLS (strictly referencing existing electrical components)
        let electrical_sel_count = app
            .selected_components
            .iter()
            .filter(|id| app.resolved.hardware.component(id).is_some())
            .count();

        egui::CollapsingHeader::new(
            RichText::new(format!(
                "Composite Controls ({})",
                app.project.layout.composites.len()
            ))
            .strong()
            .color(ACCENT_VIOLET),
        )
        .default_open(!app.project.layout.composites.is_empty())
        .show(ui, |ui| {
            if ui
                .add_enabled(
                    electrical_sel_count >= 2,
                    egui::Button::new("Link Selected Parts").small(),
                )
                .on_hover_text(
                    "Select 2+ imported electrical parts (e.g. Button + LED or Encoder + LEDs) to form a Composite Control",
                )
                .clicked()
            {
                app.show_composite_modal = true;
            }

            if app.show_composite_modal {
                Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, ACCENT_VIOLET))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(5.0)
                    .show(ui, |ui| {
                        ui.text_edit_singleline(&mut app.composite_name_input);
                        ui.horizontal(|ui| {
                            if ui.small_button("Create").clicked() {
                                let name = app.composite_name_input.trim().to_owned();
                                let sel = app.selected_components.clone();
                                let reg = app.registry.clone();
                                if !name.is_empty() {
                                    let hw_snap = app.resolved.hardware.clone();
                                    app.apply_mutation(format!("Create composite '{name}'"), |p| {
                                        p.layout.create_composite_from_electrical(
                                            &sel,
                                            name,
                                            &hw_snap,
                                            &reg,
                                        );
                                    });
                                    app.show_composite_modal = false;
                                }
                            }
                            if ui.small_button("Cancel").clicked() {
                                app.show_composite_modal = false;
                            }
                        });
                    });
            }

            let mut remove_comp_idx = None;
            let comps = app.project.layout.composites.clone();
            for (i, comp) in comps.iter().enumerate() {
                let member_refs: Vec<String> = comp
                    .member_components
                    .iter()
                    .filter_map(|id| {
                        app.resolved
                            .hardware
                            .component(id)
                            .map(|c| c.reference.clone())
                    })
                    .collect();
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            false,
                            format!("{} [{}]", comp.name, member_refs.join("+")),
                        )
                        .on_hover_text(comp.kind.label())
                        .clicked()
                    {
                        app.selected_components = comp.member_components.clone();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("×")
                            .on_hover_text("Dissolve composite")
                            .clicked()
                        {
                            remove_comp_idx = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove_comp_idx {
                app.apply_mutation("Dissolve composite", |p| {
                    p.layout.composites.remove(i);
                });
            }
        });

        ui.add_space(4.0);

        // 5. VIRTUAL-ONLY CONTROLS (Zero Electrical Circuitry)
        egui::CollapsingHeader::new(
            RichText::new("Virtual-Only Controls")
                .strong()
                .color(TEXT_MUTED),
        )
        .default_open(false)
        .show(ui, |ui| {
            let vdefs: Vec<_> = app
                .registry
                .virtual_definitions()
                .into_iter()
                .cloned()
                .collect();
            for vdef in vdefs {
                if ui.small_button(format!("+ {}", vdef.name)).clicked() {
                    let center = Vec2Mm::new(
                        app.project.layout.enclosure.width_mm * 0.5,
                        app.project.layout.enclosure.height_mm * 0.5,
                    );
                    let n = app.project.layout.virtual_controls.len() + 1;
                    let name = format!("{}_{:02}", vdef.short_name, n);
                    let def_id = vdef.id.clone();
                    let mut new_id = None;
                    app.apply_mutation(format!("Add virtual control {name}"), |p| {
                        new_id = Some(p.layout.add_virtual_control(def_id, name, center));
                    });
                    if let Some(id) = new_id {
                        app.selected_components = vec![id];
                    }
                }
            }
        });
    });

    if let Some(did) = attach_pcb_for {
        app.selected_board_design = Some(did.clone());
        app.action_import_pcb_for(did);
    }
    if let Some(did) = reimport_for {
        app.selected_board_design = Some(did.clone());
        app.action_import_schematic_for(Some(did));
    }
    if let Some(id) = place_now {
        let center = Vec2Mm::new(
            app.project.layout.enclosure.width_mm * 0.5,
            app.project.layout.enclosure.height_mm * 0.5,
        );
        app.place_imported_at(id, center);
    }
    if let Some(id) = select_now {
        app.selected_components = vec![id];
    }
    if let Some(id) = unplace_now {
        app.apply_mutation("Unplace control", |p| {
            p.unplace_or_delete_virtual(&[id]);
        });
    }
}
