use egui_dock::{DockState, NodeIndex};
use somatic_core::{
    BoardDesignId, BoardInstanceId, CapabilityKind, CcMode, ComponentBinding, ComponentId,
    ComponentRegistry, ControllerEngine, ControllerOutput, DerivedTopology, EngineMidiEvent,
    FeedbackRule, FeedbackSource, FeedbackTargetMode, HardwareEvent, HarnessPinMapping, History,
    LayerId, MidiAction, PcbImportPlan, ResolvedSystemHardware, SchematicReimportPlan,
    SomaticProject, SpatialLedRuntimeState, TriggerMode, ValidationReport, Vec2Mm,
    apply_pcb_import, apply_schematic_reimport, plan_pcb_import, plan_schematic_reimport,
    validate_project,
};
use somatic_kicad::{
    KicadCli, build_kicad_example_project, import_pcb_path, import_schematic_path,
};
use somatic_midi::{MidiManager, MidiMessage};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockTab {
    Components,
    Canvas,
    Hardware,
    Inspector,
    SpatialLed,
    Diagnostics,
    MidiMonitor,
}

impl DockTab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Components => "Boards & Parts",
            Self::Canvas => "Surface Layout",
            Self::Hardware => "Derived Hardware",
            Self::Inspector => "Inspector",
            Self::SpatialLed => "Spatial LED FX",
            Self::Diagnostics => "Diagnostics & ERC",
            Self::MidiMonitor => "MIDI Monitor",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMode {
    Design,
    Simulate,
}

#[derive(Clone, Copy, Debug)]
pub enum SnapGuide {
    Vertical(f32),
    Horizontal(f32),
}

#[derive(Clone, Debug)]
pub enum CanvasDragState {
    None,
    Panning,
    Marquee {
        start_mm: Vec2Mm,
        current_mm: Vec2Mm,
    },
    MovingComponents {
        start_pointer_mm: Vec2Mm,
        initial_positions: BTreeMap<ComponentId, Vec2Mm>,
    },
    MovingBoardInstance {
        instance_id: BoardInstanceId,
        start_pointer_mm: Vec2Mm,
        initial_origin_mm: Vec2Mm,
    },
    SimulatingAnalog {
        component_id: ComponentId,
        slot_id: String,
        start_screen_y: f32,
        start_value: f32,
    },
    SimulatingEncoder {
        component_id: ComponentId,
        slot_id: String,
        push_slot_id: Option<String>,
        last_screen_y: f32,
        accum_px: f32,
        total_drag_px: f32,
    },
    SimulatingPress {
        component_id: ComponentId,
        slot_id: String,
        is_pressure: bool,
    },
}

#[derive(Clone, Debug)]
pub struct CanvasViewport {
    pub pan_mm: Vec2Mm,
    pub zoom_px_per_mm: f32,
    pub move_boards_tool: bool,
    pub show_pcb_assemblies: bool,
    pub show_pcb_ics: bool,
    pub show_led_preview: bool,
    pub show_labels: bool,
    pub show_midi_badges: bool,
    pub show_groups: bool,
    pub show_composites: bool,
    pub show_dimensions: bool,
    pub cursor_mm: Option<Vec2Mm>,
    pub drag: CanvasDragState,
    pub active_guides: Vec<SnapGuide>,
    pub fit_requested: bool,
}

