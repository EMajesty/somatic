use egui_dock::{DockState, NodeIndex};
use somatic_core::{
    ComponentId, ComponentInstance, ComponentRegistry, DefinitionId, EffectId, HardwareNodeId,
    History, LayerId, ModifierId, SomaticProject, SpatialLedRuntimeState, ValidationReport, Vec2Mm,
    build_example_somatic_m1, validate_project,
};
use somatic_integrations::{CadImportPreview, HardwareLearnSession};
use somatic_midi::{MidiManager, MidiMessage};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockTab {
    Library,
    Canvas,
    Topology,
    Inspector,
    SpatialLed,
    Diagnostics,
    MidiMonitor,
    Integrations,
}

impl DockTab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Library => "Component Library",
            Self::Canvas => "Physical Layout",
            Self::Topology => "Hardware Topology",
            Self::Inspector => "Inspector",
            Self::SpatialLed => "Spatial LED FX",
            Self::Diagnostics => "Diagnostics",
            Self::MidiMonitor => "MIDI Monitor",
            Self::Integrations => "Integrations & IR",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMode {
    Design,
    Simulate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopologySubTab {
    Schematic,
    Pins,
    Buses,
    Matrices,
    DaisyChains,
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
    SimulatingControl {
        component_id: ComponentId,
        start_screen_y: f32,
        start_value: f32,
    },
}

#[derive(Clone, Debug)]
pub struct CanvasViewport {
    pub pan_mm: Vec2Mm,
    pub zoom_px_per_mm: f32,
    pub show_pcb_layer: bool,
    pub show_led_preview: bool,
    pub show_labels: bool,
    pub show_groups: bool,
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
            show_pcb_layer: true,
            show_led_preview: true,
            show_labels: true,
            show_groups: true,
            show_dimensions: true,
            cursor_mm: None,
            drag: CanvasDragState::None,
            active_guides: Vec::new(),
            fit_requested: true,
        }
    }
}

pub struct SomaticApp {
    pub project: SomaticProject,
    pub registry: ComponentRegistry,
    pub history: History<SomaticProject>,
    pub current_file: Option<PathBuf>,
    pub dirty: bool,

    pub dock_state: DockState<DockTab>,
    pub workspace_mode: WorkspaceMode,
    pub viewport: CanvasViewport,

    pub selected_components: Vec<ComponentId>,
    pub clipboard: Vec<ComponentInstance>,
    pub active_layer: LayerId,
    pub active_modifier: Option<ModifierId>,

    pub led_runtime: SpatialLedRuntimeState,
    pub selected_effect: Option<EffectId>,

    pub topology_subtab: TopologySubTab,
    pub selected_topology_node: Option<HardwareNodeId>,
    pub topology_pan: egui::Vec2,

    pub library_search: String,
    pub library_category_filter: Option<somatic_core::ComponentCategory>,
    pub dragging_library_def: Option<DefinitionId>,
    pub composite_name_input: String,
    pub show_composite_modal: bool,

    pub validation: ValidationReport,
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
    pub kicad_preview: Option<CadImportPreview>,

    pub status_banner: Option<String>,
    pub last_frame_time: Option<f64>,
}

impl SomaticApp {
    pub fn new() -> Self {
        let project = build_example_somatic_m1();
        let mut registry = ComponentRegistry::with_builtins();
        registry.load_custom_definitions(&project.custom_definitions);
        let validation = validate_project(&project, &registry);
        let active_layer = project.runtime.device_prefs.default_layer.clone();
        let selected_effect = project.runtime.effects.first().map(|e| e.id.clone());
        let selected_topology_node = project.topology.nodes.first().map(|n| n.id.clone());

        let mut led_runtime = SpatialLedRuntimeState {
            active_layer: active_layer.clone(),
            ..Default::default()
        };
        // Seed initial control values so encoder rings & faders look alive immediately
        for (i, cid) in ["cmp_enc_01", "cmp_enc_02", "cmp_enc_03", "cmp_enc_04"]
            .iter()
            .enumerate()
        {
            led_runtime
                .control_values
                .insert(ComponentId::new(*cid), 0.35 + i as f32 * 0.18);
        }
        for (i, cid) in ["cmp_fdr_01", "cmp_fdr_02", "cmp_fdr_03", "cmp_fdr_04"]
            .iter()
            .enumerate()
        {
            led_runtime
                .control_values
                .insert(ComponentId::new(*cid), 0.72 - i as f32 * 0.12);
        }
        for (i, cid) in ["cmp_pot_01", "cmp_pot_02", "cmp_pot_03", "cmp_pot_04"]
            .iter()
            .enumerate()
        {
            led_runtime
                .control_values
                .insert(ComponentId::new(*cid), 0.25 + i as f32 * 0.17);
        }

        Self {
            project,
            registry,
            history: History::new(100),
            current_file: None,
            dirty: false,
            dock_state: build_default_dock_state(),
            workspace_mode: WorkspaceMode::Design,
            viewport: CanvasViewport::default(),
            selected_components: vec![ComponentId::new("cmp_pad_01")],
            clipboard: Vec::new(),
            active_layer,
            active_modifier: None,
            led_runtime,
            selected_effect,
            topology_subtab: TopologySubTab::Schematic,
            selected_topology_node,
            topology_pan: egui::Vec2::ZERO,
            library_search: String::new(),
            library_category_filter: None,
            dragging_library_def: None,
            composite_name_input: "Custom Composite".to_owned(),
            show_composite_modal: false,
            validation,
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
            kicad_preview: None,
            status_banner: Some(
                "Loaded reference project: Somatic M1 — Hybrid Performance Controller".to_owned(),
            ),
            last_frame_time: None,
        }
    }

