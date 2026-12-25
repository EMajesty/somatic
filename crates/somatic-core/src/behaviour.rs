use crate::ids::{ComponentId, EffectId, LayerId, ModifierId};
use crate::library::ParamValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerDefinition {
    pub id: LayerId,
    pub name: String,
    pub color: [u8; 3],
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModifierDefinition {
    pub id: ModifierId,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerMode {
    Momentary,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CcMode {
    Absolute,
    RelativeTwosComp,
    RelativeBinaryOffset,
    MomentaryToggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerSwitchMode {
    Momentary,
    Toggle,
    Set,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MidiAction {
    None,
    Note {
        channel: u8,
        note: u8,
        velocity: u8,
        mode: TriggerMode,
    },
    ControlChange {
        channel: u8,
        cc: u8,
        min: u8,
        max: u8,
        mode: CcMode,
    },
    PitchBend {
        channel: u8,
    },
    ProgramChange {
        channel: u8,
        program: u8,
    },
    Aftertouch {
        channel: u8,
        note: Option<u8>,
    },
    SysEx {
        hex_template: String,
    },
    LayerSwitch {
        target_layer: LayerId,
        mode: LayerSwitchMode,
    },
    ModifierAction {
        modifier_id: ModifierId,
        mode: TriggerMode,
    },
}

impl MidiAction {
    pub fn summary(&self) -> String {
        match self {
            Self::None => "Unassigned".to_owned(),
            Self::Note {
                channel,
                note,
                velocity,
                ..
            } => format!("Ch{} Note {} (vel {})", channel, note, velocity),
            Self::ControlChange {
                channel,
                cc,
                min,
                max,
                mode,
            } => match mode {
                CcMode::Absolute => format!("Ch{} CC {} [{}..{}]", channel, cc, min, max),
                CcMode::RelativeTwosComp => format!("Ch{} CC {} (Rel 2's)", channel, cc),
                CcMode::RelativeBinaryOffset => format!("Ch{} CC {} (Rel Bin)", channel, cc),
                CcMode::MomentaryToggle => format!("Ch{} CC {} (Trig)", channel, cc),
            },
            Self::PitchBend { channel } => format!("Ch{} Pitch Bend", channel),
            Self::ProgramChange { channel, program } => format!("Ch{} PC {}", channel, program),
            Self::Aftertouch { channel, note } => match note {
                Some(n) => format!("Ch{} Poly AT {}", channel, n),
                None => format!("Ch{} Chan Pressure", channel),
            },
            Self::SysEx { hex_template } => format!("SysEx {}", hex_template),
            Self::LayerSwitch { target_layer, .. } => format!("Layer -> {}", target_layer),
            Self::ModifierAction { modifier_id, .. } => format!("Modifier {}", modifier_id),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum FeedbackSource {
    IncomingMidiCc { channel: u8, cc: u8 },
    IncomingMidiNote { channel: u8, note: u8 },
    LocalControlValue,
    ActiveLayerIndicator,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum FeedbackTargetMode {
    LedBrightness,
    LedColorSwitch,
    EncoderRingMeter,
    DisplayReadout { label: String },
    TriggerSpatialEffect { effect_id: EffectId },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedbackRule {
    pub enabled: bool,
    pub source: FeedbackSource,
    pub target_mode: FeedbackTargetMode,
    pub on_color: [u8; 3],
    pub off_color: [u8; 3],
}

impl Default for FeedbackRule {
    fn default() -> Self {
        Self {
            enabled: true,
            source: FeedbackSource::LocalControlValue,
            target_mode: FeedbackTargetMode::LedBrightness,
            on_color: [0, 212, 255],
            off_color: [20, 26, 36],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentBinding {
    pub component_id: ComponentId,
    pub slot_id: String,
    pub layer_id: LayerId,
    #[serde(default)]
    pub modifier_id: Option<ModifierId>,
    pub action: MidiAction,
    #[serde(default)]
    pub feedback: Option<FeedbackRule>,
}

/// Domain 3: Behaviour configuration (MIDI mappings, layers, modifiers, feedback, component params).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BehaviourConfig {
    pub layers: Vec<LayerDefinition>,
    pub modifiers: Vec<ModifierDefinition>,
    pub bindings: Vec<ComponentBinding>,
    #[serde(default)]
    pub param_overrides: BTreeMap<ComponentId, BTreeMap<String, ParamValue>>,
}

impl Default for BehaviourConfig {
    fn default() -> Self {
        Self {
            layers: vec![LayerDefinition {
                id: LayerId::new("layer_main"),
                name: "Main".to_owned(),
                color: [66, 184, 245],
                description: "Primary performance layer".to_owned(),
            }],
            modifiers: vec![ModifierDefinition {
                id: ModifierId::new("mod_shift"),
                name: "Shift".to_owned(),
                description: "Secondary parameter modifier".to_owned(),
            }],
            bindings: Vec::new(),
            param_overrides: BTreeMap::new(),
        }
    }
}

impl BehaviourConfig {
    pub fn find_binding(
        &self,
        component_id: &ComponentId,
        slot_id: &str,
        layer_id: &LayerId,
        modifier_id: Option<&ModifierId>,
    ) -> Option<&ComponentBinding> {
        self.bindings.iter().find(|b| {
            &b.component_id == component_id
                && b.slot_id == slot_id
                && &b.layer_id == layer_id
                && b.modifier_id.as_ref() == modifier_id
        })
    }

    /// Resolve effective binding with fallback: (layer + modifier) -> (layer + none) -> (base layer + none).
    pub fn resolve_binding(
        &self,
        component_id: &ComponentId,
        slot_id: &str,
        layer_id: &LayerId,
        modifier_id: Option<&ModifierId>,
    ) -> Option<&ComponentBinding> {
        if let Some(m) = modifier_id
            && let Some(b) = self.find_binding(component_id, slot_id, layer_id, Some(m))
        {
            return Some(b);
        }
        if let Some(b) = self.find_binding(component_id, slot_id, layer_id, None) {
            return Some(b);
        }
        if let Some(first_layer) = self.layers.first()
            && &first_layer.id != layer_id
        {
            return self.find_binding(component_id, slot_id, &first_layer.id, None);
        }
        None
    }

    pub fn upsert_binding(&mut self, binding: ComponentBinding) {
        if let Some(existing) = self.bindings.iter_mut().find(|b| {
            b.component_id == binding.component_id
                && b.slot_id == binding.slot_id
                && b.layer_id == binding.layer_id
                && b.modifier_id == binding.modifier_id
        }) {
            *existing = binding;
        } else {
            self.bindings.push(binding);
        }
    }

    pub fn get_param(&self, component_id: &ComponentId, key: &str) -> Option<&ParamValue> {
        self.param_overrides
            .get(component_id)
            .and_then(|map| map.get(key))
    }

    pub fn set_param(&mut self, component_id: ComponentId, key: String, value: ParamValue) {
        self.param_overrides
            .entry(component_id)
            .or_default()
            .insert(key, value);
    }

    pub fn remove_references_to_component(&mut self, id: &ComponentId) {
        self.bindings.retain(|b| &b.component_id != id);
        self.param_overrides.remove(id);
    }
}
