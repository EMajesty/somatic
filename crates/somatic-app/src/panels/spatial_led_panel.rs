use crate::state::SomaticApp;
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_VIOLET, BG_SURFACE, BORDER_HAIRLINE,
    TEXT_MUTED,
};
use egui::{Color32, CornerRadius, Frame, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use somatic_core::{
    BlendMode, ColorStop, EffectId, EffectTrigger, EvaluatedLedAddress, GradientShape,
    LedColorMode, SpatialEffectKind, SpatialLedEffect, SpatialLedEngine, Vec2Mm, Waveform,
    sample_palette,
};

pub fn show_spatial_led_panel(app: &mut SomaticApp, ui: &mut Ui) {
    // Real-time preview transport bar
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let play_lbl = if app.led_runtime.playing {
                    "Pause"
                } else {
                    "Play"
                };
                if ui.button(play_lbl).clicked() {
                    app.led_runtime.playing = !app.led_runtime.playing;
                }
                if ui.button("Reset").clicked() {
                    app.led_runtime.time_sec = 0.0;
                    app.led_runtime.triggers.clear();
                }
                if ui
                    .button("Pulse Center")
                    .on_hover_text("Fire a reactive ripple at enclosure center")
                    .clicked()
                {
                    let c = Vec2Mm::new(
                        app.project.layout.enclosure.width_mm * 0.5,
                        app.project.layout.enclosure.height_mm * 0.5,
                    );
                    app.led_runtime.push_trigger(c, 1.0, None, None);
                }
                ui.label(
                    RichText::new(format!("t={:.2}s", app.led_runtime.time_sec))
                        .monospace()
                        .size(10.5)
                        .color(ACCENT_CYAN),
                );
            });

            ui.horizontal(|ui| {
                ui.label("Brightness");
                let before = app.project.clone();
                let mut chg = ui
                    .add(
                        egui::Slider::new(
                            &mut app.project.runtime.device_prefs.global_brightness,
                            0.0..=1.0,
                        )
                        .fixed_decimals(2),
                    )
                    .changed();
                ui.label("BPM");
                chg |= ui
                    .add(
                        egui::DragValue::new(&mut app.project.runtime.device_prefs.bpm)
                            .range(40.0..=240.0)
                            .speed(1.0),
                    )
                    .changed();
                if chg {
                    app.record_edit("Update LED runtime prefs", before);
                }
            });
        });

    ui.add_space(6.0);

    // Effect Stack Header + Add Menu
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Spatial Effect Stack")
                .strong()
                .color(ACCENT_CYAN),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button("+ Add Effect", |ui| {
                let center = Vec2Mm::new(
                    app.project.layout.enclosure.width_mm * 0.5,
                    app.project.layout.enclosure.height_mm * 0.5,
                );
                if ui.button("Directional Wave").clicked() {
                    let fx = SpatialLedEffect::default_wave();
                    let id = fx.id.clone();
                    app.apply_mutation("Add directional wave", |p| p.runtime.effects.push(fx));
                    app.selected_effect = Some(id);
                    ui.close_menu();
                }
                if ui.button("Radial Ripple").clicked() {
                    let fx = SpatialLedEffect::default_ripple(center);
                    let id = fx.id.clone();
                    app.apply_mutation("Add radial ripple", |p| p.runtime.effects.push(fx));
                    app.selected_effect = Some(id);
                    ui.close_menu();
                }
                if ui.button("Spatial Gradient").clicked() {
                    let fx = SpatialLedEffect::default_gradient(center);
                    let id = fx.id.clone();
                    app.apply_mutation("Add spatial gradient", |p| p.runtime.effects.push(fx));
                    app.selected_effect = Some(id);
                    ui.close_menu();
                }
                if ui.button("Reactive Pulse").clicked() {
                    let fx = SpatialLedEffect {
                        id: EffectId::generate(),
                        name: "Reactive Pad Pulse".to_owned(),
                        enabled: true,
                        kind: SpatialEffectKind::ReactivePulse {
                            radius_mm: 55.0,
                            decay_per_sec: 2.2,
                        },
                        palette: vec![
                            ColorStop {
                                position: 0.0,
                                color: [255, 210, 80],
                            },
                            ColorStop {
                                position: 1.0,
                                color: [220, 40, 120],
                            },
                        ],
                        blend_mode: BlendMode::Add,
                        opacity: 0.9,
                        target_group: None,
                        trigger: EffectTrigger::OnComponentActuated { component_id: None },
                    };
                    let id = fx.id.clone();
                    app.apply_mutation("Add reactive pulse", |p| p.runtime.effects.push(fx));
                    app.selected_effect = Some(id);
                    ui.close_menu();
                }
            });
        });
    });

    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        // Effect layer list
        let count = app.project.runtime.effects.len();
        let mut move_up: Option<usize> = None;
        let mut move_down: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;

        for i in 0..count {
            let fx_id = app.project.runtime.effects[i].id.clone();
            let fx_name = app.project.runtime.effects[i].name.clone();
            let fx_kind = app.project.runtime.effects[i].kind.label();
            let is_selected = app.selected_effect.as_ref() == Some(&fx_id);

            ui.horizontal(|ui| {
                let before = app.project.clone();
                if ui
                    .checkbox(&mut app.project.runtime.effects[i].enabled, "")
                    .changed()
                {
                    app.record_edit("Toggle LED effect", before);
                }

                if ui
                    .selectable_label(is_selected, format!("{}  [{}]", fx_name, fx_kind))
                    .clicked()
                {
                    app.selected_effect = Some(fx_id);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").clicked() {
                        delete_idx = Some(i);
                    }
                    if i + 1 < count && ui.small_button("↓").clicked() {
                        move_down = Some(i);
                    }
                    if i > 0 && ui.small_button("↑").clicked() {
                        move_up = Some(i);
                    }
                });
            });
        }

        if let Some(i) = move_up {
            app.apply_mutation("Reorder LED effect", |p| p.runtime.effects.swap(i, i - 1));
        } else if let Some(i) = move_down {
            app.apply_mutation("Reorder LED effect", |p| p.runtime.effects.swap(i, i + 1));
        } else if let Some(i) = delete_idx {
            app.apply_mutation("Delete LED effect", |p| {
                p.runtime.effects.remove(i);
            });
            app.selected_effect = app.project.runtime.effects.first().map(|e| e.id.clone());
        }

        ui.add_space(8.0);
        ui.separator();

        // Selected Effect Inspector
        let Some(sel_id) = app.selected_effect.clone() else {
            ui.label(RichText::new("Select an effect above to edit parameters.").color(TEXT_MUTED));
            return;
        };
        let Some(idx) = app
            .project
            .runtime
            .effects
            .iter()
            .position(|e| e.id == sel_id)
        else {
            return;
        };

        let before = app.project.clone();
        let mut changed = false;
        let groups_snap = app.project.layout.groups.clone();
        let fx = &mut app.project.runtime.effects[idx];

        ui.label(
            RichText::new(format!("Parameters: {}", fx.kind.label()))
                .strong()
                .color(ACCENT_AMBER),
        );

        egui::Grid::new("fx_common_grid")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label("Name");
                changed |= ui.text_edit_singleline(&mut fx.name).changed();
                ui.end_row();

                ui.label("Blend");
                egui::ComboBox::from_id_salt("fx_blend_cb")
                    .selected_text(fx.blend_mode.label())
                    .show_ui(ui, |ui| {
                        for m in BlendMode::ALL {
                            if ui
                                .selectable_value(&mut fx.blend_mode, m, m.label())
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                ui.end_row();

                ui.label("Opacity");
                changed |= ui
                    .add(egui::Slider::new(&mut fx.opacity, 0.0..=1.0).fixed_decimals(2))
                    .changed();
                ui.end_row();

                ui.label("Group Mask");
                let grp_lbl = fx
                    .target_group
                    .as_ref()
                    .and_then(|gid| {
                        groups_snap
                            .iter()
                            .find(|g| &g.id == gid)
                            .map(|g| g.name.as_str())
                    })
                    .unwrap_or("All Enclosure LEDs");
                egui::ComboBox::from_id_salt("fx_grp_cb")
                    .selected_text(grp_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(fx.target_group.is_none(), "All Enclosure LEDs")
                            .clicked()
                        {
                            fx.target_group = None;
                            changed = true;
                        }
                        for g in &groups_snap {
                            if ui
                                .selectable_label(fx.target_group.as_ref() == Some(&g.id), &g.name)
                                .clicked()
                            {
                                fx.target_group = Some(g.id.clone());
                                changed = true;
                            }
                        }
                    });
                ui.end_row();

                ui.label("Trigger");
                let trig_lbl = match fx.trigger {
                    EffectTrigger::Continuous => "Continuous",
                    EffectTrigger::OnComponentActuated { .. } => "On Control / Pad Hit",
                    EffectTrigger::OnMidiNote { .. } => "On MIDI Note",
                    EffectTrigger::OnMidiCc { .. } => "On MIDI CC",
                    EffectTrigger::OnLayerChange => "On Layer Change",
                };
                egui::ComboBox::from_id_salt("fx_trig_cb")
                    .selected_text(trig_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(trig_lbl == "Continuous", "Continuous")
                            .clicked()
                        {
                            fx.trigger = EffectTrigger::Continuous;
                            changed = true;
                        }
                        if ui
                            .selectable_label(
                                trig_lbl == "On Control / Pad Hit",
                                "On Control / Pad Hit",
                            )
                            .clicked()
                        {
                            fx.trigger = EffectTrigger::OnComponentActuated { component_id: None };
                            changed = true;
                        }
                        if ui
                            .selectable_label(trig_lbl == "On MIDI Note", "On MIDI Note")
                            .clicked()
                        {
                            fx.trigger = EffectTrigger::OnMidiNote {
                                channel: None,
                                note: None,
                            };
                            changed = true;
                        }
                        if ui
                            .selectable_label(trig_lbl == "On Layer Change", "On Layer Change")
                            .clicked()
                        {
                            fx.trigger = EffectTrigger::OnLayerChange;
                            changed = true;
                        }
                    });
                ui.end_row();
            });

        ui.add_space(4.0);

        // Kind-specific physical mm parameters
        egui::Grid::new("fx_kind_grid")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| match &mut fx.kind {
                SpatialEffectKind::DirectionalWave {
                    angle_deg,
                    wavelength_mm,
                    speed_mm_per_sec,
                    waveform,
                } => {
                    ui.label("Angle");
                    changed |= ui
                        .add(egui::Slider::new(angle_deg, 0.0..=360.0).suffix("°"))
                        .changed();
                    ui.end_row();

                    ui.label("Wavelength");
                    changed |= ui
                        .add(egui::Slider::new(wavelength_mm, 15.0..=400.0).suffix(" mm"))
                        .changed();
                    ui.end_row();

                    ui.label("Speed");
                    changed |= ui
                        .add(egui::Slider::new(speed_mm_per_sec, -250.0..=250.0).suffix(" mm/s"))
                        .changed();
                    ui.end_row();

                    ui.label("Waveform");
                    egui::ComboBox::from_id_salt("fx_wf_cb")
                        .selected_text(waveform.label())
                        .show_ui(ui, |ui| {
                            for wf in Waveform::ALL {
                                if ui.selectable_value(waveform, wf, wf.label()).changed() {
                                    changed = true;
                                }
                            }
                        });
                    ui.end_row();
                }
                SpatialEffectKind::RadialRipple {
                    origin_mm,
                    follow_trigger_position,
                    speed_mm_per_sec,
                    ring_width_mm,
                    decay_per_sec,
                    ..
                } => {
                    ui.label("Follow Hit");
                    changed |= ui
                        .checkbox(follow_trigger_position, "Origin at actuated component")
                        .changed();
                    ui.end_row();

                    ui.label("Origin X/Y");
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(egui::DragValue::new(&mut origin_mm.x).suffix(" mm"))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut origin_mm.y).suffix(" mm"))
                            .changed();
                    });
                    ui.end_row();

                    ui.label("Expand Speed");
                    changed |= ui
                        .add(egui::Slider::new(speed_mm_per_sec, 10.0..=350.0).suffix(" mm/s"))
                        .changed();
                    ui.end_row();

                    ui.label("Ring Width");
                    changed |= ui
                        .add(egui::Slider::new(ring_width_mm, 4.0..=90.0).suffix(" mm"))
                        .changed();
                    ui.end_row();

                    ui.label("Decay");
                    changed |= ui
                        .add(egui::Slider::new(decay_per_sec, 0.1..=4.0))
                        .changed();
                    ui.end_row();
                }
                SpatialEffectKind::SpatialGradient {
                    shape,
                    angle_deg,
                    center_mm,
                    scale_mm,
                    drift_speed,
                } => {
                    ui.label("Shape");
                    egui::ComboBox::from_id_salt("fx_grad_shape")
                        .selected_text(shape.label())
                        .show_ui(ui, |ui| {
                            for s in GradientShape::ALL {
                                if ui.selectable_value(shape, s, s.label()).changed() {
                                    changed = true;
                                }
                            }
                        });
                    ui.end_row();

                    ui.label("Angle");
                    changed |= ui
                        .add(egui::Slider::new(angle_deg, 0.0..=360.0).suffix("°"))
                        .changed();
                    ui.end_row();

                    ui.label("Center X/Y");
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(egui::DragValue::new(&mut center_mm.x).suffix(" mm"))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut center_mm.y).suffix(" mm"))
                            .changed();
                    });
                    ui.end_row();

                    ui.label("Scale");
                    changed |= ui
                        .add(egui::Slider::new(scale_mm, 20.0..=500.0).suffix(" mm"))
                        .changed();
                    ui.end_row();

                    ui.label("Drift Speed");
                    changed |= ui.add(egui::Slider::new(drift_speed, -1.0..=1.0)).changed();
                    ui.end_row();
                }
                SpatialEffectKind::ReactivePulse {
                    radius_mm,
                    decay_per_sec,
                } => {
                    ui.label("Radius");
                    changed |= ui
                        .add(egui::Slider::new(radius_mm, 10.0..=180.0).suffix(" mm"))
                        .changed();
                    ui.end_row();

                    ui.label("Decay");
                    changed |= ui
                        .add(egui::Slider::new(decay_per_sec, 0.2..=6.0))
                        .changed();
                    ui.end_row();
                }
                SpatialEffectKind::SolidColor => {
                    ui.label("Mode");
                    ui.label(RichText::new("Uses first palette color").color(TEXT_MUTED));
                    ui.end_row();
                }
            });

        // Color Palette Preview Ramp + Stop Editor
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Color Palette").strong().color(ACCENT_VIOLET));
            if ui.small_button("+ Stop").clicked() {
                fx.palette.push(ColorStop {
                    position: 0.5,
                    color: [56, 200, 255],
                });
                changed = true;
            }
        });

        // Draw gradient preview bar
        let (bar_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), egui::Sense::hover());
        let p = ui.painter();
        let steps = 48;
        let seg_w = bar_rect.width() / steps as f32;
        for s in 0..steps {
            let t = s as f32 / (steps - 1) as f32;
            let rgb = sample_palette(&fx.palette, t);
            let c = Color32::from_rgb(
                (rgb[0] * 255.0) as u8,
                (rgb[1] * 255.0) as u8,
                (rgb[2] * 255.0) as u8,
            );
            let r = Rect::from_min_max(
                Pos2::new(bar_rect.min.x + s as f32 * seg_w, bar_rect.min.y),
                Pos2::new(
                    bar_rect.min.x + (s + 1) as f32 * seg_w + 0.5,
                    bar_rect.max.y,
                ),
            );
            p.rect_filled(r, 0.0, c);
        }
        p.rect_stroke(
            bar_rect,
            CornerRadius::same(2),
            Stroke::new(1.0_f32, BORDER_HAIRLINE),
            egui::StrokeKind::Inside,
        );

        let mut remove_stop = None;
        let stop_count = fx.palette.len();
        for s in 0..stop_count {
            ui.horizontal(|ui| {
                changed |= ui
                    .color_edit_button_srgb(&mut fx.palette[s].color)
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut fx.palette[s].position, 0.0..=1.0).fixed_decimals(2),
                    )
                    .changed();
                if stop_count > 1 && ui.small_button("×").clicked() {
                    remove_stop = Some(s);
                }
            });
        }
        if let Some(s) = remove_stop {
            fx.palette.remove(s);
            changed = true;
        }

        if changed {
            app.record_edit("Edit spatial LED effect", before);
        }

        ui.add_space(8.0);
        ui.separator();

        // Live Hardware LED Output Readout (SK6812 pixels, TLC5947 12-bit PWM channels, Monochrome)
        let eval_leds = SpatialLedEngine::evaluate_with_topology(
            &app.project,
            Some(&app.derived),
            &app.registry,
            &app.led_runtime,
            &app.engine,
        );
        egui::CollapsingHeader::new(
            RichText::new(format!("Live Hardware LED Output ({})", eval_leds.len()))
                .strong()
                .color(ACCENT_EMERALD),
        )
        .default_open(false)
        .show(ui, |ui| {
            if eval_leds.is_empty() {
                ui.label(
                    RichText::new("No placed LED emitters on the surface.")
                        .size(10.0)
                        .color(TEXT_MUTED),
                );
            } else {
                for led in &eval_leds {
                    let lbl = app
                        .project
                        .layout
                        .resolve_label(&led.component_id, &app.resolved.hardware);
                    ui.horizontal(|ui| {
                        let (swatch, _) =
                            ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                        ui.painter().rect_filled(
                            swatch,
                            CornerRadius::same(2),
                            Color32::from_rgb(led.color[0], led.color[1], led.color[2]),
                        );
                        ui.label(RichText::new(lbl).monospace().size(10.0));
                        let addr = led.hardware_address.summary();
                        let val_str = match (&led.hardware_address, led.color_mode) {
                            (EvaluatedLedAddress::PwmRgbChannels { .. }, _) => format!(
                                "12b[{},{},{}]",
                                led.pwm_12bit[0], led.pwm_12bit[1], led.pwm_12bit[2]
                            ),
                            (EvaluatedLedAddress::PwmMonoChannel { .. }, _) => {
                                format!("12b[{}]", led.pwm_12bit[0])
                            }
                            (_, LedColorMode::Monochrome) => {
                                format!("{:.0}%", led.mono_level * 100.0)
                            }
                            _ => format!(
                                "#{:02X}{:02X}{:02X}",
                                led.color[0], led.color[1], led.color[2]
                            ),
                        };
                        ui.label(
                            RichText::new(format!("{addr} · {val_str}"))
                                .monospace()
                                .size(9.5)
                                .color(TEXT_MUTED),
                        );
                    });
                }
            }
        });
    });
}
