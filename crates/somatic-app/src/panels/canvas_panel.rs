use crate::state::{CanvasDragState, SnapGuide, SomaticApp, WorkspaceMode};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, ACCENT_VIOLET, BG_CANVAS, BG_SURFACE,
    BORDER_HAIRLINE, TEXT_MUTED, TEXT_PRIMARY, rgb_to_color32,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use somatic_core::{
    AlignMode, BoardInstanceId, CapabilityKind, ComponentDefinition, ComponentId, DistributeAxis,
    FootprintPrimitive, HardwareEvent, MidiAction, MountingPlane, OutlineShape, PlacementSource,
    RectMm, SpatialLedEngine, SurfacePlacement, Vec2Mm,
};
use somatic_kicad::{build_kicad_example_project, build_modular_example_project};
use std::collections::BTreeMap;

const RULER_THICKNESS: f32 = 22.0;

pub fn show_canvas_panel(app: &mut SomaticApp, ui: &mut Ui) {
    show_canvas_toolbar(app, ui);
    ui.separator();

    let available = ui.available_rect_before_wrap();
    let canvas_rect = Rect::from_min_max(
        Pos2::new(
            available.min.x + RULER_THICKNESS,
            available.min.y + RULER_THICKNESS,
        ),
        available.max,
    );

    if app.viewport.fit_requested && canvas_rect.width() > 40.0 && canvas_rect.height() > 40.0 {
        fit_enclosure(app, canvas_rect);
        app.viewport.fit_requested = false;
    }

    let response = ui.allocate_rect(available, Sense::click_and_drag());
    let painter = ui.painter_at(available);
    painter.rect_filled(available, 0.0, BG_CANVAS);

    let to_screen = |mm: Vec2Mm, pan: Vec2Mm, zoom: f32| -> Pos2 {
        Pos2::new(
            canvas_rect.min.x + (mm.x - pan.x) * zoom,
            canvas_rect.min.y + (mm.y - pan.y) * zoom,
        )
    };
    let to_world = |pos: Pos2, pan: Vec2Mm, zoom: f32| -> Vec2Mm {
        Vec2Mm::new(
            (pos.x - canvas_rect.min.x) / zoom + pan.x,
            (pos.y - canvas_rect.min.y) / zoom + pan.y,
        )
    };

    let pointer_pos = ui.ctx().pointer_latest_pos();
    if let Some(pos) = pointer_pos
        && canvas_rect.contains(pos)
    {
        app.viewport.cursor_mm = Some(to_world(
            pos,
            app.viewport.pan_mm,
            app.viewport.zoom_px_per_mm,
        ));
    } else if !response.dragged() {
        app.viewport.cursor_mm = None;
    }

    // Zoom via scroll wheel (or turn hovered encoder in Simulate mode when Alt/no-modifier over encoder)
    if response.hovered() {
        let scroll_delta = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_delta.abs() > 0.1 {
            // Scroll wheel in Simulate mode: turn hovered encoder OR adjust hovered analog pot/fader
            let mut handled_sim_wheel = false;
            if app.workspace_mode == WorkspaceMode::Simulate
                && let Some(cursor_mm) = app.viewport.cursor_mm
                && let Some(hit_id) = hit_test_placement(app, cursor_mm)
                && let Some(def) = app.project.layout.resolve_definition(
                    &hit_id,
                    &app.resolved.hardware,
                    &app.registry,
                )
            {
                if let Some(slot) = def
                    .capabilities
                    .iter()
                    .find(|c| matches!(c.kind, CapabilityKind::RotaryEncoder { .. }))
                {
                    let steps = if scroll_delta > 0.0 { 1 } else { -1 };
                    app.dispatch_engine_event(HardwareEvent::EncoderDelta {
                        component_id: hit_id,
                        slot_id: slot.id.clone(),
                        steps,
                    });
                    handled_sim_wheel = true;
                } else if let Some(slot) = def
                    .capabilities
                    .iter()
                    .find(|c| matches!(c.kind, CapabilityKind::AnalogInput { .. }))
                {
                    let cur = app
                        .engine
                        .control_values
                        .get(&hit_id)
                        .copied()
                        .unwrap_or(0.5);
                    let step = if scroll_delta > 0.0 { 0.04 } else { -0.04 };
                    app.dispatch_engine_event(HardwareEvent::AnalogChange {
                        component_id: hit_id,
                        slot_id: slot.id.clone(),
                        raw_value: (cur + step).clamp(0.0, 1.0),
                    });
                    handled_sim_wheel = true;
                }
            }

            if !handled_sim_wheel {
                let factor = (1.0 + scroll_delta * 0.0025).clamp(0.75, 1.35);
                let old_zoom = app.viewport.zoom_px_per_mm;
                let new_zoom = (old_zoom * factor).clamp(0.6, 24.0);
                if let Some(pos) = pointer_pos {
                    let before = to_world(pos, app.viewport.pan_mm, old_zoom);
                    app.viewport.zoom_px_per_mm = new_zoom;
                    let after = to_world(pos, app.viewport.pan_mm, new_zoom);
                    app.viewport.pan_mm.x += before.x - after.x;
                    app.viewport.pan_mm.y += before.y - after.y;
                } else {
                    app.viewport.zoom_px_per_mm = new_zoom;
                }
            }
        }
    }

    // Drop unplaced KiCad component onto canvas
    if let Some(comp_id) = app.dragging_unplaced_id.clone() {
        if let Some(pos) = pointer_pos
            && canvas_rect.contains(pos)
            && ui.input(|i| i.pointer.any_released())
        {
            let world = to_world(pos, app.viewport.pan_mm, app.viewport.zoom_px_per_mm);
            app.place_imported_at(comp_id, world);
            app.dragging_unplaced_id = None;
        } else if ui.input(|i| i.pointer.any_released()) {
            app.dragging_unplaced_id = None;
        }
    }

    // Pointer interaction
    handle_canvas_interaction(app, ui, &response, canvas_rect);

    // Draw clipped canvas contents
    let canvas_painter = ui.painter_at(canvas_rect);
    draw_grid(&canvas_painter, canvas_rect, app);
    draw_enclosure(&canvas_painter, canvas_rect, app);

    if app.viewport.show_pcb_assemblies {
        draw_pcb_assemblies(&canvas_painter, canvas_rect, app);
    }

    if app.viewport.show_groups {
        draw_group_overlays(&canvas_painter, canvas_rect, app);
    }

    if app.viewport.show_composites {
        draw_composite_links(&canvas_painter, canvas_rect, app);
    }

    let evaluated_leds = if app.viewport.show_led_preview {
        SpatialLedEngine::evaluate_with_topology(
            &app.project,
            Some(&app.derived),
            &app.registry,
            &app.led_runtime,
            &app.engine,
        )
    } else {
        Vec::new()
    };

    let sim_key_map: BTreeMap<ComponentId, &'static str> =
        if app.workspace_mode == WorkspaceMode::Simulate && app.sim_keyboard_enabled {
            app.sim_keyboard_bindings()
                .into_iter()
                .map(|(_, lbl, cid, _, _)| (cid, lbl))
                .collect()
        } else {
            BTreeMap::new()
        };

    // Draw Internal PCB ICs first, then Front Panel & Virtual controls
    let placements_snap = app.project.layout.placements.clone();
    if app.viewport.show_pcb_ics {
        for pl in &placements_snap {
            if let Some(def) = app.project.layout.resolve_definition(
                &pl.component_id,
                &app.resolved.hardware,
                &app.registry,
            ) && def.mounting == MountingPlane::InternalPcb
            {
                draw_placement(&canvas_painter, canvas_rect, app, pl, def, true, None);
            }
        }
    }

    for pl in &placements_snap {
        let Some(def) = app.project.layout.resolve_definition(
            &pl.component_id,
            &app.resolved.hardware,
            &app.registry,
        ) else {
            continue;
        };
        if def.mounting != MountingPlane::InternalPcb {
            let key_hint = sim_key_map.get(&pl.component_id).copied();
            draw_placement(&canvas_painter, canvas_rect, app, pl, def, false, key_hint);
        }
    }

    // Real-time Spatial LED glow overlay at exact physical mm coordinates
    if app.viewport.show_led_preview {
        for led in &evaluated_leds {
            if led.intensity < 0.015 {
                continue;
            }
            let center = to_screen(
                led.world_pos_mm,
                app.viewport.pan_mm,
                app.viewport.zoom_px_per_mm,
            );
            let r_px = (led.radius_mm * app.viewport.zoom_px_per_mm).max(3.0);
            let [r, g, b] = led.color;
            canvas_painter.circle_filled(
                center,
                r_px * 2.4,
                Color32::from_rgba_unmultiplied(r, g, b, (led.intensity * 48.0) as u8),
            );
            canvas_painter.circle_filled(
                center,
                r_px * 1.35,
                Color32::from_rgba_unmultiplied(r, g, b, (led.intensity * 145.0) as u8),
            );
            canvas_painter.circle_filled(
                center,
                r_px * 0.65,
                Color32::from_rgba_unmultiplied(
                    r.saturating_add(50),
                    g.saturating_add(50),
                    b.saturating_add(50),
                    (led.intensity * 240.0) as u8,
                ),
            );
        }
    }

    // Smart alignment snap guides
    for guide in &app.viewport.active_guides {
        match *guide {
            SnapGuide::Vertical(x_mm) => {
                let p = to_screen(
                    Vec2Mm::new(x_mm, 0.0),
                    app.viewport.pan_mm,
                    app.viewport.zoom_px_per_mm,
                );
                canvas_painter.line_segment(
                    [
                        Pos2::new(p.x, canvas_rect.min.y),
                        Pos2::new(p.x, canvas_rect.max.y),
                    ],
                    Stroke::new(1.0_f32, ACCENT_CYAN),
                );
            }
            SnapGuide::Horizontal(y_mm) => {
                let p = to_screen(
                    Vec2Mm::new(0.0, y_mm),
                    app.viewport.pan_mm,
                    app.viewport.zoom_px_per_mm,
                );
                canvas_painter.line_segment(
                    [
                        Pos2::new(canvas_rect.min.x, p.y),
                        Pos2::new(canvas_rect.max.x, p.y),
                    ],
                    Stroke::new(1.0_f32, ACCENT_CYAN),
                );
            }
        }
    }

    // Marquee selection box
    if let CanvasDragState::Marquee {
        start_mm,
        current_mm,
    } = app.viewport.drag
    {
        let a = to_screen(start_mm, app.viewport.pan_mm, app.viewport.zoom_px_per_mm);
        let b = to_screen(current_mm, app.viewport.pan_mm, app.viewport.zoom_px_per_mm);
        let rect = Rect::from_two_pos(a, b);
        canvas_painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(56, 189, 248, 30));
        canvas_painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, ACCENT_CYAN),
            egui::StrokeKind::Inside,
        );
    }

    // Ghost preview when dragging an unplaced KiCad component
    if let Some(ref cid) = app.dragging_unplaced_id
        && let Some(cursor_mm) = app.viewport.cursor_mm
    {
        let snapped = if app.project.layout.snap_to_grid {
            cursor_mm.snap_to_grid(app.project.layout.grid_pitch_mm)
        } else {
            cursor_mm
        };
        let (w_mm, h_mm) = app
            .project
            .layout
            .resolve_definition(cid, &app.resolved.hardware, &app.registry)
            .map(|d| (d.footprint.width_mm, d.footprint.height_mm))
            .unwrap_or((12.0, 12.0));
        let label = app
            .project
            .layout
            .resolve_label(cid, &app.resolved.hardware);
        let center = to_screen(snapped, app.viewport.pan_mm, app.viewport.zoom_px_per_mm);
        let r = Rect::from_center_size(
            center,
            Vec2::new(
                w_mm * app.viewport.zoom_px_per_mm,
                h_mm * app.viewport.zoom_px_per_mm,
            ),
        );
        canvas_painter.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(245, 158, 11, 45));
        canvas_painter.rect_stroke(
            r,
            3.0,
            Stroke::new(1.5_f32, ACCENT_AMBER),
            egui::StrokeKind::Inside,
        );
        canvas_painter.text(
            center,
            Align2::CENTER_CENTER,
            format!("Place {label} ({:.1}, {:.1} mm)", snapped.x, snapped.y),
            FontId::monospace(10.5),
            Color32::WHITE,
        );
    }

    draw_rulers(&painter, available, canvas_rect, app);

    // Guided Getting Started overlay when the project is completely blank
    if app.project.system.designs.is_empty() && app.project.layout.placements.is_empty() {
        let card_size = Vec2::new(370.0, 172.0);
        let card_rect = Rect::from_center_size(canvas_rect.center(), card_size);
        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(card_rect)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        egui::Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.2_f32, ACCENT_CYAN))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(14.0)
            .show(&mut child_ui, |ui| {
                ui.label(
                    RichText::new("Start a Somatic Controller Project")
                        .strong()
                        .size(14.0)
                        .color(ACCENT_CYAN),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "1. Import one or more KiCad schematics (.kicad_sch / .net)\n2. Attach optional .kicad_pcb files & instantiate repeated boards\n3. Link board connectors, assign MIDI behaviour, and simulate",
                    )
                    .size(11.0)
                    .color(TEXT_MUTED),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("+ Import KiCad Schematic...").strong().color(ACCENT_EMERALD))
                        .clicked()
                    {
                        app.action_import_schematic_for(None);
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.small_button("Load Modular Example").clicked() {
                        let proj = build_modular_example_project(&app.registry);
                        app.load_project(proj, None);
                    }
                    if ui.small_button("Load Somatic M1 Example").clicked() {
                        let proj = build_kicad_example_project(&app.registry);
                        app.load_project(proj, None);
                    }
                });
            });
    }
}

