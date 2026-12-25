use crate::geometry::Vec2Mm;
use crate::ids::DefinitionId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentCategory {
    Input,
    Output,
    Controller,
    Expander,
    Driver,
    Composite,
    Custom,
}

impl ComponentCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Input => "Inputs",
            Self::Output => "Outputs",
            Self::Controller => "MCUs",
            Self::Expander => "Mux & Shift Regs",
            Self::Driver => "LED Drivers",
            Self::Composite => "Composites",
            Self::Custom => "Custom",
        }
    }

    pub const ALL: [Self; 7] = [
        Self::Input,
        Self::Output,
        Self::Composite,
        Self::Controller,
        Self::Expander,
        Self::Driver,
        Self::Custom,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountingPlane {
    FrontPanel,
    InternalPcb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedColorMode {
    Monochrome,
    Rgb,
    Rgbw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShiftDirection {
    InputPiso,
    OutputSipo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriverProtocol {
    I2c,
    Spi,
    OneWire,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CapabilityKind {
    DigitalInput {
        momentary: bool,
    },
    AnalogInput {
        resolution_bits: u8,
        bipolar: bool,
    },
    RotaryEncoder {
        detents_per_rev: u16,
    },
    PressureSensor {
        supports_aftertouch: bool,
    },
    LedOutput {
        color_mode: LedColorMode,
        emitter_count: u8,
    },
    DisplayOutput {
        width_px: u16,
        height_px: u16,
        monochrome: bool,
    },
    McuHost {
        architecture: String,
        gpio_count: u16,
        adc_channels: u8,
    },
    Multiplexer {
        channels: u8,
        analog_capable: bool,
    },
    ShiftRegister {
        bits: u8,
        direction: ShiftDirection,
    },
    LedDriver {
        channels: u16,
        protocol: DriverProtocol,
    },
}

impl CapabilityKind {
    pub fn supports_midi_action(&self) -> bool {
        matches!(
            self,
            Self::DigitalInput { .. }
                | Self::AnalogInput { .. }
                | Self::RotaryEncoder { .. }
                | Self::PressureSensor { .. }
        )
    }

    pub fn supports_feedback(&self) -> bool {
        matches!(self, Self::LedOutput { .. } | Self::DisplayOutput { .. })
    }

    pub fn short_badge(&self) -> &'static str {
        match self {
            Self::DigitalInput { .. } => "DIG IN",
            Self::AnalogInput { .. } => "ADC IN",
            Self::RotaryEncoder { .. } => "ENC",
            Self::PressureSensor { .. } => "FSR",
            Self::LedOutput {
                color_mode: LedColorMode::Monochrome,
                ..
            } => "LED",
            Self::LedOutput { .. } => "RGB LED",
            Self::DisplayOutput { .. } => "DISP",
            Self::McuHost { .. } => "MCU",
            Self::Multiplexer { .. } => "MUX",
            Self::ShiftRegister { .. } => "SR",
            Self::LedDriver { .. } => "LED DRV",
        }
    }
}

/// A named capability exposed by a component definition (or sub-element of a composite).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CapabilitySlot {
    pub id: String,
    pub label: String,
    pub kind: CapabilityKind,
    #[serde(default)]
    pub local_offset_mm: Vec2Mm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalKind {
    DigitalIn,
    DigitalOut,
    AnalogIn,
    PwmOut,
    I2cSda,
    I2cScl,
    SpiMosi,
    SpiMiso,
    SpiSck,
    SpiCs,
    UartTx,
    UartRx,
    LedDataIn,
    LedDataOut,
    Power,
    Ground,
    GenericGpio,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerminalSpec {
    pub name: String,
    pub kind: TerminalKind,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParamType {
    Float { min: f32, max: f32, step: f32 },
    Int { min: i32, max: i32 },
    Bool,
    Enum { options: Vec<String> },
    Text,
    ColorRgb,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ParamValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    Enum(String),
    Text(String),
    ColorRgb([u8; 3]),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamSchema {
    pub key: String,
    pub label: String,
    pub description: String,
    pub unit: Option<String>,
    pub param_type: ParamType,
    pub default: ParamValue,
    pub slot_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum OutlineShape {
    Rect { corner_radius_mm: f32 },
    Circle { diameter_mm: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FootprintPrimitive {
    Rect {
        center_mm: Vec2Mm,
        width_mm: f32,
        height_mm: f32,
        corner_radius_mm: f32,
        fill: Option<[u8; 3]>,
        stroke: Option<[u8; 3]>,
    },
    Circle {
        center_mm: Vec2Mm,
        radius_mm: f32,
        fill: Option<[u8; 3]>,
        stroke: Option<[u8; 3]>,
    },
    Line {
        from_mm: Vec2Mm,
        to_mm: Vec2Mm,
        stroke: [u8; 3],
    },
    FaderSlot {
        center_mm: Vec2Mm,
        length_mm: f32,
        cap_width_mm: f32,
        cap_height_mm: f32,
    },
    RotaryKnob {
        center_mm: Vec2Mm,
        radius_mm: f32,
        has_pointer: bool,
    },
    DisplayScreen {
        center_mm: Vec2Mm,
        width_mm: f32,
        height_mm: f32,
    },
    IcPackage {
        center_mm: Vec2Mm,
        width_mm: f32,
        height_mm: f32,
        pin_count: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LedEmitterSpec {
    pub slot_id: String,
    pub local_offset_mm: Vec2Mm,
    pub radius_mm: f32,
    pub color_mode: LedColorMode,
    pub fixed_color: Option<[u8; 3]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Footprint {
    pub width_mm: f32,
    pub height_mm: f32,
    pub outline: OutlineShape,
    pub primitives: Vec<FootprintPrimitive>,
    pub led_emitters: Vec<LedEmitterSpec>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompositeMemberSpec {
    pub sub_id: String,
    pub definition_id: DefinitionId,
    pub local_offset_mm: Vec2Mm,
    pub rotation_deg: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentDefinition {
    pub id: DefinitionId,
    pub name: String,
    pub short_name: String,
    pub category: ComponentCategory,
    pub mounting: MountingPlane,
    pub description: String,
    pub footprint: Footprint,
    pub capabilities: Vec<CapabilitySlot>,
    pub terminals: Vec<TerminalSpec>,
    pub params: Vec<ParamSchema>,
    #[serde(default)]
    pub composite_members: Vec<CompositeMemberSpec>,
}

impl ComponentDefinition {
    pub fn is_composite(&self) -> bool {
        !self.composite_members.is_empty() || self.category == ComponentCategory::Composite
    }

    pub fn default_param(&self, key: &str) -> Option<&ParamValue> {
        self.params
            .iter()
            .find(|p| p.key == key)
            .map(|p| &p.default)
    }

    pub fn has_midi_capabilities(&self) -> bool {
        self.capabilities
            .iter()
            .any(|c| c.kind.supports_midi_action())
    }

    pub fn has_led_emitters(&self) -> bool {
        !self.footprint.led_emitters.is_empty()
    }
}

/// Extensible registry of built-in and custom/composite component definitions.
#[derive(Clone, Debug, Default)]
pub struct ComponentRegistry {
    definitions: BTreeMap<DefinitionId, ComponentDefinition>,
}

impl ComponentRegistry {
    pub fn with_builtins() -> Self {
        let mut reg = Self::default();
        for def in builtin_definitions() {
            reg.register(def);
        }
        reg
    }

    pub fn register(&mut self, def: ComponentDefinition) {
        self.definitions.insert(def.id.clone(), def);
    }

    pub fn get(&self, id: &DefinitionId) -> Option<&ComponentDefinition> {
        self.definitions.get(id)
    }

    pub fn all(&self) -> impl Iterator<Item = &ComponentDefinition> {
        self.definitions.values()
    }

    pub fn by_category(&self, category: ComponentCategory) -> Vec<&ComponentDefinition> {
        self.definitions
            .values()
            .filter(|d| d.category == category)
            .collect()
    }

    pub fn load_custom_definitions(&mut self, defs: &[ComponentDefinition]) {
        for def in defs {
            self.register(def.clone());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn param_float(
    key: &str,
    label: &str,
    desc: &str,
    unit: Option<&str>,
    min: f32,
    max: f32,
    step: f32,
    default: f32,
    slot_id: Option<&str>,
) -> ParamSchema {
    ParamSchema {
        key: key.to_owned(),
        label: label.to_owned(),
        description: desc.to_owned(),
        unit: unit.map(str::to_owned),
        param_type: ParamType::Float { min, max, step },
        default: ParamValue::Float(default),
        slot_id: slot_id.map(str::to_owned),
    }
}

#[allow(clippy::too_many_arguments)]
fn param_int(
    key: &str,
    label: &str,
    desc: &str,
    unit: Option<&str>,
    min: i32,
    max: i32,
    default: i32,
    slot_id: Option<&str>,
) -> ParamSchema {
    ParamSchema {
        key: key.to_owned(),
        label: label.to_owned(),
        description: desc.to_owned(),
        unit: unit.map(str::to_owned),
        param_type: ParamType::Int { min, max },
        default: ParamValue::Int(default),
        slot_id: slot_id.map(str::to_owned),
    }
}

fn param_bool(
    key: &str,
    label: &str,
    desc: &str,
    default: bool,
    slot_id: Option<&str>,
) -> ParamSchema {
    ParamSchema {
        key: key.to_owned(),
        label: label.to_owned(),
        description: desc.to_owned(),
        unit: None,
        param_type: ParamType::Bool,
        default: ParamValue::Bool(default),
        slot_id: slot_id.map(str::to_owned),
    }
}

fn param_enum(
    key: &str,
    label: &str,
    desc: &str,
    options: &[&str],
    default: &str,
    slot_id: Option<&str>,
) -> ParamSchema {
    ParamSchema {
        key: key.to_owned(),
        label: label.to_owned(),
        description: desc.to_owned(),
        unit: None,
        param_type: ParamType::Enum {
            options: options.iter().map(|s| (*s).to_owned()).collect(),
        },
        default: ParamValue::Enum(default.to_owned()),
        slot_id: slot_id.map(str::to_owned),
    }
}

fn term(name: &str, kind: TerminalKind, required: bool) -> TerminalSpec {
    TerminalSpec {
        name: name.to_owned(),
        kind,
        required,
    }
}

pub fn builtin_definitions() -> Vec<ComponentDefinition> {
    vec![
        // 1. Tactile Button
        ComponentDefinition {
            id: DefinitionId::new("somatic.btn.tactile_12mm"),
            name: "Tactile Button (12mm)".to_owned(),
            short_name: "BTN".to_owned(),
            category: ComponentCategory::Input,
            mounting: MountingPlane::FrontPanel,
            description: "12x12mm square tactile switch with snap cap.".to_owned(),
            footprint: Footprint {
                width_mm: 12.0,
                height_mm: 12.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.5,
                },
                primitives: vec![
                    FootprintPrimitive::Rect {
                        center_mm: Vec2Mm::ZERO,
                        width_mm: 9.0,
                        height_mm: 9.0,
                        corner_radius_mm: 1.2,
                        fill: Some([46, 52, 62]),
                        stroke: Some([110, 122, 138]),
                    },
                    FootprintPrimitive::Circle {
                        center_mm: Vec2Mm::ZERO,
                        radius_mm: 2.8,
                        fill: Some([62, 70, 84]),
                        stroke: None,
                    },
                ],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "switch".to_owned(),
                label: "Switch".to_owned(),
                kind: CapabilityKind::DigitalInput { momentary: true },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("SIG", TerminalKind::DigitalIn, true),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![
                param_int(
                    "debounce_ms",
                    "Debounce Time",
                    "Digital switch debounce window",
                    Some("ms"),
                    1,
                    50,
                    8,
                    Some("switch"),
                ),
                param_bool(
                    "active_low",
                    "Active Low",
                    "Pull-up resistor with switch closing to GND",
                    true,
                    Some("switch"),
                ),
            ],
            composite_members: vec![],
        },
        // 2. Arcade Button 24mm
        ComponentDefinition {
            id: DefinitionId::new("somatic.btn.arcade_24mm"),
            name: "Arcade Button (24mm)".to_owned(),
            short_name: "ARC".to_owned(),
            category: ComponentCategory::Input,
            mounting: MountingPlane::FrontPanel,
            description: "Sanwa-style 24mm round panel-mount arcade pushbutton.".to_owned(),
            footprint: Footprint {
                width_mm: 27.0,
                height_mm: 27.0,
                outline: OutlineShape::Circle { diameter_mm: 27.0 },
                primitives: vec![
                    FootprintPrimitive::Circle {
                        center_mm: Vec2Mm::ZERO,
                        radius_mm: 13.5,
                        fill: Some([36, 40, 48]),
                        stroke: Some([112, 124, 140]),
                    },
                    FootprintPrimitive::Circle {
                        center_mm: Vec2Mm::ZERO,
                        radius_mm: 10.2,
                        fill: Some([58, 66, 78]),
                        stroke: Some([145, 160, 178]),
                    },
                ],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "switch".to_owned(),
                label: "Switch".to_owned(),
                kind: CapabilityKind::DigitalInput { momentary: true },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("SIG", TerminalKind::DigitalIn, true),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![param_int(
                "debounce_ms",
                "Debounce Time",
                "Switch debounce interval",
                Some("ms"),
                1,
                50,
                5,
                Some("switch"),
            )],
            composite_members: vec![],
        },
        // 3. Rotary Encoder EC11
        ComponentDefinition {
            id: DefinitionId::new("somatic.enc.ec11"),
            name: "EC11 Rotary Encoder".to_owned(),
            short_name: "ENC".to_owned(),
            category: ComponentCategory::Input,
            mounting: MountingPlane::FrontPanel,
            description: "Endless quadrature rotary encoder with integrated push switch."
                .to_owned(),
            footprint: Footprint {
                width_mm: 18.0,
                height_mm: 18.0,
                outline: OutlineShape::Circle { diameter_mm: 18.0 },
                primitives: vec![FootprintPrimitive::RotaryKnob {
                    center_mm: Vec2Mm::ZERO,
                    radius_mm: 7.5,
                    has_pointer: false,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![
                CapabilitySlot {
                    id: "rotary".to_owned(),
                    label: "Quadrature Rotation".to_owned(),
                    kind: CapabilityKind::RotaryEncoder {
                        detents_per_rev: 24,
                    },
                    local_offset_mm: Vec2Mm::ZERO,
                },
                CapabilitySlot {
                    id: "push".to_owned(),
                    label: "Push Switch".to_owned(),
                    kind: CapabilityKind::DigitalInput { momentary: true },
                    local_offset_mm: Vec2Mm::ZERO,
                },
            ],
            terminals: vec![
                term("A", TerminalKind::DigitalIn, true),
                term("B", TerminalKind::DigitalIn, true),
                term("SW", TerminalKind::DigitalIn, false),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![
                param_int(
                    "steps_per_detent",
                    "Steps / Detent",
                    "Quadrature pulses per physical detent",
                    None,
                    1,
                    4,
                    4,
                    Some("rotary"),
                ),
                param_float(
                    "acceleration",
                    "Acceleration",
                    "Velocity scaling factor for rapid turns",
                    None,
                    1.0,
                    8.0,
                    0.25,
                    1.5,
                    Some("rotary"),
                ),
                param_bool(
                    "invert_direction",
                    "Invert Direction",
                    "Swap CW/CCW direction",
                    false,
                    Some("rotary"),
                ),
            ],
            composite_members: vec![],
        },
        // 4. Rotary Potentiometer 16mm
        ComponentDefinition {
            id: DefinitionId::new("somatic.pot.rotary_16mm"),
            name: "Rotary Potentiometer (16mm)".to_owned(),
            short_name: "POT".to_owned(),
            category: ComponentCategory::Input,
            mounting: MountingPlane::FrontPanel,
            description: "Linear 10kΩ B-taper rotary potentiometer with 16mm knob footprint."
                .to_owned(),
            footprint: Footprint {
                width_mm: 18.0,
                height_mm: 18.0,
                outline: OutlineShape::Circle { diameter_mm: 18.0 },
                primitives: vec![FootprintPrimitive::RotaryKnob {
                    center_mm: Vec2Mm::ZERO,
                    radius_mm: 7.5,
                    has_pointer: true,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "wiper".to_owned(),
                label: "Analog Wiper".to_owned(),
                kind: CapabilityKind::AnalogInput {
                    resolution_bits: 12,
                    bipolar: false,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("WIPER", TerminalKind::AnalogIn, true),
                term("VCC", TerminalKind::Power, false),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![
                param_enum(
                    "curve",
                    "Response Curve",
                    "Transfer curve from ADC reading to MIDI value",
                    &["linear", "logarithmic", "exponential", "s_curve"],
                    "linear",
                    Some("wiper"),
                ),
                param_float(
                    "smoothing",
                    "EMA Smoothing",
                    "Exponential moving average filter coefficient",
                    None,
                    0.0,
                    0.95,
                    0.05,
                    0.25,
                    Some("wiper"),
                ),
                param_float(
                    "deadzone_pct",
                    "End Deadzone",
                    "Endpoint deadzone percentage",
                    Some("%"),
                    0.0,
                    10.0,
                    0.5,
                    1.0,
                    Some("wiper"),
                ),
                param_bool(
                    "invert",
                    "Invert",
                    "Invert 0..100% range",
                    false,
                    Some("wiper"),
                ),
            ],
            composite_members: vec![],
        },
        // 5. Linear Fader 60mm
        ComponentDefinition {
            id: DefinitionId::new("somatic.fader.linear_60mm"),
            name: "Linear Fader (60mm Travel)".to_owned(),
            short_name: "FDR".to_owned(),
            category: ComponentCategory::Input,
            mounting: MountingPlane::FrontPanel,
            description: "60mm travel slide potentiometer with dust cover and fader cap."
                .to_owned(),
            footprint: Footprint {
                width_mm: 16.0,
                height_mm: 75.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 2.0,
                },
                primitives: vec![FootprintPrimitive::FaderSlot {
                    center_mm: Vec2Mm::ZERO,
                    length_mm: 60.0,
                    cap_width_mm: 12.0,
                    cap_height_mm: 10.0,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "wiper".to_owned(),
                label: "Slide Wiper".to_owned(),
                kind: CapabilityKind::AnalogInput {
                    resolution_bits: 12,
                    bipolar: false,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("WIPER", TerminalKind::AnalogIn, true),
                term("VCC", TerminalKind::Power, false),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![
                param_enum(
                    "curve",
                    "Taper Curve",
                    "Audio or linear taper compensation",
                    &["linear", "audio_log", "exponential"],
                    "linear",
                    Some("wiper"),
                ),
                param_float(
                    "smoothing",
                    "Smoothing",
                    "ADC noise smoothing factor",
                    None,
                    0.0,
                    0.95,
                    0.05,
                    0.3,
                    Some("wiper"),
                ),
                param_bool(
                    "invert",
                    "Invert Travel",
                    "Invert bottom-to-top travel",
                    false,
                    Some("wiper"),
                ),
            ],
            composite_members: vec![],
        },
        // 6. FSR Pad
        ComponentDefinition {
            id: DefinitionId::new("somatic.fsr.pad_28mm"),
            name: "FSR Pressure Pad (28mm)".to_owned(),
            short_name: "FSR".to_owned(),
            category: ComponentCategory::Input,
            mounting: MountingPlane::FrontPanel,
            description:
                "28x28mm silicone pad over force-sensitive resistor for velocity & pressure."
                    .to_owned(),
            footprint: Footprint {
                width_mm: 28.0,
                height_mm: 28.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 3.0,
                },
                primitives: vec![FootprintPrimitive::Rect {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 24.0,
                    height_mm: 24.0,
                    corner_radius_mm: 2.5,
                    fill: Some([44, 48, 58]),
                    stroke: Some([118, 130, 148]),
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "fsr".to_owned(),
                label: "Force Sensor".to_owned(),
                kind: CapabilityKind::PressureSensor {
                    supports_aftertouch: true,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("FSR", TerminalKind::AnalogIn, true),
                term("VCC", TerminalKind::Power, false),
            ],
            params: vec![
                param_float(
                    "threshold",
                    "Trigger Threshold",
                    "Minimum normalized force to trigger Note On",
                    None,
                    0.01,
                    0.5,
                    0.01,
                    0.08,
                    Some("fsr"),
                ),
                param_enum(
                    "velocity_curve",
                    "Velocity Curve",
                    "Mapping from strike peak to MIDI velocity",
                    &["linear", "soft", "hard", "exponential"],
                    "soft",
                    Some("fsr"),
                ),
                param_bool(
                    "poly_aftertouch",
                    "Poly Aftertouch",
                    "Emit continuous pressure after strike",
                    true,
                    Some("fsr"),
                ),
            ],
            composite_members: vec![],
        },
        // 7. Single-color LED
        ComponentDefinition {
            id: DefinitionId::new("somatic.led.5mm"),
            name: "Indicator LED (5mm)".to_owned(),
            short_name: "LED".to_owned(),
            category: ComponentCategory::Output,
            mounting: MountingPlane::FrontPanel,
            description: "5mm panel-mount monochrome indicator LED.".to_owned(),
            footprint: Footprint {
                width_mm: 6.0,
                height_mm: 6.0,
                outline: OutlineShape::Circle { diameter_mm: 6.0 },
                primitives: vec![FootprintPrimitive::Circle {
                    center_mm: Vec2Mm::ZERO,
                    radius_mm: 2.5,
                    fill: Some([40, 44, 52]),
                    stroke: Some([140, 150, 165]),
                }],
                led_emitters: vec![LedEmitterSpec {
                    slot_id: "led".to_owned(),
                    local_offset_mm: Vec2Mm::ZERO,
                    radius_mm: 2.4,
                    color_mode: LedColorMode::Monochrome,
                    fixed_color: Some([255, 176, 46]),
                }],
            },
            capabilities: vec![CapabilitySlot {
                id: "led".to_owned(),
                label: "Indicator LED".to_owned(),
                kind: CapabilityKind::LedOutput {
                    color_mode: LedColorMode::Monochrome,
                    emitter_count: 1,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("ANODE", TerminalKind::PwmOut, true),
                term("CATHODE", TerminalKind::Ground, false),
            ],
            params: vec![param_float(
                "max_brightness",
                "Max Brightness",
                "Duty-cycle ceiling",
                None,
                0.05,
                1.0,
                0.05,
                0.85,
                Some("led"),
            )],
            composite_members: vec![],
        },
        // 8. Addressable RGB LED (WS2812B)
        ComponentDefinition {
            id: DefinitionId::new("somatic.led.ws2812b"),
            name: "WS2812B Addressable RGB LED".to_owned(),
            short_name: "RGB".to_owned(),
            category: ComponentCategory::Output,
            mounting: MountingPlane::FrontPanel,
            description: "5050 addressable RGB pixel for daisy-chained spatial lighting."
                .to_owned(),
            footprint: Footprint {
                width_mm: 6.0,
                height_mm: 6.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 0.8,
                },
                primitives: vec![FootprintPrimitive::Rect {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 5.0,
                    height_mm: 5.0,
                    corner_radius_mm: 0.6,
                    fill: Some([36, 40, 48]),
                    stroke: Some([130, 145, 165]),
                }],
                led_emitters: vec![LedEmitterSpec {
                    slot_id: "rgb_led".to_owned(),
                    local_offset_mm: Vec2Mm::ZERO,
                    radius_mm: 2.4,
                    color_mode: LedColorMode::Rgb,
                    fixed_color: None,
                }],
            },
            capabilities: vec![CapabilitySlot {
                id: "rgb_led".to_owned(),
                label: "Addressable RGB".to_owned(),
                kind: CapabilityKind::LedOutput {
                    color_mode: LedColorMode::Rgb,
                    emitter_count: 1,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("DIN", TerminalKind::LedDataIn, true),
                term("DOUT", TerminalKind::LedDataOut, false),
                term("5V", TerminalKind::Power, false),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![param_enum(
                "color_order",
                "Pixel Color Order",
                "Wire byte order",
                &["GRB", "RGB", "GRBW"],
                "GRB",
                Some("rgb_led"),
            )],
            composite_members: vec![],
        },
        // 9. OLED Display 128x64
        ComponentDefinition {
            id: DefinitionId::new("somatic.display.oled_128x64"),
            name: "OLED Display 0.96\" (128x64)".to_owned(),
            short_name: "OLED".to_owned(),
            category: ComponentCategory::Output,
            mounting: MountingPlane::FrontPanel,
            description: "SSD1306 I2C monochrome 128x64 graphic OLED module.".to_owned(),
            footprint: Footprint {
                width_mm: 27.0,
                height_mm: 27.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.5,
                },
                primitives: vec![FootprintPrimitive::DisplayScreen {
                    center_mm: Vec2Mm::new(0.0, 1.0),
                    width_mm: 23.0,
                    height_mm: 13.0,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "display".to_owned(),
                label: "OLED Screen".to_owned(),
                kind: CapabilityKind::DisplayOutput {
                    width_px: 128,
                    height_px: 64,
                    monochrome: true,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("SDA", TerminalKind::I2cSda, true),
                term("SCL", TerminalKind::I2cScl, true),
                term("3V3", TerminalKind::Power, false),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![
                param_enum(
                    "i2c_address",
                    "I2C Address",
                    "7-bit I2C device address",
                    &["0x3C", "0x3D"],
                    "0x3C",
                    Some("display"),
                ),
                param_int(
                    "contrast",
                    "Contrast",
                    "SSD1306 contrast register (0-255)",
                    None,
                    0,
                    255,
                    200,
                    Some("display"),
                ),
                param_bool(
                    "flip_180",
                    "Rotate 180°",
                    "Flip framebuffer orientation",
                    false,
                    Some("display"),
                ),
            ],
            composite_members: vec![],
        },
        // 10. MCU: RP2040 / Pico
        ComponentDefinition {
            id: DefinitionId::new("somatic.mcu.rp2040_pico"),
            name: "RP2040 / Pi Pico MCU".to_owned(),
            short_name: "RP2040".to_owned(),
            category: ComponentCategory::Controller,
            mounting: MountingPlane::InternalPcb,
            description: "Dual Cortex-M0+ MCU with PIO, USB-MIDI, 26 GPIO, 3x 12-bit ADC."
                .to_owned(),
            footprint: Footprint {
                width_mm: 21.0,
                height_mm: 51.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.0,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 19.0,
                    height_mm: 49.0,
                    pin_count: 40,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "mcu".to_owned(),
                label: "RP2040 Host".to_owned(),
                kind: CapabilityKind::McuHost {
                    architecture: "ARM Cortex-M0+ (RP2040)".to_owned(),
                    gpio_count: 26,
                    adc_channels: 3,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("USB", TerminalKind::GenericGpio, false),
                term("3V3", TerminalKind::Power, false),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![param_int(
                "scan_rate_hz",
                "Scan Rate",
                "Control polling loop frequency",
                Some("Hz"),
                100,
                4000,
                1000,
                Some("mcu"),
            )],
            composite_members: vec![],
        },
        // 11. MCU: Teensy 4.1
        ComponentDefinition {
            id: DefinitionId::new("somatic.mcu.teensy41"),
            name: "Teensy 4.1 MCU".to_owned(),
            short_name: "T4.1".to_owned(),
            category: ComponentCategory::Controller,
            mounting: MountingPlane::InternalPcb,
            description: "600MHz i.MX RT1062 MCU with native USB MIDI and 18 ADC inputs."
                .to_owned(),
            footprint: Footprint {
                width_mm: 18.0,
                height_mm: 61.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.0,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 16.0,
                    height_mm: 58.0,
                    pin_count: 48,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "mcu".to_owned(),
                label: "Teensy 4.1 Host".to_owned(),
                kind: CapabilityKind::McuHost {
                    architecture: "ARM Cortex-M7 (IMXRT1062)".to_owned(),
                    gpio_count: 42,
                    adc_channels: 18,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("3V3", TerminalKind::Power, false),
                term("GND", TerminalKind::Ground, false),
            ],
            params: vec![param_int(
                "scan_rate_hz",
                "Scan Rate",
                "Control polling frequency",
                Some("Hz"),
                100,
                8000,
                2000,
                Some("mcu"),
            )],
            composite_members: vec![],
        },
        // 12. Multiplexer: CD74HC4067
        ComponentDefinition {
            id: DefinitionId::new("somatic.mux.cd74hc4067"),
            name: "CD74HC4067 16-Ch Mux".to_owned(),
            short_name: "MUX16".to_owned(),
            category: ComponentCategory::Expander,
            mounting: MountingPlane::InternalPcb,
            description: "16-channel analog/digital multiplexer breakout (4 address lines + SIG)."
                .to_owned(),
            footprint: Footprint {
                width_mm: 18.0,
                height_mm: 41.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.0,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 16.0,
                    height_mm: 39.0,
                    pin_count: 24,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "mux".to_owned(),
                label: "16-Ch Analog Mux".to_owned(),
                kind: CapabilityKind::Multiplexer {
                    channels: 16,
                    analog_capable: true,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("SIG", TerminalKind::AnalogIn, true),
                term("S0", TerminalKind::DigitalOut, true),
                term("S1", TerminalKind::DigitalOut, true),
                term("S2", TerminalKind::DigitalOut, true),
                term("S3", TerminalKind::DigitalOut, true),
            ],
            params: vec![param_int(
                "settle_us",
                "Settling Time",
                "Channel switch ADC settle delay",
                Some("us"),
                1,
                100,
                10,
                Some("mux"),
            )],
            composite_members: vec![],
        },
        // 13. Shift Register: 74HC165 (Input)
        ComponentDefinition {
            id: DefinitionId::new("somatic.sr.74hc165"),
            name: "74HC165 8-Bit Input Shift Reg".to_owned(),
            short_name: "165".to_owned(),
            category: ComponentCategory::Expander,
            mounting: MountingPlane::InternalPcb,
            description: "Parallel-in serial-out 8-bit daisy-chainable digital input expander."
                .to_owned(),
            footprint: Footprint {
                width_mm: 10.0,
                height_mm: 20.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 0.8,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 8.5,
                    height_mm: 18.0,
                    pin_count: 16,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "sr".to_owned(),
                label: "8-Bit PISO".to_owned(),
                kind: CapabilityKind::ShiftRegister {
                    bits: 8,
                    direction: ShiftDirection::InputPiso,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("QH", TerminalKind::SpiMiso, true),
                term("CLK", TerminalKind::SpiSck, true),
                term("SH_LD", TerminalKind::DigitalOut, true),
            ],
            params: vec![],
            composite_members: vec![],
        },
        // 14. Shift Register: 74HC595 (Output)
        ComponentDefinition {
            id: DefinitionId::new("somatic.sr.74hc595"),
            name: "74HC595 8-Bit Output Shift Reg".to_owned(),
            short_name: "595".to_owned(),
            category: ComponentCategory::Expander,
            mounting: MountingPlane::InternalPcb,
            description:
                "Serial-in parallel-out 8-bit daisy-chainable digital/LED output expander."
                    .to_owned(),
            footprint: Footprint {
                width_mm: 10.0,
                height_mm: 20.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 0.8,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 8.5,
                    height_mm: 18.0,
                    pin_count: 16,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "sr".to_owned(),
                label: "8-Bit SIPO".to_owned(),
                kind: CapabilityKind::ShiftRegister {
                    bits: 8,
                    direction: ShiftDirection::OutputSipo,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("SER", TerminalKind::SpiMosi, true),
                term("SRCLK", TerminalKind::SpiSck, true),
                term("RCLK", TerminalKind::DigitalOut, true),
            ],
            params: vec![],
            composite_members: vec![],
        },
        // 15. LED Driver: IS31FL3731
        ComponentDefinition {
            id: DefinitionId::new("somatic.drv.is31fl3731"),
            name: "IS31FL3731 I2C LED Matrix Driver".to_owned(),
            short_name: "IS31".to_owned(),
            category: ComponentCategory::Driver,
            mounting: MountingPlane::InternalPcb,
            description: "144-LED charlieplexed PWM LED matrix driver over I2C.".to_owned(),
            footprint: Footprint {
                width_mm: 18.0,
                height_mm: 28.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.0,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 16.0,
                    height_mm: 26.0,
                    pin_count: 28,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "driver".to_owned(),
                label: "144-Ch LED Driver".to_owned(),
                kind: CapabilityKind::LedDriver {
                    channels: 144,
                    protocol: DriverProtocol::I2c,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("SDA", TerminalKind::I2cSda, true),
                term("SCL", TerminalKind::I2cScl, true),
            ],
            params: vec![param_enum(
                "i2c_address",
                "I2C Address",
                "7-bit I2C address",
                &["0x74", "0x75", "0x76", "0x77"],
                "0x74",
                Some("driver"),
            )],
            composite_members: vec![],
        },
        // 16. LED Driver: TLC5947
        ComponentDefinition {
            id: DefinitionId::new("somatic.drv.tlc5947"),
            name: "TLC5947 24-Ch SPI PWM Driver".to_owned(),
            short_name: "TLC5947".to_owned(),
            category: ComponentCategory::Driver,
            mounting: MountingPlane::InternalPcb,
            description: "24-channel 12-bit constant-current SPI PWM LED driver.".to_owned(),
            footprint: Footprint {
                width_mm: 20.0,
                height_mm: 40.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.0,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 18.0,
                    height_mm: 38.0,
                    pin_count: 32,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "driver".to_owned(),
                label: "24-Ch PWM Driver".to_owned(),
                kind: CapabilityKind::LedDriver {
                    channels: 24,
                    protocol: DriverProtocol::Spi,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            terminals: vec![
                term("SIN", TerminalKind::SpiMosi, true),
                term("SCLK", TerminalKind::SpiSck, true),
                term("XLAT", TerminalKind::SpiCs, true),
            ],
            params: vec![],
            composite_members: vec![],
        },
        // === REUSABLE COMPOSITES ===
        // 17. Illuminated Encoder (EC11 + Push + 4-LED RGB Halo Ring)
        ComponentDefinition {
            id: DefinitionId::new("somatic.composite.illuminated_encoder"),
            name: "Illuminated Rotary Encoder".to_owned(),
            short_name: "I-ENC".to_owned(),
            category: ComponentCategory::Composite,
            mounting: MountingPlane::FrontPanel,
            description: "Composite EC11 rotary encoder with push switch and 4-point RGB LED ring."
                .to_owned(),
            footprint: Footprint {
                width_mm: 24.0,
                height_mm: 24.0,
                outline: OutlineShape::Circle { diameter_mm: 24.0 },
                primitives: vec![
                    FootprintPrimitive::Circle {
                        center_mm: Vec2Mm::ZERO,
                        radius_mm: 11.8,
                        fill: Some([30, 34, 42]),
                        stroke: Some([92, 104, 120]),
                    },
                    FootprintPrimitive::RotaryKnob {
                        center_mm: Vec2Mm::ZERO,
                        radius_mm: 7.5,
                        has_pointer: false,
                    },
                ],
                led_emitters: vec![
                    LedEmitterSpec {
                        slot_id: "led_ring_0".to_owned(),
                        local_offset_mm: Vec2Mm::new(-7.5, 5.5),
                        radius_mm: 1.6,
                        color_mode: LedColorMode::Rgb,
                        fixed_color: None,
                    },
                    LedEmitterSpec {
                        slot_id: "led_ring_1".to_owned(),
                        local_offset_mm: Vec2Mm::new(-7.5, -5.5),
                        radius_mm: 1.6,
                        color_mode: LedColorMode::Rgb,
                        fixed_color: None,
                    },
                    LedEmitterSpec {
                        slot_id: "led_ring_2".to_owned(),
                        local_offset_mm: Vec2Mm::new(7.5, -5.5),
                        radius_mm: 1.6,
                        color_mode: LedColorMode::Rgb,
                        fixed_color: None,
                    },
                    LedEmitterSpec {
                        slot_id: "led_ring_3".to_owned(),
                        local_offset_mm: Vec2Mm::new(7.5, 5.5),
                        radius_mm: 1.6,
                        color_mode: LedColorMode::Rgb,
                        fixed_color: None,
                    },
                ],
            },
            capabilities: vec![
                CapabilitySlot {
                    id: "rotary".to_owned(),
                    label: "Encoder Rotation".to_owned(),
                    kind: CapabilityKind::RotaryEncoder {
                        detents_per_rev: 24,
                    },
                    local_offset_mm: Vec2Mm::ZERO,
                },
                CapabilitySlot {
                    id: "push".to_owned(),
                    label: "Push Switch".to_owned(),
                    kind: CapabilityKind::DigitalInput { momentary: true },
                    local_offset_mm: Vec2Mm::ZERO,
                },
                CapabilitySlot {
                    id: "led_ring".to_owned(),
                    label: "RGB Halo Ring".to_owned(),
                    kind: CapabilityKind::LedOutput {
                        color_mode: LedColorMode::Rgb,
                        emitter_count: 4,
                    },
                    local_offset_mm: Vec2Mm::ZERO,
                },
            ],
            terminals: vec![
                term("A", TerminalKind::DigitalIn, true),
                term("B", TerminalKind::DigitalIn, true),
                term("SW", TerminalKind::DigitalIn, false),
                term("LED_DIN", TerminalKind::LedDataIn, true),
                term("LED_DOUT", TerminalKind::LedDataOut, false),
            ],
            params: vec![
                param_int(
                    "steps_per_detent",
                    "Steps / Detent",
                    "Quadrature pulses per detent",
                    None,
                    1,
                    4,
                    4,
                    Some("rotary"),
                ),
                param_float(
                    "acceleration",
                    "Acceleration",
                    "Velocity curve for quick rotation",
                    None,
                    1.0,
                    8.0,
                    0.25,
                    1.75,
                    Some("rotary"),
                ),
                param_enum(
                    "ring_mode",
                    "LED Ring Mode",
                    "Visual style for encoder value ring",
                    &["bar_fill", "single_dot", "bipolar_pan", "spatial_only"],
                    "bar_fill",
                    Some("led_ring"),
                ),
            ],
            composite_members: vec![
                CompositeMemberSpec {
                    sub_id: "encoder".to_owned(),
                    definition_id: DefinitionId::new("somatic.enc.ec11"),
                    local_offset_mm: Vec2Mm::ZERO,
                    rotation_deg: 0.0,
                },
                CompositeMemberSpec {
                    sub_id: "halo_leds".to_owned(),
                    definition_id: DefinitionId::new("somatic.led.ws2812b"),
                    local_offset_mm: Vec2Mm::ZERO,
                    rotation_deg: 0.0,
                },
            ],
        },
        // 18. RGB Velocity-Sensitive Pad (FSR + Addressable RGB LED)
        ComponentDefinition {
            id: DefinitionId::new("somatic.composite.rgb_fsr_pad"),
            name: "RGB Velocity FSR Pad".to_owned(),
            short_name: "RGB-PAD".to_owned(),
            category: ComponentCategory::Composite,
            mounting: MountingPlane::FrontPanel,
            description:
                "Composite 28x28mm silicone velocity-sensitive FSR pad with RGB underglow."
                    .to_owned(),
            footprint: Footprint {
                width_mm: 28.0,
                height_mm: 28.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 3.5,
                },
                primitives: vec![FootprintPrimitive::Rect {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 25.0,
                    height_mm: 25.0,
                    corner_radius_mm: 3.0,
                    fill: Some([42, 46, 56]),
                    stroke: Some([120, 134, 154]),
                }],
                led_emitters: vec![LedEmitterSpec {
                    slot_id: "rgb_led".to_owned(),
                    local_offset_mm: Vec2Mm::ZERO,
                    radius_mm: 10.5,
                    color_mode: LedColorMode::Rgb,
                    fixed_color: None,
                }],
            },
            capabilities: vec![
                CapabilitySlot {
                    id: "fsr".to_owned(),
                    label: "Velocity & Pressure".to_owned(),
                    kind: CapabilityKind::PressureSensor {
                        supports_aftertouch: true,
                    },
                    local_offset_mm: Vec2Mm::ZERO,
                },
                CapabilitySlot {
                    id: "rgb_led".to_owned(),
                    label: "RGB Pad Backlight".to_owned(),
                    kind: CapabilityKind::LedOutput {
                        color_mode: LedColorMode::Rgb,
                        emitter_count: 1,
                    },
                    local_offset_mm: Vec2Mm::ZERO,
                },
            ],
            terminals: vec![
                term("FSR", TerminalKind::AnalogIn, true),
                term("LED_DIN", TerminalKind::LedDataIn, true),
                term("LED_DOUT", TerminalKind::LedDataOut, false),
            ],
            params: vec![
                param_float(
                    "threshold",
                    "Trigger Threshold",
                    "Minimum force to emit Note On",
                    None,
                    0.01,
                    0.5,
                    0.01,
                    0.06,
                    Some("fsr"),
                ),
                param_enum(
                    "velocity_curve",
                    "Velocity Curve",
                    "Strike-to-velocity shaping",
                    &["linear", "soft", "hard", "exponential"],
                    "soft",
                    Some("fsr"),
                ),
                param_bool(
                    "poly_aftertouch",
                    "Poly Aftertouch",
                    "Send per-pad pressure updates while held",
                    true,
                    Some("fsr"),
                ),
            ],
            composite_members: vec![
                CompositeMemberSpec {
                    sub_id: "sensor".to_owned(),
                    definition_id: DefinitionId::new("somatic.fsr.pad_28mm"),
                    local_offset_mm: Vec2Mm::ZERO,
                    rotation_deg: 0.0,
                },
                CompositeMemberSpec {
                    sub_id: "backlight".to_owned(),
                    definition_id: DefinitionId::new("somatic.led.ws2812b"),
                    local_offset_mm: Vec2Mm::ZERO,
                    rotation_deg: 0.0,
                },
            ],
        },
        // 19. Illuminated Tactile Button
        ComponentDefinition {
            id: DefinitionId::new("somatic.composite.illuminated_button"),
            name: "Illuminated Tactile Button".to_owned(),
            short_name: "I-BTN".to_owned(),
            category: ComponentCategory::Composite,
            mounting: MountingPlane::FrontPanel,
            description: "Composite 14x14mm tactile switch with translucent RGB cap.".to_owned(),
            footprint: Footprint {
                width_mm: 14.0,
                height_mm: 14.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 2.0,
                },
                primitives: vec![FootprintPrimitive::Rect {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 11.5,
                    height_mm: 11.5,
                    corner_radius_mm: 1.8,
                    fill: Some([44, 50, 60]),
                    stroke: Some([120, 134, 152]),
                }],
                led_emitters: vec![LedEmitterSpec {
                    slot_id: "rgb_led".to_owned(),
                    local_offset_mm: Vec2Mm::ZERO,
                    radius_mm: 4.5,
                    color_mode: LedColorMode::Rgb,
                    fixed_color: None,
                }],
            },
            capabilities: vec![
                CapabilitySlot {
                    id: "switch".to_owned(),
                    label: "Switch".to_owned(),
                    kind: CapabilityKind::DigitalInput { momentary: true },
                    local_offset_mm: Vec2Mm::ZERO,
                },
                CapabilitySlot {
                    id: "rgb_led".to_owned(),
                    label: "RGB Cap LED".to_owned(),
                    kind: CapabilityKind::LedOutput {
                        color_mode: LedColorMode::Rgb,
                        emitter_count: 1,
                    },
                    local_offset_mm: Vec2Mm::ZERO,
                },
            ],
            terminals: vec![
                term("SIG", TerminalKind::DigitalIn, true),
                term("LED_DIN", TerminalKind::LedDataIn, true),
                term("LED_DOUT", TerminalKind::LedDataOut, false),
            ],
            params: vec![param_int(
                "debounce_ms",
                "Debounce Time",
                "Switch debounce window",
                Some("ms"),
                1,
                50,
                8,
                Some("switch"),
            )],
            composite_members: vec![
                CompositeMemberSpec {
                    sub_id: "switch".to_owned(),
                    definition_id: DefinitionId::new("somatic.btn.tactile_12mm"),
                    local_offset_mm: Vec2Mm::ZERO,
                    rotation_deg: 0.0,
                },
                CompositeMemberSpec {
                    sub_id: "led".to_owned(),
                    definition_id: DefinitionId::new("somatic.led.ws2812b"),
                    local_offset_mm: Vec2Mm::ZERO,
                    rotation_deg: 0.0,
                },
            ],
        },
    ]
}
