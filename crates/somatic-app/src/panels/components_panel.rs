use crate::state::SomaticApp;
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_VIOLET, BG_SURFACE, BORDER_HAIRLINE,
    TEXT_MUTED,
};
use egui::{Color32, CornerRadius, Frame, RichText, Sense, Stroke, Ui};
use somatic_core::{ComponentClass, ComponentId, Vec2Mm};

/// Imported KiCad Component Browser, Unplaced Components List, Composite Controls
/// (referencing existing electrical parts), PCB Assemblies, and Virtual-Only Controls.
pub fn show_components_panel(app: &mut SomaticApp, ui: &mut Ui) {
    // Search & passive visibility filter
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.browser_search)
                .hint_text("Filter imported Ref / Value...")
                .desired_width(ui.available_width() - 26.0),
        );
        if ui.small_button("×").clicked() {
            app.browser_search.clear();
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut app.browser_show_passives, "Show passives (R/C/D)");
    });
    ui.separator();

    let query = app.browser_search.trim().to_ascii_lowercase();
    let mut place_now: Option<ComponentId> = None;
    let mut select_now: Option<ComponentId> = None;
    let mut unplace_now: Option<ComponentId> = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        // 1. UNPLACED IMPORTED KICAD COMPONENTS
        let unplaced: Vec<_> = app
            .project
            .layout
            .unplaced_components(&app.project.hardware, &app.registry, true)
            .into_iter()
            .filter(|c| {
                query.is_empty()
                    || c.reference.to_ascii_lowercase().contains(&query)
                    || c.display_name.to_ascii_lowercase().contains(&query)
                    || c.value.to_ascii_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        egui::CollapsingHeader::new(
            RichText::new(format!("Unplaced KiCad Parts ({})", unplaced.len()))
                .strong()
                .color(if unplaced.is_empty() {
                    TEXT_MUTED
                } else {
                    ACCENT_AMBER
                }),
        )
        .default_open(true)
        .show(ui, |ui| {
            if unplaced.is_empty() {
                ui.label(
                    RichText::new("All imported KiCad controls are placed on the surface.")
                        .size(10.5)
                        .color(TEXT_MUTED),
                );
            } else {
                ui.label(
                    RichText::new("Drag onto canvas or click + to place manually")
                        .size(10.0)
                        .color(TEXT_MUTED),
                );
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
                                ui.label(RichText::new(&comp.display_name).size(11.0));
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
            }
        });

        ui.add_space(4.0);

        // 2. IMPORTED KICAD COMPONENTS BROWSER (Placed & Hardware Inventory)
        let placed_items: Vec<_> = app
            .project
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
            RichText::new(format!("Placed & Imported Hardware ({})", placed_items.len()))
                .strong()
                .color(ACCENT_CYAN),
        )
        .default_open(true)
        .show(ui, |ui| {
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
                    let lbl = format!("{}  {}", comp.reference, comp.display_name);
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

        // 3. COMPOSITE CONTROLS (strictly referencing existing electrical components)
        let electrical_sel_count = app
            .selected_components
            .iter()
            .filter(|id| app.project.hardware.component(id).is_some())
            .count();

        egui::CollapsingHeader::new(
            RichText::new(format!(
                "Composite Controls ({})",
                app.project.layout.composites.len()
            ))
            .strong()
            .color(ACCENT_VIOLET),
        )
        .default_open(true)
        .show(ui, |ui| {
            if ui
                .add_enabled(
                    electrical_sel_count >= 2,
                    egui::Button::new("Link Selected Electrical Parts").small(),
                )
                .on_hover_text(
                    "Select 2+ imported electrical components (e.g. Encoder + RGB LEDs) to form a Composite Control",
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
                                    app.apply_mutation(format!("Create composite '{name}'"), |p| {
                                        p.layout.create_composite_from_electrical(
                                            &sel,
                                            name,
                                            &p.hardware,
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
                    .filter_map(|id| app.project.hardware.component(id).map(|c| c.reference.clone()))
                    .collect();
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(false, format!("{} [{}]", comp.name, member_refs.join("+")))
                        .on_hover_text(comp.kind.label())
                        .clicked()
                    {
                        app.selected_components = comp.member_components.clone();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Dissolve composite").clicked() {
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

        // 4. PCB ASSEMBLIES (Multi-PCB Support)
        egui::CollapsingHeader::new(
            RichText::new(format!(
                "PCB Assemblies ({})",
                app.project.layout.assemblies.len()
            ))
            .strong()
            .color(ACCENT_EMERALD),
        )
        .default_open(true)
        .show(ui, |ui| {
            if app.project.layout.assemblies.is_empty() {
                ui.label(
                    RichText::new("No .kicad_pcb imported (manual arrangement active).")
                        .size(10.0)
                        .color(TEXT_MUTED),
                );
            } else {
                let asm_ids: Vec<_> = app
                    .project
                    .layout
                    .assemblies
                    .iter()
                    .map(|a| a.id.clone())
                    .collect();
                for aid in asm_ids {
                    let Some(asm) = app.project.layout.assembly(&aid).cloned() else {
                        continue;
                    };
                    Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(4.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let mut vis = asm.visible;
                                if ui.checkbox(&mut vis, "").changed() {
                                    app.apply_mutation("Toggle PCB visibility", |p| {
                                        if let Some(a) = p.layout.assembly_mut(&aid) {
                                            a.visible = vis;
                                        }
                                    });
                                }
                                ui.label(RichText::new(&asm.name).size(11.0).strong());
                            });
                            ui.label(
                                RichText::new(format!(
                                    "{:.0}×{:.0} mm",
                                    asm.board_size_mm.x, asm.board_size_mm.y
                                ))
                                .monospace()
                                .size(9.5)
                                .color(TEXT_MUTED),
                            );
                            let mut ox = asm.origin_mm.x;
                            let mut oy = asm.origin_mm.y;
                            ui.horizontal(|ui| {
                                ui.label("X");
                                let cx = ui
                                    .add(egui::DragValue::new(&mut ox).speed(1.0).suffix("mm"))
                                    .changed();
                                ui.label("Y");
                                let cy = ui
                                    .add(egui::DragValue::new(&mut oy).speed(1.0).suffix("mm"))
                                    .changed();
                                if cx || cy {
                                    app.apply_mutation("Move PCB assembly", |p| {
                                        p.layout.translate_assembly(&aid, Vec2Mm::new(ox, oy));
                                    });
                                }
                            });
                        });
                }
            }
        });

        ui.add_space(4.0);

        // 5. VIRTUAL-ONLY CONTROLS (Zero Electrical Circuitry)
        egui::CollapsingHeader::new(RichText::new("Virtual-Only Controls").strong().color(TEXT_MUTED))
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Software/simulation controls only — no KiCad hardware.")
                        .size(10.0)
                        .color(TEXT_MUTED),
                );
                let vdefs: Vec<_> = app
                    .registry
                    .virtual_definitions()
                    .into_iter()
                    .cloned()
                    .collect();
                for vdef in vdefs {
                    if ui.small_button(format!("+ Add {}", vdef.name)).clicked() {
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