fn show_canvas_toolbar(app: &mut SomaticApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let is_design = app.workspace_mode == WorkspaceMode::Design;
        if ui
            .selectable_label(is_design, "Design")
            .on_hover_text("Arrange boards, surface controls, groups & composites (Key: 1)")
            .clicked()
        {
            app.set_workspace_mode(WorkspaceMode::Design);
        }
        if ui
            .selectable_label(!is_design, RichText::new("Simulate").color(if !is_design { ACCENT_EMERALD } else { TEXT_PRIMARY }))
            .on_hover_text(
                "Play controls via mouse or keyboard (Z.. / A.. / Q..), test MIDI & LEDs (Key: 2)",
            )
            .clicked()
        {
            app.set_workspace_mode(WorkspaceMode::Simulate);
        }

        ui.separator();

        if is_design {
            ui.toggle_value(&mut app.viewport.move_boards_tool, "Move Boards")
                .on_hover_text("Drag PCB assemblies directly on canvas (or Alt+Drag any board)");
            if ui
                .small_button("Fit")
                .on_hover_text("Zoom to fit enclosure (F)")
                .clicked()
            {
                app.viewport.fit_requested = true;
            }
            ui.toggle_value(&mut app.project.layout.snap_to_grid, "Snap");
            egui::ComboBox::from_id_salt("grid_pitch_cb")
                .width(54.0)
                .selected_text(format!("{}mm", app.project.layout.grid_pitch_mm))
                .show_ui(ui, |ui| {
                    for pitch in [1.0f32, 2.54, 5.0, 10.0] {
                        ui.selectable_value(
                            &mut app.project.layout.grid_pitch_mm,
                            pitch,
                            format!("{pitch} mm"),
                        );
                    }
                });
        } else {
            ui.toggle_value(&mut app.sim_keyboard_enabled, "Keys")
                .on_hover_text("Play surface buttons & pads with Z.. / A.. / Q.. keys (Tab = cycle layer, Esc = release)");
            if ui.small_button("Fit").clicked() {
                app.viewport.fit_requested = true;
            }
            ui.separator();
            // Quick Layer pills in Simulate mode
            let layers_snap = app.project.behaviour.layers.clone();
            for l in &layers_snap {
                let active = app.engine.active_layer == l.id;
                if ui
                    .selectable_label(active, RichText::new(&l.name).size(10.5))
                    .clicked()
                {
                    app.engine.set_active_layer(l.id.clone());
                }
            }
            // Quick Modifier toggle pills in Simulate mode
            if !app.project.behaviour.modifiers.is_empty() {
                ui.separator();
                let mods_snap = app.project.behaviour.modifiers.clone();
                for m in &mods_snap {
                    let mut active = app.engine.active_modifiers.contains(&m.id);
                    if ui
                        .toggle_value(&mut active, RichText::new(&m.name).size(10.5).color(ACCENT_AMBER))
                        .changed()
                    {
                        if active {
                            app.engine.active_modifiers.insert(m.id.clone());
                        } else {
                            app.engine.active_modifiers.remove(&m.id);
                        }
                    }
                }
            }
            ui.separator();
            if ui
                .small_button(RichText::new("Panic").color(ACCENT_ROSE))
                .on_hover_text("Release all active notes & send CC 123 All Notes Off (Esc)")
                .clicked()
            {
                app.panic_all_notes_off();
            }
        }

        ui.separator();
        ui.toggle_value(&mut app.viewport.show_led_preview, "LEDs");
        ui.menu_button("View ▾", |ui| {
            ui.checkbox(&mut app.viewport.show_pcb_assemblies, "PCB Outlines");
            ui.checkbox(&mut app.viewport.show_pcb_ics, "Internal PCB ICs");
            ui.checkbox(&mut app.viewport.show_composites, "Composite Links");
            ui.checkbox(&mut app.viewport.show_groups, "Visual Groups");
            ui.checkbox(&mut app.viewport.show_labels, "Component Labels");
            ui.checkbox(&mut app.viewport.show_midi_badges, "MIDI Badges");
            ui.checkbox(&mut app.viewport.show_dimensions, "Enclosure Dimensions");
        });

        if is_design {
            let n_sel = app.selected_components.len();
            if n_sel >= 1 {
                ui.separator();
                if ui
                    .small_button("Rot 90°")
                    .on_hover_text("Rotate selection 90° (R)")
                    .clicked()
                {
                    app.rotate_selection(90.0);
                }
                if ui
                    .small_button("Unplace")
                    .on_hover_text("Return imported parts to Unplaced list (Del)")
                    .clicked()
                {
                    app.unplace_selection();
                }
            }
            if n_sel >= 2 {
                if ui
                    .small_button("Group")
                    .on_hover_text("Visual group selection (Ctrl+G)")
                    .clicked()
                {
                    let ids = app.selected_components.clone();
                    let grp_num = app.project.layout.groups.len() + 1;
                    app.apply_mutation("Group components", |p| {
                        p.layout.group_components(&ids, format!("Group {grp_num}"));
                    });
                }
                ui.separator();
                let ids = app.selected_components.clone();
                let reg = app.registry.clone();
                for (lbl, mode) in [
                    ("L", AlignMode::Left),
                    ("CX", AlignMode::CenterX),
                    ("R", AlignMode::Right),
                    ("T", AlignMode::Top),
                    ("CY", AlignMode::CenterY),
                    ("B", AlignMode::Bottom),
                ] {
                    if ui
                        .small_button(lbl)
                        .on_hover_text(format!("Align {mode:?}"))
                        .clicked()
                    {
                        let hw_snap = app.resolved.hardware.clone();
                        app.apply_mutation(format!("Align {mode:?}"), |p| {
                            p.layout.align_components(&ids, mode, &hw_snap, &reg);
                        });
                    }
                }
                if n_sel >= 3 {
                    if ui.small_button("Dist H").clicked() {
                        app.apply_mutation("Distribute horizontal", |p| {
                            p.layout
                                .distribute_components(&ids, DistributeAxis::Horizontal);
                        });
                    }
                    if ui.small_button("Dist V").clicked() {
                        app.apply_mutation("Distribute vertical", |p| {
                            p.layout
                                .distribute_components(&ids, DistributeAxis::Vertical);
                        });
                    }
                }
            }
        }
    });
}

