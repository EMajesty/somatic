use crate::behaviour::{
    CcMode, FeedbackSource, FeedbackTargetMode, LayerSwitchMode, MidiAction, TriggerMode,
};
use crate::geometry::Vec2Mm;
use crate::ids::{ComponentId, EffectId, LayerId, ModifierId};
use crate::library::{ComponentRegistry, ParamValue};
use crate::project::SomaticProject;
use std::collections::{BTreeMap, BTreeSet};

/// Framework-agnostic MIDI event produced or consumed by `ControllerEngine`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineMidiEvent {
    NoteOn { channel: u8, note: u8, velocity: u8 },
    NoteOff { channel: u8, note: u8, velocity: u8 },
    ControlChange { channel: u8, cc: u8, value: u8 },
    ProgramChange { channel: u8, program: u8 },
    PitchBend { channel: u8, value: u16 },
    PolyAftertouch { channel: u8, note: u8, pressure: u8 },
    ChannelPressure { channel: u8, pressure: u8 },
    SysEx(Vec<u8>),
}

/// Hardware or virtual control input event fed into `ControllerEngine`.
#[derive(Clone, Debug, PartialEq)]
pub enum HardwareEvent {
    DigitalChange {
        component_id: ComponentId,
        slot_id: String,
        pressed: bool,
    },
    AnalogChange {
        component_id: ComponentId,
        slot_id: String,
        raw_value: f32,
    },
    EncoderDelta {
        component_id: ComponentId,
        slot_id: String,
        steps: i16,
    },
    PressureChange {
        component_id: ComponentId,
        slot_id: String,
        force: f32,
    },
    IncomingMidi(EngineMidiEvent),
    Tick {
        dt_sec: f32,
    },
}

