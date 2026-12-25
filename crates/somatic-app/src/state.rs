use egui_dock::{DockState, NodeIndex};
use somatic_core::{
    BoardDesignId, BoardInstanceId, ComponentId, ComponentRegistry, ControllerEngine,
    ControllerOutput, DerivedTopology, EngineMidiEvent, HardwareEvent, HarnessPinMapping, History,
    LayerId, PcbImportPlan, ResolvedSystemHardware, SchematicReimportPlan, SomaticProject,
    SpatialLedRuntimeState, ValidationReport, Vec2Mm, apply_pcb_import, apply_schematic_reimport,
    validate_project,
};
use somatic_integrations::HardwareLearnSession;
use somatic_kicad::{KicadCli, build_kicad_example_project};
use somatic_midi::{MidiManager, MidiMessage};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockTab {
    Components,
    Canvas,
    Hardware,
    Inspector,
    SpatialLed,
    Diagnostics,
    MidiMonitor,
    Integrations,
}

impl DockTab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Components => "Imported Components",
            Self::Canvas => "Surface Layout",
            Self::Hardware => "Derived Hardware",
            Self::Inspector => "Inspector",
            Self::SpatialLed => "Spatial LED FX",
            Self::Diagnostics => "Diagnostics & ERC",
            Self::MidiMonitor => "MIDI Monitor",
            Self::Integrations => "IR & Learn",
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
    SimulatingAnalog {
        component_id: ComponentId,
        slot_id: String,
        start_screen_y: f32,
        start_value: f32,
    },
    SimulatingEncoder {
        component_id: ComponentId,
        slot_id: String,
        last_screen_y: f32,
        accum_px: f32,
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
    pub show_pcb_assemblies: bool,
    pub show_pcb_ics: bool,
    pub show_led_preview: bool,
    pub show_labels: bool,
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
            show_pcb_assemblies: true,
            show_pcb_ics: true,
            show_led_preview: true,
            show_labels: true,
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
    pub engine: ControllerEngine,
    pub led_runtime: SpatialLedRuntimeState,
    pub selected_effect: Option<somatic_core::EffectId>,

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
    pub last_midi_summary: String,

    pub learn_session: HardwareLearnSession,
    pub ir_preview_cache: Option<String>,

    pub status_banner: Option<String>,
    pub last_frame_time: Option<f64>,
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
        // Seed continuous control visual defaults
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
            harness_draft: HarnessDraft {
                name: "Ribbon Cable".to_owned(),
                ..Default::default()
            },
            engine,
            led_runtime: SpatialLedRuntimeState::default(),
            selected_effect,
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
            last_midi_summary: "Ready".to_owned(),
            learn_session: HardwareLearnSession::default(),
            ir_preview_cache: None,
            status_banner: Some(
                "Loaded reference KiCad project: Somatic M1 (RP2040 + 74HC165 + WS2812B + 2 PCBs)"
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
        self.ir_preview_cache = None;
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
            self.ir_preview_cache = None;
            self.revalidate();
            self.status_banner = Some("Undo applied".to_owned());
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo(self.project.clone()) {
            self.project = next;
            self.dirty = true;
            self.ir_preview_cache = None;
            self.revalidate();
            self.status_banner = Some("Redo applied".to_owned());
        }
    }

    pub fn load_project(&mut self, project: SomaticProject, path: Option<PathBuf>) {
        self.project = project;
        self.history.clear();
        self.current_file = path;
        self.dirty = false;
        self.selected_components.clear();
        self.engine =
            ControllerEngine::new(self.project.runtime.device_prefs.default_layer.clone());
        self.selected_effect = self.project.runtime.effects.first().map(|e| e.id.clone());
        self.viewport.fit_requested = true;
        self.ir_preview_cache = None;
        self.revalidate();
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
        let before = self.project.clone();
        apply_pcb_import(&mut self.project, plan, overwrite_manual);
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
        let link = somatic_core::HarnessLink {
            id: somatic_core::HarnessId::generate(),
            name: if self.harness_draft.name.trim().is_empty() {
                format!(
                    "{}.{} <-> {}.{}",
                    fi.0, self.harness_draft.from_connector, ti.0, self.harness_draft.to_connector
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
        self.apply_mutation(format!("Add harness '{}'", link.name), |p| {
            p.system.harness_links.push(link);
        });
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
                    self.last_midi_summary =
                        format!("Mod {} {}", modifier_id, if active { "ON" } else { "OFF" });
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
            if let Some(ch) = entry.message.channel() {
                let _ = self.learn_session.feed_event(
                    somatic_integrations::HardwareLearnEvent::MidiActivity {
                        channel: ch,
                        summary: entry.message.to_string(),
                    },
                );
            }
            if let Some(ev) = midi_msg_to_engine(&entry.message) {
                self.dispatch_engine_event(HardwareEvent::IncomingMidi(ev));
            }
        }
    }

    pub fn active_layer_id(&self) -> LayerId {
        self.engine.active_layer.clone()
    }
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

    let [_left, center] = surface.split_left(NodeIndex::root(), 0.20, vec![DockTab::Components]);
    let [center, _right] =
        surface.split_right(center, 0.73, vec![DockTab::Inspector, DockTab::SpatialLed]);
    let [_center, _bottom] = surface.split_below(
        center,
        0.74,
        vec![
            DockTab::Diagnostics,
            DockTab::MidiMonitor,
            DockTab::Integrations,
        ],
    );

    dock_state
}