fn fit_enclosure(app: &mut SomaticApp, canvas_rect: Rect) {
    let margin = 22.0;
    let enc_w = app.project.layout.enclosure.width_mm.max(40.0);
    let enc_h = app.project.layout.enclosure.height_mm.max(40.0);
    let zx = (canvas_rect.width() - margin * 2.0) / enc_w;
    let zy = (canvas_rect.height() - margin * 2.0) / enc_h;
    let zoom = zx.min(zy).clamp(0.8, 12.0);
    app.viewport.zoom_px_per_mm = zoom;
    let view_w_mm = canvas_rect.width() / zoom;
    let view_h_mm = canvas_rect.height() / zoom;
    app.viewport.pan_mm = Vec2Mm::new((enc_w - view_w_mm) * 0.5, (enc_h - view_h_mm) * 0.5);
}

fn handle_canvas_interaction(
    app: &mut SomaticApp,
    ui: &Ui,
    response: &egui::Response,
    canvas_rect: Rect,
) {
    let pan = app.viewport.pan_mm;
    let zoom = app.viewport.zoom_px_per_mm;
    let to_world = |pos: Pos2| -> Vec2Mm {
        Vec2Mm::new(
            (pos.x - canvas_rect.min.x) / zoom + pan.x,
            (pos.y - canvas_rect.min.y) / zoom + pan.y,
        )
    };

    let space_held = ui.input(|i| i.key_down(egui::Key::Space));
    let shift_held = ui.input(|i| i.modifiers.shift);

    if response.drag_started_by(egui::PointerButton::Middle)
        || response.drag_started_by(egui::PointerButton::Secondary)
        || (space_held && response.drag_started_by(egui::PointerButton::Primary))
    {
        app.viewport.drag = CanvasDragState::Panning;
    }

    if matches!(app.viewport.drag, CanvasDragState::Panning) {
        if response.dragged() {
            let d = response.drag_delta();
            app.viewport.pan_mm.x -= d.x / zoom;
            app.viewport.pan_mm.y -= d.y / zoom;
        }
        if response.drag_stopped() {
            app.viewport.drag = CanvasDragState::None;
        }
        return;
    }

    if app.workspace_mode == WorkspaceMode::Simulate {
        handle_simulate_interaction(app, ui, response, canvas_rect, to_world);
        return;
    }

    // DESIGN MODE: Click to select
    if response.clicked_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
        && canvas_rect.contains(pos)
    {
        let world = to_world(pos);
        if let Some(hit_id) = hit_test_placement(app, world) {
            if shift_held {
                if let Some(idx) = app.selected_components.iter().position(|id| id == &hit_id) {
                    app.selected_components.remove(idx);
                } else {
                    app.selected_components.push(hit_id);
                }
            } else {
                let alt_held = ui.input(|i| i.modifiers.alt);
                if !alt_held
                    && let Some(gid) = app
                        .project
                        .layout
                        .placement(&hit_id)
                        .and_then(|p| p.group_id.clone())
                {
                    app.selected_components = app
                        .project
                        .layout
                        .placements
                        .iter()
                        .filter(|p| p.group_id.as_ref() == Some(&gid))
                        .map(|p| p.component_id.clone())
                        .collect();
                } else {
                    app.selected_components = vec![hit_id];
                }
            }
        } else if !shift_held {
            app.selected_components.clear();
        }
    }

    // Drag start: move board instance, move placements, or start marquee box
    let alt_held = ui.input(|i| i.modifiers.alt);
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
        && canvas_rect.contains(pos)
    {
        let world = to_world(pos);
        if (app.viewport.move_boards_tool || alt_held)
            && let Some(inst_id) = hit_test_board_instance(app, world)
            && let Some(inst) = app.project.system.instance(&inst_id)
            && !inst.locked
        {
            let initial_origin_mm = inst.origin_mm;
            let iname = inst.name.clone();
            app.history
                .begin_transaction(format!("Move board '{iname}'"), app.project.clone());
            app.viewport.drag = CanvasDragState::MovingBoardInstance {
                instance_id: inst_id,
                start_pointer_mm: world,
                initial_origin_mm,
            };
        } else if let Some(hit_id) = hit_test_placement(app, world) {
            if !app.selected_components.contains(&hit_id) {
                app.selected_components = vec![hit_id];
            }
            let mut initial_positions = BTreeMap::new();
            for id in &app.selected_components {
                if let Some(pl) = app.project.layout.placement(id)
                    && !pl.locked
                {
                    initial_positions.insert(id.clone(), pl.position_mm);
                }
            }
            if !initial_positions.is_empty() {
                app.history.begin_transaction(
                    format!("Move {} placement(s)", initial_positions.len()),
                    app.project.clone(),
                );
                app.viewport.drag = CanvasDragState::MovingComponents {
                    start_pointer_mm: world,
                    initial_positions,
                };
            }
        } else {
            app.viewport.drag = CanvasDragState::Marquee {
                start_mm: world,
                current_mm: world,
            };
        }
    }

    // Drag update
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let world = to_world(pos);
        match app.viewport.drag.clone() {
            CanvasDragState::MovingBoardInstance {
                instance_id,
                start_pointer_mm,
                initial_origin_mm,
            } => {
                let mut next_origin = initial_origin_mm + (world - start_pointer_mm);
                if app.project.layout.snap_to_grid {
                    next_origin = next_origin.snap_to_grid(app.project.layout.grid_pitch_mm);
                }
                if let Some(inst) = app.project.system.instance(&instance_id).cloned() {
                    app.project.transform_board_instance(
                        &instance_id,
                        next_origin,
                        inst.rotation_deg,
                        inst.orientation,
                    );
                }
            }
            CanvasDragState::MovingComponents {
                start_pointer_mm,
                initial_positions,
            } => {
                let mut delta = world - start_pointer_mm;
                app.viewport.active_guides.clear();

                if app.project.layout.snap_to_guides
                    && let Some((_, lead_start)) = initial_positions.iter().next()
                {
                    let mut candidate = *lead_start + delta;
                    if app.project.layout.snap_to_grid {
                        candidate = candidate.snap_to_grid(app.project.layout.grid_pitch_mm);
                    }
                    let threshold = 2.0f32;
                    let mut snap_x = None;
                    let mut snap_y = None;
                    for other in &app.project.layout.placements {
                        if initial_positions.contains_key(&other.component_id) {
                            continue;
                        }
                        if (other.position_mm.x - candidate.x).abs() < threshold {
                            snap_x = Some(other.position_mm.x);
                        }
                        if (other.position_mm.y - candidate.y).abs() < threshold {
                            snap_y = Some(other.position_mm.y);
                        }
                    }
                    if let Some(sx) = snap_x {
                        candidate.x = sx;
                        app.viewport.active_guides.push(SnapGuide::Vertical(sx));
                    }
                    if let Some(sy) = snap_y {
                        candidate.y = sy;
                        app.viewport.active_guides.push(SnapGuide::Horizontal(sy));
                    }
                    delta = candidate - *lead_start;
                } else if app.project.layout.snap_to_grid {
                    delta = delta.snap_to_grid(app.project.layout.grid_pitch_mm);
                }

                for (id, init_pos) in &initial_positions {
                    if let Some(pl) = app.project.layout.placement_mut(id) {
                        pl.position_mm = *init_pos + delta;
                        if matches!(pl.source, PlacementSource::PcbImported { .. }) {
                            pl.source = PlacementSource::Manual;
                        }
                    }
                }
            }
            CanvasDragState::Marquee { start_mm, .. } => {
                app.viewport.drag = CanvasDragState::Marquee {
                    start_mm,
                    current_mm: world,
                };
            }
            _ => {}
        }
    }

    if response.drag_stopped() {
        match app.viewport.drag.clone() {
            CanvasDragState::MovingComponents { .. }
            | CanvasDragState::MovingBoardInstance { .. } => {
                app.history.commit_transaction(&app.project);
                app.dirty = true;
                app.revalidate();
            }
            CanvasDragState::Marquee {
                start_mm,
                current_mm,
            } => {
                let sel_rect = RectMm::from_two_points(start_mm, current_mm);
                let hits: Vec<ComponentId> = app
                    .project
                    .layout
                    .placements
                    .iter()
                    .filter(|p| {
                        app.project
                            .layout
                            .component_bounds_mm(
                                &p.component_id,
                                &app.resolved.hardware,
                                &app.registry,
                            )
                            .is_some_and(|b| b.intersects(&sel_rect))
                    })
                    .map(|p| p.component_id.clone())
                    .collect();
                if shift_held {
                    for h in hits {
                        if !app.selected_components.contains(&h) {
                            app.selected_components.push(h);
                        }
                    }
                } else {
                    app.selected_components = hits;
                }
            }
            _ => {}
        }
        app.viewport.drag = CanvasDragState::None;
        app.viewport.active_guides.clear();
    }
}