    pub fn revalidate(&mut self) {
        self.validation = validate_project(&self.project, &self.registry);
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
            self.rebuild_registry();
            self.dirty = true;
            self.ir_preview_cache = None;
            self.revalidate();
            self.status_banner = Some("Undo applied".to_owned());
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo(self.project.clone()) {
            self.project = next;
            self.rebuild_registry();
            self.dirty = true;
            self.ir_preview_cache = None;
            self.revalidate();
            self.status_banner = Some("Redo applied".to_owned());
        }
    }

    pub fn rebuild_registry(&mut self) {
        self.registry = ComponentRegistry::with_builtins();
        self.registry
            .load_custom_definitions(&self.project.custom_definitions);
    }

    pub fn load_project(&mut self, project: SomaticProject, path: Option<PathBuf>) {
        self.project = project;
        self.rebuild_registry();
        self.history.clear();
        self.current_file = path;
        self.dirty = false;
        self.selected_components.clear();
        self.active_layer = self.project.runtime.device_prefs.default_layer.clone();
        self.led_runtime.active_layer = self.active_layer.clone();
        self.selected_effect = self.project.runtime.effects.first().map(|e| e.id.clone());
        self.selected_topology_node = self.project.topology.nodes.first().map(|n| n.id.clone());
        self.viewport.fit_requested = true;
        self.ir_preview_cache = None;
        self.revalidate();
    }

    pub fn place_component_at(&mut self, def_id: DefinitionId, pos_mm: Vec2Mm) {
        let snapped = if self.project.layout.snap_to_grid {
            pos_mm.snap_to_grid(self.project.layout.grid_pitch_mm)
        } else {
            pos_mm
        };
        let short_name = self
            .registry
            .get(&def_id)
            .map(|d| d.short_name.clone())
            .unwrap_or_else(|| "CMP".to_owned());
        let name = self.project.layout.next_default_name(&short_name);
        let before = self.project.clone();
        let new_id = self
            .project
            .layout
            .add_component(def_id, name.clone(), snapped);
        self.record_edit(format!("Add {name}"), before);
        self.selected_components = vec![new_id];
    }

    pub fn duplicate_selection(&mut self) {
        if self.selected_components.is_empty() {
            return;
        }
        let ids = self.selected_components.clone();
        let step = self.project.layout.grid_pitch_mm.max(10.0);
        let before = self.project.clone();
        let created = self
            .project
            .layout
            .duplicate_components(&ids, Vec2Mm::new(step, step));
        if !created.is_empty() {
            self.record_edit(format!("Duplicate {} item(s)", created.len()), before);
            self.selected_components = created;
        }
    }

    pub fn delete_selection(&mut self) {
        if self.selected_components.is_empty() {
            return;
        }
        let ids = self.selected_components.clone();
        let before = self.project.clone();
        self.project.delete_components(&ids);
        self.record_edit(format!("Delete {} component(s)", ids.len()), before);
        self.selected_components.clear();
    }

    pub fn rotate_selection(&mut self, delta_deg: f32) {
        if self.selected_components.is_empty() {
            return;
        }
        let ids = self.selected_components.clone();
        self.apply_mutation(format!("Rotate {} component(s)", ids.len()), |proj| {
            for id in &ids {
                if let Some(c) = proj.layout.component_mut(id)
                    && !c.locked
                {
                    c.rotation_deg = (c.rotation_deg + delta_deg).rem_euclid(360.0);
                }
            }
        });
    }

    pub fn nudge_selection(&mut self, delta_mm: Vec2Mm) {
        if self.selected_components.is_empty() {
            return;
        }
        let ids = self.selected_components.clone();
        self.apply_mutation("Nudge components", |proj| {
            for id in &ids {
                if let Some(c) = proj.layout.component_mut(id)
                    && !c.locked
                {
                    c.position_mm = c.position_mm + delta_mm;
                }
            }
        });
    }