impl Default for CanvasViewport {
    fn default() -> Self {
        Self {
            pan_mm: Vec2Mm::new(-16.0, -16.0),
            zoom_px_per_mm: 3.1,
            move_boards_tool: false,
            show_pcb_assemblies: true,
            show_pcb_ics: true,
            show_led_preview: true,
            show_labels: true,
            show_midi_badges: true,
            show_groups: true,
            show_composites: true,
            show_dimensions: true,
            cursor_mm: None,
            drag: CanvasDragState::None,
            active_guides: Vec::new(),
            fit_requested: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HarnessDraft {
    pub name: String,
    pub from_instance: Option<BoardInstanceId>,
    pub from_connector: String,
    pub to_instance: Option<BoardInstanceId>,
    pub to_connector: String,
    pub reversed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkSortOrder {
    LeftToRight,
    TopToBottom,
    Reference,
    SelectionOrder,
}

impl BulkSortOrder {
    pub fn label(self) -> &'static str {
        match self {
            Self::LeftToRight => "Left → Right (X)",
            Self::TopToBottom => "Top → Bottom (Y)",
            Self::Reference => "Reference (Ref)",
            Self::SelectionOrder => "Selection Order",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkMidiKind {
    Note,
    ControlChange,
    ProgramChange,
    Clear,
}

impl BulkMidiKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Note => "Sequential MIDI Notes",
            Self::ControlChange => "Sequential Control Change (CC)",
            Self::ProgramChange => "Sequential Program Change",
            Self::Clear => "Clear Bindings",
        }
    }
}

#[derive(Clone, Debug)]
pub struct BulkMidiDraft {
    pub sort_order: BulkSortOrder,
    pub kind: BulkMidiKind,
    pub channel: u8,
    pub start_number: u8,
    pub step: i8,
    pub velocity: u8,
    pub cc_min: u8,
    pub cc_max: u8,
    pub trigger_mode: TriggerMode,
    pub cc_mode: CcMode,
    pub attach_feedback: bool,
    pub fb_on_color: [u8; 3],
    pub fb_off_color: [u8; 3],
}

impl Default for BulkMidiDraft {
    fn default() -> Self {
        Self {
            sort_order: BulkSortOrder::LeftToRight,
            kind: BulkMidiKind::Note,
            channel: 1,
            start_number: 36,
            step: 1,
            velocity: 100,
            cc_min: 0,
            cc_max: 127,
            trigger_mode: TriggerMode::Momentary,
            cc_mode: CcMode::Absolute,
            attach_feedback: false,
            fb_on_color: [56, 220, 160],
            fb_off_color: [16, 24, 34],
        }
    }
}

pub const SIM_KEY_LAYOUT: &[(egui::Key, &str)] = &[
    (egui::Key::Z, "Z"),
    (egui::Key::X, "X"),
    (egui::Key::C, "C"),
    (egui::Key::V, "V"),
    (egui::Key::B, "B"),
    (egui::Key::N, "N"),
    (egui::Key::M, "M"),
    (egui::Key::Comma, ","),
    (egui::Key::A, "A"),
    (egui::Key::S, "S"),
    (egui::Key::D, "D"),
    (egui::Key::F, "F"),
    (egui::Key::G, "G"),
    (egui::Key::H, "H"),
    (egui::Key::J, "J"),
    (egui::Key::K, "K"),
    (egui::Key::Q, "Q"),
    (egui::Key::W, "W"),
    (egui::Key::E, "E"),
    (egui::Key::R, "R"),
    (egui::Key::T, "T"),
    (egui::Key::Y, "Y"),
    (egui::Key::U, "U"),
    (egui::Key::I, "I"),
];

pub struct SomaticApp {
    pub project: SomaticProject,
    pub registry: ComponentRegistry,
    pub resolved: ResolvedSystemHardware,
    pub derived: DerivedTopology,
    pub validation: ValidationReport,
    pub history: History<SomaticProject>,
    pub current_file: Option<PathBuf>,
    pub dirty: bool,

    pub dock_state: DockState<DockTab>,
    pub workspace_mode: WorkspaceMode,
    pub viewport: CanvasViewport,

    pub selected_components: Vec<ComponentId>,
    pub selected_board_design: Option<BoardDesignId>,
    pub harness_draft: HarnessDraft,
    pub bulk_midi: BulkMidiDraft,

    pub engine: ControllerEngine,
    pub led_runtime: SpatialLedRuntimeState,
    pub selected_effect: Option<somatic_core::EffectId>,

    pub sim_keyboard_enabled: bool,
    pub held_sim_keys: BTreeMap<egui::Key, (ComponentId, String, bool)>,

    pub browser_search: String,
    pub browser_show_passives: bool,
    pub dragging_unplaced_id: Option<ComponentId>,
    pub composite_name_input: String,
    pub show_composite_modal: bool,

    pub kicad_cli_version: Option<String>,
    pub pending_schematic_reimport: Option<SchematicReimportPlan>,
    pub pending_pcb_import: Option<(PcbImportPlan, bool)>,

    pub diag_show_errors: bool,
    pub diag_show_warnings: bool,
    pub diag_show_info: bool,

    pub midi: MidiManager,
    pub midi_monitor_paused: bool,
    pub midi_filter_text: String,
    pub midi_test_channel: u8,
    pub midi_test_note: u8,
    pub midi_test_cc: u8,
    pub midi_test_val: u8,
    pub midi_test_as_incoming: bool,
    pub last_midi_summary: String,

    pub status_banner: Option<String>,
    pub last_frame_time: Option<f64>,
}

impl Default for SomaticApp {
    fn default() -> Self {
        Self::new()
    }
}

impl SomaticApp {
    pub fn new() -> Self {
        let registry = ComponentRegistry::with_builtins();
        let project = build_kicad_example_project(&registry);
        let resolved = project.resolve_hardware();
        let (derived, validation) = validate_project(&project, &registry);
        let default_layer = project.runtime.device_prefs.default_layer.clone();
        let selected_effect = project.runtime.effects.first().map(|e| e.id.clone());
        let selected_board_design = project.system.designs.first().map(|d| d.id.clone());

        let mut engine = ControllerEngine::new(default_layer);
        for (ref_name, val) in [
            ("ENC1", 0.55f32),
            ("ENC2", 0.35),
            ("RV1", 0.42),
            ("RV2", 0.74),
        ] {
            if let Some(c) = resolved.hardware.component_by_reference(ref_name) {
                engine.control_values.insert(c.id.clone(), val);
            }
        }

        let initial_sel = resolved
            .hardware
            .component_by_reference("FSR1")
            .map(|c| vec![c.id.clone()])
            .unwrap_or_default();

        let kicad_cli_version = KicadCli::detect().and_then(|cli| cli.version().ok());

        Self {
            project,
            registry,
            resolved,
            derived,
            validation,
            history: History::new(100),
            current_file: None,
            dirty: false,
            dock_state: build_default_dock_state(),
            workspace_mode: WorkspaceMode::Design,
            viewport: CanvasViewport::default(),
            selected_components: initial_sel,
            selected_board_design,
            harness_draft: HarnessDraft::default(),
            bulk_midi: BulkMidiDraft::default(),
            engine,
            led_runtime: SpatialLedRuntimeState::default(),
            selected_effect,
            sim_keyboard_enabled: true,
            held_sim_keys: BTreeMap::new(),
            browser_search: String::new(),
            browser_show_passives: false,
            dragging_unplaced_id: None,
            composite_name_input: "Illuminated Control".to_owned(),
            show_composite_modal: false,
            kicad_cli_version,
            pending_schematic_reimport: None,
            pending_pcb_import: None,
            diag_show_errors: true,
            diag_show_warnings: true,
            diag_show_info: true,
            midi: MidiManager::new(),
            midi_monitor_paused: false,
            midi_filter_text: String::new(),
            midi_test_channel: 10,
            midi_test_note: 36,
            midi_test_cc: 16,
            midi_test_val: 96,
            midi_test_as_incoming: false,
            last_midi_summary: "Ready".to_owned(),
            status_banner: Some(
                "Loaded Somatic M1 — press 2 for Simulate mode or File → New Blank Project"
                    .to_owned(),
            ),
            last_frame_time: None,
        }
    }

    pub fn revalidate(&mut self) {
        self.resolved = self.project.resolve_hardware();
        let (derived, report) = validate_project(&self.project, &self.registry);
        self.derived = derived;
        self.validation = report;
        if self
            .selected_board_design
            .as_ref()
            .is_none_or(|id| self.project.system.design(id).is_none())
        {
            self.selected_board_design = self.project.system.designs.first().map(|d| d.id.clone());
        }
    }

    pub fn record_edit(&mut self, label: impl Into<String>, before: SomaticProject) {
        self.history.push(label, before);
        self.dirty = true;
        self.revalidate();
    }

    pub fn apply_mutation(
        &mut self,
        label: impl Into<String>,
        f: impl FnOnce(&mut SomaticProject),
    ) {
        let before = self.project.clone();
        f(&mut self.project);
        if self.project != before {
            self.record_edit(label, before);
        }
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.history.undo(self.project.clone()) {
            self.project = prev;
            self.dirty = true;
            self.revalidate();
            self.status_banner = Some("Undo applied".to_owned());
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo(self.project.clone()) {
            self.project = next;
            self.dirty = true;
            self.revalidate();
            self.status_banner = Some("Redo applied".to_owned());
        }
    }

    pub fn set_workspace_mode(&mut self, mode: WorkspaceMode) {
        if self.workspace_mode == mode {
            return;
        }
        if self.workspace_mode == WorkspaceMode::Simulate {
            self.release_all_simulation_inputs();
        }
        self.workspace_mode = mode;
        self.viewport.drag = CanvasDragState::None;
    }

    pub fn release_all_simulation_inputs(&mut self) {
        let keys: Vec<_> = std::mem::take(&mut self.held_sim_keys)
            .into_values()
            .collect();
        for (cid, slot, is_pressure) in keys {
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
        if let CanvasDragState::SimulatingPress {
            component_id,
            slot_id,
            is_pressure,
        } = self.viewport.drag.clone()
        {
            if is_pressure {
                self.dispatch_engine_event(HardwareEvent::PressureChange {
                    component_id,
                    slot_id,
                    force: 0.0,
                });
            } else {
                self.dispatch_engine_event(HardwareEvent::DigitalChange {
                    component_id,
                    slot_id,
                    pressed: false,
                });
            }
            self.viewport.drag = CanvasDragState::None;
        }
        let outputs = self.engine.release_all_inputs();
        self.handle_engine_outputs(outputs);
    }

    pub fn panic_all_notes_off(&mut self) {
        self.release_all_simulation_inputs();
        self.midi.send_all_notes_off();
        self.last_midi_summary = "All Notes Off (Panic)".to_owned();
        self.status_banner =
            Some("Released all active controls & sent MIDI All Notes Off".to_owned());
    }

    pub fn load_project(&mut self, project: SomaticProject, path: Option<PathBuf>) {
        self.release_all_simulation_inputs();
        self.project = project;
        self.history.clear();
        self.current_file = path;
        self.dirty = false;
        self.selected_components.clear();
        self.harness_draft = HarnessDraft::default();
        self.engine =
            ControllerEngine::new(self.project.runtime.device_prefs.default_layer.clone());
        self.selected_effect = self.project.runtime.effects.first().map(|e| e.id.clone());
        self.viewport.fit_requested = true;
        self.revalidate();
    }

    /// Plan a schematic import/reimport from a filesystem path for an optional target board design.
    pub fn stage_schematic_import(
        &mut self,
        path: &Path,
        target_design: Option<BoardDesignId>,
    ) -> Result<(), String> {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("board")
            .to_owned();
        let design_id = target_design.unwrap_or_else(|| {
            let slug: String = stem
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            BoardDesignId::new(format!("brd_{slug}"))
        });
        let design_name = self
            .project
            .system
            .design(&design_id)
            .map(|d| d.name.clone())
            .unwrap_or(stem);
        let hw = import_schematic_path(path, &self.registry)
            .map_err(|e| format!("KiCad schematic import failed: {e}"))?;
        let plan =
            plan_schematic_reimport(&self.project, design_id, design_name, hw, &self.registry);
        self.pending_schematic_reimport = Some(plan);
        Ok(())
    }

    /// Plan an optional PCB import from a filesystem path onto a specific board design.
    pub fn stage_pcb_import(
        &mut self,
        path: &Path,
        target_design: BoardDesignId,
    ) -> Result<(), String> {
        let template = import_pcb_path(path, Vec2Mm::ZERO)
            .map_err(|e| format!("KiCad PCB import failed: {e}"))?;
        let plan = plan_pcb_import(&self.project, &target_design, template, &self.registry);
        self.pending_pcb_import = Some((plan, false));
        Ok(())
    }

    pub fn commit_schematic_reimport(&mut self, plan: SchematicReimportPlan) {
        let added_n = plan.added.len();
        let updated_n = plan.updated.len();
        let removed_n = plan.removed.len();
        let design_id = plan.target_design_id.clone();
        let design_name = plan.design_name.clone();
        let before = self.project.clone();
        apply_schematic_reimport(&mut self.project, plan, &self.registry);
        self.selected_board_design = Some(design_id);
        self.record_edit(
            format!("KiCad reimport '{design_name}' (+{added_n} / ~{updated_n} / -{removed_n})"),
            before,
        );
        self.status_banner = Some(format!(
            "Applied KiCad board '{design_name}': +{added_n} added, {updated_n} updated, {removed_n} removed"
        ));
    }

    pub fn commit_pcb_import(&mut self, plan: PcbImportPlan, overwrite_manual: bool) {
        let name = plan.template.name.clone();
        let matched = plan.matched.len();
        let was_empty_layout = self.project.layout.placements.is_empty();
        let before = self.project.clone();
        apply_pcb_import(&mut self.project, plan, overwrite_manual);
        if was_empty_layout {
            self.project.fit_enclosure_to_boards(12.0);
        }
        self.record_edit(
            format!("Import PCB '{name}' ({matched} footprints)"),
            before,
        );
        self.viewport.fit_requested = true;
        self.status_banner = Some(format!(
            "Applied PCB template '{name}' ({matched} matched footprints)"
        ));
    }

    pub fn add_harness_from_draft(&mut self) {
        let (Some(fi), Some(ti)) = (
            self.harness_draft.from_instance.clone(),
            self.harness_draft.to_instance.clone(),
        ) else {
            return;
        };
        if self.harness_draft.from_connector.trim().is_empty()
            || self.harness_draft.to_connector.trim().is_empty()
        {
            return;
        }
        let from_name = self
            .project
            .system
            .instance(&fi)
            .map(|i| i.name.as_str())
            .unwrap_or(&fi.0);
        let to_name = self
            .project
            .system
            .instance(&ti)
            .map(|i| i.name.as_str())
            .unwrap_or(&ti.0);
        let link = somatic_core::HarnessLink {
            id: somatic_core::HarnessId::generate(),
            name: if self.harness_draft.name.trim().is_empty() {
                format!(
                    "{}.{} ↔ {}.{}",
                    from_name,
                    self.harness_draft.from_connector.trim(),
                    to_name,
                    self.harness_draft.to_connector.trim()
                )
            } else {
                self.harness_draft.name.trim().to_owned()
            },
            from_instance: fi,
            from_connector_ref: self.harness_draft.from_connector.trim().to_owned(),
            to_instance: ti,
            to_connector_ref: self.harness_draft.to_connector.trim().to_owned(),
            pin_mapping: if self.harness_draft.reversed {
                HarnessPinMapping::Reversed
            } else {
                HarnessPinMapping::Direct1To1
            },
            status: somatic_core::HarnessVerificationStatus::Provisional,
            enabled: true,
            notes: String::new(),
        };
        let label = link.name.clone();
        self.apply_mutation(format!("Add harness '{label}'"), |p| {
            p.system.harness_links.push(link);
        });
        self.harness_draft.name.clear();
        self.status_banner = Some(format!(
            "Added provisional harness '{label}' (verify after confirming physical wiring)"
        ));
    }

    /// Sort selected MIDI-capable components according to `bulk_midi.sort_order` and return
    /// `(component_id, primary_midi_slot_id, display_label)`.
    pub fn ordered_bulk_midi_targets(&self) -> Vec<(ComponentId, String, String)> {
        let mut items: Vec<(ComponentId, String, String, Vec2Mm, String)> = self
            .selected_components
            .iter()
            .filter_map(|cid| {
                let def = self.project.layout.resolve_definition(
                    cid,
                    &self.resolved.hardware,
                    &self.registry,
                )?;
                let slot = def
                    .capabilities
                    .iter()
                    .find(|c| c.kind.supports_midi_action())?;
                let pos = self
                    .project
                    .layout
                    .placement(cid)
                    .map(|p| p.position_mm)
                    .unwrap_or(Vec2Mm::ZERO);
                let label = self
                    .project
                    .layout
                    .resolve_label(cid, &self.resolved.hardware);
                let ref_str = self
                    .resolved
                    .hardware
                    .component(cid)
                    .map(|c| c.reference.clone())
                    .unwrap_or_else(|| label.clone());
                Some((cid.clone(), slot.id.clone(), label, pos, ref_str))
            })
            .collect();

        match self.bulk_midi.sort_order {
            BulkSortOrder::LeftToRight => {
                items.sort_by(|a, b| {
                    let row_a = (a.3.y / 12.0).round() as i32;
                    let row_b = (b.3.y / 12.0).round() as i32;
                    row_a
                        .cmp(&row_b)
                        .then_with(|| a.3.x.total_cmp(&b.3.x))
                        .then_with(|| a.4.cmp(&b.4))
                });
            }
            BulkSortOrder::TopToBottom => {
                items.sort_by(|a, b| {
                    let col_a = (a.3.x / 12.0).round() as i32;
                    let col_b = (b.3.x / 12.0).round() as i32;
                    col_a
                        .cmp(&col_b)
                        .then_with(|| a.3.y.total_cmp(&b.3.y))
                        .then_with(|| a.4.cmp(&b.4))
                });
            }
            BulkSortOrder::Reference => {
                items.sort_by(|a, b| natural_ref_cmp(&a.4, &b.4));
            }
            BulkSortOrder::SelectionOrder => {}
        }

        items
            .into_iter()
            .map(|(cid, slot, label, _, _)| (cid, slot, label))
            .collect()
    }

    /// Apply bulk / sequential MIDI bindings across all selected MIDI-capable components in one undo step.
    pub fn apply_bulk_midi_assignment(&mut self) -> usize {
        let targets = self.ordered_bulk_midi_targets();
        if targets.is_empty() {
            return 0;
        }
        let layer_id = self.active_layer_id();
        let modifier_id = self.engine.active_modifier().cloned();
        let draft = self.bulk_midi.clone();
        let count = targets.len();

        self.apply_mutation(format!("Bulk MIDI assign ({count} controls)"), |p| {
            for (idx, (cid, slot_id, _)) in targets.iter().enumerate() {
                let num = (draft.start_number as i32 + idx as i32 * draft.step as i32).clamp(0, 127)
                    as u8;
                let (action, feedback) = match draft.kind {
                    BulkMidiKind::Clear => (MidiAction::None, None),
                    BulkMidiKind::Note => {
                        let fb = draft.attach_feedback.then_some(FeedbackRule {
                            enabled: true,
                            source: FeedbackSource::IncomingMidiNote {
                                channel: draft.channel,
                                note: num,
                            },
                            target_mode: FeedbackTargetMode::LedColorSwitch,
                            on_color: draft.fb_on_color,
                            off_color: draft.fb_off_color,
                        });
                        (
                            MidiAction::Note {
                                channel: draft.channel,
                                note: num,
                                velocity: draft.velocity,
                                mode: draft.trigger_mode,
                            },
                            fb,
                        )
                    }
                    BulkMidiKind::ControlChange => {
                        let fb = draft.attach_feedback.then_some(FeedbackRule {
                            enabled: true,
                            source: FeedbackSource::IncomingMidiCc {
                                channel: draft.channel,
                                cc: num,
                            },
                            target_mode: FeedbackTargetMode::LedBrightness,
                            on_color: draft.fb_on_color,
                            off_color: draft.fb_off_color,
                        });
                        (
                            MidiAction::ControlChange {
                                channel: draft.channel,
                                cc: num,
                                min: draft.cc_min,
                                max: draft.cc_max,
                                mode: draft.cc_mode,
                            },
                            fb,
                        )
                    }
                    BulkMidiKind::ProgramChange => (
                        MidiAction::ProgramChange {
                            channel: draft.channel,
                            program: num,
                        },
                        None,
                    ),
                };

                if matches!(action, MidiAction::None) {
                    p.behaviour.bindings.retain(|b| {
                        !(b.component_id == *cid
                            && b.slot_id == *slot_id
                            && b.layer_id == layer_id
                            && b.modifier_id == modifier_id)
                    });
                } else {
                    p.behaviour.upsert_binding(ComponentBinding {
                        component_id: cid.clone(),
                        slot_id: slot_id.clone(),
                        layer_id: layer_id.clone(),
                        modifier_id: modifier_id.clone(),
                        action,
                        feedback,
                    });
                }
            }
        });
        self.status_banner = Some(format!(
            "Applied {} to {count} selected control(s)",
            draft.kind.label()
        ));
        count
    }

    /// Deterministically map playable computer keys (`Z..`, `A..`, `Q..`) to surface digital/pressure controls.
    pub fn sim_keyboard_bindings(
        &self,
    ) -> Vec<(egui::Key, &'static str, ComponentId, String, bool)> {
        let mut playable: Vec<(Vec2Mm, ComponentId, String, bool)> = Vec::new();
        for pl in &self.project.layout.placements {
            let Some(def) = self.project.layout.resolve_definition(
                &pl.component_id,
                &self.resolved.hardware,
                &self.registry,
            ) else {
                continue;
            };
            if let Some(slot) = def
                .capabilities
                .iter()
                .find(|c| matches!(c.kind, CapabilityKind::PressureSensor { .. }))
            {
                playable.push((
                    pl.position_mm,
                    pl.component_id.clone(),
                    slot.id.clone(),
                    true,
                ));
            } else if let Some(slot) = def
                .capabilities
                .iter()
                .find(|c| matches!(c.kind, CapabilityKind::DigitalInput { .. }))
                && !def
                    .capabilities
                    .iter()
                    .any(|c| matches!(c.kind, CapabilityKind::RotaryEncoder { .. }))
            {
                playable.push((
                    pl.position_mm,
                    pl.component_id.clone(),
                    slot.id.clone(),
                    false,
                ));
            }
        }
        // Sort bottom-row-first or top-to-bottom? Top-to-bottom rows, left-to-right feels super natural!
        playable.sort_by(|a, b| {
            let row_a = (a.0.y / 14.0).round() as i32;
            let row_b = (b.0.y / 14.0).round() as i32;
            row_a
                .cmp(&row_b)
                .then_with(|| a.0.x.total_cmp(&b.0.x))
                .then_with(|| a.1.cmp(&b.1))
        });

        SIM_KEY_LAYOUT
            .iter()
            .zip(playable)
            .map(|(&(key, lbl), (_, cid, slot, is_pressure))| (key, lbl, cid, slot, is_pressure))
            .collect()
    }

    pub fn place_imported_at(&mut self, id: ComponentId, pos_mm: Vec2Mm) {
        let snapped = if self.project.layout.snap_to_grid {
            pos_mm.snap_to_grid(self.project.layout.grid_pitch_mm)
        } else {
            pos_mm
        };
        let label = self
            .project
            .layout
            .resolve_label(&id, &self.resolved.hardware);
        self.apply_mutation(format!("Place {label}"), |p| {
            p.layout.place_imported_component(id.clone(), snapped);
        });
        self.selected_components = vec![id];
    }

    pub fn unplace_selection(&mut self) {
        if self.selected_components.is_empty() {
            return;
        }
        let ids = self.selected_components.clone();
        self.apply_mutation(format!("Unplace {} control(s)", ids.len()), |p| {
            p.unplace_or_delete_virtual(&ids);
        });
        self.selected_components.clear();
    }

    pub fn rotate_selection(&mut self, delta_deg: f32) {
        if self.selected_components.is_empty() {
            return;
        }
        let ids = self.selected_components.clone();
        self.apply_mutation(format!("Rotate {} control(s)", ids.len()), |proj| {
            for id in &ids {
                if let Some(pl) = proj.layout.placement_mut(id)
                    && !pl.locked
                {
                    pl.rotation_deg = (pl.rotation_deg + delta_deg).rem_euclid(360.0);
                    if matches!(pl.source, somatic_core::PlacementSource::PcbImported { .. }) {
                        pl.source = somatic_core::PlacementSource::Manual;
                    }
                }
            }
        });
    }

    pub fn nudge_selection(&mut self, delta_mm: Vec2Mm) {
        if self.selected_components.is_empty() {
            return;
        }
        let ids = self.selected_components.clone();
        self.apply_mutation("Nudge placements", |proj| {
            for id in &ids {
                if let Some(pl) = proj.layout.placement_mut(id)
                    && !pl.locked
                {
                    pl.position_mm = pl.position_mm + delta_mm;
                    if matches!(pl.source, somatic_core::PlacementSource::PcbImported { .. }) {
                        pl.source = somatic_core::PlacementSource::Manual;
                    }
                }
            }
        });
    }

    pub fn focus_tab(&mut self, tab: DockTab) {
        if let Some((surface, node, tab_idx)) = self.dock_state.find_tab(&tab) {
            self.dock_state.set_active_tab((surface, node, tab_idx));
        }
    }

    /// Feed a hardware or MIDI event into the headless `ControllerEngine` and dispatch its outputs.
    pub fn dispatch_engine_event(&mut self, event: HardwareEvent) {
        let outputs = self
            .engine
            .process_event(&self.project, &self.registry, event);
        self.handle_engine_outputs(outputs);
    }

    fn handle_engine_outputs(&mut self, outputs: Vec<ControllerOutput>) {
        for output in outputs {
            match output {
                ControllerOutput::Midi(ev) => {
                    let msg = engine_to_midi_msg(ev);
                    self.last_midi_summary = msg.to_string();
                    if let Err(err) = self.midi.send(msg) {
                        self.status_banner = Some(format!("MIDI send error: {err}"));
                    }
                }
                ControllerOutput::LayerChanged(lyr) => {
                    let lname = self
                        .project
                        .behaviour
                        .layers
                        .iter()
                        .find(|l| l.id == lyr)
                        .map(|l| l.name.as_str())
                        .unwrap_or(lyr.as_str());
                    self.last_midi_summary = format!("Layer -> {lname}");
                }
                ControllerOutput::ModifierChanged {
                    modifier_id,
                    active,
                } => {
                    let mname = self
                        .project
                        .behaviour
                        .modifiers
                        .iter()
                        .find(|m| m.id == modifier_id)
                        .map(|m| m.name.as_str())
                        .unwrap_or(modifier_id.as_str());
                    self.last_midi_summary =
                        format!("Mod {mname} {}", if active { "ON" } else { "OFF" });
                }
                ControllerOutput::SpatialTrigger {
                    origin_mm,
                    intensity,
                    source_component,
                    target_effect,
                } => {
                    self.led_runtime.push_trigger(
                        origin_mm,
                        intensity,
                        source_component,
                        target_effect,
                    );
                }
            }
        }
    }

    pub fn poll_midi_and_feedback(&mut self) {
        let incoming = self.midi.poll_incoming();
        for entry in incoming {
            self.last_midi_summary = entry.message.to_string();
            if let Some(ev) = midi_msg_to_engine(&entry.message) {
                self.dispatch_engine_event(HardwareEvent::IncomingMidi(ev));
            }
        }
    }

    pub fn active_layer_id(&self) -> LayerId {
        self.engine.active_layer.clone()
    }
}

fn natural_ref_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| -> (String, u32) {
        let digits_start = s
            .rfind(|c: char| !c.is_ascii_digit())
            .map(|i| i + 1)
            .unwrap_or(0);
        let prefix = s[..digits_start].to_ascii_lowercase();
        let num = s[digits_start..].parse::<u32>().unwrap_or(0);
        (prefix, num)
    };
    let (pa, na) = split(a);
    let (pb, nb) = split(b);
    pa.cmp(&pb).then_with(|| na.cmp(&nb)).then_with(|| a.cmp(b))
}

pub fn engine_to_midi_msg(ev: EngineMidiEvent) -> MidiMessage {
    match ev {
        EngineMidiEvent::NoteOn {
            channel,
            note,
            velocity,
        } => MidiMessage::NoteOn {
            channel,
            note,
            velocity,
        },
        EngineMidiEvent::NoteOff {
            channel,
            note,
            velocity,
        } => MidiMessage::NoteOff {
            channel,
            note,
            velocity,
        },
        EngineMidiEvent::ControlChange { channel, cc, value } => {
            MidiMessage::ControlChange { channel, cc, value }
        }
        EngineMidiEvent::ProgramChange { channel, program } => {
            MidiMessage::ProgramChange { channel, program }
        }
        EngineMidiEvent::PitchBend { channel, value } => MidiMessage::PitchBend { channel, value },
        EngineMidiEvent::PolyAftertouch {
            channel,
            note,
            pressure,
        } => MidiMessage::PolyAftertouch {
            channel,
            note,
            pressure,
        },
        EngineMidiEvent::ChannelPressure { channel, pressure } => {
            MidiMessage::ChannelPressure { channel, pressure }
        }
        EngineMidiEvent::SysEx(data) => MidiMessage::SysEx(data),
    }
}

pub fn midi_msg_to_engine(msg: &MidiMessage) -> Option<EngineMidiEvent> {
    match msg {
        MidiMessage::NoteOn {
            channel,
            note,
            velocity,
        } => Some(EngineMidiEvent::NoteOn {
            channel: *channel,
            note: *note,
            velocity: *velocity,
        }),
        MidiMessage::NoteOff {
            channel,
            note,
            velocity,
        } => Some(EngineMidiEvent::NoteOff {
            channel: *channel,
            note: *note,
            velocity: *velocity,
        }),
        MidiMessage::ControlChange { channel, cc, value } => Some(EngineMidiEvent::ControlChange {
            channel: *channel,
            cc: *cc,
            value: *value,
        }),
        MidiMessage::ProgramChange { channel, program } => Some(EngineMidiEvent::ProgramChange {
            channel: *channel,
            program: *program,
        }),
        MidiMessage::PitchBend { channel, value } => Some(EngineMidiEvent::PitchBend {
            channel: *channel,
            value: *value,
        }),
        MidiMessage::PolyAftertouch {
            channel,
            note,
            pressure,
        } => Some(EngineMidiEvent::PolyAftertouch {
            channel: *channel,
            note: *note,
            pressure: *pressure,
        }),
        MidiMessage::ChannelPressure { channel, pressure } => {
            Some(EngineMidiEvent::ChannelPressure {
                channel: *channel,
                pressure: *pressure,
            })
        }
        MidiMessage::SysEx(bytes) => Some(EngineMidiEvent::SysEx(bytes.clone())),
        _ => None,
    }
}

pub fn build_default_dock_state() -> DockState<DockTab> {
    let mut dock_state = DockState::new(vec![DockTab::Canvas, DockTab::Hardware]);
    let surface = dock_state.main_surface_mut();

    let [_left, center] = surface.split_left(NodeIndex::root(), 0.21, vec![DockTab::Components]);
    let [center, _right] =
        surface.split_right(center, 0.72, vec![DockTab::Inspector, DockTab::SpatialLed]);
    let [_center, _bottom] = surface.split_below(
        center,
        0.75,
        vec![DockTab::Diagnostics, DockTab::MidiMonitor],
    );

    dock_state
}