/// True press/release/drag simulation backed by headless `ControllerEngine`.
fn handle_simulate_interaction(
    app: &mut SomaticApp,
    ui: &Ui,
    response: &egui::Response,
    canvas_rect: Rect,
    to_world: impl Fn(Pos2) -> Vec2Mm,
) {
    let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
    let primary_down = ui.input(|i| i.pointer.primary_down());
    let primary_released = ui.input(|i| i.pointer.primary_released());

    // Double-click in Simulate mode resets an analog control to center (0.5)
    if response.double_clicked_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
        && canvas_rect.contains(pos)
        && let Some(hit_id) = hit_test_placement(app, to_world(pos))
        && let Some(def) = app
            .project
            .layout
            .resolve_definition(&hit_id, &app.resolved.hardware, &app.registry)
            .cloned()
        && let Some(slot) = def
            .capabilities
            .iter()
            .find(|c| matches!(c.kind, CapabilityKind::AnalogInput { .. }))
    {
        app.dispatch_engine_event(HardwareEvent::AnalogChange {
            component_id: hit_id,
            slot_id: slot.id.clone(),
            raw_value: 0.5,
        });
        return;
    }

    // Pointer DOWN on canvas -> start press, pressure strike, analog drag, or encoder turn/click
    if primary_pressed
        && let Some(pos) = ui.ctx().pointer_latest_pos()
        && canvas_rect.contains(pos)
    {
        let world = to_world(pos);
        if let Some(hit_id) = hit_test_placement(app, world) {
            app.selected_components = vec![hit_id.clone()];
            if let Some(def) = app
                .project
                .layout
                .resolve_definition(&hit_id, &app.resolved.hardware, &app.registry)
                .cloned()
            {
                if let Some(slot) = def
                    .capabilities
                    .iter()
                    .find(|c| matches!(c.kind, CapabilityKind::AnalogInput { .. }))
                {
                    let start_value = app
                        .engine
                        .control_values
                        .get(&hit_id)
                        .copied()
                        .unwrap_or(0.5);
                    app.viewport.drag = CanvasDragState::SimulatingAnalog {
                        component_id: hit_id,
                        slot_id: slot.id.clone(),
                        start_screen_y: pos.y,
                        start_value,
                    };
                } else if let Some(slot) = def
                    .capabilities
                    .iter()
                    .find(|c| matches!(c.kind, CapabilityKind::RotaryEncoder { .. }))
                {
                    let push_slot_id = def
                        .capabilities
                        .iter()
                        .find(|c| matches!(c.kind, CapabilityKind::DigitalInput { .. }))
                        .map(|s| s.id.clone());
                    // Shift+Click holds push switch continuously; normal short click triggers push switch on release, drag turns encoder!
                    if ui.input(|i| i.modifiers.shift)
                        && let Some(ref ps) = push_slot_id
                    {
                        app.dispatch_engine_event(HardwareEvent::DigitalChange {
                            component_id: hit_id.clone(),
                            slot_id: ps.clone(),
                            pressed: true,
                        });
                        app.viewport.drag = CanvasDragState::SimulatingPress {
                            component_id: hit_id,
                            slot_id: ps.clone(),
                            is_pressure: false,
                        };
                    } else {
                        app.viewport.drag = CanvasDragState::SimulatingEncoder {
                            component_id: hit_id,
                            slot_id: slot.id.clone(),
                            push_slot_id,
                            last_screen_y: pos.y,
                            accum_px: 0.0,
                            total_drag_px: 0.0,
                        };
                    }
                } else if let Some(slot) = def
                    .capabilities
                    .iter()
                    .find(|c| matches!(c.kind, CapabilityKind::PressureSensor { .. }))
                {
                    app.dispatch_engine_event(HardwareEvent::PressureChange {
                        component_id: hit_id.clone(),
                        slot_id: slot.id.clone(),
                        force: 0.85,
                    });
                    app.viewport.drag = CanvasDragState::SimulatingPress {
                        component_id: hit_id,
                        slot_id: slot.id.clone(),
                        is_pressure: true,
                    };
                } else if let Some(slot) = def
                    .capabilities
                    .iter()
                    .find(|c| matches!(c.kind, CapabilityKind::DigitalInput { .. }))
                {
                    app.dispatch_engine_event(HardwareEvent::DigitalChange {
                        component_id: hit_id.clone(),
                        slot_id: slot.id.clone(),
                        pressed: true,
                    });
                    app.viewport.drag = CanvasDragState::SimulatingPress {
                        component_id: hit_id,
                        slot_id: slot.id.clone(),
                        is_pressure: false,
                    };
                } else {
                    app.led_runtime.push_trigger(world, 0.9, Some(hit_id), None);
                }
            }
        } else {
            app.led_runtime.push_trigger(world, 1.0, None, None);
        }
    }

    // Pointer HELD / DRAGGED -> continuous analog, encoder steps, or FSR aftertouch
    if primary_down && let Some(pos) = ui.ctx().pointer_latest_pos() {
        match app.viewport.drag.clone() {
            CanvasDragState::SimulatingAnalog {
                component_id,
                slot_id,
                start_screen_y,
                start_value,
            } => {
                let raw = (start_value + (start_screen_y - pos.y) / 110.0).clamp(0.0, 1.0);
                app.dispatch_engine_event(HardwareEvent::AnalogChange {
                    component_id,
                    slot_id,
                    raw_value: raw,
                });
            }
            CanvasDragState::SimulatingEncoder {
                component_id,
                slot_id,
                push_slot_id,
                last_screen_y,
                accum_px,
                total_drag_px,
            } => {
                let dy = last_screen_y - pos.y;
                let total = accum_px + dy;
                let step_px = 6.0;
                let steps = (total / step_px).trunc() as i16;
                let rem = total - steps as f32 * step_px;
                if steps != 0 {
                    app.dispatch_engine_event(HardwareEvent::EncoderDelta {
                        component_id: component_id.clone(),
                        slot_id: slot_id.clone(),
                        steps,
                    });
                }
                app.viewport.drag = CanvasDragState::SimulatingEncoder {
                    component_id,
                    slot_id,
                    push_slot_id,
                    last_screen_y: pos.y,
                    accum_px: rem,
                    total_drag_px: total_drag_px + dy.abs(),
                };
            }
            CanvasDragState::SimulatingPress {
                component_id,
                slot_id,
                is_pressure: true,
            } if response.dragged() => {
                let delta = response.drag_delta().y;
                if delta.abs() > 0.2 {
                    let cur = app
                        .engine
                        .control_values
                        .get(&component_id)
                        .copied()
                        .unwrap_or(0.85);
                    let next = (cur - delta / 80.0).clamp(0.15, 1.0);
                    app.dispatch_engine_event(HardwareEvent::PressureChange {
                        component_id,
                        slot_id,
                        force: next,
                    });
                }
            }
            _ => {}
        }
    }

    // Pointer RELEASED (or no longer down!) -> reliable release event (zero stuck notes!)
    if primary_released || !primary_down {
        match app.viewport.drag.clone() {
            CanvasDragState::SimulatingPress {
                component_id,
                slot_id,
                is_pressure,
            } => {
                if is_pressure {
                    app.dispatch_engine_event(HardwareEvent::PressureChange {
                        component_id,
                        slot_id,
                        force: 0.0,
                    });
                } else {
                    app.dispatch_engine_event(HardwareEvent::DigitalChange {
                        component_id,
                        slot_id,
                        pressed: false,
                    });
                }
                app.viewport.drag = CanvasDragState::None;
            }
            CanvasDragState::SimulatingEncoder {
                component_id,
                push_slot_id: Some(ps),
                total_drag_px,
                ..
            } if primary_released && total_drag_px < 4.0 => {
                // Short click on an encoder actuates its push switch cleanly (press + release)
                app.dispatch_engine_event(HardwareEvent::DigitalChange {
                    component_id: component_id.clone(),
                    slot_id: ps.clone(),
                    pressed: true,
                });
                app.dispatch_engine_event(HardwareEvent::DigitalChange {
                    component_id,
                    slot_id: ps,
                    pressed: false,
                });
                app.viewport.drag = CanvasDragState::None;
            }
            CanvasDragState::SimulatingAnalog { .. }
            | CanvasDragState::SimulatingEncoder { .. } => {
                app.viewport.drag = CanvasDragState::None;
            }
            _ => {}
        }
    }
}

