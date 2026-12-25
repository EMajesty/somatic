use crate::state::{CanvasDragState, SnapGuide, SomaticApp, WorkspaceMode};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_VIOLET, BG_CANVAS, BORDER_HAIRLINE,
    TEXT_MUTED, TEXT_PRIMARY, rgb_to_color32,
};
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use somatic_core::{
    AlignMode, CapabilityKind, CcMode, ComponentDefinition, ComponentId, ComponentInstance,
    DistributeAxis, FootprintPrimitive, MidiAction, MountingPlane, OutlineShape, RectMm,
    SpatialLedEngine, TriggerMode, Vec2Mm,
};
use somatic_midi::MidiMessage;
use std::collections::BTreeMap;

const RULER_THICKNESS: f32 = 22.0;

pub fn show_canvas_panel(app: &mut SomaticApp, ui: &mut Ui) {
    // Top compact engineering toolbar for the canvas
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

    // Track pointer in world mm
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

    // Handle zoom via scroll wheel centered on cursor
    if response.hovered() {
        let scroll_delta = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_delta.abs() > 0.1 {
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

    // Handle library drag-and-drop placement onto canvas
    if let Some(def_id) = app.dragging_library_def.clone() {
        if let Some(pos) = pointer_pos
            && canvas_rect.contains(pos)
            && ui.input(|i| i.pointer.any_released())
        {
            let world = to_world(pos, app.viewport.pan_mm, app.viewport.zoom_px_per_mm);
            app.place_component_at(def_id, world);
            app.dragging_library_def = None;
        } else if ui.input(|i| i.pointer.any_released()) {
            app.dragging_library_def = None;
        }
    }

    // Handle mouse interaction on canvas
    handle_canvas_interaction(app, ui, &response, canvas_rect);

    // Draw clipped canvas contents
    let canvas_painter = ui.painter_at(canvas_rect);
    draw_grid(&canvas_painter, canvas_rect, app);
    draw_enclosure(&canvas_painter, canvas_rect, app);

    if app.viewport.show_groups {
        draw_group_overlays(&canvas_painter, canvas_rect, app);
    }

    // Evaluate real-time spatial LEDs
    let evaluated_leds = if app.viewport.show_led_preview {
        SpatialLedEngine::evaluate(&app.project, &app.registry, &app.led_runtime)
    } else {
        Vec::new()
    };

    // Draw internal PCB layer first (dimmed), then Front Panel components
    let components_snapshot = app.project.layout.components.clone();
    if app.viewport.show_pcb_layer {
        for comp in &components_snapshot {
            if let Some(def) = app.registry.get(&comp.definition_id)
                && def.mounting == MountingPlane::InternalPcb
            {
                draw_component(&canvas_painter, canvas_rect, app, comp, def, true);
            }
        }
    }

    for comp in &components_snapshot {
        let Some(def) = app.registry.get(&comp.definition_id) else {
            continue;
        };
        if def.mounting == MountingPlane::FrontPanel {
            draw_component(&canvas_painter, canvas_rect, app, comp, def, false);
        }
    }

    // Draw Spatial LED real-time glow overlay at physical mm coordinates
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
            let r_px = (led.radius_mm * app.viewport.zoom_px_per_mm).max(2.5);
            let [r, g, b] = led.color;
            // Outer bloom halo
            canvas_painter.circle_filled(
                center,
                r_px * 1.9,
                Color32::from_rgba_unmultiplied(r, g, b, (led.intensity * 45.0) as u8),
            );
            // Mid glow
            canvas_painter.circle_filled(
                center,
                r_px * 1.15,
                Color32::from_rgba_unmultiplied(r, g, b, (led.intensity * 135.0) as u8),
            );
            // Hot core
            canvas_painter.circle_filled(
                center,
                r_px * 0.55,
                Color32::from_rgba_unmultiplied(
                    r.saturating_add(45),
                    g.saturating_add(45),
                    b.saturating_add(45),
                    (led.intensity * 235.0) as u8,
                ),
            );
        }
    }

    // Draw smart alignment guides during drag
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

    // Draw marquee selection box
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

    // Draw ghost preview while dragging from Component Library
    if let Some(ref def_id) = app.dragging_library_def
        && let Some(def) = app.registry.get(def_id)
        && let Some(cursor_mm) = app.viewport.cursor_mm
    {
        let snapped = if app.project.layout.snap_to_grid {
            cursor_mm.snap_to_grid(app.project.layout.grid_pitch_mm)
        } else {
            cursor_mm
        };
        let center = to_screen(snapped, app.viewport.pan_mm, app.viewport.zoom_px_per_mm);
        let w = def.footprint.width_mm * app.viewport.zoom_px_per_mm;
        let h = def.footprint.height_mm * app.viewport.zoom_px_per_mm;
        let r = Rect::from_center_size(center, Vec2::new(w, h));
        canvas_painter.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(56, 189, 248, 45));
        canvas_painter.rect_stroke(
            r,
            3.0,
            Stroke::new(1.5_f32, ACCENT_CYAN),
            egui::StrokeKind::Inside,
        );
        canvas_painter.text(
            center,
            Align2::CENTER_CENTER,
            format!(
                "+ {} ({:.1}, {:.1} mm)",
                def.short_name, snapped.x, snapped.y
            ),
            FontId::monospace(10.5),
            Color32::WHITE,
        );
    }

    // Draw top & left millimetre rulers over the margins
    draw_rulers(&painter, available, canvas_rect, app);
}