    pub fn copy_selection(&mut self) {
        self.clipboard = self
            .project
            .layout
            .components
            .iter()
            .filter(|c| self.selected_components.contains(&c.id))
            .cloned()
            .collect();
        if !self.clipboard.is_empty() {
            self.status_banner = Some(format!("Copied {} component(s)", self.clipboard.len()));
        }
    }

    pub fn paste_clipboard(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let offset = Vec2Mm::new(10.0, 10.0);
        let before = self.project.clone();
        let mut created = Vec::new();
        for item in self.clipboard.clone() {
            let new_id = ComponentId::generate();
            let base = item
                .name
                .trim_end_matches(|ch: char| ch.is_ascii_digit() || ch == '_');
            let prefix = if base.is_empty() { &item.name } else { base };
            let name = self.project.layout.next_default_name(prefix);
            self.project.layout.components.push(ComponentInstance {
                id: new_id.clone(),
                definition_id: item.definition_id,
                name,
                position_mm: item.position_mm + offset,
                rotation_deg: item.rotation_deg,
                locked: false,
                group_id: None,
                notes: item.notes,
            });
            created.push(new_id);
        }
        self.record_edit(format!("Paste {} component(s)", created.len()), before);
        self.selected_components = created;
    }

    pub fn focus_tab(&mut self, tab: DockTab) {
        if let Some((surface, node, tab_idx)) = self.dock_state.find_tab(&tab) {
            self.dock_state.set_active_tab((surface, node, tab_idx));
        }
    }

    pub fn emit_simulated_midi(&mut self, msg: MidiMessage, source_component: Option<ComponentId>) {
        self.last_midi_summary = msg.to_string();
        if let Err(err) = self.midi.send(msg.clone()) {
            self.status_banner = Some(format!("MIDI send error: {err}"));
        }
        if let Some(cid) = source_component
            && let Some(comp) = self.project.layout.component(&cid)
        {
            self.led_runtime
                .push_trigger(comp.position_mm, 1.0, Some(cid), None);
        }
    }

    pub fn poll_midi_and_feedback(&mut self) {
        let incoming = self.midi.poll_incoming();
        for entry in incoming {
            self.last_midi_summary = entry.message.to_string();
            match &entry.message {
                MidiMessage::ControlChange { channel, cc, value } => {
                    self.led_runtime
                        .midi_cc_values
                        .insert((*channel, *cc), *value as f32 / 127.0);
                    let _ = self.learn_session.feed_event(
                        somatic_integrations::HardwareLearnEvent::MidiActivity {
                            channel: *channel,
                            summary: entry.message.to_string(),
                        },
                    );
                }
                MidiMessage::NoteOn {
                    channel,
                    note,
                    velocity,
                } => {
                    let norm = *velocity as f32 / 127.0;
                    self.led_runtime
                        .midi_note_values
                        .insert((*channel, *note), norm);
                    // Trigger spatial ripple at any component mapped to this note
                    let positions: Vec<(ComponentId, Vec2Mm)> = self
                        .project
                        .behaviour
                        .bindings
                        .iter()
                        .filter(|b| {
                            matches!(
                                b.action,
                                somatic_core::MidiAction::Note {
                                    channel: c,
                                    note: n,
                                    ..
                                } if c == *channel && n == *note
                            )
                        })
                        .filter_map(|b| {
                            self.project
                                .layout
                                .component(&b.component_id)
                                .map(|c| (b.component_id.clone(), c.position_mm))
                        })
                        .collect();
                    for (cid, pos) in positions {
                        self.led_runtime.push_trigger(pos, norm, Some(cid), None);
                    }
                    let _ = self.learn_session.feed_event(
                        somatic_integrations::HardwareLearnEvent::MidiActivity {
                            channel: *channel,
                            summary: entry.message.to_string(),
                        },
                    );
                }
                MidiMessage::NoteOff { channel, note, .. } => {
                    self.led_runtime
                        .midi_note_values
                        .insert((*channel, *note), 0.0);
                }
                _ => {}
            }
        }
    }
}

pub fn build_default_dock_state() -> DockState<DockTab> {
    let mut dock_state = DockState::new(vec![DockTab::Canvas, DockTab::Topology]);
    let surface = dock_state.main_surface_mut();

    let [_left, center] = surface.split_left(NodeIndex::root(), 0.17, vec![DockTab::Library]);
    let [center, _right] =
        surface.split_right(center, 0.74, vec![DockTab::Inspector, DockTab::SpatialLed]);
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