fn hit_test_board_instance(app: &SomaticApp, world_mm: Vec2Mm) -> Option<BoardInstanceId> {
    app.project
        .system
        .rendered_boards()
        .into_iter()
        .rev()
        .find(|b| b.visible && b.bounds_mm.contains_point(world_mm))
        .map(|b| b.instance_id)
}

fn hit_test_placement(app: &SomaticApp, world_mm: Vec2Mm) -> Option<ComponentId> {
    // Prefer interactive front-panel controls over co-located LEDs and rear PCB ICs!
    let mut candidates: Vec<(u8, ComponentId)> = Vec::new();
    for pl in &app.project.layout.placements {
        let Some(def) = app.project.layout.resolve_definition(
            &pl.component_id,
            &app.resolved.hardware,
            &app.registry,
        ) else {
            continue;
        };
        if def.mounting == MountingPlane::InternalPcb && !app.viewport.show_pcb_ics {
            continue;
        }
        if let Some(rect) = app.project.layout.component_bounds_mm(
            &pl.component_id,
            &app.resolved.hardware,
            &app.registry,
        ) && rect.contains_point(world_mm)
        {
            let priority = if def.has_midi_capabilities() {
                0
            } else if def.mounting != MountingPlane::InternalPcb {
                1
            } else {
                2
            };
            candidates.push((priority, pl.component_id.clone()));
        }
    }
    candidates.sort_by_key(|(prio, _)| *prio);
    candidates.into_iter().next().map(|(_, id)| id)
}

fn draw_grid(painter: &Painter, canvas_rect: Rect, app: &SomaticApp) {
    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;
    let pitch = app.project.layout.grid_pitch_mm.max(1.0);
    let step_mm = if pitch * zoom < 8.0 {
        pitch * 4.0
    } else if pitch * zoom < 14.0 {
        pitch * 2.0
    } else {
        pitch
    };

    let min_x = (pan.x / step_mm).floor() * step_mm;
    let max_x = pan.x + canvas_rect.width() / zoom;
    let min_y = (pan.y / step_mm).floor() * step_mm;
    let max_y = pan.y + canvas_rect.height() / zoom;

    let minor_col = Color32::from_rgb(24, 29, 39);
    let major_col = Color32::from_rgb(35, 42, 56);

    let mut x = min_x;
    let mut safety = 0;
    while x <= max_x && safety < 500 {
        let sx = canvas_rect.min.x + (x - pan.x) * zoom;
        let is_major = (x / (step_mm * 5.0)).fract().abs() < 0.01;
        painter.line_segment(
            [
                Pos2::new(sx, canvas_rect.min.y),
                Pos2::new(sx, canvas_rect.max.y),
            ],
            Stroke::new(1.0_f32, if is_major { major_col } else { minor_col }),
        );
        x += step_mm;
        safety += 1;
    }

    let mut y = min_y;
    safety = 0;
    while y <= max_y && safety < 500 {
        let sy = canvas_rect.min.y + (y - pan.y) * zoom;
        let is_major = (y / (step_mm * 5.0)).fract().abs() < 0.01;
        painter.line_segment(
            [
                Pos2::new(canvas_rect.min.x, sy),
                Pos2::new(canvas_rect.max.x, sy),
            ],
            Stroke::new(1.0_f32, if is_major { major_col } else { minor_col }),
        );
        y += step_mm;
        safety += 1;
    }
}

