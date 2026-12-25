use crate::panels::{
    bottom_dock::{show_diagnostics_panel, show_integrations_panel, show_midi_monitor_panel},
    canvas_panel::show_canvas_panel,
    inspector_panel::show_inspector_panel,
    library_panel::show_library_panel,
    spatial_led_panel::show_spatial_led_panel,
    topology_panel::show_topology_panel,
};
use crate::state::{DockTab, SomaticApp, WorkspaceMode, build_default_dock_state};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, BG_PANEL, TEXT_MUTED,
    apply_engineering_theme, dock_style,
};
use egui::{Key, Modifiers, RichText, Ui};
use egui_dock::{DockArea, TabViewer};
use somatic_core::{SomaticProject, Vec2Mm, build_example_somatic_m1};

struct SomaticTabViewer<'a> {
    app: &'a mut SomaticApp,
}

impl TabViewer for SomaticTabViewer<'_> {
    type Tab = DockTab;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.title().into()
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        match *tab {
            DockTab::Library => show_library_panel(self.app, ui),
            DockTab::Canvas => show_canvas_panel(self.app, ui),
            DockTab::Topology => show_topology_panel(self.app, ui),
            DockTab::Inspector => show_inspector_panel(self.app, ui),
            DockTab::SpatialLed => show_spatial_led_panel(self.app, ui),
            DockTab::Diagnostics => show_diagnostics_panel(self.app, ui),
            DockTab::MidiMonitor => show_midi_monitor_panel(self.app, ui),
            DockTab::Integrations => show_integrations_panel(self.app, ui),
        }
    }

    fn closeable(&mut self, _tab: &mut Self::Tab) -> bool {
        false
    }
}

