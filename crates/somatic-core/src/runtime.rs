use crate::geometry::Vec2Mm;
use crate::ids::{ComponentId, EffectId, GroupId, LayerId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    Add,
    Alpha,
    Screen,
    Multiply,
}

impl BlendMode {
    pub const ALL: [Self; 4] = [Self::Add, Self::Alpha, Self::Screen, Self::Multiply];

    pub fn label(self) -> &'static str {
        match self {
            Self::Add => "Additive",
            Self::Alpha => "Alpha Over",
            Self::Screen => "Screen",
            Self::Multiply => "Multiply",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Waveform {
    Sine,
    Triangle,
    Sawtooth,
    Pulse,
}

impl Waveform {
    pub const ALL: [Self; 4] = [Self::Sine, Self::Triangle, Self::Sawtooth, Self::Pulse];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sine => "Sine",
            Self::Triangle => "Triangle",
            Self::Sawtooth => "Sawtooth",
            Self::Pulse => "Pulse",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientShape {
    Linear,
    Radial,
    Conical,
}

impl GradientShape {
    pub const ALL: [Self; 3] = [Self::Linear, Self::Radial, Self::Conical];

    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Radial => "Radial",
            Self::Conical => "Conical",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorStop {
    pub position: f32,
    pub color: [u8; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "trigger", rename_all = "snake_case")]
pub enum EffectTrigger {
    Continuous,
    OnMidiNote {
        channel: Option<u8>,
        note: Option<u8>,
    },
    OnMidiCc {
        channel: Option<u8>,
        cc: Option<u8>,
    },
    OnComponentActuated {
        component_id: Option<ComponentId>,
    },
    OnLayerChange,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpatialEffectKind {
    DirectionalWave {
        angle_deg: f32,
        wavelength_mm: f32,
        speed_mm_per_sec: f32,
        waveform: Waveform,
    },
    RadialRipple {
        origin_mm: Vec2Mm,
        follow_trigger_position: bool,
        speed_mm_per_sec: f32,
        ring_width_mm: f32,
        decay_per_sec: f32,
        repeat_period_sec: Option<f32>,
    },
    SpatialGradient {
        shape: GradientShape,
        angle_deg: f32,
        center_mm: Vec2Mm,
        scale_mm: f32,
        drift_speed: f32,
    },
    ReactivePulse {
        radius_mm: f32,
        decay_per_sec: f32,
    },
    SolidColor,
}

impl SpatialEffectKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::DirectionalWave { .. } => "Directional Wave",
            Self::RadialRipple { .. } => "Radial Ripple",
            Self::SpatialGradient { .. } => "Spatial Gradient",
            Self::ReactivePulse { .. } => "Reactive Pulse",
            Self::SolidColor => "Solid Color",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpatialLedEffect {
    pub id: EffectId,
    pub name: String,
    pub enabled: bool,
    pub kind: SpatialEffectKind,
    pub palette: Vec<ColorStop>,
    pub blend_mode: BlendMode,
    pub opacity: f32,
    #[serde(default)]
    pub target_group: Option<GroupId>,
    pub trigger: EffectTrigger,
}

impl SpatialLedEffect {
    pub fn default_wave() -> Self {
        Self {
            id: EffectId::generate(),
            name: "Directional Wave".to_owned(),
            enabled: true,
            kind: SpatialEffectKind::DirectionalWave {
                angle_deg: 25.0,
                wavelength_mm: 140.0,
                speed_mm_per_sec: 55.0,
                waveform: Waveform::Sine,
            },
            palette: vec![
                ColorStop {
                    position: 0.0,
                    color: [10, 24, 64],
                },
                ColorStop {
                    position: 0.5,
                    color: [0, 196, 255],
                },
                ColorStop {
                    position: 1.0,
                    color: [255, 110, 64],
                },
            ],
            blend_mode: BlendMode::Add,
            opacity: 0.65,
            target_group: None,
            trigger: EffectTrigger::Continuous,
        }
    }

    pub fn default_ripple(origin_mm: Vec2Mm) -> Self {
        Self {
            id: EffectId::generate(),
            name: "Reactive Ripple".to_owned(),
            enabled: true,
            kind: SpatialEffectKind::RadialRipple {
                origin_mm,
                follow_trigger_position: true,
                speed_mm_per_sec: 110.0,
                ring_width_mm: 24.0,
                decay_per_sec: 0.9,
                repeat_period_sec: None,
            },
            palette: vec![
                ColorStop {
                    position: 0.0,
                    color: [255, 220, 120],
                },
                ColorStop {
                    position: 0.5,
                    color: [255, 90, 40],
                },
                ColorStop {
                    position: 1.0,
                    color: [120, 20, 220],
                },
            ],
            blend_mode: BlendMode::Add,
            opacity: 0.95,
            target_group: None,
            trigger: EffectTrigger::OnComponentActuated { component_id: None },
        }
    }

    pub fn default_gradient(center_mm: Vec2Mm) -> Self {
        Self {
            id: EffectId::generate(),
            name: "Enclosure Gradient".to_owned(),
            enabled: true,
            kind: SpatialEffectKind::SpatialGradient {
                shape: GradientShape::Linear,
                angle_deg: 0.0,
                center_mm,
                scale_mm: 240.0,
                drift_speed: 0.08,
            },
            palette: vec![
                ColorStop {
                    position: 0.0,
                    color: [22, 68, 128],
                },
                ColorStop {
                    position: 0.55,
                    color: [16, 128, 140],
                },
                ColorStop {
                    position: 1.0,
                    color: [168, 72, 48],
                },
            ],
            blend_mode: BlendMode::Alpha,
            opacity: 0.55,
            target_group: None,
            trigger: EffectTrigger::Continuous,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceRuntimePrefs {
    #[serde(default)]
    pub preferred_midi_in: Option<String>,
    #[serde(default)]
    pub preferred_midi_out: Option<String>,
    pub global_brightness: f32,
    pub bpm: f32,
    pub default_layer: LayerId,
}

impl Default for DeviceRuntimePrefs {
    fn default() -> Self {
        Self {
            preferred_midi_in: None,
            preferred_midi_out: None,
            global_brightness: 0.85,
            bpm: 120.0,
            default_layer: LayerId::new("layer_main"),
        }
    }
}

/// Domain 4: Runtime configuration (spatial LED effects stack, BPM, brightness, live device prefs).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub effects: Vec<SpatialLedEffect>,
    pub device_prefs: DeviceRuntimePrefs,
}

impl RuntimeConfig {
    pub fn remove_references_to_component(&mut self, id: &ComponentId) {
        for fx in &mut self.effects {
            if let EffectTrigger::OnComponentActuated {
                component_id: Some(cid),
            } = &fx.trigger
                && cid == id
            {
                fx.trigger = EffectTrigger::OnComponentActuated { component_id: None };
            }
        }
    }
}