fn draw_enclosure(painter: &Painter, canvas_rect: Rect, app: &SomaticApp) {
    let enc = &app.project.layout.enclosure;
    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;

    let tl = Pos2::new(
        canvas_rect.min.x + (0.0 - pan.x) * zoom,
        canvas_rect.min.y + (0.0 - pan.y) * zoom,
    );
    let br = Pos2::new(
        canvas_rect.min.x + (enc.width_mm - pan.x) * zoom,
        canvas_rect.min.y + (enc.height_mm - pan.y) * zoom,
    );
    let rect = Rect::from_min_max(tl, br);
    let radius = (enc.corner_radius_mm * zoom).clamp(0.0, 24.0);

    painter.rect_filled(
        rect,
        CornerRadius::same(radius as u8),
        Color32::from_rgb(22, 26, 34),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        Stroke::new(1.5_f32, Color32::from_rgb(90, 102, 122)),
        egui::StrokeKind::Outside,
    );

    for hole in &enc.mounting_holes {
        let c = Pos2::new(
            canvas_rect.min.x + (hole.position_mm.x - pan.x) * zoom,
            canvas_rect.min.y + (hole.position_mm.y - pan.y) * zoom,
        );
        let r = (hole.diameter_mm * 0.5 * zoom).max(2.0);
        painter.circle_filled(c, r, BG_CANVAS);
        painter.circle_stroke(c, r, Stroke::new(1.0_f32, Color32::from_rgb(130, 144, 165)));
    }

    if app.viewport.show_dimensions {
        painter.text(
            Pos2::new(rect.center().x, rect.min.y - 10.0),
            Align2::CENTER_BOTTOM,
            format!("{:.1} mm", enc.width_mm),
            FontId::monospace(10.5),
            TEXT_MUTED,
        );
        painter.text(
            Pos2::new(rect.max.x + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("{:.1} mm", enc.height_mm),
            FontId::monospace(10.5),
            TEXT_MUTED,
        );
    }
}

fn draw_pcb_assemblies(painter: &Painter, canvas_rect: Rect, app: &SomaticApp) {
    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;
    let to_px = |mm: Vec2Mm| -> Pos2 {
        Pos2::new(
            canvas_rect.min.x + (mm.x - pan.x) * zoom,
            canvas_rect.min.y + (mm.y - pan.y) * zoom,
        )
    };

    for brd in app.project.system.rendered_boards() {
        if !brd.visible {
            continue;
        }
        let rect = Rect::from_min_max(to_px(brd.bounds_mm.min), to_px(brd.bounds_mm.max));
        let (fill, stroke_col) = if brd.enabled {
            (
                Color32::from_rgba_unmultiplied(16, 56, 44, 48),
                Color32::from_rgba_unmultiplied(52, 211, 153, 165),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(40, 44, 52, 36),
                Color32::from_rgba_unmultiplied(120, 130, 145, 110),
            )
        };
        painter.rect_filled(rect, CornerRadius::same(2), fill);

        if brd.outline_segments_world.is_empty() {
            painter.rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.2_f32, stroke_col),
                egui::StrokeKind::Inside,
            );
        } else {
            for seg in &brd.outline_segments_world {
                let a = to_px(seg.start);
                let b = to_px(seg.end);
                painter.line_segment([a, b], Stroke::new(1.2_f32, stroke_col));
            }
        }

        for hole in &brd.mounting_holes_world {
            let c = to_px(hole.position_mm);
            let r = (hole.diameter_mm * 0.5 * zoom).max(1.8);
            painter.circle_stroke(c, r, Stroke::new(0.9_f32, stroke_col));
        }

        let orient_tag = if brd.orientation.is_flipped() {
            format!(" · {}", brd.orientation.label())
        } else {
            String::new()
        };
        let rot_tag = if brd.rotation_deg.abs() > 0.1 {
            format!(" · {:.0}°", brd.rotation_deg)
        } else {
            String::new()
        };
        let disabled_tag = if brd.enabled { "" } else { " [DISABLED]" };
        painter.text(
            Pos2::new(rect.min.x + 5.0, rect.max.y - 4.0),
            Align2::LEFT_BOTTOM,
            format!(
                "{} — {}{}{}{}",
                brd.instance_name, brd.template_name, rot_tag, orient_tag, disabled_tag
            ),
            FontId::monospace(9.0),
            stroke_col,
        );
    }
}

fn draw_composite_links(painter: &Painter, canvas_rect: Rect, app: &SomaticApp) {
    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;
    let to_px = |mm: Vec2Mm| -> Pos2 {
        Pos2::new(
            canvas_rect.min.x + (mm.x - pan.x) * zoom,
            canvas_rect.min.y + (mm.y - pan.y) * zoom,
        )
    };

    for comp in &app.project.layout.composites {
        let Some(primary_pos) = app
            .project
            .layout
            .placement(&comp.primary_component)
            .map(|p| to_px(p.position_mm))
        else {
            continue;
        };
        for member in &comp.member_components {
            if member == &comp.primary_component {
                continue;
            }
            if let Some(mpos) = app
                .project
                .layout
                .placement(member)
                .map(|p| to_px(p.position_mm))
            {
                painter.line_segment(
                    [primary_pos, mpos],
                    Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(167, 139, 250, 135)),
                );
            }
        }
    }
}

fn draw_group_overlays(painter: &Painter, canvas_rect: Rect, app: &SomaticApp) {
    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;

    for group in &app.project.layout.groups {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut count = 0;

        for pl in &app.project.layout.placements {
            if pl.group_id.as_ref() != Some(&group.id) {
                continue;
            }
            if let Some(b) = app.project.layout.component_bounds_mm(
                &pl.component_id,
                &app.resolved.hardware,
                &app.registry,
            ) {
                min_x = min_x.min(b.min.x);
                min_y = min_y.min(b.min.y);
                max_x = max_x.max(b.max.x);
                max_y = max_y.max(b.max.y);
                count += 1;
            }
        }
        if count == 0 {
            continue;
        }
        let pad = 3.0;
        let tl = Pos2::new(
            canvas_rect.min.x + (min_x - pad - pan.x) * zoom,
            canvas_rect.min.y + (min_y - pad - pan.y) * zoom,
        );
        let br = Pos2::new(
            canvas_rect.min.x + (max_x + pad - pan.x) * zoom,
            canvas_rect.min.y + (max_y + pad - pan.y) * zoom,
        );
        let col = rgb_to_color32(group.color);
        let rect = Rect::from_min_max(tl, br);
        painter.rect_filled(
            rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 12),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 110),
            ),
            egui::StrokeKind::Outside,
        );
        painter.text(
            Pos2::new(rect.min.x + 4.0, rect.min.y - 2.0),
            Align2::LEFT_BOTTOM,
            &group.name,
            FontId::monospace(9.5),
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 190),
        );
    }
}

