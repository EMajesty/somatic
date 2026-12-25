use crate::state::SomaticApp;
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_VIOLET, BG_SURFACE, BORDER_HAIRLINE, TEXT_MUTED,
};
use egui::{Color32, CornerRadius, Frame, RichText, Sense, Stroke, Ui};
use somatic_core::{ComponentCategory, ComponentDefinition, Vec2Mm};

pub fn show_library_panel(app: &mut SomaticApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.library_search)
                .hint_text("Filter components...")
                .desired_width(ui.available_width() - 26.0),
        );
        if ui.small_button("×").on_hover_text("Clear filter").clicked() {
            app.library_search.clear();
        }
    });

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(app.library_category_filter.is_none(), "All")
            .clicked()
        {
            app.library_category_filter = None;
        }
        for cat in ComponentCategory::ALL {
            let selected = app.library_category_filter == Some(cat);
            if ui.selectable_label(selected, cat.label()).clicked() {
                app.library_category_filter = if selected { None } else { Some(cat) };
            }
        }
    });

    ui.separator();

    // Reusable Composite Creation Action
    let can_make_composite = app.selected_components.len() >= 2;
    ui.horizontal(|ui| {
        let btn = ui.add_enabled(
            can_make_composite,
            egui::Button::new("Save Selection as Composite"),
        );
        if btn
            .on_hover_text("Select 2+ components on the canvas to package as a reusable composite")
            .clicked()
        {
            app.show_composite_modal = true;
        }
    });

    if app.show_composite_modal {
        Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, ACCENT_VIOLET))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(6.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("New Reusable Composite")
                        .strong()
                        .color(ACCENT_VIOLET),
                );
                ui.text_edit_singleline(&mut app.composite_name_input);
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() {
                        let name = app.composite_name_input.trim().to_owned();
                        if !name.is_empty()
                            && let Some(def) = app.project.layout.create_composite_from_selection(
                                &app.selected_components,
                                name.clone(),
                                &app.registry,
                            )
                        {
                            let before = app.project.clone();
                            app.project.custom_definitions.push(def.clone());
                            app.registry.register(def);
                            app.record_edit(format!("Create composite '{name}'"), before);
                            app.status_banner =
                                Some(format!("Added composite '{name}' to library"));
                            app.show_composite_modal = false;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        app.show_composite_modal = false;
                    }
                });
            });
    }

    ui.add_space(4.0);
    ui.label(
        RichText::new("Drag onto canvas or click + to place")
            .size(10.5)
            .color(TEXT_MUTED),
    );
    ui.add_space(2.0);

    let query = app.library_search.trim().to_ascii_lowercase();
    let mut place_request: Option<ComponentDefinition> = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        for cat in ComponentCategory::ALL {
            if let Some(filter_cat) = app.library_category_filter
                && filter_cat != cat
            {
                continue;
            }
            let defs: Vec<ComponentDefinition> = app
                .registry
                .by_category(cat)
                .into_iter()
                .filter(|d| {
                    query.is_empty()
                        || d.name.to_ascii_lowercase().contains(&query)
                        || d.short_name.to_ascii_lowercase().contains(&query)
                        || d.description.to_ascii_lowercase().contains(&query)
                })
                .cloned()
                .collect();

            if defs.is_empty() {
                continue;
            }

            egui::CollapsingHeader::new(
                RichText::new(format!("{} ({})", cat.label(), defs.len())).strong(),
            )
            .default_open(true)
            .show(ui, |ui| {
                for def in defs {
                    let accent = match def.category {
                        ComponentCategory::Composite => ACCENT_VIOLET,
                        ComponentCategory::Controller => ACCENT_AMBER,
                        _ => ACCENT_CYAN,
                    };

                    let card_resp = Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(5.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&def.name).size(12.0).strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("+")
                                            .on_hover_text("Place at enclosure center")
                                            .clicked()
                                        {
                                            place_request = Some(def.clone());
                                        }
                                    },
                                );
                            });

                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{:.0}×{:.0} mm",
                                        def.footprint.width_mm, def.footprint.height_mm
                                    ))
                                    .monospace()
                                    .size(10.0)
                                    .color(TEXT_MUTED),
                                );
                                for cap in &def.capabilities {
                                    ui.label(
                                        RichText::new(cap.kind.short_badge())
                                            .monospace()
                                            .size(9.5)
                                            .color(accent)
                                            .background_color(Color32::from_rgba_unmultiplied(
                                                accent.r(),
                                                accent.g(),
                                                accent.b(),
                                                26,
                                            )),
                                    );
                                }
                            });
                        })
                        .response;

                    let interact = card_resp
                        .interact(Sense::click_and_drag())
                        .on_hover_text(&def.description);

                    if interact.drag_started() {
                        app.dragging_library_def = Some(def.id.clone());
                    }
                    if interact.double_clicked() {
                        place_request = Some(def.clone());
                    }
                }
            });
        }
    });

    if let Some(def) = place_request {
        let center = Vec2Mm::new(
            app.project.layout.enclosure.width_mm * 0.5,
            app.project.layout.enclosure.height_mm * 0.5,
        );
        app.place_component_at(def.id, center);
    }
}