/// Output actions emitted by `ControllerEngine` (consumed by MIDI I/O, LED engine, or future firmware).
#[derive(Clone, Debug, PartialEq)]
pub enum ControllerOutput {
    Midi(EngineMidiEvent),
    LayerChanged(LayerId),
    ModifierChanged {
        modifier_id: ModifierId,
        active: bool,
    },
    SpatialTrigger {
        origin_mm: Vec2Mm,
        intensity: f32,
        source_component: Option<ComponentId>,
        target_effect: Option<EffectId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActiveNote {
    channel: u8,
    note: u8,
}

/// Headless, deterministic event-processing runtime engine suitable for both
/// desktop simulation and eventual embedded firmware code generation.
#[derive(Clone, Debug)]
pub struct ControllerEngine {
    pub active_layer: LayerId,
    layer_return_stack: Vec<(ComponentId, String, LayerId)>,
    pub active_modifiers: BTreeSet<ModifierId>,
    pub latched_toggles: BTreeSet<(ComponentId, String)>,
    active_notes: BTreeMap<(ComponentId, String), ActiveNote>,
    pressure_struck: BTreeSet<(ComponentId, String)>,
    pub control_values: BTreeMap<ComponentId, f32>,
    last_sent_cc: BTreeMap<(ComponentId, String), u8>,
    pub midi_cc_feedback: BTreeMap<(u8, u8), f32>,
    pub midi_note_feedback: BTreeMap<(u8, u8), f32>,
    pub time_sec: f32,
}

impl ControllerEngine {
    pub fn new(default_layer: LayerId) -> Self {
        Self {
            active_layer: default_layer,
            layer_return_stack: Vec::new(),
            active_modifiers: BTreeSet::new(),
            latched_toggles: BTreeSet::new(),
            active_notes: BTreeMap::new(),
            pressure_struck: BTreeSet::new(),
            control_values: BTreeMap::new(),
            last_sent_cc: BTreeMap::new(),
            midi_cc_feedback: BTreeMap::new(),
            midi_note_feedback: BTreeMap::new(),
            time_sec: 0.0,
        }
    }

    pub fn active_modifier(&self) -> Option<&ModifierId> {
        self.active_modifiers.iter().next()
    }

    pub fn set_active_layer(&mut self, layer_id: LayerId) {
        self.active_layer = layer_id;
    }

    /// Reliably release all currently active notes, latched toggles, pressure strikes,
    /// momentary layers, and modifiers (e.g., on mode exit, focus loss, or MIDI panic).
    pub fn release_all_inputs(&mut self) -> Vec<ControllerOutput> {
        let mut out = Vec::new();
        let active_notes = std::mem::take(&mut self.active_notes);
        for ((cid, _), note) in active_notes {
            self.control_values.insert(cid, 0.0);
            out.push(ControllerOutput::Midi(EngineMidiEvent::NoteOff {
                channel: note.channel,
                note: note.note,
                velocity: 0,
            }));
        }
        self.latched_toggles.clear();
        self.pressure_struck.clear();
        if let Some((_, _, first_prev)) = self.layer_return_stack.first().cloned() {
            self.layer_return_stack.clear();
            self.active_layer = first_prev.clone();
            out.push(ControllerOutput::LayerChanged(first_prev));
        }
        let mods: Vec<_> = self.active_modifiers.iter().cloned().collect();
        self.active_modifiers.clear();
        for modifier_id in mods {
            out.push(ControllerOutput::ModifierChanged {
                modifier_id,
                active: false,
            });
        }
        out
    }

    /// Number of currently held / latched notes tracked by the engine.
    pub fn active_note_count(&self) -> usize {
        self.active_notes.len()
    }

    /// Process one hardware/MIDI/tick event and return all emitted controller outputs.
    pub fn process_event(
        &mut self,
        project: &SomaticProject,
        registry: &ComponentRegistry,
        event: HardwareEvent,
    ) -> Vec<ControllerOutput> {
        let mut out = Vec::new();
        match event {
            HardwareEvent::Tick { dt_sec } => {
                self.time_sec += dt_sec.max(0.0);
            }
            HardwareEvent::DigitalChange {
                component_id,
                slot_id,
                pressed,
            } => {
                self.handle_digital(project, &component_id, &slot_id, pressed, &mut out);
            }
            HardwareEvent::AnalogChange {
                component_id,
                slot_id,
                raw_value,
            } => {
                self.handle_analog(
                    project,
                    registry,
                    &component_id,
                    &slot_id,
                    raw_value,
                    &mut out,
                );
            }
            HardwareEvent::EncoderDelta {
                component_id,
                slot_id,
                steps,
            } => {
                self.handle_encoder(project, registry, &component_id, &slot_id, steps, &mut out);
            }
            HardwareEvent::PressureChange {
                component_id,
                slot_id,
                force,
            } => {
                self.handle_pressure(project, registry, &component_id, &slot_id, force, &mut out);
            }
            HardwareEvent::IncomingMidi(msg) => {
                self.handle_incoming_midi(project, msg, &mut out);
            }
        }
        out
    }

    fn handle_digital(
        &mut self,
        project: &SomaticProject,
        component_id: &ComponentId,
        slot_id: &str,
        pressed: bool,
        out: &mut Vec<ControllerOutput>,
    ) {
        let key = (component_id.clone(), slot_id.to_owned());

        // On release, first check if this switch held a momentary layer switch or active note!
        if !pressed
            && let Some(pos) = self
                .layer_return_stack
                .iter()
                .rposition(|(c, s, _)| c == component_id && s == slot_id)
        {
            let (_, _, prev_layer) = self.layer_return_stack.remove(pos);
            self.active_layer = prev_layer.clone();
            self.control_values.insert(component_id.clone(), 0.0);
            out.push(ControllerOutput::LayerChanged(prev_layer));
            return;
        }

        let binding = project
            .behaviour
            .resolve_binding(
                component_id,
                slot_id,
                &self.active_layer,
                self.active_modifier(),
            )
            .cloned();

        let Some(binding) = binding else {
            // Still update local visual state & emit spatial trigger on press
            self.control_values
                .insert(component_id.clone(), if pressed { 1.0 } else { 0.0 });
            if pressed
                && let Some(pos) = project
                    .layout
                    .placement(component_id)
                    .map(|p| p.position_mm)
            {
                out.push(ControllerOutput::SpatialTrigger {
                    origin_mm: pos,
                    intensity: 0.9,
                    source_component: Some(component_id.clone()),
                    target_effect: None,
                });
            }
            return;
        };

        match binding.action {
            MidiAction::Note {
                channel,
                note,
                velocity,
                mode,
            } => match mode {
                TriggerMode::Momentary => {
                    if pressed {
                        self.control_values.insert(component_id.clone(), 1.0);
                        self.active_notes.insert(key, ActiveNote { channel, note });
                        out.push(ControllerOutput::Midi(EngineMidiEvent::NoteOn {
                            channel,
                            note,
                            velocity,
                        }));
                        self.push_component_trigger(project, component_id, 1.0, out);
                    } else {
                        self.control_values.insert(component_id.clone(), 0.0);
                        let (ch, n) = self
                            .active_notes
                            .remove(&key)
                            .map(|a| (a.channel, a.note))
                            .unwrap_or((channel, note));
                        out.push(ControllerOutput::Midi(EngineMidiEvent::NoteOff {
                            channel: ch,
                            note: n,
                            velocity: 0,
                        }));
                    }
                }
                TriggerMode::Toggle => {
                    if pressed {
                        if self.latched_toggles.remove(&key) {
                            self.control_values.insert(component_id.clone(), 0.0);
                            let (ch, n) = self
                                .active_notes
                                .remove(&key)
                                .map(|a| (a.channel, a.note))
                                .unwrap_or((channel, note));
                            out.push(ControllerOutput::Midi(EngineMidiEvent::NoteOff {
                                channel: ch,
                                note: n,
                                velocity: 0,
                            }));
                        } else {
                            self.latched_toggles.insert(key.clone());
                            self.control_values.insert(component_id.clone(), 1.0);
                            self.active_notes.insert(key, ActiveNote { channel, note });
                            out.push(ControllerOutput::Midi(EngineMidiEvent::NoteOn {
                                channel,
                                note,
                                velocity,
                            }));
                            self.push_component_trigger(project, component_id, 1.0, out);
                        }
                    }
                }
            },
            MidiAction::ControlChange {
                channel,
                cc,
                min,
                max,
                mode,
            } => {
                if mode == CcMode::MomentaryToggle {
                    if pressed {
                        let is_on = if self.latched_toggles.remove(&key) {
                            false
                        } else {
                            self.latched_toggles.insert(key);
                            true
                        };
                        self.control_values
                            .insert(component_id.clone(), if is_on { 1.0 } else { 0.0 });
                        out.push(ControllerOutput::Midi(EngineMidiEvent::ControlChange {
                            channel,
                            cc,
                            value: if is_on { max } else { min },
                        }));
                        if is_on {
                            self.push_component_trigger(project, component_id, 0.85, out);
                        }
                    }
                } else {
                    self.control_values
                        .insert(component_id.clone(), if pressed { 1.0 } else { 0.0 });
                    out.push(ControllerOutput::Midi(EngineMidiEvent::ControlChange {
                        channel,
                        cc,
                        value: if pressed { max } else { min },
                    }));
                    if pressed {
                        self.push_component_trigger(project, component_id, 0.85, out);
                    }
                }
            }
            MidiAction::ProgramChange { channel, program } => {
                if pressed {
                    self.control_values.insert(component_id.clone(), 1.0);
                    out.push(ControllerOutput::Midi(EngineMidiEvent::ProgramChange {
                        channel,
                        program,
                    }));
                    self.push_component_trigger(project, component_id, 0.8, out);
                } else {
                    self.control_values.insert(component_id.clone(), 0.0);
                }
            }
            MidiAction::LayerSwitch { target_layer, mode } => match mode {
                LayerSwitchMode::Momentary => {
                    if pressed && self.active_layer != target_layer {
                        let prev = self.active_layer.clone();
                        self.layer_return_stack.push((
                            component_id.clone(),
                            slot_id.to_owned(),
                            prev,
                        ));
                        self.active_layer = target_layer.clone();
                        self.control_values.insert(component_id.clone(), 1.0);
                        out.push(ControllerOutput::LayerChanged(target_layer));
                        self.push_component_trigger(project, component_id, 0.8, out);
                    }
                }
                LayerSwitchMode::Toggle => {
                    if pressed {
                        let next = if self.active_layer == target_layer {
                            project
                                .behaviour
                                .layers
                                .first()
                                .map(|l| l.id.clone())
                                .unwrap_or_else(|| target_layer.clone())
                        } else {
                            target_layer.clone()
                        };
                        let active = next == target_layer;
                        self.active_layer = next.clone();
                        self.control_values
                            .insert(component_id.clone(), if active { 1.0 } else { 0.0 });
                        out.push(ControllerOutput::LayerChanged(next));
                        self.push_component_trigger(project, component_id, 0.8, out);
                    }
                }
                LayerSwitchMode::Set => {
                    if pressed {
                        self.active_layer = target_layer.clone();
                        self.control_values.insert(component_id.clone(), 1.0);
                        out.push(ControllerOutput::LayerChanged(target_layer));
                        self.push_component_trigger(project, component_id, 0.8, out);
                    } else {
                        self.control_values.insert(component_id.clone(), 0.0);
                    }
                }
            },
            MidiAction::ModifierAction { modifier_id, mode } => match mode {
                TriggerMode::Momentary => {
                    if pressed {
                        self.active_modifiers.insert(modifier_id.clone());
                    } else {
                        self.active_modifiers.remove(&modifier_id);
                    }
                    self.control_values
                        .insert(component_id.clone(), if pressed { 1.0 } else { 0.0 });
                    out.push(ControllerOutput::ModifierChanged {
                        modifier_id,
                        active: pressed,
                    });
                    if pressed {
                        self.push_component_trigger(project, component_id, 0.75, out);
                    }
                }
                TriggerMode::Toggle => {
                    if pressed {
                        let active = if self.active_modifiers.remove(&modifier_id) {
                            false
                        } else {
                            self.active_modifiers.insert(modifier_id.clone());
                            true
                        };
                        self.control_values
                            .insert(component_id.clone(), if active { 1.0 } else { 0.0 });
                        out.push(ControllerOutput::ModifierChanged {
                            modifier_id,
                            active,
                        });
                        if active {
                            self.push_component_trigger(project, component_id, 0.75, out);
                        }
                    }
                }
            },
            MidiAction::SysEx { hex_template } if pressed => {
                let bytes = parse_sysex_template(&hex_template, 127);
                out.push(ControllerOutput::Midi(EngineMidiEvent::SysEx(bytes)));
            }
            _ => {}
        }
    }

    fn handle_analog(
        &mut self,
        project: &SomaticProject,
        registry: &ComponentRegistry,
        component_id: &ComponentId,
        slot_id: &str,
        raw_value: f32,
        out: &mut Vec<ControllerOutput>,
    ) {
        let shaped = shape_analog_value(project, registry, component_id, raw_value);
        self.control_values.insert(component_id.clone(), shaped);

        let Some(binding) = project.behaviour.resolve_binding(
            component_id,
            slot_id,
            &self.active_layer,
            self.active_modifier(),
        ) else {
            return;
        };

        let key = (component_id.clone(), slot_id.to_owned());
        match &binding.action {
            MidiAction::ControlChange {
                channel,
                cc,
                min,
                max,
                ..
            } => {
                let val = (*min as f32 + (*max as f32 - *min as f32) * shaped).round() as u8;
                if self.last_sent_cc.get(&key) != Some(&val) {
                    self.last_sent_cc.insert(key, val);
                    out.push(ControllerOutput::Midi(EngineMidiEvent::ControlChange {
                        channel: *channel,
                        cc: *cc,
                        value: val,
                    }));
                }
            }
            MidiAction::PitchBend { channel } => {
                let pb = (shaped * 16383.0).round() as u16;
                out.push(ControllerOutput::Midi(EngineMidiEvent::PitchBend {
                    channel: *channel,
                    value: pb,
                }));
            }
            MidiAction::Aftertouch { channel, note } => {
                let p = (shaped * 127.0).round() as u8;
                if let Some(n) = note {
                    out.push(ControllerOutput::Midi(EngineMidiEvent::PolyAftertouch {
                        channel: *channel,
                        note: *n,
                        pressure: p,
                    }));
                } else {
                    out.push(ControllerOutput::Midi(EngineMidiEvent::ChannelPressure {
                        channel: *channel,
                        pressure: p,
                    }));
                }
            }
            _ => {}
        }
    }

    fn handle_encoder(
        &mut self,
        project: &SomaticProject,
        registry: &ComponentRegistry,
        component_id: &ComponentId,
        slot_id: &str,
        steps: i16,
        out: &mut Vec<ControllerOutput>,
    ) {
        if steps == 0 {
            return;
        }
        let invert = get_bool_param(project, registry, component_id, "invert_direction", false);
        let dir_steps = if invert { -steps } else { steps };

        let cur = self
            .control_values
            .get(component_id)
            .copied()
            .unwrap_or(0.5);
        let next = (cur + dir_steps as f32 / 64.0).clamp(0.0, 1.0);
        self.control_values.insert(component_id.clone(), next);

        let Some(binding) = project.behaviour.resolve_binding(
            component_id,
            slot_id,
            &self.active_layer,
            self.active_modifier(),
        ) else {
            return;
        };

        if let MidiAction::ControlChange {
            channel,
            cc,
            min,
            max,
            mode,
        } = &binding.action
        {
            let value = match mode {
                CcMode::Absolute | CcMode::MomentaryToggle => {
                    (*min as f32 + (*max as f32 - *min as f32) * next).round() as u8
                }
                CcMode::RelativeTwosComp => {
                    let clamped = dir_steps.clamp(-63, 63);
                    if clamped >= 0 {
                        clamped as u8
                    } else {
                        (128 + clamped) as u8
                    }
                }
                CcMode::RelativeBinaryOffset => {
                    let clamped = dir_steps.clamp(-63, 63);
                    (64 + clamped) as u8
                }
            };
            out.push(ControllerOutput::Midi(EngineMidiEvent::ControlChange {
                channel: *channel,
                cc: *cc,
                value,
            }));
        }
    }

    fn handle_pressure(
        &mut self,
        project: &SomaticProject,
        registry: &ComponentRegistry,
        component_id: &ComponentId,
        slot_id: &str,
        force: f32,
        out: &mut Vec<ControllerOutput>,
    ) {
        let force = force.clamp(0.0, 1.0);
        self.control_values.insert(component_id.clone(), force);

        let threshold = get_float_param(project, registry, component_id, "threshold", 0.08);
        let release_threshold = (threshold * 0.6).max(0.01);
        let vel_curve = get_enum_param(project, registry, component_id, "velocity_curve", "soft");
        let poly_at = get_bool_param(project, registry, component_id, "poly_aftertouch", true);
        let key = (component_id.clone(), slot_id.to_owned());

        let Some(binding) = project
            .behaviour
            .resolve_binding(
                component_id,
                slot_id,
                &self.active_layer,
                self.active_modifier(),
            )
            .cloned()
        else {
            if force >= threshold && self.pressure_struck.insert(key.clone()) {
                self.push_component_trigger(project, component_id, force, out);
            } else if force < release_threshold {
                self.pressure_struck.remove(&key);
            }
            return;
        };

        if let MidiAction::Note {
            channel,
            note,
            velocity,
            ..
        } = binding.action
        {
            if !self.pressure_struck.contains(&key) {
                if force >= threshold {
                    self.pressure_struck.insert(key.clone());
                    let shaped = apply_curve(&vel_curve, force);
                    let vel = ((velocity as f32) * shaped).clamp(1.0, 127.0).round() as u8;
                    self.active_notes.insert(key, ActiveNote { channel, note });
                    out.push(ControllerOutput::Midi(EngineMidiEvent::NoteOn {
                        channel,
                        note,
                        velocity: vel,
                    }));
                    self.push_component_trigger(project, component_id, shaped, out);
                }
            } else if force < release_threshold {
                self.pressure_struck.remove(&key);
                let (ch, n) = self
                    .active_notes
                    .remove(&key)
                    .map(|a| (a.channel, a.note))
                    .unwrap_or((channel, note));
                out.push(ControllerOutput::Midi(EngineMidiEvent::NoteOff {
                    channel: ch,
                    note: n,
                    velocity: 0,
                }));
            } else if poly_at {
                let (ch, n) = self
                    .active_notes
                    .get(&key)
                    .map(|a| (a.channel, a.note))
                    .unwrap_or((channel, note));
                let pressure = (force * 127.0).round() as u8;
                out.push(ControllerOutput::Midi(EngineMidiEvent::PolyAftertouch {
                    channel: ch,
                    note: n,
                    pressure,
                }));
            }
        }
    }

    fn handle_incoming_midi(
        &mut self,
        project: &SomaticProject,
        msg: EngineMidiEvent,
        out: &mut Vec<ControllerOutput>,
    ) {
        match msg {
            EngineMidiEvent::ControlChange { channel, cc, value } => {
                let norm = value as f32 / 127.0;
                self.midi_cc_feedback.insert((channel, cc), norm);
                for b in &project.behaviour.bindings {
                    if let Some(ref fb) = b.feedback
                        && fb.enabled
                        && matches!(
                            fb.source,
                            FeedbackSource::IncomingMidiCc {
                                channel: c,
                                cc: num
                            } if c == channel && num == cc
                        )
                        && let FeedbackTargetMode::TriggerSpatialEffect { ref effect_id } =
                            fb.target_mode
                        && let Some(pos) = project
                            .layout
                            .placement(&b.component_id)
                            .map(|p| p.position_mm)
                    {
                        out.push(ControllerOutput::SpatialTrigger {
                            origin_mm: pos,
                            intensity: norm,
                            source_component: Some(b.component_id.clone()),
                            target_effect: Some(effect_id.clone()),
                        });
                    }
                }
            }
            EngineMidiEvent::NoteOn {
                channel,
                note,
                velocity,
            } => {
                let norm = velocity as f32 / 127.0;
                self.midi_note_feedback.insert((channel, note), norm);
                for b in &project.behaviour.bindings {
                    let matches_action = matches!(
                        b.action,
                        MidiAction::Note {
                            channel: c,
                            note: n,
                            ..
                        } if c == channel && n == note
                    );
                    let matches_fb = b.feedback.as_ref().is_some_and(|fb| {
                        fb.enabled
                            && matches!(
                                fb.source,
                                FeedbackSource::IncomingMidiNote {
                                    channel: c,
                                    note: n
                                } if c == channel && n == note
                            )
                    });
                    if (matches_action || matches_fb)
                        && let Some(pos) = project
                            .layout
                            .placement(&b.component_id)
                            .map(|p| p.position_mm)
                    {
                        let target_effect = b.feedback.as_ref().and_then(|fb| {
                            if let FeedbackTargetMode::TriggerSpatialEffect { ref effect_id } =
                                fb.target_mode
                            {
                                Some(effect_id.clone())
                            } else {
                                None
                            }
                        });
                        out.push(ControllerOutput::SpatialTrigger {
                            origin_mm: pos,
                            intensity: norm,
                            source_component: Some(b.component_id.clone()),
                            target_effect,
                        });
                    }
                }
            }
            EngineMidiEvent::NoteOff { channel, note, .. } => {
                self.midi_note_feedback.insert((channel, note), 0.0);
            }
            _ => {}
        }
    }

    fn push_component_trigger(
        &self,
        project: &SomaticProject,
        component_id: &ComponentId,
        intensity: f32,
        out: &mut Vec<ControllerOutput>,
    ) {
        if let Some(pos) = project
            .layout
            .placement(component_id)
            .map(|p| p.position_mm)
        {
            out.push(ControllerOutput::SpatialTrigger {
                origin_mm: pos,
                intensity,
                source_component: Some(component_id.clone()),
                target_effect: None,
            });
        }
    }
}

fn shape_analog_value(
    project: &SomaticProject,
    registry: &ComponentRegistry,
    component_id: &ComponentId,
    raw: f32,
) -> f32 {
    let mut v = raw.clamp(0.0, 1.0);
    let deadzone_pct = get_float_param(project, registry, component_id, "deadzone_pct", 0.0);
    let dz = (deadzone_pct / 100.0).clamp(0.0, 0.25);
    if dz > 0.0 {
        if v <= dz {
            v = 0.0;
        } else if v >= 1.0 - dz {
            v = 1.0;
        } else {
            v = (v - dz) / (1.0 - 2.0 * dz);
        }
    }
    if get_bool_param(project, registry, component_id, "invert", false) {
        v = 1.0 - v;
    }
    let curve = get_enum_param(project, registry, component_id, "curve", "linear");
    apply_curve(&curve, v).clamp(0.0, 1.0)
}

fn apply_curve(curve: &str, v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    match curve {
        "logarithmic" | "soft" => v.sqrt(),
        "exponential" | "hard" => v * v,
        "s_curve" => v * v * (3.0 - 2.0 * v),
        _ => v,
    }
}

fn get_float_param(
    project: &SomaticProject,
    registry: &ComponentRegistry,
    cid: &ComponentId,
    key: &str,
    fallback: f32,
) -> f32 {
    if let Some(ParamValue::Float(v)) = project.behaviour.get_param(cid, key) {
        return *v;
    }
    if let Some(def) = project
        .layout
        .resolve_definition_in_system(cid, &project.system, registry)
        && let Some(ParamValue::Float(v)) = def.default_param(key)
    {
        return *v;
    }
    fallback
}

fn get_bool_param(
    project: &SomaticProject,
    registry: &ComponentRegistry,
    cid: &ComponentId,
    key: &str,
    fallback: bool,
) -> bool {
    if let Some(ParamValue::Bool(v)) = project.behaviour.get_param(cid, key) {
        return *v;
    }
    if let Some(def) = project
        .layout
        .resolve_definition_in_system(cid, &project.system, registry)
        && let Some(ParamValue::Bool(v)) = def.default_param(key)
    {
        return *v;
    }
    fallback
}

fn get_enum_param(
    project: &SomaticProject,
    registry: &ComponentRegistry,
    cid: &ComponentId,
    key: &str,
    fallback: &str,
) -> String {
    if let Some(ParamValue::Enum(v)) = project.behaviour.get_param(cid, key) {
        return v.clone();
    }
    if let Some(def) = project
        .layout
        .resolve_definition_in_system(cid, &project.system, registry)
        && let Some(ParamValue::Enum(v)) = def.default_param(key)
    {
        return v.clone();
    }
    fallback.to_owned()
}

fn parse_sysex_template(template: &str, val: u8) -> Vec<u8> {
    template
        .split_whitespace()
        .filter_map(|tok| {
            if tok.eq_ignore_ascii_case("$VAL") {
                Some(val & 0x7F)
            } else {
                u8::from_str_radix(tok.trim_start_matches("0x"), 16).ok()
            }
        })
        .collect()
}