impl SomaticApp {
    pub fn setup_egui(cc: &eframe::CreationContext<'_>) -> Self {
        apply_engineering_theme(&cc.egui_ctx);
        Self::new()
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Avoid hijacking keyboard when a text field is focused
        if ctx.wants_keyboard_input() {
            return;
        }

        let mut actions = Vec::new();
        ctx.input(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;

            if cmd && i.key_pressed(Key::Z) && !shift {
                actions.push("undo");
            } else if (cmd && i.key_pressed(Key::Y)) || (cmd && shift && i.key_pressed(Key::Z)) {
                actions.push("redo");
            } else if cmd && i.key_pressed(Key::S) && !shift {
                actions.push("save");
            } else if cmd && shift && i.key_pressed(Key::S) {
                actions.push("save_as");
            } else if cmd && i.key_pressed(Key::O) {
                actions.push("open");
            } else if cmd && i.key_pressed(Key::N) {
                actions.push("new");
            } else if cmd && i.key_pressed(Key::D) {
                actions.push("duplicate");
            } else if cmd && i.key_pressed(Key::C) {
                actions.push("copy");
            } else if cmd && i.key_pressed(Key::V) {
                actions.push("paste");
            } else if cmd && i.key_pressed(Key::G) && !shift {
                actions.push("group");
            } else if cmd && shift && i.key_pressed(Key::G) {
                actions.push("ungroup");
            } else if cmd && i.key_pressed(Key::A) {
                actions.push("select_all");
            } else if !cmd && i.key_pressed(Key::R) {
                actions.push("rotate");
            } else if !cmd && i.key_pressed(Key::F) {
                actions.push("fit");
            } else if !cmd && i.key_pressed(Key::G) {
                actions.push("toggle_snap");
            } else if !cmd && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
                actions.push("delete");
            } else if !cmd && i.key_pressed(Key::Num1) {
                actions.push("mode_design");
            } else if !cmd && i.key_pressed(Key::Num2) {
                actions.push("mode_simulate");
            } else if !cmd && i.key_pressed(Key::Num3) {
                actions.push("tab_topology");
            } else if !cmd && i.key_pressed(Key::ArrowLeft) {
                actions.push(if shift {
                    "nudge_left_fine"
                } else {
                    "nudge_left"
                });
            } else if !cmd && i.key_pressed(Key::ArrowRight) {
                actions.push(if shift {
                    "nudge_right_fine"
                } else {
                    "nudge_right"
                });
            } else if !cmd && i.key_pressed(Key::ArrowUp) {
                actions.push(if shift { "nudge_up_fine" } else { "nudge_up" });
            } else if !cmd && i.key_pressed(Key::ArrowDown) {
                actions.push(if shift {
                    "nudge_down_fine"
                } else {
                    "nudge_down"
                });
            }
        });

        let step = self.project.layout.grid_pitch_mm.max(1.0);
        for act in actions {
            match act {
                "undo" => self.undo(),
                "redo" => self.redo(),
                "save" => self.action_save(),
                "save_as" => self.action_save_as(),
                "open" => self.action_open(),
                "new" => self.action_new(),
                "duplicate" => self.duplicate_selection(),
                "copy" => self.copy_selection(),
                "paste" => self.paste_clipboard(),
                "group" => {
                    let ids = self.selected_components.clone();
                    let n = self.project.layout.groups.len() + 1;
                    self.apply_mutation("Group components", |p| {
                        p.layout.group_components(&ids, format!("Group {n}"));
                    });
                }
                "ungroup" => {
                    let ids = self.selected_components.clone();
                    self.apply_mutation("Ungroup components", |p| {
                        p.layout.ungroup_components(&ids);
                    });
                }
                "select_all" => {
                    self.selected_components = self
                        .project
                        .layout
                        .components
                        .iter()
                        .map(|c| c.id.clone())
                        .collect();
                }
                "rotate" => self.rotate_selection(90.0),
                "fit" => self.viewport.fit_requested = true,
                "toggle_snap" => {
                    self.project.layout.snap_to_grid = !self.project.layout.snap_to_grid;
                }
                "delete" => self.delete_selection(),
                "mode_design" => self.workspace_mode = WorkspaceMode::Design,
                "mode_simulate" => self.workspace_mode = WorkspaceMode::Simulate,
                "tab_topology" => self.focus_tab(DockTab::Topology),
                "nudge_left" => self.nudge_selection(Vec2Mm::new(-step, 0.0)),
                "nudge_right" => self.nudge_selection(Vec2Mm::new(step, 0.0)),
                "nudge_up" => self.nudge_selection(Vec2Mm::new(0.0, -step)),
                "nudge_down" => self.nudge_selection(Vec2Mm::new(0.0, step)),
                "nudge_left_fine" => self.nudge_selection(Vec2Mm::new(-0.5, 0.0)),
                "nudge_right_fine" => self.nudge_selection(Vec2Mm::new(0.5, 0.0)),
                "nudge_up_fine" => self.nudge_selection(Vec2Mm::new(0.0, -0.5)),
                "nudge_down_fine" => self.nudge_selection(Vec2Mm::new(0.0, 0.5)),
                _ => {}
            }
        }
    }

    fn action_new(&mut self) {
        let mut proj = SomaticProject::default();
        proj.topology.nodes.push(somatic_core::HardwareNode::rp2040(
            somatic_core::HardwareNodeId::new("hw_mcu_01"),
            "RP2040 Main MCU",
            None,
            [260.0, 160.0],
        ));
        self.load_project(proj, None);
        self.status_banner = Some("Created new blank controller project".to_owned());
    }

    fn action_open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Somatic Project", &["json"])
            .pick_file()
        {
            match SomaticProject::load_from_path(&path) {
                Ok(proj) => {
                    self.status_banner = Some(format!("Opened {}", path.display()));
                    self.load_project(proj, Some(path));
                }
                Err(err) => {
                    self.status_banner = Some(format!("Failed to open project: {err}"));
                }
            }
        }
    }

    fn action_save(&mut self) {
        if let Some(path) = self.current_file.clone() {
            match self.project.save_to_path(&path) {
                Ok(()) => {
                    self.dirty = false;
                    self.status_banner = Some(format!("Saved {}", path.display()));
                }
                Err(err) => {
                    self.status_banner = Some(format!("Save failed: {err}"));
                }
            }
        } else {
            self.action_save_as();
        }
    }

    fn action_save_as(&mut self) {
        let default_name = format!(
            "{}.somatic.json",
            self.project
                .metadata
                .name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
        );
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter("Somatic Project", &["json"])
            .save_file()
        {
            match self.project.save_to_path(&path) {
                Ok(()) => {
                    self.current_file = Some(path.clone());
                    self.dirty = false;
                    self.status_banner = Some(format!("Saved {}", path.display()));
                }
                Err(err) => {
                    self.status_banner = Some(format!("Save failed: {err}"));
                }
            }
        }
    }

    fn show_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("somatic_top_bar")
            .exact_height(30.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(8, 4)),
            )
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.label(
                        RichText::new("SOMATIC")
                            .monospace()
                            .strong()
                            .size(13.0)
                            .color(ACCENT_CYAN),
                    );
                    ui.label(
                        RichText::new("somati.cc")
                            .monospace()
                            .size(10.0)
                            .color(TEXT_MUTED),
                    );
                    ui.separator();

                    ui.menu_button("File", |ui| {
                        if ui
                            .add(egui::Button::new("New Project").shortcut_text("Ctrl+N"))
                            .clicked()
                        {
                            self.action_new();
                            ui.close_menu();
                        }
                        if ui
                            .add(egui::Button::new("Open Project...").shortcut_text("Ctrl+O"))
                            .clicked()
                        {
                            self.action_open();
                            ui.close_menu();
                        }
                        if ui
                            .add(egui::Button::new("Save").shortcut_text("Ctrl+S"))
                            .clicked()
                        {
                            self.action_save();
                            ui.close_menu();
                        }
                        if ui
                            .add(egui::Button::new("Save As...").shortcut_text("Ctrl+Shift+S"))
                            .clicked()
                        {
                            self.action_save_as();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Load Example: Somatic M1").clicked() {
                            self.load_project(build_example_somatic_m1(), None);
                            self.status_banner =
                                Some("Loaded example project: Somatic M1".to_owned());
                            ui.close_menu();
                        }
                    });

                    ui.menu_button("Edit", |ui| {
                        let undo_txt = self
                            .history
                            .undo_label()
                            .map(|l| format!("Undo {l}"))
                            .unwrap_or_else(|| "Undo".to_owned());
                        if ui
                            .add_enabled(
                                self.history.can_undo(),
                                egui::Button::new(undo_txt).shortcut_text("Ctrl+Z"),
                            )
                            .clicked()
                        {
                            self.undo();
                            ui.close_menu();
                        }
                        let redo_txt = self
                            .history
                            .redo_label()
                            .map(|l| format!("Redo {l}"))
                            .unwrap_or_else(|| "Redo".to_owned());
                        if ui
                            .add_enabled(
                                self.history.can_redo(),
                                egui::Button::new(redo_txt).shortcut_text("Ctrl+Y"),
                            )
                            .clicked()
                        {
                            self.redo();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .add(egui::Button::new("Duplicate").shortcut_text("Ctrl+D"))
                            .clicked()
                        {
                            self.duplicate_selection();
                            ui.close_menu();
                        }
                        if ui
                            .add(egui::Button::new("Delete").shortcut_text("Del"))
                            .clicked()
                        {
                            self.delete_selection();
                            ui.close_menu();
                        }
                    });

                    ui.menu_button("Workspace", |ui| {
                        for tab in [
                            DockTab::Canvas,
                            DockTab::Topology,
                            DockTab::Library,
                            DockTab::Inspector,
                            DockTab::SpatialLed,
                            DockTab::Diagnostics,
                            DockTab::MidiMonitor,
                            DockTab::Integrations,
                        ] {
                            if ui.button(format!("Focus {}", tab.title())).clicked() {
                                self.focus_tab(tab);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button("Reset Panel Layout").clicked() {
                            self.dock_state = build_default_dock_state();
                            ui.close_menu();
                        }
                    });

                    ui.separator();

                    // Active Project Title + Dirty marker
                    let dirty_mark = if self.dirty { " *" } else { "" };
                    ui.label(
                        RichText::new(format!("{}{}", self.project.metadata.name, dirty_mark))
                            .strong(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Validation status badge
                        let errs = self.validation.error_count();
                        let warns = self.validation.warning_count();
                        let (lbl, col) = if errs > 0 {
                            (format!("✖ {errs} ERR / {warns} WRN"), ACCENT_ROSE)
                        } else if warns > 0 {
                            (format!("▲ {warns} WRN"), ACCENT_AMBER)
                        } else {
                            ("✔ VALID".to_owned(), ACCENT_EMERALD)
                        };
                        if ui
                            .selectable_label(
                                false,
                                RichText::new(lbl).monospace().size(11.0).color(col),
                            )
                            .on_hover_text("Open Diagnostics panel")
                            .clicked()
                        {
                            self.focus_tab(DockTab::Diagnostics);
                        }

                        ui.separator();

                        // Active Layer indicator
                        let layer_name = self
                            .project
                            .behaviour
                            .layers
                            .iter()
                            .find(|l| l.id == self.active_layer)
                            .map(|l| l.name.clone())
                            .unwrap_or_else(|| "Main".to_owned());
                        ui.label(
                            RichText::new(format!("LAYER: {layer_name}"))
                                .monospace()
                                .size(11.0)
                                .color(ACCENT_CYAN),
                        );
                    });
                });
            });
    }

    fn show_status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("somatic_status_bar")
            .exact_height(24.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let cursor_str = self
                        .viewport
                        .cursor_mm
                        .map(|p| format!("X: {:6.1} mm   Y: {:6.1} mm", p.x, p.y))
                        .unwrap_or_else(|| "X:    — mm   Y:    — mm".to_owned());
                    ui.label(
                        RichText::new(cursor_str)
                            .monospace()
                            .size(10.5)
                            .color(ACCENT_CYAN),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "Zoom: {:.0}%  |  Grid: {}mm ({})  |  Components: {}",
                            self.viewport.zoom_px_per_mm * 25.0,
                            self.project.layout.grid_pitch_mm,
                            if self.project.layout.snap_to_grid {
                                "SNAP"
                            } else {
                                "FREE"
                            },
                            self.project.layout.components.len()
                        ))
                        .monospace()
                        .size(10.5)
                        .color(TEXT_MUTED),
                    );
                    ui.separator();
                    if let Some(ref banner) = self.status_banner {
                        ui.label(RichText::new(banner).size(10.5).color(TEXT_MUTED));
                    }
                });
            });
        let _ = Modifiers::NONE;
    }
}

