use crate::panels::{
    bottom_dock::{show_diagnostics_panel, show_midi_monitor_panel},
    canvas_panel::show_canvas_panel,
    components_panel::show_components_panel,
    hardware_panel::show_hardware_panel,
    inspector_panel::show_inspector_panel,
    spatial_led_panel::show_spatial_led_panel,
};
use crate::state::{DockTab, SomaticApp, WorkspaceMode, build_default_dock_state};
use crate::theme::{
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_ROSE, BG_PANEL, TEXT_MUTED,
    apply_engineering_theme, dock_style,
};
use egui::{Key, RichText, Ui};
use egui_dock::{DockArea, TabViewer};
use somatic_core::{BoardDesignId, HardwareEvent, SomaticProject, Vec2Mm};
use somatic_integrations::ControllerIr;
use somatic_kicad::{build_kicad_example_project, build_modular_example_project, import_erc_path};
use std::collections::BTreeSet;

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
            DockTab::Components => show_components_panel(self.app, ui),
            DockTab::Canvas => show_canvas_panel(self.app, ui),
            DockTab::Hardware => show_hardware_panel(self.app, ui),
            DockTab::Inspector => show_inspector_panel(self.app, ui),
            DockTab::SpatialLed => show_spatial_led_panel(self.app, ui),
            DockTab::Diagnostics => show_diagnostics_panel(self.app, ui),
            DockTab::MidiMonitor => show_midi_monitor_panel(self.app, ui),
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

    /// Execute one complete UI + simulation frame (used by both `eframe::App::update` and desktop UI tests).
    pub fn render_frame(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let dt = self
            .last_frame_time
            .map(|prev| (now - prev).clamp(0.0, 0.1) as f32)
            .unwrap_or(1.0 / 60.0);
        self.last_frame_time = Some(now);
        self.led_runtime.advance(dt);
        self.dispatch_engine_event(HardwareEvent::Tick { dt_sec: dt });

        self.poll_midi_and_feedback();
        self.handle_shortcuts_and_sim_keys(ctx);

        self.show_top_bar(ctx);
        self.show_status_bar(ctx);
        self.show_reimport_modals(ctx);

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

        if self.viewport.show_led_preview
            && (self.led_runtime.playing || !self.led_runtime.triggers.is_empty())
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    fn handle_shortcuts_and_sim_keys(&mut self, ctx: &egui::Context) {
        // Safety: if window loses focus while keys are held in Simulate mode, release cleanly!
        let focused = ctx.input(|i| i.focused);
        if !focused && (!self.held_sim_keys.is_empty() || self.engine.active_note_count() > 0) {
            self.release_all_simulation_inputs();
        }

        if ctx.wants_keyboard_input() {
            if !self.held_sim_keys.is_empty() {
                self.release_all_simulation_inputs();
            }
            return;
        }

        let is_sim = self.workspace_mode == WorkspaceMode::Simulate;
        let mut actions = Vec::new();
        let mut pressed_keys: Vec<Key> = Vec::new();
        let mut down_keys: BTreeSet<Key> = BTreeSet::new();

        ctx.input(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;

            // Global command shortcuts (always active)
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
            } else if !cmd && i.key_pressed(Key::Num1) {
                actions.push("mode_design");
            } else if !cmd && i.key_pressed(Key::Num2) {
                actions.push("mode_simulate");
            } else if !cmd && i.key_pressed(Key::Num3) {
                actions.push("tab_hardware");
            } else if !cmd && i.key_pressed(Key::Escape) {
                actions.push("escape");
            }

            if is_sim {
                if !cmd && i.key_pressed(Key::Tab) {
                    actions.push("cycle_layer");
                }
                if !cmd && self.sim_keyboard_enabled {
                    for &(k, _) in crate::state::SIM_KEY_LAYOUT {
                        if i.key_pressed(k) {
                            pressed_keys.push(k);
                        }
                        if i.key_down(k) {
                            down_keys.insert(k);
                        }
                    }
                }
            } else {
                // Design-only shortcuts (never collide with Simulate keyboard playing!)
                if cmd && i.key_pressed(Key::G) && !shift {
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
                    actions.push("unplace");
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
                "mode_design" => self.set_workspace_mode(WorkspaceMode::Design),
                "mode_simulate" => self.set_workspace_mode(WorkspaceMode::Simulate),
                "tab_hardware" => self.focus_tab(DockTab::Hardware),
                "escape" => {
                    if self.workspace_mode == WorkspaceMode::Simulate {
                        self.release_all_simulation_inputs();
                    } else {
                        self.selected_components.clear();
                    }
                }
                "cycle_layer" => {
                    if !self.project.behaviour.layers.is_empty() {
                        let cur = self
                            .project
                            .behaviour
                            .layers
                            .iter()
                            .position(|l| l.id == self.engine.active_layer)
                            .unwrap_or(0);
                        let next = (cur + 1) % self.project.behaviour.layers.len();
                        let lid = self.project.behaviour.layers[next].id.clone();
                        self.engine.set_active_layer(lid);
                    }
                }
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
                        .placements
                        .iter()
                        .map(|p| p.component_id.clone())
                        .collect();
                }
                "rotate" => self.rotate_selection(90.0),
                "fit" => self.viewport.fit_requested = true,
                "toggle_snap" => {
                    self.project.layout.snap_to_grid = !self.project.layout.snap_to_grid;
                }
                "unplace" => self.unplace_selection(),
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

        // Handle playable computer keyboard triggers in Simulate mode (guaranteed press & release!)
        if self.workspace_mode == WorkspaceMode::Simulate && self.sim_keyboard_enabled {
            // 1. Release any previously held key that is no longer down
            let released: Vec<Key> = self
                .held_sim_keys
                .keys()
                .copied()
                .filter(|k| !down_keys.contains(k))
                .collect();
            for k in released {
                if let Some((cid, slot, is_pressure)) = self.held_sim_keys.remove(&k) {
                    if is_pressure {
                        self.dispatch_engine_event(HardwareEvent::PressureChange {
                            component_id: cid,
                            slot_id: slot,
                            force: 0.0,
                        });
                    } else {
                        self.dispatch_engine_event(HardwareEvent::DigitalChange {
                            component_id: cid,
                            slot_id: slot,
                            pressed: false,
                        });
                    }
                }
            }

            // 2. Press newly pressed mapped keys
            if !pressed_keys.is_empty() {
                let bindings = self.sim_keyboard_bindings();
                for k in pressed_keys {
                    if self.held_sim_keys.contains_key(&k) {
                        continue;
                    }
                    if let Some((_, _, cid, slot, is_pressure)) =
                        bindings.iter().find(|(bk, _, _, _, _)| *bk == k)
                    {
                        let cid = cid.clone();
                        let slot = slot.clone();
                        let is_pressure = *is_pressure;
                        self.held_sim_keys
                            .insert(k, (cid.clone(), slot.clone(), is_pressure));
                        if is_pressure {
                            self.dispatch_engine_event(HardwareEvent::PressureChange {
                                component_id: cid,
                                slot_id: slot,
                                force: 0.85,
                            });
                        } else {
                            self.dispatch_engine_event(HardwareEvent::DigitalChange {
                                component_id: cid,
                                slot_id: slot,
                                pressed: true,
                            });
                        }
                    }
                }
            }
        }
    }

    pub fn action_new(&mut self) {
        self.load_project(SomaticProject::default(), None);
        self.status_banner = Some(
            "Created blank project — import a KiCad schematic (.kicad_sch / .net) to begin"
                .to_owned(),
        );
    }

    fn action_open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Somatic Project (.somatic.json)", &["json"])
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
            .add_filter("Somatic Project (.somatic.json)", &["json"])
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

    fn action_export_ir(&mut self) {
        match ControllerIr::compile(&self.project, &self.registry, true) {
            Ok((ir, _)) => match ir.to_json_pretty() {
                Ok(json) => {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("controller_ir.json")
                        .add_filter("Somatic Controller IR (JSON)", &["json"])
                        .save_file()
                    {
                        match std::fs::write(&path, json) {
                            Ok(()) => {
                                self.status_banner =
                                    Some(format!("Exported Controller IR to {}", path.display()));
                            }
                            Err(e) => {
                                self.status_banner = Some(format!("IR export failed: {e}"));
                            }
                        }
                    }
                }
                Err(e) => self.status_banner = Some(format!("IR serialization failed: {e}")),
            },
            Err(e) => self.status_banner = Some(format!("IR compile failed: {e}")),
        }
    }

    pub fn action_import_schematic_for(&mut self, target_design: Option<BoardDesignId>) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("KiCad Schematic / Netlist", &["kicad_sch", "net"])
            .pick_file()
            && let Err(err) = self.stage_schematic_import(&path, target_design)
        {
            self.status_banner = Some(err);
        }
    }

    pub fn action_import_pcb_for(&mut self, target_design: BoardDesignId) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("KiCad PCB", &["kicad_pcb"])
            .pick_file()
            && let Err(err) = self.stage_pcb_import(&path, target_design)
        {
            self.status_banner = Some(err);
        }
    }

    fn action_load_erc(&mut self) {
        let Some(target_design) = self
            .selected_board_design
            .clone()
            .or_else(|| self.project.system.designs.first().map(|d| d.id.clone()))
        else {
            self.status_banner =
                Some("Import a KiCad board schematic before loading an ERC report.".to_owned());
            return;
        };
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("KiCad ERC JSON", &["json"])
            .pick_file()
        {
            match import_erc_path(&path) {
                Ok(report) => {
                    let count = report.violations.len();
                    self.apply_mutation("Load KiCad ERC report", |p| {
                        if let Some(d) = p.system.design_mut(&target_design) {
                            d.hardware.erc_report = Some(report);
                        }
                    });
                    self.status_banner =
                        Some(format!("Loaded KiCad ERC report ({count} violation(s))"));
                    self.focus_tab(DockTab::Diagnostics);
                }
                Err(err) => {
                    self.status_banner = Some(format!("ERC load failed: {err}"));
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
                    ui.separator();

                    ui.menu_button("File", |ui| {
                        if ui
                            .add(egui::Button::new("New Blank Project").shortcut_text("Ctrl+N"))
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
                        if ui.button("Export Controller IR (JSON)...").clicked() {
                            self.action_export_ir();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .button("Load Modular Multi-Board Example (Somatic Modular)")
                            .clicked()
                        {
                            let proj = build_modular_example_project(&self.registry);
                            self.load_project(proj, None);
                            self.status_banner = Some(
                                "Loaded Somatic Modular (3 KiCad boards, 4 instances, 3 harnesses)"
                                    .to_owned(),
                            );
                            ui.close_menu();
                        }
                        if ui
                            .button("Load Reference KiCad Example (Somatic M1)")
                            .clicked()
                        {
                            let proj = build_kicad_example_project(&self.registry);
                            self.load_project(proj, None);
                            self.status_banner =
                                Some("Loaded reference KiCad project: Somatic M1".to_owned());
                            ui.close_menu();
                        }
                    });

                    ui.menu_button("KiCad", |ui| {
                        if ui
                            .button("Import New Board Schematic (.kicad_sch / .net)...")
                            .clicked()
                        {
                            self.action_import_schematic_for(None);
                            ui.close_menu();
                        }
                        let sel_design = self
                            .selected_board_design
                            .clone()
                            .or_else(|| self.project.system.designs.first().map(|d| d.id.clone()));
                        if ui
                            .add_enabled(
                                sel_design.is_some(),
                                egui::Button::new("Reimport Selected Board Schematic..."),
                            )
                            .clicked()
                            && let Some(did) = sel_design.clone()
                        {
                            self.action_import_schematic_for(Some(did));
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(
                                sel_design.is_some(),
                                egui::Button::new("Attach PCB to Selected Board (.kicad_pcb)..."),
                            )
                            .clicked()
                            && let Some(did) = sel_design
                        {
                            self.action_import_pcb_for(did);
                            ui.close_menu();
                        }
                        if ui.button("Load KiCad ERC Report (.erc.json)...").clicked() {
                            self.action_load_erc();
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
                        if ui.button("Fit Enclosure to Boards").clicked() {
                            self.apply_mutation("Fit enclosure to boards", |p| {
                                p.fit_enclosure_to_boards(12.0);
                            });
                            self.viewport.fit_requested = true;
                            ui.close_menu();
                        }
                        if ui
                            .add(egui::Button::new("Unplace / Delete Virtual").shortcut_text("Del"))
                            .clicked()
                        {
                            self.unplace_selection();
                            ui.close_menu();
                        }
                    });

                    ui.menu_button("Workspace", |ui| {
                        for tab in [
                            DockTab::Canvas,
                            DockTab::Hardware,
                            DockTab::Components,
                            DockTab::Inspector,
                            DockTab::SpatialLed,
                            DockTab::Diagnostics,
                            DockTab::MidiMonitor,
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

                    let dirty_mark = if self.dirty { " *" } else { "" };
                    ui.label(
                        RichText::new(format!("{}{}", self.project.metadata.name, dirty_mark))
                            .strong(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                            .on_hover_text("Open Diagnostics & KiCad ERC panel")
                            .clicked()
                        {
                            self.focus_tab(DockTab::Diagnostics);
                        }

                        ui.separator();

                        // Quick clickable active Layer selector
                        let active_layer = self.engine.active_layer.clone();
                        let layer_name = self
                            .project
                            .behaviour
                            .layers
                            .iter()
                            .find(|l| l.id == active_layer)
                            .map(|l| l.name.clone())
                            .unwrap_or_else(|| "Main".to_owned());
                        let layers_snap = self.project.behaviour.layers.clone();
                        egui::ComboBox::from_id_salt("top_layer_cb")
                            .selected_text(
                                RichText::new(format!("LAYER: {layer_name}"))
                                    .monospace()
                                    .size(10.5)
                                    .color(ACCENT_CYAN),
                            )
                            .width(115.0)
                            .show_ui(ui, |ui| {
                                for l in &layers_snap {
                                    if ui.selectable_label(active_layer == l.id, &l.name).clicked()
                                    {
                                        self.engine.set_active_layer(l.id.clone());
                                    }
                                }
                            });

                        if self.engine.active_note_count() > 0
                            && ui
                                .small_button(
                                    RichText::new(format!(
                                        "PANIC ({})",
                                        self.engine.active_note_count()
                                    ))
                                    .monospace()
                                    .color(ACCENT_ROSE),
                                )
                                .on_hover_text("Release all active notes (Esc)")
                                .clicked()
                        {
                            self.panic_all_notes_off();
                        }
                    });
                });
            });
    }

    fn show_reimport_modals(&mut self, ctx: &egui::Context) {
        // 1. Review Schematic Reimport Modal
        if let Some(plan) = self.pending_schematic_reimport.clone() {
            let mut apply_now = false;
            let mut cancel_now = false;
            egui::Window::new("Review KiCad Schematic Import / Reimport")
                .collapsible(false)
                .resizable(true)
                .default_width(520.0)
                .show(ctx, |ui| {
                    if let Some(src) = plan.incoming_hardware.sources.first() {
                        ui.label(
                            RichText::new(format!("Source: {} ({})", src.path, src.importer))
                                .monospace()
                                .size(10.5)
                                .color(ACCENT_CYAN),
                        );
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("+{} Added", plan.added.len()))
                                .strong()
                                .color(ACCENT_EMERALD),
                        );
                        ui.label(
                            RichText::new(format!("~{} Updated", plan.updated.len()))
                                .strong()
                                .color(ACCENT_CYAN),
                        );
                        ui.label(
                            RichText::new(format!("-{} Removed", plan.removed.len()))
                                .strong()
                                .color(if plan.removed.is_empty() {
                                    TEXT_MUTED
                                } else {
                                    ACCENT_ROSE
                                }),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Derived Issues: {}",
                                plan.derived_preview.issues.len()
                            ))
                            .color(
                                if plan.derived_preview.issues.is_empty() {
                                    ACCENT_EMERALD
                                } else {
                                    ACCENT_AMBER
                                },
                            ),
                        );
                    });
                    if plan.has_blocking_conflicts() {
                        ui.label(
                            RichText::new(format!(
                                "BLOCKING CONFLICTS ({}): resolve duplicates in KiCad before applying!",
                                plan.conflicts.len()
                            ))
                            .strong()
                            .color(ACCENT_ROSE),
                        );
                    }
                    ui.add_space(4.0);

                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for c in &plan.conflicts {
                                ui.label(
                                    RichText::new(format!("! [{}] {}", c.kind, c.message))
                                        .monospace()
                                        .size(10.5)
                                        .color(ACCENT_ROSE),
                                );
                            }
                            for rep in &plan.replaced {
                                ui.label(
                                    RichText::new(format!(
                                        "⇄ {} replaced: {} -> {} ({} binding(s) need review)",
                                        rep.reference,
                                        rep.old_definition,
                                        rep.new_definition,
                                        rep.affected_bindings
                                    ))
                                    .monospace()
                                    .size(10.5)
                                    .color(ACCENT_AMBER),
                                );
                            }
                            for a in &plan.added {
                                ui.label(
                                    RichText::new(format!(
                                        "+ {} ({}) [{}] -> {}",
                                        a.reference, a.value, a.sheet_path, a.definition_id
                                    ))
                                    .monospace()
                                    .size(10.5)
                                    .color(ACCENT_EMERALD),
                                );
                            }
                            for u in &plan.updated {
                                ui.label(
                                    RichText::new(format!(
                                        "~ {} -> {} (preserves {} placement(s), {} MIDI binding(s))",
                                        u.old_reference,
                                        u.new_reference,
                                        u.preserved_placements,
                                        u.preserved_bindings
                                    ))
                                    .monospace()
                                    .size(10.5)
                                    .color(ACCENT_CYAN),
                                );
                            }
                            for r in &plan.removed {
                                ui.label(
                                    RichText::new(format!(
                                        "- {} ({} placement(s), {} binding(s) will be removed)",
                                        r.reference, r.removed_placements, r.lost_bindings
                                    ))
                                    .monospace()
                                    .size(10.5)
                                    .color(ACCENT_ROSE),
                                );
                            }
                            for issue in &plan.derived_preview.issues {
                                ui.label(
                                    RichText::new(format!(
                                        "  [{}] {:?}: {}",
                                        issue.code, issue.severity, issue.message
                                    ))
                                    .monospace()
                                    .size(10.0)
                                    .color(ACCENT_AMBER),
                                );
                            }
                        });

                    ui.separator();
                    ui.horizontal(|ui| {
                        let can_apply = !plan.has_blocking_conflicts();
                        if ui
                            .add_enabled(
                                can_apply,
                                egui::Button::new("Apply Import (Preserves Stable Identities)"),
                            )
                            .clicked()
                        {
                            apply_now = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel_now = true;
                        }
                    });
                });

            if apply_now {
                if let Some(p) = self.pending_schematic_reimport.take() {
                    self.commit_schematic_reimport(p);
                }
            } else if cancel_now {
                self.pending_schematic_reimport = None;
            }
        }

        // 2. Review PCB Assembly Import Modal
        if let Some((plan, mut overwrite_manual)) = self.pending_pcb_import.clone() {
            let mut apply_now = false;
            let mut cancel_now = false;
            let manual_conflicts = plan
                .matched
                .iter()
                .filter(|m| m.was_manual_override)
                .count();

            egui::Window::new("Review KiCad PCB Assembly Import")
                .collapsible(false)
                .resizable(true)
                .default_width(480.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Board Template: {} ({:.1} × {:.1} mm, {} mounting holes)",
                            plan.template.name,
                            plan.template.board_size_mm.x,
                            plan.template.board_size_mm.y,
                            plan.template.mounting_holes.len()
                        ))
                        .monospace()
                        .color(ACCENT_EMERALD),
                    );
                    ui.label(format!(
                        "Matched {} footprint(s); {} ambiguous; {} duplicate; {} unmatched.",
                        plan.matched.len(),
                        plan.ambiguous_matches.len(),
                        plan.duplicate_footprints.len(),
                        plan.unmatched_footprints.len()
                    ));
                    if !plan.ambiguous_matches.is_empty() || !plan.duplicate_footprints.is_empty() {
                        ui.label(
                            RichText::new(
                                "Ambiguous/duplicate footprints were skipped (Somatic never guesses).",
                            )
                            .size(10.5)
                            .color(ACCENT_AMBER),
                        );
                    }
                    if manual_conflicts > 0 {
                        ui.checkbox(
                            &mut overwrite_manual,
                            format!(
                                "Overwrite {manual_conflicts} manually repositioned control(s) with PCB coordinates"
                            ),
                        );
                    }
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| {
                            for amb in &plan.ambiguous_matches {
                                ui.label(
                                    RichText::new(format!(
                                        "? [AMBIGUOUS] {}: {}",
                                        amb.footprint_ref, amb.reason
                                    ))
                                    .monospace()
                                    .size(10.0)
                                    .color(ACCENT_AMBER),
                                );
                            }
                            for dup in &plan.duplicate_footprints {
                                ui.label(
                                    RichText::new(format!("! [DUPLICATE] {dup}"))
                                        .monospace()
                                        .size(10.0)
                                        .color(ACCENT_ROSE),
                                );
                            }
                            for m in &plan.matched {
                                let tag = if m.was_manual_override {
                                    " [MANUAL]"
                                } else {
                                    ""
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "  {} -> ({:.1}, {:.1} mm) rot {:.0}°{}",
                                        m.reference,
                                        m.new_pos_mm.x,
                                        m.new_pos_mm.y,
                                        m.new_rot_deg,
                                        tag
                                    ))
                                    .monospace()
                                    .size(10.0),
                                );
                            }
                        });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Apply PCB Placement").clicked() {
                            apply_now = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel_now = true;
                        }
                    });
                });

            if apply_now {
                if let Some((p, _)) = self.pending_pcb_import.take() {
                    self.commit_pcb_import(p, overwrite_manual);
                }
            } else if cancel_now {
                self.pending_pcb_import = None;
            } else if let Some((_, ref mut flag)) = self.pending_pcb_import {
                *flag = overwrite_manual;
            }
        }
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
                            "Zoom: {:.0}%  |  Boards: {} ({} inst)  |  Harnesses: {}  |  Placed: {}",
                            self.viewport.zoom_px_per_mm * 25.0,
                            self.project.system.designs.len(),
                            self.project.system.instances.len(),
                            self.project.system.harness_links.len(),
                            self.project.layout.placements.len(),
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
    }
}

impl eframe::App for SomaticApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_frame(ctx);
    }
}