fn draw_placement(
    painter: &Painter,
    canvas_rect: Rect,
    app: &SomaticApp,
    pl: &SurfacePlacement,
    def: &ComponentDefinition,
    is_pcb_ic: bool,
    sim_key_hint: Option<&str>,
) {
    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;
    let selected = app.selected_components.contains(&pl.component_id);
    let sim_val = app
        .engine
        .control_values
        .get(&pl.component_id)
        .copied()
        .unwrap_or(
            if def.capabilities.iter().any(|c| {
                matches!(
                    c.kind,
                    CapabilityKind::AnalogInput { .. } | CapabilityKind::RotaryEncoder { .. }
                )
            }) {
                0.5
            } else {
                0.0
            },
        );
    let label = app
        .project
        .layout
        .resolve_label(&pl.component_id, &app.resolved.hardware);

    let world_to_px = |local_mm: Vec2Mm| -> Pos2 {
        let w = pl.position_mm + local_mm.rotate_deg(pl.rotation_deg);
        Pos2::new(
            canvas_rect.min.x + (w.x - pan.x) * zoom,
            canvas_rect.min.y + (w.y - pan.y) * zoom,
        )
    };

    let center = world_to_px(Vec2Mm::ZERO);
    let is_rot_90 = ((pl.rotation_deg / 90.0).round() as i32).rem_euclid(2) == 1;
    let (draw_w_mm, draw_h_mm) = if is_rot_90 {
        (def.footprint.height_mm, def.footprint.width_mm)
    } else {
        (def.footprint.width_mm, def.footprint.height_mm)
    };
    let outer_rect = Rect::from_center_size(center, Vec2::new(draw_w_mm * zoom, draw_h_mm * zoom));

    let base_fill = if is_pcb_ic {
        Color32::from_rgba_unmultiplied(20, 62, 48, 90)
    } else if def.is_virtual() {
        Color32::from_rgba_unmultiplied(30, 48, 76, 175)
    } else {
        Color32::from_rgb(33, 38, 48)
    };
    let base_stroke = if selected {
        Stroke::new(2.0_f32, ACCENT_AMBER)
    } else if is_pcb_ic {
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(52, 211, 153, 140))
    } else if def.is_virtual() {
        Stroke::new(1.2_f32, ACCENT_CYAN)
    } else {
        Stroke::new(1.0_f32, Color32::from_rgb(86, 98, 118))
    };

    match def.footprint.outline {
        OutlineShape::Rect { corner_radius_mm } => {
            let r = (corner_radius_mm * zoom).clamp(0.0, 14.0) as u8;
            painter.rect_filled(outer_rect, CornerRadius::same(r), base_fill);
            painter.rect_stroke(
                outer_rect,
                CornerRadius::same(r),
                base_stroke,
                egui::StrokeKind::Inside,
            );
        }
        OutlineShape::Circle { diameter_mm } => {
            let r = diameter_mm * 0.5 * zoom;
            painter.circle_filled(center, r, base_fill);
            painter.circle_stroke(center, r, base_stroke);
        }
    }

    for prim in &def.footprint.primitives {
        match prim {
            FootprintPrimitive::Rect {
                center_mm,
                width_mm,
                height_mm,
                corner_radius_mm,
                fill,
                stroke,
            } => {
                let c = world_to_px(*center_mm);
                let (pw, ph) = if is_rot_90 {
                    (*height_mm * zoom, *width_mm * zoom)
                } else {
                    (*width_mm * zoom, *height_mm * zoom)
                };
                let r = Rect::from_center_size(c, Vec2::new(pw, ph));
                let cr = (*corner_radius_mm * zoom).clamp(0.0, 12.0) as u8;
                if let Some(f) = fill {
                    let boost = if !is_pcb_ic && sim_val > 0.6 && def.has_midi_capabilities() {
                        22
                    } else {
                        0
                    };
                    painter.rect_filled(
                        r,
                        CornerRadius::same(cr),
                        Color32::from_rgb(
                            f[0].saturating_add(boost),
                            f[1].saturating_add(boost),
                            f[2].saturating_add(boost),
                        ),
                    );
                }
                if let Some(s) = stroke {
                    painter.rect_stroke(
                        r,
                        CornerRadius::same(cr),
                        Stroke::new(1.0_f32, rgb_to_color32(*s)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            FootprintPrimitive::Circle {
                center_mm,
                radius_mm,
                fill,
                stroke,
            } => {
                let c = world_to_px(*center_mm);
                let r = *radius_mm * zoom;
                if let Some(f) = fill {
                    painter.circle_filled(c, r, rgb_to_color32(*f));
                }
                if let Some(s) = stroke {
                    painter.circle_stroke(c, r, Stroke::new(1.0_f32, rgb_to_color32(*s)));
                }
            }
            FootprintPrimitive::Line {
                from_mm,
                to_mm,
                stroke,
            } => {
                painter.line_segment(
                    [world_to_px(*from_mm), world_to_px(*to_mm)],
                    Stroke::new(1.0_f32, rgb_to_color32(*stroke)),
                );
            }
            FootprintPrimitive::FaderSlot {
                center_mm,
                length_mm,
                cap_width_mm,
                cap_height_mm,
            } => {
                let top = world_to_px(*center_mm + Vec2Mm::new(0.0, -length_mm * 0.5));
                let bot = world_to_px(*center_mm + Vec2Mm::new(0.0, length_mm * 0.5));
                painter.line_segment(
                    [top, bot],
                    Stroke::new(2.5_f32, Color32::from_rgb(12, 15, 20)),
                );
                let cap_y = length_mm * 0.5 - sim_val * length_mm;
                let cap_c = world_to_px(*center_mm + Vec2Mm::new(0.0, cap_y));
                let (cw, ch) = if is_rot_90 {
                    (*cap_height_mm * zoom, *cap_width_mm * zoom)
                } else {
                    (*cap_width_mm * zoom, *cap_height_mm * zoom)
                };
                let cap_rect = Rect::from_center_size(cap_c, Vec2::new(cw, ch));
                painter.rect_filled(
                    cap_rect,
                    CornerRadius::same(2),
                    Color32::from_rgb(66, 76, 92),
                );
                painter.rect_stroke(
                    cap_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.0_f32, Color32::from_rgb(160, 174, 194)),
                    egui::StrokeKind::Inside,
                );
                painter.line_segment(
                    [
                        Pos2::new(cap_rect.min.x + 2.0, cap_rect.center().y),
                        Pos2::new(cap_rect.max.x - 2.0, cap_rect.center().y),
                    ],
                    Stroke::new(1.4_f32, ACCENT_CYAN),
                );
            }
            FootprintPrimitive::RotaryKnob {
                center_mm,
                radius_mm,
                has_pointer,
            } => {
                let c = world_to_px(*center_mm);
                let r = *radius_mm * zoom;
                painter.circle_filled(c, r, Color32::from_rgb(48, 55, 68));
                painter.circle_stroke(c, r, Stroke::new(1.2_f32, Color32::from_rgb(138, 152, 172)));
                // Subtle value indicator arc around potentiometer / encoder perimeter
                let start_deg = -135.0 - 90.0 + pl.rotation_deg;
                let sweep_deg = sim_val.clamp(0.0, 1.0) * 270.0;
                let segs = ((sweep_deg / 18.0).ceil() as usize).max(1);
                let arc_col = if *has_pointer {
                    ACCENT_AMBER
                } else {
                    ACCENT_CYAN
                };
                if sim_val > 0.01 {
                    let mut pts = Vec::with_capacity(segs + 1);
                    for s in 0..=segs {
                        let a = (start_deg + sweep_deg * (s as f32 / segs as f32)).to_radians();
                        pts.push(Pos2::new(
                            c.x + a.cos() * (r + 1.4),
                            c.y + a.sin() * (r + 1.4),
                        ));
                    }
                    painter.add(egui::Shape::line(pts, Stroke::new(1.6_f32, arc_col)));
                }
                painter.circle_filled(c, r * 0.72, Color32::from_rgb(36, 42, 52));
                if *has_pointer {
                    let angle = (-135.0 + sim_val * 270.0 - 90.0 + pl.rotation_deg).to_radians();
                    let tip = Pos2::new(c.x + angle.cos() * r * 0.85, c.y + angle.sin() * r * 0.85);
                    painter.line_segment([c, tip], Stroke::new(2.0_f32, ACCENT_AMBER));
                } else {
                    let angle = (sim_val * 360.0 - 90.0 + pl.rotation_deg).to_radians();
                    let dot = Pos2::new(c.x + angle.cos() * r * 0.55, c.y + angle.sin() * r * 0.55);
                    painter.circle_filled(dot, (r * 0.16).max(1.5), ACCENT_CYAN);
                }
            }
            FootprintPrimitive::DisplayScreen {
                center_mm,
                width_mm,
                height_mm,
            } => {
                let c = world_to_px(*center_mm);
                let r = Rect::from_center_size(c, Vec2::new(*width_mm * zoom, *height_mm * zoom));
                painter.rect_filled(r, CornerRadius::same(2), Color32::from_rgb(8, 14, 22));
                painter.rect_stroke(
                    r,
                    CornerRadius::same(2),
                    Stroke::new(1.0_f32, ACCENT_CYAN),
                    egui::StrokeKind::Inside,
                );
                if zoom > 1.8 {
                    let layer_name = app
                        .project
                        .behaviour
                        .layers
                        .iter()
                        .find(|l| l.id == app.engine.active_layer)
                        .map(|l| l.name.as_str())
                        .unwrap_or("MAIN");
                    painter.text(
                        Pos2::new(r.min.x + 3.0, r.min.y + 3.0),
                        Align2::LEFT_TOP,
                        format!(
                            "{} | {:.0}BPM",
                            layer_name, app.project.runtime.device_prefs.bpm
                        ),
                        FontId::monospace((2.8 * zoom).clamp(7.0, 10.5)),
                        ACCENT_CYAN,
                    );
                    painter.text(
                        Pos2::new(r.min.x + 3.0, r.max.y - 3.0),
                        Align2::LEFT_BOTTOM,
                        &app.last_midi_summary,
                        FontId::monospace((2.2 * zoom).clamp(6.5, 9.0)),
                        Color32::from_rgb(176, 232, 255),
                    );
                }
            }
            FootprintPrimitive::IcPackage {
                center_mm,
                width_mm,
                height_mm,
                ..
            } => {
                let c = world_to_px(*center_mm);
                let (pw, ph) = if is_rot_90 {
                    (*height_mm * zoom, *width_mm * zoom)
                } else {
                    (*width_mm * zoom, *height_mm * zoom)
                };
                let r = Rect::from_center_size(c, Vec2::new(pw, ph));
                painter.rect_filled(
                    r,
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(24, 52, 44, 110),
                );
                painter.rect_stroke(
                    r,
                    CornerRadius::same(2),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(52, 211, 153, 155)),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    // Active MIDI / Pressure actuation highlight for digital switches and FSR pads
    if !is_pcb_ic
        && sim_val > 0.05
        && def.capabilities.iter().any(|c| {
            matches!(
                c.kind,
                CapabilityKind::DigitalInput { .. } | CapabilityKind::PressureSensor { .. }
            )
        })
        && !def
            .capabilities
            .iter()
            .any(|c| matches!(c.kind, CapabilityKind::RotaryEncoder { .. }))
    {
        let alpha = (sim_val.clamp(0.0, 1.0) * 95.0) as u8;
        painter.rect_filled(
            outer_rect.shrink(1.5),
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(56, 189, 248, alpha),
        );
    }

    // Compact MIDI binding badge (e.g. "N36", "CC16", "LYR") on controls when zoomed in
    if !is_pcb_ic
        && app.viewport.show_midi_badges
        && zoom >= 2.0
        && let Some(primary_slot) = def.primary_midi_slot_id()
        && let Some(binding) = app.project.behaviour.resolve_binding(
            &pl.component_id,
            primary_slot,
            &app.engine.active_layer,
            app.engine.active_modifier(),
        )
    {
        let badge = match &binding.action {
            MidiAction::Note { note, .. } => Some((format!("N{note}"), ACCENT_CYAN)),
            MidiAction::ControlChange { cc, .. } => Some((format!("C{cc}"), ACCENT_EMERALD)),
            MidiAction::ProgramChange { program, .. } => {
                Some((format!("P{program}"), ACCENT_VIOLET))
            }
            MidiAction::PitchBend { .. } => Some(("PB".to_owned(), ACCENT_AMBER)),
            MidiAction::LayerSwitch { .. } => Some(("LYR".to_owned(), ACCENT_AMBER)),
            MidiAction::ModifierAction { .. } => Some(("MOD".to_owned(), ACCENT_AMBER)),
            _ => None,
        };
        if let Some((txt, col)) = badge {
            painter.text(
                outer_rect.right_top() + Vec2::new(-2.0, 2.0),
                Align2::RIGHT_TOP,
                txt,
                FontId::monospace((2.1 * zoom).clamp(7.0, 9.5)),
                col,
            );
        }
    }

    // Playable keyboard shortcut keycap hint in Simulate mode (e.g. "[Z]", "[X]")
    if let Some(key_lbl) = sim_key_hint
        && zoom >= 1.6
    {
        let cap_rect = Rect::from_min_size(
            outer_rect.left_top() + Vec2::new(2.0, 2.0),
            Vec2::new(14.0, 12.0),
        );
        painter.rect_filled(
            cap_rect,
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(12, 18, 28, 210),
        );
        painter.rect_stroke(
            cap_rect,
            CornerRadius::same(2),
            Stroke::new(0.8_f32, ACCENT_EMERALD),
            egui::StrokeKind::Inside,
        );
        painter.text(
            cap_rect.center(),
            Align2::CENTER_CENTER,
            key_lbl,
            FontId::monospace(8.5),
            ACCENT_EMERALD,
        );
    }

    if app.viewport.show_labels
        && zoom > 1.4
        && (!def.has_led_emitters() || def.has_midi_capabilities())
    {
        let label_col = if selected {
            ACCENT_AMBER
        } else if is_pcb_ic {
            Color32::from_rgba_unmultiplied(110, 231, 183, 185)
        } else {
            TEXT_PRIMARY
        };
        let (label_pos, align) = if is_pcb_ic {
            (center, Align2::CENTER_CENTER)
        } else {
            (
                Pos2::new(outer_rect.center().x, outer_rect.max.y + 2.0),
                Align2::CENTER_TOP,
            )
        };
        painter.text(
            label_pos,
            align,
            &label,
            FontId::monospace((2.6 * zoom).clamp(8.5, 11.0)),
            label_col,
        );
    }

    if selected {
        let hs = 3.5;
        for pt in [
            outer_rect.left_top(),
            outer_rect.right_top(),
            outer_rect.left_bottom(),
            outer_rect.right_bottom(),
        ] {
            painter.rect_filled(
                Rect::from_center_size(pt, Vec2::splat(hs * 2.0)),
                0.0,
                ACCENT_AMBER,
            );
        }
        if pl.locked {
            painter.text(
                outer_rect.right_top() + Vec2::new(-3.0, 2.0),
                Align2::RIGHT_TOP,
                "LOCK",
                FontId::monospace(8.5),
                ACCENT_VIOLET,
            );
        }
    }
}

fn draw_rulers(painter: &Painter, available: Rect, canvas_rect: Rect, app: &SomaticApp) {
    let ruler_bg = Color32::from_rgb(19, 23, 30);
    let top_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x, available.min.y),
        Pos2::new(canvas_rect.max.x, canvas_rect.min.y),
    );
    let left_rect = Rect::from_min_max(
        Pos2::new(available.min.x, canvas_rect.min.y),
        Pos2::new(canvas_rect.min.x, canvas_rect.max.y),
    );
    let corner_rect = Rect::from_min_max(available.min, canvas_rect.min);

    painter.rect_filled(top_rect, 0.0, ruler_bg);
    painter.rect_filled(left_rect, 0.0, ruler_bg);
    painter.rect_filled(corner_rect, 0.0, Color32::from_rgb(24, 29, 38));
    painter.text(
        corner_rect.center(),
        Align2::CENTER_CENTER,
        "mm",
        FontId::monospace(9.0),
        TEXT_MUTED,
    );

    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;
    let tick_mm = if zoom > 7.0 {
        5.0
    } else if zoom > 2.2 {
        10.0
    } else if zoom > 1.0 {
        25.0
    } else {
        50.0
    };

    let start_x = (pan.x / tick_mm).floor() * tick_mm;
    let end_x = pan.x + canvas_rect.width() / zoom;
    let mut x = start_x;
    let mut count = 0;
    while x <= end_x && count < 200 {
        let sx = canvas_rect.min.x + (x - pan.x) * zoom;
        if sx >= top_rect.min.x && sx <= top_rect.max.x {
            painter.line_segment(
                [
                    Pos2::new(sx, top_rect.max.y - 6.0),
                    Pos2::new(sx, top_rect.max.y),
                ],
                Stroke::new(1.0_f32, BORDER_HAIRLINE),
            );
            painter.text(
                Pos2::new(sx + 2.0, top_rect.min.y + 3.0),
                Align2::LEFT_TOP,
                format!("{x:.0}"),
                FontId::monospace(9.0),
                TEXT_MUTED,
            );
        }
        x += tick_mm;
        count += 1;
    }

    let start_y = (pan.y / tick_mm).floor() * tick_mm;
    let end_y = pan.y + canvas_rect.height() / zoom;
    let mut y = start_y;
    count = 0;
    while y <= end_y && count < 200 {
        let sy = canvas_rect.min.y + (y - pan.y) * zoom;
        if sy >= left_rect.min.y && sy <= left_rect.max.y {
            painter.line_segment(
                [
                    Pos2::new(left_rect.max.x - 6.0, sy),
                    Pos2::new(left_rect.max.x, sy),
                ],
                Stroke::new(1.0_f32, BORDER_HAIRLINE),
            );
            painter.text(
                Pos2::new(left_rect.min.x + 2.0, sy + 1.0),
                Align2::LEFT_TOP,
                format!("{y:.0}"),
                FontId::monospace(8.5),
                TEXT_MUTED,
            );
        }
        y += tick_mm;
        count += 1;
    }

    if let Some(c) = app.viewport.cursor_mm {
        let cx = canvas_rect.min.x + (c.x - pan.x) * zoom;
        let cy = canvas_rect.min.y + (c.y - pan.y) * zoom;
        painter.line_segment(
            [Pos2::new(cx, top_rect.min.y), Pos2::new(cx, top_rect.max.y)],
            Stroke::new(1.2_f32, ACCENT_EMERALD),
        );
        painter.line_segment(
            [
                Pos2::new(left_rect.min.x, cy),
                Pos2::new(left_rect.max.x, cy),
            ],
            Stroke::new(1.2_f32, ACCENT_EMERALD),
        );
    }

    painter.line_segment(
        [
            Pos2::new(available.min.x, canvas_rect.min.y),
            Pos2::new(available.max.x, canvas_rect.min.y),
        ],
        Stroke::new(1.0_f32, BORDER_HAIRLINE),
    );
    painter.line_segment(
        [
            Pos2::new(canvas_rect.min.x, available.min.y),
            Pos2::new(canvas_rect.min.x, available.max.y),
        ],
        Stroke::new(1.0_f32, BORDER_HAIRLINE),
    );
}