fn show_canvas_toolbar(app: &mut SomaticApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        // Mode switcher: Design vs Simulate
        let is_design = app.workspace_mode == WorkspaceMode::Design;
        if ui
            .selectable_label(is_design, "Design")
            .on_hover_text("Edit physical placement, alignment & groups (Key: 1)")
            .clicked()
        {
            app.workspace_mode = WorkspaceMode::Design;
        }
        if ui
            .selectable_label(!is_design, "Simulate")
            .on_hover_text(
                "Click pads/buttons & drag faders/pots/encoders to test MIDI + LEDs (Key: 2)",
            )
            .clicked()
        {
            app.workspace_mode = WorkspaceMode::Simulate;
        }

        ui.separator();

        // View & snap toggles
        if ui
            .small_button("Fit")
            .on_hover_text("Zoom to fit enclosure (F)")
            .clicked()
        {
            app.viewport.fit_requested = true;
        }
        ui.toggle_value(&mut app.project.layout.snap_to_grid, "Snap");
        egui::ComboBox::from_id_salt("grid_pitch_cb")
            .width(58.0)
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
        ui.toggle_value(&mut app.viewport.show_led_preview, "LEDs");
        ui.toggle_value(&mut app.viewport.show_pcb_layer, "PCB");
        ui.toggle_value(&mut app.viewport.show_labels, "Labels");

        ui.separator();

        // Selection actions (Align, Distribute, Group, Rotate, Duplicate)
        let n_sel = app.selected_components.len();
        if ui
            .add_enabled(n_sel >= 1, egui::Button::new("Rot 90°").small())
            .on_hover_text("Rotate selection 90° (R)")
            .clicked()
        {
            app.rotate_selection(90.0);
        }
        if ui
            .add_enabled(n_sel >= 1, egui::Button::new("Dup").small())
            .on_hover_text("Duplicate selection (Ctrl+D)")
            .clicked()
        {
            app.duplicate_selection();
        }
        if ui
            .add_enabled(n_sel >= 2, egui::Button::new("Group").small())
            .on_hover_text("Group selected components (Ctrl+G)")
            .clicked()
        {
            let ids = app.selected_components.clone();
            let grp_num = app.project.layout.groups.len() + 1;
            app.apply_mutation("Group components", |p| {
                p.layout.group_components(&ids, format!("Group {grp_num}"));
            });
        }
        if ui
            .add_enabled(n_sel >= 1, egui::Button::new("Ungroup").small())
            .clicked()
        {
            let ids = app.selected_components.clone();
            app.apply_mutation("Ungroup components", |p| {
                p.layout.ungroup_components(&ids);
            });
        }

        if n_sel >= 2 {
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
                    app.apply_mutation(format!("Align {mode:?}"), |p| {
                        p.layout.align_components(&ids, mode, &reg);
                    });
                }
            }
            if n_sel >= 3 {
                if ui.small_button("Dist H").clicked() {
                    app.apply_mutation("Distribute horizontal", |p| {
                        p.layout
                            .distribute_components(&ids, DistributeAxis::Horizontal, &reg);
                    });
                }
                if ui.small_button("Dist V").clicked() {
                    app.apply_mutation("Distribute vertical", |p| {
                        p.layout
                            .distribute_components(&ids, DistributeAxis::Vertical, &reg);
                    });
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

    // Middle or Right mouse drag pans in both Design & Simulate modes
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

    // SIMULATE MODE: click & drag interactive controls to emit live MIDI & reactive LEDs!
    if app.workspace_mode == WorkspaceMode::Simulate {
        handle_simulate_interaction(app, response, to_world);
        return;
    }

    // DESIGN MODE: Click to select
    if response.clicked_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
        && canvas_rect.contains(pos)
    {
        let world = to_world(pos);
        if let Some(hit_id) = hit_test_component(app, world) {
            if shift_held {
                if let Some(idx) = app.selected_components.iter().position(|id| id == &hit_id) {
                    app.selected_components.remove(idx);
                } else {
                    app.selected_components.push(hit_id);
                }
            } else {
                // If clicking a grouped component (without Alt), select its whole group!
                let alt_held = ui.input(|i| i.modifiers.alt);
                if !alt_held
                    && let Some(gid) = app
                        .project
                        .layout
                        .component(&hit_id)
                        .and_then(|c| c.group_id.clone())
                {
                    app.selected_components = app
                        .project
                        .layout
                        .components
                        .iter()
                        .filter(|c| c.group_id.as_ref() == Some(&gid))
                        .map(|c| c.id.clone())
                        .collect();
                } else {
                    app.selected_components = vec![hit_id];
                }
            }
        } else if !shift_held {
            app.selected_components.clear();
        }
    }

    // Primary drag start: move components or start marquee box
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
        && canvas_rect.contains(pos)
    {
        let world = to_world(pos);
        if let Some(hit_id) = hit_test_component(app, world) {
            if !app.selected_components.contains(&hit_id) {
                if let Some(gid) = app
                    .project
                    .layout
                    .component(&hit_id)
                    .and_then(|c| c.group_id.clone())
                {
                    app.selected_components = app
                        .project
                        .layout
                        .components
                        .iter()
                        .filter(|c| c.group_id.as_ref() == Some(&gid))
                        .map(|c| c.id.clone())
                        .collect();
                } else {
                    app.selected_components = vec![hit_id];
                }
            }

            let mut initial_positions = BTreeMap::new();
            for id in &app.selected_components {
                if let Some(c) = app.project.layout.component(id)
                    && !c.locked
                {
                    initial_positions.insert(id.clone(), c.position_mm);
                }
            }
            if !initial_positions.is_empty() {
                app.history.begin_transaction(
                    format!("Move {} component(s)", initial_positions.len()),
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

    // Active drag update
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let world = to_world(pos);
        match app.viewport.drag.clone() {
            CanvasDragState::MovingComponents {
                start_pointer_mm,
                initial_positions,
            } => {
                let mut delta = world - start_pointer_mm;
                app.viewport.active_guides.clear();

                // Smart alignment snap to unselected component centers
                if app.project.layout.snap_to_guides
                    && let Some((lead_id, lead_start)) = initial_positions.iter().next()
                {
                    let mut candidate = *lead_start + delta;
                    if app.project.layout.snap_to_grid {
                        candidate = candidate.snap_to_grid(app.project.layout.grid_pitch_mm);
                    }
                    let threshold = 2.0f32;
                    let mut snap_x: Option<f32> = None;
                    let mut snap_y: Option<f32> = None;
                    for other in &app.project.layout.components {
                        if initial_positions.contains_key(&other.id) {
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
                    let _ = lead_id;
                    delta = candidate - *lead_start;
                } else if app.project.layout.snap_to_grid {
                    let pitch = app.project.layout.grid_pitch_mm;
                    delta = delta.snap_to_grid(pitch);
                }

                for (id, init_pos) in &initial_positions {
                    if let Some(c) = app.project.layout.component_mut(id) {
                        c.position_mm = *init_pos + delta;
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

    // Drag finish
    if response.drag_stopped() {
        match app.viewport.drag.clone() {
            CanvasDragState::MovingComponents { .. } => {
                app.history.commit_transaction(&app.project);
                app.dirty = true;
                app.ir_preview_cache = None;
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
                    .components
                    .iter()
                    .filter(|c| {
                        app.project
                            .layout
                            .component_bounds_mm(&c.id, &app.registry)
                            .is_some_and(|b| b.intersects(&sel_rect))
                    })
                    .map(|c| c.id.clone())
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

fn handle_simulate_interaction(
    app: &mut SomaticApp,
    response: &egui::Response,
    to_world: impl Fn(Pos2) -> Vec2Mm,
) {
    if response.clicked_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let world = to_world(pos);
        if let Some(hit_id) = hit_test_component(app, world) {
            app.selected_components = vec![hit_id.clone()];
            trigger_simulated_press(app, &hit_id, 0.92);
        } else {
            // Clicking empty canvas in Simulate mode fires a test spatial ripple!
            app.led_runtime.push_trigger(world, 1.0, None, None);
        }
    }

    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let world = to_world(pos);
        if let Some(hit_id) = hit_test_component(app, world) {
            app.selected_components = vec![hit_id.clone()];
            let start_value = app
                .led_runtime
                .control_values
                .get(&hit_id)
                .copied()
                .unwrap_or(0.5);
            app.viewport.drag = CanvasDragState::SimulatingControl {
                component_id: hit_id,
                start_screen_y: pos.y,
                start_value,
            };
        }
    }

    if response.dragged_by(egui::PointerButton::Primary)
        && let CanvasDragState::SimulatingControl {
            component_id,
            start_screen_y,
            start_value,
        } = app.viewport.drag.clone()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let new_val = (start_value + (start_screen_y - pos.y) / 110.0).clamp(0.0, 1.0);
        let prev_val = app
            .led_runtime
            .control_values
            .insert(component_id.clone(), new_val)
            .unwrap_or(start_value);

        if (new_val - prev_val).abs() > 0.008 {
            emit_continuous_control_midi(app, &component_id, new_val, new_val - prev_val);
        }
    }

    if response.drag_stopped() {
        app.viewport.drag = CanvasDragState::None;
    }
}

fn trigger_simulated_press(app: &mut SomaticApp, component_id: &ComponentId, intensity: f32) {
    let Some(comp) = app.project.layout.component(component_id).cloned() else {
        return;
    };
    let Some(def) = app.registry.get(&comp.definition_id).cloned() else {
        return;
    };

    // Toggle / flash local control value
    let cur = app
        .led_runtime
        .control_values
        .get(component_id)
        .copied()
        .unwrap_or(0.0);
    let next_val = if cur > 0.5 { 0.0 } else { intensity };
    app.led_runtime
        .control_values
        .insert(component_id.clone(), next_val);

    // Find first digital/FSR/push capability slot
    let slot_id = def
        .capabilities
        .iter()
        .find(|c| {
            matches!(
                c.kind,
                CapabilityKind::PressureSensor { .. } | CapabilityKind::DigitalInput { .. }
            )
        })
        .map(|c| c.id.clone());

    if let Some(slot) = slot_id
        && let Some(binding) = app
            .project
            .behaviour
            .resolve_binding(
                component_id,
                &slot,
                &app.active_layer,
                app.active_modifier.as_ref(),
            )
            .cloned()
    {
        match binding.action {
            MidiAction::Note {
                channel,
                note,
                velocity,
                mode,
            } => {
                let vel = ((velocity as f32) * intensity).clamp(1.0, 127.0) as u8;
                let msg = if mode == TriggerMode::Toggle && next_val < 0.1 {
                    MidiMessage::NoteOff {
                        channel,
                        note,
                        velocity: 0,
                    }
                } else {
                    MidiMessage::NoteOn {
                        channel,
                        note,
                        velocity: vel,
                    }
                };
                app.emit_simulated_midi(msg, Some(component_id.clone()));
            }
            MidiAction::ControlChange {
                channel,
                cc,
                min,
                max,
                ..
            } => {
                let v = if next_val > 0.5 { max } else { min };
                app.emit_simulated_midi(
                    MidiMessage::ControlChange {
                        channel,
                        cc,
                        value: v,
                    },
                    Some(component_id.clone()),
                );
            }
            MidiAction::LayerSwitch { target_layer, .. } => {
                if app.active_layer == target_layer {
                    if let Some(first) = app.project.behaviour.layers.first() {
                        app.active_layer = first.id.clone();
                    }
                } else {
                    app.active_layer = target_layer;
                }
                app.led_runtime.active_layer = app.active_layer.clone();
                app.led_runtime.push_trigger(
                    comp.position_mm,
                    1.0,
                    Some(component_id.clone()),
                    None,
                );
            }
            MidiAction::ModifierAction { modifier_id, .. } => {
                if app.active_modifier.as_ref() == Some(&modifier_id) {
                    app.active_modifier = None;
                } else {
                    app.active_modifier = Some(modifier_id);
                }
                app.led_runtime.push_trigger(
                    comp.position_mm,
                    0.85,
                    Some(component_id.clone()),
                    None,
                );
            }
            _ => {
                app.led_runtime.push_trigger(
                    comp.position_mm,
                    intensity,
                    Some(component_id.clone()),
                    None,
                );
            }
        }
    } else {
        app.led_runtime.push_trigger(
            comp.position_mm,
            intensity,
            Some(component_id.clone()),
            None,
        );
    }
}

fn emit_continuous_control_midi(
    app: &mut SomaticApp,
    component_id: &ComponentId,
    norm: f32,
    delta: f32,
) {
    let Some(comp) = app.project.layout.component(component_id).cloned() else {
        return;
    };
    let Some(def) = app.registry.get(&comp.definition_id).cloned() else {
        return;
    };

    let slot_id = def
        .capabilities
        .iter()
        .find(|c| {
            matches!(
                c.kind,
                CapabilityKind::AnalogInput { .. }
                    | CapabilityKind::RotaryEncoder { .. }
                    | CapabilityKind::PressureSensor { .. }
            )
        })
        .map(|c| c.id.clone());

    if let Some(slot) = slot_id
        && let Some(binding) = app
            .project
            .behaviour
            .resolve_binding(
                component_id,
                &slot,
                &app.active_layer,
                app.active_modifier.as_ref(),
            )
            .cloned()
        && let MidiAction::ControlChange {
            channel,
            cc,
            min,
            max,
            mode,
        } = binding.action
    {
        let value = match mode {
            CcMode::Absolute | CcMode::MomentaryToggle => {
                (min as f32 + (max as f32 - min as f32) * norm).round() as u8
            }
            CcMode::RelativeTwosComp => {
                if delta >= 0.0 {
                    1
                } else {
                    127
                }
            }
            CcMode::RelativeBinaryOffset => {
                if delta >= 0.0 {
                    65
                } else {
                    63
                }
            }
        };
        app.emit_simulated_midi(MidiMessage::ControlChange { channel, cc, value }, None);
    }
}

fn hit_test_component(app: &SomaticApp, world_mm: Vec2Mm) -> Option<ComponentId> {
    // Check front-panel components first (top-most), then internal PCB components
    for mounting in [MountingPlane::FrontPanel, MountingPlane::InternalPcb] {
        if mounting == MountingPlane::InternalPcb && !app.viewport.show_pcb_layer {
            continue;
        }
        for comp in app.project.layout.components.iter().rev() {
            let Some(def) = app.registry.get(&comp.definition_id) else {
                continue;
            };
            if def.mounting != mounting {
                continue;
            }
            if let Some(rect) = app
                .project
                .layout
                .component_bounds_mm(&comp.id, &app.registry)
                && rect.contains_point(world_mm)
            {
                return Some(comp.id.clone());
            }
        }
    }
    None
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

    // Anodized chassis surface
    painter.rect_filled(
        rect,
        CornerRadius::same(radius as u8),
        Color32::from_rgb(24, 28, 36),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        Stroke::new(1.5_f32, Color32::from_rgb(90, 102, 122)),
        egui::StrokeKind::Outside,
    );

    // Mounting holes
    for hole in &enc.mounting_holes {
        let c = Pos2::new(
            canvas_rect.min.x + (hole.position_mm.x - pan.x) * zoom,
            canvas_rect.min.y + (hole.position_mm.y - pan.y) * zoom,
        );
        let r = (hole.diameter_mm * 0.5 * zoom).max(2.0);
        painter.circle_filled(c, r, BG_CANVAS);
        painter.circle_stroke(c, r, Stroke::new(1.0_f32, Color32::from_rgb(130, 144, 165)));
        painter.line_segment(
            [Pos2::new(c.x - r - 2.0, c.y), Pos2::new(c.x + r + 2.0, c.y)],
            Stroke::new(0.7_f32, Color32::from_rgb(80, 92, 110)),
        );
        painter.line_segment(
            [Pos2::new(c.x, c.y - r - 2.0), Pos2::new(c.x, c.y + r + 2.0)],
            Stroke::new(0.7_f32, Color32::from_rgb(80, 92, 110)),
        );
    }

    // Outer mm dimension callouts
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

fn draw_group_overlays(painter: &Painter, canvas_rect: Rect, app: &SomaticApp) {
    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;

    for group in &app.project.layout.groups {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut count = 0;

        for comp in &app.project.layout.components {
            if comp.group_id.as_ref() != Some(&group.id) {
                continue;
            }
            if let Some(b) = app
                .project
                .layout
                .component_bounds_mm(&comp.id, &app.registry)
            {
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

fn draw_component(
    painter: &Painter,
    canvas_rect: Rect,
    app: &SomaticApp,
    comp: &ComponentInstance,
    def: &ComponentDefinition,
    is_pcb_layer: bool,
) {
    let zoom = app.viewport.zoom_px_per_mm;
    let pan = app.viewport.pan_mm;
    let selected = app.selected_components.contains(&comp.id);
    let sim_val = app
        .led_runtime
        .control_values
        .get(&comp.id)
        .copied()
        .unwrap_or(0.5);

    let world_to_px = |local_mm: Vec2Mm| -> Pos2 {
        let w = comp.position_mm + local_mm.rotate_deg(comp.rotation_deg);
        Pos2::new(
            canvas_rect.min.x + (w.x - pan.x) * zoom,
            canvas_rect.min.y + (w.y - pan.y) * zoom,
        )
    };

    let center = world_to_px(Vec2Mm::ZERO);
    let is_rot_90 = ((comp.rotation_deg / 90.0).round() as i32).rem_euclid(2) == 1;
    let (draw_w_mm, draw_h_mm) = if is_rot_90 {
        (def.footprint.height_mm, def.footprint.width_mm)
    } else {
        (def.footprint.width_mm, def.footprint.height_mm)
    };
    let outer_rect = Rect::from_center_size(center, Vec2::new(draw_w_mm * zoom, draw_h_mm * zoom));

    let alpha_scale = if is_pcb_layer { 0.45 } else { 1.0 };
    let base_fill = if is_pcb_layer {
        Color32::from_rgba_unmultiplied(22, 68, 52, 95)
    } else {
        Color32::from_rgb(33, 38, 48)
    };
    let base_stroke = if selected {
        Stroke::new(2.0_f32, ACCENT_AMBER)
    } else if is_pcb_layer {
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(52, 211, 153, 140))
    } else if def.is_composite() {
        Stroke::new(1.1_f32, Color32::from_rgb(122, 134, 168))
    } else {
        Stroke::new(1.0_f32, Color32::from_rgb(86, 98, 118))
    };

    // 1. Footprint outline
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

    // 2. Declarative vector primitives (no hardcoded component ID checks!)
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
                    painter.rect_filled(
                        r,
                        CornerRadius::same(cr),
                        Color32::from_rgba_unmultiplied(
                            f[0],
                            f[1],
                            f[2],
                            (255.0 * alpha_scale) as u8,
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

                // Scale ticks
                for step in 0..=10 {
                    let y = -length_mm * 0.5 + (step as f32 / 10.0) * length_mm;
                    let a = world_to_px(*center_mm + Vec2Mm::new(-5.5, y));
                    let b = world_to_px(*center_mm + Vec2Mm::new(-3.2, y));
                    painter.line_segment(
                        [a, b],
                        Stroke::new(0.8_f32, Color32::from_rgb(90, 102, 120)),
                    );
                }

                // Live fader cap position from sim_val (0 = bottom, 1 = top)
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
                // Center indicator stripe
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
                painter.circle_filled(c, r * 0.72, Color32::from_rgb(36, 42, 52));
                if *has_pointer {
                    // -135° to +135° sweep
                    let angle = (-135.0 + sim_val * 270.0 - 90.0 + comp.rotation_deg).to_radians();
                    let tip = Pos2::new(c.x + angle.cos() * r * 0.85, c.y + angle.sin() * r * 0.85);
                    painter.line_segment([c, tip], Stroke::new(2.0_f32, ACCENT_AMBER));
                } else {
                    // Endless encoder dot
                    let angle = (sim_val * 360.0 - 90.0 + comp.rotation_deg).to_radians();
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
                        .find(|l| l.id == app.active_layer)
                        .map(|l| l.name.as_str())
                        .unwrap_or("MAIN");
                    painter.text(
                        Pos2::new(r.min.x + 3.0, r.min.y + 3.0),
                        Align2::LEFT_TOP,
                        format!(
                            "{} | {:.0}BPM",
                            layer_name, app.project.runtime.device_prefs.bpm
                        ),
                        FontId::monospace((3.0 * zoom).clamp(7.0, 11.0)),
                        ACCENT_CYAN,
                    );
                    painter.text(
                        Pos2::new(r.min.x + 3.0, r.max.y - 3.0),
                        Align2::LEFT_BOTTOM,
                        &app.last_midi_summary,
                        FontId::monospace((2.4 * zoom).clamp(6.5, 9.5)),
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
                    Color32::from_rgba_unmultiplied(24, 52, 44, 115),
                );
                painter.rect_stroke(
                    r,
                    CornerRadius::same(2),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(52, 211, 153, 160)),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    // Component name label
    if app.viewport.show_labels && zoom > 1.4 {
        let label_col = if selected {
            ACCENT_AMBER
        } else if is_pcb_layer {
            Color32::from_rgba_unmultiplied(110, 231, 183, 185)
        } else {
            TEXT_PRIMARY
        };
        let label_pos = if is_pcb_layer {
            center
        } else {
            Pos2::new(outer_rect.center().x, outer_rect.max.y + 2.0)
        };
        let align = if is_pcb_layer {
            Align2::CENTER_CENTER
        } else {
            Align2::CENTER_TOP
        };
        painter.text(
            label_pos,
            align,
            &comp.name,
            FontId::monospace((2.8 * zoom).clamp(8.5, 11.5)),
            label_col,
        );
    }

    // Selection corner handles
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
        if comp.locked {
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

    // Cursor tick projection onto rulers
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