impl eframe::App for SomaticApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Advance real-time Spatial LED animation clock
        let now = ctx.input(|i| i.time);
        let dt = self
            .last_frame_time
            .map(|prev| (now - prev).clamp(0.0, 0.1) as f32)
            .unwrap_or(1.0 / 60.0);
        self.last_frame_time = Some(now);
        self.led_runtime.advance(dt);

        // Poll incoming MIDI events & trigger reactive LED feedback
        self.poll_midi_and_feedback();

        // Handle keyboard shortcuts
        self.handle_shortcuts(ctx);

        // Render chrome & dockable workspace
        self.show_top_bar(ctx);
        self.show_status_bar(ctx);

        let style = dock_style(&ctx.style());
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_PANEL))
            .show(ctx, |ui| {
                let mut dock_state =
                    std::mem::replace(&mut self.dock_state, egui_dock::DockState::new(Vec::new()));
                {
                    let mut viewer = SomaticTabViewer { app: self };
                    DockArea::new(&mut dock_state)
                        .style(style)
                        .show_inside(ui, &mut viewer);
                }
                self.dock_state = dock_state;
            });

        // Keep spatial LED animation smooth at ~60fps when previewing
        if self.viewport.show_led_preview
            && (self.led_runtime.playing || !self.led_runtime.triggers.is_empty())
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}
