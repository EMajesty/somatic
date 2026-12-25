use crate::geometry::Vec2Mm;
use crate::ids::DefinitionId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Well-known Somatic KiCad symbol property names for the Somatic KiCad library.
pub mod kicad_props {
    pub const DEFINITION: &str = "Somatic_Definition";
    pub const ROLE: &str = "Somatic_Role";
    pub const ID: &str = "Somatic_Id";
    pub const LABEL: &str = "Somatic_Label";
    pub const COMPOSITE: &str = "Somatic_Composite";
    pub const COMPOSITE_KIND: &str = "Somatic_Composite_Kind";
    pub const PARAMS: &str = "Somatic_Params";
    pub const PIN_MAP: &str = "Somatic_PinMap";
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentClass {
    ControlInput,
    ControlOutput,
    Mcu,
    Expander,
    LedDriver,
    SupportPassive,
    VirtualControl,
    Unclassified,
}

impl ComponentClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::ControlInput => "Controls (Input)",
            Self::ControlOutput => "Indicators & Displays",
            Self::Mcu => "MCUs",
            Self::Expander => "Expanders (SR / Mux)",
            Self::LedDriver => "LED Drivers",
            Self::SupportPassive => "Passives & Support",
            Self::VirtualControl => "Virtual Controls",
            Self::Unclassified => "Unclassified",
        }
    }

    pub fn is_surface_control(self) -> bool {
        matches!(
            self,
            Self::ControlInput | Self::ControlOutput | Self::VirtualControl
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountingPlane {
    FrontPanel,
    InternalPcb,
    VirtualOnly,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassiveKind {
    Resistor,
    Capacitor,
    Diode,
    Connector,
    PowerFlag,
    MountingHole,
    PowerRegulator,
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
        addressable: bool,
    },
    DisplayOutput {
        width_px: u16,
        height_px: u16,
        monochrome: bool,
    },
    McuHost {
        architecture: String,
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
    SupportPassive {
        passive_kind: PassiveKind,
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
                addressable: true,
                color_mode: LedColorMode::Rgbw,
            } => "SK6812",
            Self::LedOutput {
                addressable: true, ..
            } => "RGB-PIX",
            Self::LedOutput {
                color_mode: LedColorMode::Monochrome,
                ..
            } => "LED",
            Self::LedOutput { .. } => "RGB",
            Self::DisplayOutput { .. } => "OLED",
            Self::McuHost { .. } => "MCU",
            Self::Multiplexer { .. } => "MUX",
            Self::ShiftRegister {
                direction: ShiftDirection::InputPiso,
                ..
            } => "SR-IN",
            Self::ShiftRegister {
                direction: ShiftDirection::OutputSipo,
                ..
            } => "SR-OUT",
            Self::LedDriver { .. } => "LED DRV",
            Self::SupportPassive { .. } => "PASSIVE",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CapabilitySlot {
    pub id: String,
    pub label: String,
    pub kind: CapabilityKind,
    #[serde(default)]
    pub local_offset_mm: Vec2Mm,
}

/// Declarative pin role used as the single source of truth for circuit derivation & validation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinRole {
    SwitchA,
    SwitchB,
    AnalogTop,
    AnalogWiper,
    AnalogBottom,
    EncoderA,
    EncoderB,
    EncoderCommon,
    EncoderSw1,
    EncoderSw2,
    LedAnode,
    LedCathode,
    LedRed,
    LedGreen,
    LedBlue,
    LedCommon,
    LedDataIn,
    LedDataOut,
    I2cSda,
    I2cScl,
    SpiMosi,
    SpiSck,
    SpiLatch,
    SpiCascadeOut,
    PwmBlank,
    PwmIref,
    ShiftSerialIn,
    ShiftSerialOut,
    ShiftClock,
    ShiftLatch,
    ShiftClockEnable,
    ShiftBit(u8),
    MuxCommon,
    MuxSelect(u8),
    MuxEnable,
    MuxChannel(u8),
    DriverChannel(u8),
    BufferOe(u8),
    BufferIn(u8),
    BufferOut(u8),
    PowerVdd,
    PowerVss,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinRoleSpec {
    pub role: PinRole,
    pub pin_names: Vec<String>,
    pub pin_numbers: Vec<String>,
    pub required: bool,
}

impl PinRoleSpec {
    /// Match a KiCad pin against this role spec.
    ///
    /// When the pin carries a meaningful non-numeric name (e.g. `"DIN"`, `"VSS"`, `"~{PL}"`),
    /// name matching takes strict precedence so differing physical packages (such as SK6812MINI vs
    /// SK6812MINI-E) never misclassify a named signal pin by pin number alone.
    pub fn matches(&self, pin_number: &str, pin_name: &str) -> bool {
        let pnum = pin_number.trim();
        let pname = pin_name.trim();
        let has_meaningful_name = !pname.is_empty()
            && pname != "~"
            && !pname.eq_ignore_ascii_case(pnum)
            && !pname.to_ascii_lowercase().starts_with("pin_");
        if has_meaningful_name {
            if self.pin_names.iter().any(|n| n.eq_ignore_ascii_case(pname)) {
                return true;
            }
            // Only fall back to pin_number when this role has no pin names defined
            // (e.g. generic passive pins or unnamed buffer gates).
            return self.pin_names.is_empty()
                && !pnum.is_empty()
                && self
                    .pin_numbers
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(pnum));
        }
        self.pin_names
            .iter()
            .any(|n| !pname.is_empty() && n.eq_ignore_ascii_case(pname))
            || self
                .pin_numbers
                .iter()
                .any(|n| !pnum.is_empty() && n.eq_ignore_ascii_case(pnum))
    }
}

/// Declarative hardware circuit pattern handled by `derivation.rs` (no hardcoded part IDs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriverPattern {
    #[default]
    None,
    McuHost,
    DigitalSwitch,
    AnalogControl,
    QuadratureEncoder,
    ShiftRegisterIn,
    ShiftRegisterOut,
    AnalogMux,
    AddressableLedChain,
    SpiPwmLedDriver,
    LevelShifterBuffer,
    I2cPeripheral,
    DirectLed,
    Passive,
}

/// Declarative electrical validation requirements owned by the component registry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CircuitRequirements {
    pub driver_pattern: DriverPattern,
    pub requires_adc: bool,
    pub requires_series_resistor: bool,
    pub requires_divider_resistor: bool,
    pub requires_i2c_pullups: bool,
    pub requires_power_rails: bool,
    /// Acceptable supply rail voltage range `(min_v, max_v)` when powered.
    #[serde(default)]
    pub supply_voltage_range_v: Option<(f32, f32)>,
    /// Maximum logic/signal voltage tolerated on GPIO/ADC pins (e.g. `3.3V` for RP2040).
    #[serde(default)]
    pub max_signal_voltage_v: Option<f32>,
    /// Protocol label (e.g. `"SK6812"`, `"WS2812B"`, `"TLC5947"`, `"I2C"`).
    #[serde(default)]
    pub protocol_label: Option<String>,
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KicadMatchRules {
    pub somatic_roles: Vec<String>,
    pub lib_id_patterns: Vec<String>,
    pub value_or_footprint_patterns: Vec<String>,
    pub ref_prefixes: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McuPinCap {
    Gpio,
    Adc,
    Pwm,
    I2c,
    Spi,
    Uart,
    Pio,
    Power,
    Ground,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McuPinSpec {
    pub physical_pin: String,
    pub gpio_name: String,
    pub aliases: Vec<String>,
    pub adc_channel: Option<u8>,
    pub capabilities: Vec<McuPinCap>,
}

impl McuPinSpec {
    pub fn has(&self, cap: McuPinCap) -> bool {
        self.capabilities.contains(&cap)
    }

    pub fn matches_pin(&self, pin_num: &str, pin_name: &str) -> bool {
        let p_num = pin_num.trim();
        let p_name = pin_name.trim();
        if !p_num.is_empty() && self.physical_pin.eq_ignore_ascii_case(p_num) {
            return true;
        }
        if !p_name.is_empty() && self.gpio_name.eq_ignore_ascii_case(p_name) {
            return true;
        }
        self.aliases
            .iter()
            .any(|a| a.eq_ignore_ascii_case(p_name) || a.eq_ignore_ascii_case(p_num))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentDefinition {
    pub id: DefinitionId,
    pub name: String,
    pub short_name: String,
    pub class: ComponentClass,
    pub mounting: MountingPlane,
    pub description: String,
    pub footprint: Footprint,
    pub capabilities: Vec<CapabilitySlot>,
    pub params: Vec<ParamSchema>,
    #[serde(default)]
    pub kicad_match: KicadMatchRules,
    #[serde(default)]
    pub pin_roles: Vec<PinRoleSpec>,
    #[serde(default)]
    pub circuit_requirements: CircuitRequirements,
    #[serde(default)]
    pub mcu_pins: Vec<McuPinSpec>,
}

impl ComponentDefinition {
    pub fn has_midi_capabilities(&self) -> bool {
        self.capabilities
            .iter()
            .any(|c| c.kind.supports_midi_action())
    }

    pub fn has_led_emitters(&self) -> bool {
        !self.footprint.led_emitters.is_empty()
    }

    pub fn is_virtual(&self) -> bool {
        self.class == ComponentClass::VirtualControl
    }

    pub fn is_passive(&self) -> bool {
        self.class == ComponentClass::SupportPassive
    }

    pub fn passive_kind(&self) -> Option<PassiveKind> {
        self.capabilities.iter().find_map(|c| match c.kind {
            CapabilityKind::SupportPassive { passive_kind } => Some(passive_kind),
            _ => None,
        })
    }

    pub fn default_param(&self, key: &str) -> Option<&ParamValue> {
        self.params
            .iter()
            .find(|p| p.key == key)
            .map(|p| &p.default)
    }

    pub fn find_mcu_pin(&self, pin_num: &str, pin_name: &str) -> Option<&McuPinSpec> {
        self.mcu_pins
            .iter()
            .find(|p| p.matches_pin(pin_num, pin_name))
    }

    pub fn pin_spec(&self, role: PinRole) -> Option<&PinRoleSpec> {
        self.pin_roles.iter().find(|r| r.role == role)
    }

    pub fn required_pin_roles(&self) -> impl Iterator<Item = &PinRoleSpec> {
        self.pin_roles.iter().filter(|r| r.required)
    }

    pub fn primary_midi_slot_id(&self) -> Option<&str> {
        self.capabilities
            .iter()
            .find(|c| c.kind.supports_midi_action())
            .map(|c| c.id.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchSource {
    SomaticMetadata,
    KicadLibId,
    ValueOrFootprint,
    RefPrefix,
    Unclassified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolClassification {
    pub definition_id: DefinitionId,
    pub match_source: MatchSource,
}

/// Data-driven single source of truth for symbol recognition, pin roles,
/// capabilities, driver requirements, and electrical validation rules.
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

    pub fn virtual_definitions(&self) -> Vec<&ComponentDefinition> {
        self.definitions
            .values()
            .filter(|d| d.is_virtual())
            .collect()
    }

    pub fn classifiable_hardware_definitions(&self) -> Vec<&ComponentDefinition> {
        self.definitions
            .values()
            .filter(|d| !d.is_virtual())
            .collect()
    }

    /// Classify an imported KiCad symbol using `Somatic_*` metadata first, then standard KiCad rules.
    /// Unknown active symbols return `somatic.unclassified` explicitly rather than guessing.
    pub fn classify_kicad_symbol(
        &self,
        lib_id: &str,
        value: &str,
        footprint: &str,
        reference: &str,
        properties: &BTreeMap<String, String>,
    ) -> SymbolClassification {
        if let Some(explicit_def) = properties
            .get(kicad_props::DEFINITION)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            let id = DefinitionId::new(explicit_def);
            if self.definitions.contains_key(&id) {
                return SymbolClassification {
                    definition_id: id,
                    match_source: MatchSource::SomaticMetadata,
                };
            }
        }

        if let Some(role) = properties
            .get(kicad_props::ROLE)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
        {
            for def in self.definitions.values() {
                if def
                    .kicad_match
                    .somatic_roles
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(&role))
                {
                    return SymbolClassification {
                        definition_id: def.id.clone(),
                        match_source: MatchSource::SomaticMetadata,
                    };
                }
            }
        }

        let lib_lc = lib_id.to_ascii_lowercase();
        let val_fp_lc = format!("{value} {footprint}").to_ascii_lowercase();

        let mut best_lib: Option<(&ComponentDefinition, usize)> = None;
        for def in self.definitions.values() {
            for pat in &def.kicad_match.lib_id_patterns {
                let pat_lc = pat.to_ascii_lowercase();
                if lib_lc.contains(&pat_lc) && best_lib.is_none_or(|(_, len)| pat_lc.len() > len) {
                    best_lib = Some((def, pat_lc.len()));
                }
            }
        }
        if let Some((def, _)) = best_lib {
            if def.id.as_str() == "somatic.input.potentiometer"
                && (val_fp_lc.contains("slide") || val_fp_lc.contains("fader"))
            {
                return SymbolClassification {
                    definition_id: DefinitionId::new("somatic.input.fader"),
                    match_source: MatchSource::ValueOrFootprint,
                };
            }
            if def.id.as_str() == "somatic.passive.resistor" && val_fp_lc.contains("fsr") {
                return SymbolClassification {
                    definition_id: DefinitionId::new("somatic.input.fsr_pad"),
                    match_source: MatchSource::ValueOrFootprint,
                };
            }
            return SymbolClassification {
                definition_id: def.id.clone(),
                match_source: MatchSource::KicadLibId,
            };
        }

        let mut best_vf: Option<(&ComponentDefinition, usize)> = None;
        for def in self.definitions.values() {
            for pat in &def.kicad_match.value_or_footprint_patterns {
                let pat_lc = pat.to_ascii_lowercase();
                if val_fp_lc.contains(&pat_lc) && best_vf.is_none_or(|(_, len)| pat_lc.len() > len)
                {
                    best_vf = Some((def, pat_lc.len()));
                }
            }
        }
        if let Some((def, _)) = best_vf {
            return SymbolClassification {
                definition_id: def.id.clone(),
                match_source: MatchSource::ValueOrFootprint,
            };
        }

        let ref_upper = reference.trim().to_ascii_uppercase();
        if ref_upper.starts_with("#PWR") || ref_upper.starts_with("#FLG") {
            return SymbolClassification {
                definition_id: DefinitionId::new("somatic.passive.power_flag"),
                match_source: MatchSource::RefPrefix,
            };
        }
        for def in self.definitions.values() {
            if !def.is_passive() {
                continue;
            }
            for pref in &def.kicad_match.ref_prefixes {
                let pu = pref.to_ascii_uppercase();
                if ref_upper.starts_with(&pu)
                    && ref_upper[pu.len()..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_digit())
                {
                    return SymbolClassification {
                        definition_id: def.id.clone(),
                        match_source: MatchSource::RefPrefix,
                    };
                }
            }
        }

        SymbolClassification {
            definition_id: DefinitionId::new("somatic.unclassified"),
            match_source: MatchSource::Unclassified,
        }
    }
}

fn pin_role(role: PinRole, names: &[&str], numbers: &[&str], required: bool) -> PinRoleSpec {
    PinRoleSpec {
        role,
        pin_names: names.iter().map(|s| (*s).to_owned()).collect(),
        pin_numbers: numbers.iter().map(|s| (*s).to_owned()).collect(),
        required,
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

pub fn rp2040_pico_pins() -> Vec<McuPinSpec> {
    let mut pins = Vec::new();
    let gpio_map: &[(u8, u8, Option<u8>)] = &[
        (1, 0, None),
        (2, 1, None),
        (4, 2, None),
        (5, 3, None),
        (6, 4, None),
        (7, 5, None),
        (9, 6, None),
        (10, 7, None),
        (11, 8, None),
        (12, 9, None),
        (14, 10, None),
        (15, 11, None),
        (16, 12, None),
        (17, 13, None),
        (19, 14, None),
        (20, 15, None),
        (21, 16, None),
        (22, 17, None),
        (24, 18, None),
        (25, 19, None),
        (26, 20, None),
        (27, 21, None),
        (29, 22, None),
        (31, 26, Some(0)),
        (32, 27, Some(1)),
        (34, 28, Some(2)),
    ];

    for &(phys, gp, adc) in gpio_map {
        let mut caps = vec![McuPinCap::Gpio, McuPinCap::Pwm, McuPinCap::Pio];
        let mut aliases = vec![format!("GPIO{gp}")];
        if let Some(ch) = adc {
            caps.push(McuPinCap::Adc);
            aliases.push(format!("GP{gp}_ADC{ch}"));
            aliases.push(format!("ADC{ch}"));
        }
        if matches!(gp, 0..=21 | 26 | 27) {
            caps.push(McuPinCap::I2c);
        }
        if matches!(gp, 0..=19) {
            caps.push(McuPinCap::Spi);
        }
        if matches!(gp, 0 | 1 | 4 | 5 | 8 | 9 | 12 | 13 | 16 | 17) {
            caps.push(McuPinCap::Uart);
        }
        pins.push(McuPinSpec {
            physical_pin: phys.to_string(),
            gpio_name: format!("GP{gp}"),
            aliases,
            adc_channel: adc,
            capabilities: caps,
        });
    }

    for gnd in [3, 8, 13, 18, 23, 28, 33, 38] {
        pins.push(McuPinSpec {
            physical_pin: gnd.to_string(),
            gpio_name: "GND".to_owned(),
            aliases: vec!["AGND".to_owned()],
            adc_channel: None,
            capabilities: vec![McuPinCap::Ground],
        });
    }
    for (phys, name) in [(36, "3V3"), (39, "VSYS"), (40, "VBUS"), (35, "ADC_VREF")] {
        pins.push(McuPinSpec {
            physical_pin: phys.to_string(),
            gpio_name: name.to_owned(),
            aliases: vec![format!("+{name}")],
            adc_channel: None,
            capabilities: vec![McuPinCap::Power],
        });
    }
    pins
}

pub fn builtin_definitions() -> Vec<ComponentDefinition> {
    let mut sr165_pins = vec![
        pin_role(
            PinRole::ShiftLatch,
            &["SH/LD", "SH_LD", "~{PL}", "PL"],
            &["1"],
            true,
        ),
        pin_role(PinRole::ShiftClock, &["CLK", "CP"], &["2"], true),
        pin_role(PinRole::ShiftSerialIn, &["SER", "DS"], &["10"], false),
        pin_role(PinRole::ShiftSerialOut, &["QH", "Q7"], &["9"], true),
        pin_role(PinRole::PowerVdd, &["VCC", "VDD"], &["16"], true),
        pin_role(PinRole::PowerVss, &["GND", "VSS"], &["8"], true),
    ];
    for (bit, pname, pnum) in [
        (0, "A", "11"),
        (1, "B", "12"),
        (2, "C", "13"),
        (3, "D", "14"),
        (4, "E", "3"),
        (5, "F", "4"),
        (6, "G", "5"),
        (7, "H", "6"),
    ] {
        sr165_pins.push(pin_role(
            PinRole::ShiftBit(bit),
            &[pname, &format!("D{bit}")],
            &[pnum],
            false,
        ));
    }
    sr165_pins.push(pin_role(
        PinRole::ShiftClockEnable,
        &["~{CE}", "CE", "CLK_INH", "INH"],
        &["15"],
        false,
    ));

    let mut sr595_pins = vec![
        pin_role(PinRole::ShiftSerialIn, &["SER", "DS"], &["14"], true),
        pin_role(
            PinRole::ShiftClock,
            &["SRCLK", "SHCP", "CLK"],
            &["11"],
            true,
        ),
        pin_role(
            PinRole::ShiftLatch,
            &["RCLK", "STCP", "LATCH"],
            &["12"],
            true,
        ),
        pin_role(
            PinRole::ShiftSerialOut,
            &["QH'", "Q7S", "Q7'"],
            &["9"],
            false,
        ),
        pin_role(PinRole::PowerVdd, &["VCC", "VDD"], &["16"], true),
        pin_role(PinRole::PowerVss, &["GND", "VSS"], &["8"], true),
    ];
    for (bit, pname, pnum) in [
        (0, "QA", "15"),
        (1, "QB", "1"),
        (2, "QC", "2"),
        (3, "QD", "3"),
        (4, "QE", "4"),
        (5, "QF", "5"),
        (6, "QG", "6"),
        (7, "QH", "7"),
    ] {
        sr595_pins.push(pin_role(
            PinRole::ShiftBit(bit),
            &[pname, &format!("Q{bit}")],
            &[pnum],
            false,
        ));
    }

    let mut mux4067_pins = vec![
        pin_role(PinRole::MuxCommon, &["SIG", "COM", "Z"], &["1"], true),
        pin_role(PinRole::MuxSelect(0), &["S0"], &["10"], true),
        pin_role(PinRole::MuxSelect(1), &["S1"], &["11"], true),
        pin_role(PinRole::MuxSelect(2), &["S2"], &["14"], true),
        pin_role(PinRole::MuxSelect(3), &["S3"], &["13"], true),
        pin_role(PinRole::MuxEnable, &["EN", "~{E}", "E"], &["15"], false),
        pin_role(PinRole::PowerVdd, &["VCC", "VDD"], &["24"], true),
        pin_role(PinRole::PowerVss, &["GND", "VSS"], &["12"], true),
    ];
    let mux_ch_pins = [
        (0, "9"),
        (1, "8"),
        (2, "7"),
        (3, "6"),
        (4, "5"),
        (5, "4"),
        (6, "3"),
        (7, "2"),
        (8, "23"),
        (9, "22"),
        (10, "21"),
        (11, "20"),
        (12, "19"),
        (13, "18"),
        (14, "17"),
        (15, "16"),
    ];
    for (ch, pnum) in mux_ch_pins {
        mux4067_pins.push(pin_role(
            PinRole::MuxChannel(ch),
            &[&format!("C{ch}"), &format!("I{ch}"), &format!("Y{ch}")],
            &[pnum],
            false,
        ));
    }

    let mut tlc5947_pins = vec![
        pin_role(PinRole::SpiMosi, &["SIN", "DIN", "MOSI"], &["4"], true),
        pin_role(PinRole::SpiSck, &["SCLK", "CLK", "SCK"], &["3"], true),
        pin_role(PinRole::SpiLatch, &["XLAT", "LAT", "CS"], &["30"], true),
        pin_role(PinRole::PwmBlank, &["BLANK", "OE"], &["2"], false),
        pin_role(PinRole::PwmIref, &["IREF"], &["31"], false),
        pin_role(PinRole::SpiCascadeOut, &["SOUT", "DOUT"], &["29"], false),
        pin_role(PinRole::PowerVdd, &["VCC", "V+"], &["32"], true),
        pin_role(PinRole::PowerVss, &["GND"], &["1"], true),
    ];
    for ch in 0..24u8 {
        tlc5947_pins.push(pin_role(
            PinRole::DriverChannel(ch),
            &[&format!("OUT{ch}")],
            &[&(ch + 5).to_string()],
            false,
        ));
    }

    vec![
        // 1. Pushbutton / Matrix Switch
        ComponentDefinition {
            id: DefinitionId::new("somatic.input.button"),
            name: "Pushbutton Switch".to_owned(),
            short_name: "BTN".to_owned(),
            class: ComponentClass::ControlInput,
            mounting: MountingPlane::FrontPanel,
            description: "Momentary digital tactile, keyswitch, or matrix pushbutton.".to_owned(),
            footprint: Footprint {
                width_mm: 13.0,
                height_mm: 13.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.5,
                },
                primitives: vec![
                    FootprintPrimitive::Rect {
                        center_mm: Vec2Mm::ZERO,
                        width_mm: 10.0,
                        height_mm: 10.0,
                        corner_radius_mm: 1.2,
                        fill: Some([46, 52, 62]),
                        stroke: Some([118, 130, 148]),
                    },
                    FootprintPrimitive::Circle {
                        center_mm: Vec2Mm::ZERO,
                        radius_mm: 3.0,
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
            params: vec![param_int(
                "debounce_ms",
                "Debounce Time",
                "Digital switch debounce window",
                Some("ms"),
                1,
                50,
                8,
                Some("switch"),
            )],
            kicad_match: KicadMatchRules {
                somatic_roles: vec![
                    "button".to_owned(),
                    "switch".to_owned(),
                    "tactile".to_owned(),
                    "key".to_owned(),
                ],
                lib_id_patterns: vec![
                    "somatic:button".to_owned(),
                    "switch:sw_push".to_owned(),
                    "switch:sw_spst".to_owned(),
                    "switch:sw_mec".to_owned(),
                    "switch:sw_tact".to_owned(),
                ],
                value_or_footprint_patterns: vec![
                    "sw_push".to_owned(),
                    "tactile".to_owned(),
                    "cherry_mx".to_owned(),
                    "kailh".to_owned(),
                    "arcade".to_owned(),
                ],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::SwitchA, &["1", "A"], &["1"], true),
                pin_role(PinRole::SwitchB, &["2", "B"], &["2"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::DigitalSwitch,
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 2. Quadrature Rotary Encoder (+ Switch)
        ComponentDefinition {
            id: DefinitionId::new("somatic.input.encoder"),
            name: "Rotary Encoder (EC11)".to_owned(),
            short_name: "ENC".to_owned(),
            class: ComponentClass::ControlInput,
            mounting: MountingPlane::FrontPanel,
            description: "Quadrature rotary encoder with optional integrated push switch."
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
                    label: "Rotation".to_owned(),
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
            params: vec![
                param_int(
                    "steps_per_detent",
                    "Steps / Detent",
                    "Quadrature transitions per detent",
                    None,
                    1,
                    4,
                    4,
                    Some("rotary"),
                ),
                param_float(
                    "acceleration",
                    "Acceleration",
                    "Velocity multiplier for fast turns",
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
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["encoder".to_owned(), "rotary_encoder".to_owned()],
                lib_id_patterns: vec![
                    "somatic:encoder".to_owned(),
                    "device:rotaryencoder".to_owned(),
                    "rotary_encoder".to_owned(),
                ],
                value_or_footprint_patterns: vec!["ec11".to_owned(), "rotaryencoder".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::EncoderA, &["A", "CLK"], &["A", "1"], true),
                pin_role(
                    PinRole::EncoderCommon,
                    &["C", "COM", "GND"],
                    &["C", "2"],
                    true,
                ),
                pin_role(PinRole::EncoderB, &["B", "DT"], &["B", "3"], true),
                pin_role(
                    PinRole::EncoderSw1,
                    &["S1", "SW", "SW1"],
                    &["S1", "4"],
                    false,
                ),
                pin_role(PinRole::EncoderSw2, &["S2", "SW2"], &["S2", "5"], false),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::QuadratureEncoder,
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 2b. Illuminated RGB Rotary Encoder (e.g. Bourns PEL12T / PEC11R RGB)
        ComponentDefinition {
            id: DefinitionId::new("somatic.input.rgb_encoder"),
            name: "Illuminated RGB Encoder".to_owned(),
            short_name: "RGB-ENC".to_owned(),
            class: ComponentClass::ControlInput,
            mounting: MountingPlane::FrontPanel,
            description: "Quadrature rotary encoder with integrated push switch and RGB LED (e.g. Bourns PEL12T)."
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
                led_emitters: vec![LedEmitterSpec {
                    slot_id: "led".to_owned(),
                    local_offset_mm: Vec2Mm::ZERO,
                    radius_mm: 5.0,
                    color_mode: LedColorMode::Rgb,
                    fixed_color: None,
                }],
            },
            capabilities: vec![
                CapabilitySlot {
                    id: "rotary".to_owned(),
                    label: "Rotation".to_owned(),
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
                    id: "led".to_owned(),
                    label: "RGB Illumination".to_owned(),
                    kind: CapabilityKind::LedOutput {
                        color_mode: LedColorMode::Rgb,
                        addressable: false,
                    },
                    local_offset_mm: Vec2Mm::ZERO,
                },
            ],
            params: vec![
                param_int(
                    "steps_per_detent",
                    "Steps / Detent",
                    "Quadrature transitions per detent",
                    None,
                    1,
                    4,
                    4,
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
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["rgb_encoder".to_owned(), "illuminated_encoder".to_owned()],
                lib_id_patterns: vec![
                    "bourns_pel12".to_owned(),
                    "pel12t".to_owned(),
                    "rotaryencoder_switch_rgb".to_owned(),
                    "pec11r_rgb".to_owned(),
                ],
                value_or_footprint_patterns: vec![
                    "pel12t".to_owned(),
                    "bourns pel12".to_owned(),
                    "pec11r_rgb".to_owned(),
                ],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::EncoderA, &["A", "CLK"], &["6", "A"], true),
                pin_role(PinRole::EncoderCommon, &["C", "GND"], &["7", "C"], true),
                pin_role(PinRole::EncoderB, &["B", "DT"], &["8", "B"], true),
                pin_role(PinRole::EncoderSw1, &["SW", "S1", "SW1"], &["3"], false),
                pin_role(PinRole::EncoderSw2, &["S2", "SW2"], &[], false),
                pin_role(PinRole::LedRed, &["R-", "R", "RED", "R_K"], &["1"], false),
                pin_role(PinRole::LedGreen, &["G-", "G", "GREEN", "G_K"], &["2"], false),
                pin_role(PinRole::LedBlue, &["B-", "BLUE", "B_K"], &["4"], false),
                pin_role(PinRole::LedCommon, &["COM+", "COM", "CA", "CC", "V+"], &["5"], false),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::QuadratureEncoder,
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 3. Rotary Potentiometer
        ComponentDefinition {
            id: DefinitionId::new("somatic.input.potentiometer"),
            name: "Rotary Potentiometer".to_owned(),
            short_name: "POT".to_owned(),
            class: ComponentClass::ControlInput,
            mounting: MountingPlane::FrontPanel,
            description: "Analog rotary potentiometer wired as voltage divider to ADC.".to_owned(),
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
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["potentiometer".to_owned(), "pot".to_owned()],
                lib_id_patterns: vec![
                    "somatic:potentiometer".to_owned(),
                    "somatic:pot".to_owned(),
                    "device:r_potentiometer".to_owned(),
                ],
                value_or_footprint_patterns: vec!["potentiometer".to_owned(), "rv09".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::AnalogTop, &["1", "VCC"], &["1"], true),
                pin_role(PinRole::AnalogWiper, &["2", "WIPER", "SIG"], &["2"], true),
                pin_role(PinRole::AnalogBottom, &["3", "GND"], &["3"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::AnalogControl,
                requires_adc: true,
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 4. Linear Slide Fader
        ComponentDefinition {
            id: DefinitionId::new("somatic.input.fader"),
            name: "Linear Slide Fader".to_owned(),
            short_name: "FDR".to_owned(),
            class: ComponentClass::ControlInput,
            mounting: MountingPlane::FrontPanel,
            description: "Linear slide potentiometer (45mm/60mm travel) wired to ADC.".to_owned(),
            footprint: Footprint {
                width_mm: 16.0,
                height_mm: 65.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 2.0,
                },
                primitives: vec![FootprintPrimitive::FaderSlot {
                    center_mm: Vec2Mm::ZERO,
                    length_mm: 52.0,
                    cap_width_mm: 12.0,
                    cap_height_mm: 9.0,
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
            params: vec![
                param_enum(
                    "curve",
                    "Taper Curve",
                    "Linear or audio-log response curve",
                    &["linear", "logarithmic", "exponential"],
                    "linear",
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
                    "Invert Travel",
                    "Invert fader direction",
                    false,
                    Some("wiper"),
                ),
            ],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["fader".to_owned(), "slider".to_owned()],
                lib_id_patterns: vec!["somatic:fader".to_owned()],
                value_or_footprint_patterns: vec![
                    "slidepot".to_owned(),
                    "fader".to_owned(),
                    "pta45".to_owned(),
                    "pta60".to_owned(),
                ],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::AnalogTop, &["1", "VCC"], &["1"], true),
                pin_role(PinRole::AnalogWiper, &["2", "WIPER", "SIG"], &["2"], true),
                pin_role(PinRole::AnalogBottom, &["3", "GND"], &["3"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::AnalogControl,
                requires_adc: true,
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 5. FSR Velocity / Pressure Pad
        ComponentDefinition {
            id: DefinitionId::new("somatic.input.fsr_pad"),
            name: "FSR Pressure Pad".to_owned(),
            short_name: "FSR".to_owned(),
            class: ComponentClass::ControlInput,
            mounting: MountingPlane::FrontPanel,
            description: "Force-sensitive resistor voltage-divider velocity & aftertouch pad."
                .to_owned(),
            footprint: Footprint {
                width_mm: 26.0,
                height_mm: 26.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 3.0,
                },
                primitives: vec![FootprintPrimitive::Rect {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 22.0,
                    height_mm: 22.0,
                    corner_radius_mm: 2.5,
                    fill: Some([44, 48, 58]),
                    stroke: Some([120, 134, 154]),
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
            params: vec![
                param_float(
                    "threshold",
                    "Trigger Threshold",
                    "Minimum normalized force to emit Note On",
                    None,
                    0.02,
                    0.5,
                    0.01,
                    0.08,
                    Some("fsr"),
                ),
                param_enum(
                    "velocity_curve",
                    "Velocity Curve",
                    "Strike-to-velocity shaping curve",
                    &["linear", "soft", "hard", "exponential"],
                    "soft",
                    Some("fsr"),
                ),
                param_bool(
                    "poly_aftertouch",
                    "Poly Aftertouch",
                    "Emit pressure updates while pad is held",
                    true,
                    Some("fsr"),
                ),
            ],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["fsr".to_owned(), "fsr_pad".to_owned(), "pad".to_owned()],
                lib_id_patterns: vec!["somatic:fsr".to_owned(), "sensor:fsr".to_owned()],
                value_or_footprint_patterns: vec![
                    "fsr402".to_owned(),
                    "fsr406".to_owned(),
                    "fsr_pad".to_owned(),
                ],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::AnalogTop, &["1", "VCC"], &["1"], true),
                pin_role(PinRole::AnalogWiper, &["SENSE", "SIG", "2"], &["2"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::AnalogControl,
                requires_adc: true,
                requires_divider_resistor: true,
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 6. Discrete Indicator LED
        ComponentDefinition {
            id: DefinitionId::new("somatic.output.led"),
            name: "Indicator LED".to_owned(),
            short_name: "LED".to_owned(),
            class: ComponentClass::ControlOutput,
            mounting: MountingPlane::FrontPanel,
            description: "Single-color discrete indicator LED driven by GPIO, 74HC595, or TLC5947."
                .to_owned(),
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
                    radius_mm: 2.5,
                    color_mode: LedColorMode::Monochrome,
                    fixed_color: Some([255, 176, 46]),
                }],
            },
            capabilities: vec![CapabilitySlot {
                id: "led".to_owned(),
                label: "Indicator LED".to_owned(),
                kind: CapabilityKind::LedOutput {
                    color_mode: LedColorMode::Monochrome,
                    addressable: false,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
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
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["led".to_owned()],
                lib_id_patterns: vec!["somatic:led_indicator".to_owned(), "device:led".to_owned()],
                value_or_footprint_patterns: vec![],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::LedAnode, &["A", "ANODE"], &["2"], true),
                pin_role(PinRole::LedCathode, &["K", "CATHODE"], &["1"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::DirectLed,
                requires_series_resistor: true,
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 7. SK6812 Addressable RGB/RGBW LED
        ComponentDefinition {
            id: DefinitionId::new("somatic.output.sk6812"),
            name: "SK6812 Addressable LED".to_owned(),
            short_name: "SK6812".to_owned(),
            class: ComponentClass::ControlOutput,
            mounting: MountingPlane::FrontPanel,
            description: "SK6812 / SK6812MINI addressable 1-wire RGB/RGBW pixel.".to_owned(),
            footprint: Footprint {
                width_mm: 5.5,
                height_mm: 5.5,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 0.7,
                },
                primitives: vec![FootprintPrimitive::Rect {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 4.5,
                    height_mm: 4.5,
                    corner_radius_mm: 0.5,
                    fill: Some([36, 40, 48]),
                    stroke: Some([130, 145, 165]),
                }],
                led_emitters: vec![LedEmitterSpec {
                    slot_id: "rgb_led".to_owned(),
                    local_offset_mm: Vec2Mm::ZERO,
                    radius_mm: 3.2,
                    color_mode: LedColorMode::Rgb,
                    fixed_color: None,
                }],
            },
            capabilities: vec![CapabilitySlot {
                id: "rgb_led".to_owned(),
                label: "SK6812 RGB".to_owned(),
                kind: CapabilityKind::LedOutput {
                    color_mode: LedColorMode::Rgb,
                    addressable: true,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![param_enum(
                "color_order",
                "Color Byte Order",
                "Pixel protocol wire byte order",
                &["GRB", "GRBW", "RGB"],
                "GRB",
                Some("rgb_led"),
            )],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["sk6812".to_owned(), "sk6812mini".to_owned()],
                lib_id_patterns: vec!["somatic:led_sk6812".to_owned(), "led:sk6812".to_owned()],
                value_or_footprint_patterns: vec!["sk6812".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::LedDataIn, &["DIN", "DI", "DATA_IN"], &["3"], true),
                pin_role(
                    PinRole::LedDataOut,
                    &["DOUT", "DO", "DATA_OUT"],
                    &["1"],
                    false,
                ),
                pin_role(PinRole::PowerVdd, &["VDD", "VCC"], &["4"], true),
                pin_role(PinRole::PowerVss, &["VSS", "GND"], &["2"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::AddressableLedChain,
                requires_power_rails: true,
                supply_voltage_range_v: Some((3.3, 5.5)),
                protocol_label: Some("SK6812".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 8. WS2812B Addressable RGB LED
        ComponentDefinition {
            id: DefinitionId::new("somatic.output.ws2812b"),
            name: "WS2812B Addressable RGB LED".to_owned(),
            short_name: "WS2812".to_owned(),
            class: ComponentClass::ControlOutput,
            mounting: MountingPlane::FrontPanel,
            description: "WS2812B 5050 addressable RGB pixel for daisy-chained spatial effects."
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
                    radius_mm: 3.2,
                    color_mode: LedColorMode::Rgb,
                    fixed_color: None,
                }],
            },
            capabilities: vec![CapabilitySlot {
                id: "rgb_led".to_owned(),
                label: "WS2812B RGB".to_owned(),
                kind: CapabilityKind::LedOutput {
                    color_mode: LedColorMode::Rgb,
                    addressable: true,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![param_enum(
                "color_order",
                "Color Byte Order",
                "Pixel protocol wire byte order",
                &["GRB", "RGB"],
                "GRB",
                Some("rgb_led"),
            )],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["rgb_led".to_owned(), "ws2812b".to_owned()],
                lib_id_patterns: vec![
                    "somatic:ws2812".to_owned(),
                    "led:ws2812".to_owned(),
                    "led:neopixel".to_owned(),
                ],
                value_or_footprint_patterns: vec!["ws2812".to_owned(), "neopixel".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::LedDataIn, &["DIN", "DI", "DATA_IN"], &["4"], true),
                pin_role(
                    PinRole::LedDataOut,
                    &["DOUT", "DO", "DATA_OUT"],
                    &["2"],
                    false,
                ),
                pin_role(PinRole::PowerVdd, &["VDD", "VCC"], &["1"], true),
                pin_role(PinRole::PowerVss, &["VSS", "GND"], &["3"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::AddressableLedChain,
                requires_power_rails: true,
                supply_voltage_range_v: Some((3.5, 5.5)),
                protocol_label: Some("WS2812B".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 9. OLED Display SSD1306
        ComponentDefinition {
            id: DefinitionId::new("somatic.output.oled_ssd1306"),
            name: "SSD1306 OLED Display (128×64)".to_owned(),
            short_name: "OLED".to_owned(),
            class: ComponentClass::ControlOutput,
            mounting: MountingPlane::FrontPanel,
            description: "I2C graphic OLED status readout module.".to_owned(),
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
                    "Display contrast register",
                    None,
                    0,
                    255,
                    200,
                    Some("display"),
                ),
            ],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["display_oled".to_owned(), "oled".to_owned()],
                lib_id_patterns: vec![
                    "somatic:oled".to_owned(),
                    "display_graphic:ssd1306".to_owned(),
                    "ssd1306".to_owned(),
                ],
                value_or_footprint_patterns: vec!["ssd1306".to_owned(), "oled_128x64".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::PowerVdd, &["VCC", "VDD"], &["1"], true),
                pin_role(PinRole::PowerVss, &["GND", "VSS"], &["2"], true),
                pin_role(PinRole::I2cScl, &["SCL", "CLK", "SCK"], &["3"], true),
                pin_role(PinRole::I2cSda, &["SDA", "DATA"], &["4"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::I2cPeripheral,
                requires_i2c_pullups: true,
                requires_power_rails: true,
                supply_voltage_range_v: Some((3.0, 5.5)),
                protocol_label: Some("I2C".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 10. MCU: RP2040 / Raspberry Pi Pico
        ComponentDefinition {
            id: DefinitionId::new("somatic.mcu.rp2040_pico"),
            name: "RP2040 / Raspberry Pi Pico".to_owned(),
            short_name: "RP2040".to_owned(),
            class: ComponentClass::Mcu,
            mounting: MountingPlane::InternalPcb,
            description: "RP2040 microcontroller board (3.3V I/O, 26 GPIO, 3x 12-bit ADC, PIO)."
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
                label: "RP2040 MCU".to_owned(),
                kind: CapabilityKind::McuHost {
                    architecture: "RP2040 (ARM Cortex-M0+, 3.3V)".to_owned(),
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![param_int(
                "scan_rate_hz",
                "Scan Rate",
                "Hardware polling loop frequency",
                Some("Hz"),
                100,
                4000,
                1000,
                Some("mcu"),
            )],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["mcu".to_owned(), "rp2040".to_owned(), "pico".to_owned()],
                lib_id_patterns: vec![
                    "somatic:raspberrypi_pico".to_owned(),
                    "somatic:rp2040".to_owned(),
                    "mcu_module:raspberrypi_pico".to_owned(),
                    "mcu_raspberrypi".to_owned(),
                    "rp2040".to_owned(),
                ],
                value_or_footprint_patterns: vec![
                    "raspberrypi_pico".to_owned(),
                    "rp2040".to_owned(),
                    "pico".to_owned(),
                ],
                ref_prefixes: vec![],
            },
            pin_roles: vec![],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::McuHost,
                max_signal_voltage_v: Some(3.6),
                ..Default::default()
            },
            mcu_pins: rp2040_pico_pins(),
        },
        // 11. 74HC165 8-Bit Input Shift Register
        ComponentDefinition {
            id: DefinitionId::new("somatic.expander.74hc165"),
            name: "74HC165 8-Bit Input Shift Register".to_owned(),
            short_name: "165".to_owned(),
            class: ComponentClass::Expander,
            mounting: MountingPlane::InternalPcb,
            description: "Daisy-chainable 8-bit PISO digital input shift register.".to_owned(),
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
                label: "8-Bit Input SR".to_owned(),
                kind: CapabilityKind::ShiftRegister {
                    bits: 8,
                    direction: ShiftDirection::InputPiso,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["shift_register_in".to_owned(), "74hc165".to_owned()],
                lib_id_patterns: vec![
                    "somatic:shiftreg_74hc165".to_owned(),
                    "74xx:74hc165".to_owned(),
                    "74hc165".to_owned(),
                ],
                value_or_footprint_patterns: vec!["74hc165".to_owned(), "74ls165".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: sr165_pins,
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::ShiftRegisterIn,
                requires_power_rails: true,
                supply_voltage_range_v: Some((2.0, 5.5)),
                protocol_label: Some("74HC165".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 12. 74HC595 8-Bit Output Shift Register
        ComponentDefinition {
            id: DefinitionId::new("somatic.expander.74hc595"),
            name: "74HC595 8-Bit Output Shift Register".to_owned(),
            short_name: "595".to_owned(),
            class: ComponentClass::Expander,
            mounting: MountingPlane::InternalPcb,
            description: "Daisy-chainable 8-bit SIPO digital/LED output shift register.".to_owned(),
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
                label: "8-Bit Output SR".to_owned(),
                kind: CapabilityKind::ShiftRegister {
                    bits: 8,
                    direction: ShiftDirection::OutputSipo,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["shift_register_out".to_owned(), "74hc595".to_owned()],
                lib_id_patterns: vec![
                    "somatic:shiftreg_74hc595".to_owned(),
                    "74xx:74hc595".to_owned(),
                    "74hc595".to_owned(),
                ],
                value_or_footprint_patterns: vec!["74hc595".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: sr595_pins,
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::ShiftRegisterOut,
                requires_power_rails: true,
                supply_voltage_range_v: Some((2.0, 5.5)),
                protocol_label: Some("74HC595".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 13. CD74HC4067 16-Ch Analog Multiplexer
        ComponentDefinition {
            id: DefinitionId::new("somatic.expander.cd74hc4067"),
            name: "CD74HC4067 16-Ch Analog Mux".to_owned(),
            short_name: "MUX16".to_owned(),
            class: ComponentClass::Expander,
            mounting: MountingPlane::InternalPcb,
            description: "16-channel analog/digital multiplexer.".to_owned(),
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
            params: vec![param_int(
                "settle_us",
                "Settling Time",
                "ADC channel switch settle delay",
                Some("us"),
                1,
                100,
                10,
                Some("mux"),
            )],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["mux".to_owned(), "cd74hc4067".to_owned()],
                lib_id_patterns: vec![
                    "somatic:mux_cd74hc4067".to_owned(),
                    "analog_switch:cd74hc4067".to_owned(),
                    "cd74hc4067".to_owned(),
                    "74hc4067".to_owned(),
                ],
                value_or_footprint_patterns: vec!["74hc4067".to_owned(), "cd74hc4067".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: mux4067_pins,
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::AnalogMux,
                requires_power_rails: true,
                supply_voltage_range_v: Some((2.0, 5.5)),
                protocol_label: Some("CD74HC4067".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 14. TLC5947 24-Ch SPI PWM LED Driver
        ComponentDefinition {
            id: DefinitionId::new("somatic.driver.tlc5947"),
            name: "TLC5947 24-Ch SPI PWM LED Driver".to_owned(),
            short_name: "TLC5947".to_owned(),
            class: ComponentClass::LedDriver,
            mounting: MountingPlane::InternalPcb,
            description: "24-channel 12-bit constant-current SPI PWM LED driver.".to_owned(),
            footprint: Footprint {
                width_mm: 18.0,
                height_mm: 32.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.0,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 16.0,
                    height_mm: 30.0,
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
            params: vec![],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["tlc5947".to_owned(), "pwm_led_driver".to_owned()],
                lib_id_patterns: vec![
                    "somatic:driver_tlc5947".to_owned(),
                    "driver_led:tlc5947".to_owned(),
                    "tlc5947".to_owned(),
                ],
                value_or_footprint_patterns: vec!["tlc5947".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: tlc5947_pins,
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::SpiPwmLedDriver,
                requires_power_rails: true,
                supply_voltage_range_v: Some((3.0, 5.5)),
                protocol_label: Some("TLC5947".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 15. IS31FL3731 I2C LED Matrix Driver
        ComponentDefinition {
            id: DefinitionId::new("somatic.driver.is31fl3731"),
            name: "IS31FL3731 I2C LED Matrix Driver".to_owned(),
            short_name: "IS31".to_owned(),
            class: ComponentClass::LedDriver,
            mounting: MountingPlane::InternalPcb,
            description: "144-LED PWM matrix driver over I2C.".to_owned(),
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
                label: "I2C LED Driver".to_owned(),
                kind: CapabilityKind::LedDriver {
                    channels: 144,
                    protocol: DriverProtocol::I2c,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["led_driver".to_owned(), "is31fl3731".to_owned()],
                lib_id_patterns: vec!["is31fl3731".to_owned()],
                value_or_footprint_patterns: vec!["is31fl3731".to_owned()],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::I2cSda, &["SDA"], &["13"], true),
                pin_role(PinRole::I2cScl, &["SCL"], &["12"], true),
                pin_role(PinRole::PowerVdd, &["VCC"], &["17"], true),
                pin_role(PinRole::PowerVss, &["GND"], &["16"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::I2cPeripheral,
                requires_i2c_pullups: true,
                requires_power_rails: true,
                supply_voltage_range_v: Some((2.7, 5.5)),
                protocol_label: Some("I2C".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // 16. 74AHCT125 / 74HCT125 / 74LVC125 Quad Bus Buffer / Level Translator
        ComponentDefinition {
            id: DefinitionId::new("somatic.buffer.74ahct125"),
            name: "74AHCT125 Quad Bus Buffer / Level Shifter".to_owned(),
            short_name: "74AHCT125".to_owned(),
            class: ComponentClass::Expander,
            mounting: MountingPlane::InternalPcb,
            description: "Quad non-inverting 3-state bus buffer / 3.3V-to-5V logic level translator."
                .to_owned(),
            footprint: Footprint {
                width_mm: 10.0,
                height_mm: 16.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 0.8,
                },
                primitives: vec![FootprintPrimitive::IcPackage {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 8.5,
                    height_mm: 14.0,
                    pin_count: 14,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![],
            params: vec![],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["level_shifter".to_owned(), "74ahct125".to_owned(), "buffer".to_owned()],
                lib_id_patterns: vec![
                    "somatic:buffer_74ahct125".to_owned(),
                    "74xx:74ahct125".to_owned(),
                    "74xx:74hct125".to_owned(),
                    "74xx:74lvc125".to_owned(),
                    "74xx:74hc125".to_owned(),
                    "74ahct1g125".to_owned(),
                ],
                value_or_footprint_patterns: vec![
                    "74ahct125".to_owned(),
                    "74hct125".to_owned(),
                    "74lvc125".to_owned(),
                    "74ahct1g125".to_owned(),
                ],
                ref_prefixes: vec![],
            },
            pin_roles: vec![
                pin_role(PinRole::BufferOe(0), &["1~{OE}", "1OE", "~{OE}1", "OE1"], &["1"], false),
                pin_role(PinRole::BufferIn(0), &["1A", "A1", "IN1"], &["2"], false),
                pin_role(PinRole::BufferOut(0), &["1Y", "Y1", "OUT1"], &["3"], false),
                pin_role(PinRole::BufferOe(1), &["2~{OE}", "2OE", "~{OE}2", "OE2"], &["4"], false),
                pin_role(PinRole::BufferIn(1), &["2A", "A2", "IN2"], &["5"], false),
                pin_role(PinRole::BufferOut(1), &["2Y", "Y2", "OUT2"], &["6"], false),
                pin_role(PinRole::BufferOe(2), &["3~{OE}", "3OE", "~{OE}3", "OE3"], &["10"], false),
                pin_role(PinRole::BufferIn(2), &["3A", "A3", "IN3"], &["9"], false),
                pin_role(PinRole::BufferOut(2), &["3Y", "Y3", "OUT3"], &["8"], false),
                pin_role(PinRole::BufferOe(3), &["4~{OE}", "4OE", "~{OE}4", "OE4"], &["13"], false),
                pin_role(PinRole::BufferIn(3), &["4A", "A4", "IN4"], &["12"], false),
                pin_role(PinRole::BufferOut(3), &["4Y", "Y4", "OUT4"], &["11"], false),
                pin_role(PinRole::PowerVdd, &["VCC", "VDD"], &["14"], true),
                pin_role(PinRole::PowerVss, &["GND", "VSS"], &["7"], true),
            ],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::LevelShifterBuffer,
                requires_power_rails: true,
                supply_voltage_range_v: Some((3.0, 5.5)),
                protocol_label: Some("74AHCT125".to_owned()),
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // Support Passives
        passive_def(
            "somatic.passive.resistor",
            "Resistor",
            "R",
            PassiveKind::Resistor,
            &["device:r", "device:r_us", "device:r_small"],
            &["R"],
        ),
        passive_def(
            "somatic.passive.capacitor",
            "Capacitor",
            "C",
            PassiveKind::Capacitor,
            &["device:c", "device:c_small", "device:c_polarized"],
            &["C"],
        ),
        passive_def(
            "somatic.passive.diode",
            "Diode",
            "D",
            PassiveKind::Diode,
            &["device:d", "device:d_small", "device:d_schottky", "diode:"],
            &[],
        ),
        passive_def(
            "somatic.passive.connector",
            "Connector / Header",
            "J",
            PassiveKind::Connector,
            &["connector:", "connector_generic:"],
            &["J", "P", "TP"],
        ),
        passive_def(
            "somatic.passive.power_flag",
            "Power Symbol",
            "PWR",
            PassiveKind::PowerFlag,
            &["power:"],
            &["#PWR", "#FLG"],
        ),
        passive_def(
            "somatic.passive.mounting_hole",
            "Mounting Hole",
            "MH",
            PassiveKind::MountingHole,
            &["mechanical:mountinghole"],
            &["H"],
        ),
        ComponentDefinition {
            id: DefinitionId::new("somatic.power.regulator"),
            name: "DC Power Regulator".to_owned(),
            short_name: "REG".to_owned(),
            class: ComponentClass::SupportPassive,
            mounting: MountingPlane::InternalPcb,
            description: "Linear or switching DC voltage regulator (LDO / buck converter).".to_owned(),
            footprint: Footprint {
                width_mm: 10.0,
                height_mm: 10.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 0.8,
                },
                primitives: vec![],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "passive".to_owned(),
                label: "Power Regulator".to_owned(),
                kind: CapabilityKind::SupportPassive {
                    passive_kind: PassiveKind::PowerRegulator,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["regulator".to_owned(), "ldo".to_owned(), "buck".to_owned()],
                lib_id_patterns: vec![
                    "regulator_linear:".to_owned(),
                    "regulator_switching:".to_owned(),
                    "recom_r78".to_owned(),
                    "lm78".to_owned(),
                    "ams1117".to_owned(),
                    "lm1117".to_owned(),
                    "ap2112".to_owned(),
                ],
                value_or_footprint_patterns: vec![
                    "recom r78".to_owned(),
                    "r-78".to_owned(),
                    "r78k".to_owned(),
                    "ams1117".to_owned(),
                    "lm1117".to_owned(),
                    "lm7805".to_owned(),
                ],
                ref_prefixes: vec![],
            },
            pin_roles: vec![],
            circuit_requirements: CircuitRequirements {
                driver_pattern: DriverPattern::Passive,
                ..Default::default()
            },
            mcu_pins: vec![],
        },
        // Virtual-Only Controls
        ComponentDefinition {
            id: DefinitionId::new("somatic.virtual.button"),
            name: "Virtual Trigger Button".to_owned(),
            short_name: "V-BTN".to_owned(),
            class: ComponentClass::VirtualControl,
            mounting: MountingPlane::VirtualOnly,
            description: "Software/simulation-only trigger button with no physical KiCad hardware."
                .to_owned(),
            footprint: Footprint {
                width_mm: 16.0,
                height_mm: 12.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 2.0,
                },
                primitives: vec![FootprintPrimitive::Rect {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 13.0,
                    height_mm: 9.0,
                    corner_radius_mm: 1.5,
                    fill: Some([36, 48, 66]),
                    stroke: Some([96, 165, 250]),
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "switch".to_owned(),
                label: "Virtual Switch".to_owned(),
                kind: CapabilityKind::DigitalInput { momentary: true },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![],
            kicad_match: KicadMatchRules::default(),
            pin_roles: vec![],
            circuit_requirements: CircuitRequirements::default(),
            mcu_pins: vec![],
        },
        ComponentDefinition {
            id: DefinitionId::new("somatic.virtual.fader"),
            name: "Virtual Macro Slider".to_owned(),
            short_name: "V-SLD".to_owned(),
            class: ComponentClass::VirtualControl,
            mounting: MountingPlane::VirtualOnly,
            description: "Virtual continuous macro control for simulation & UI testing.".to_owned(),
            footprint: Footprint {
                width_mm: 14.0,
                height_mm: 48.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 2.0,
                },
                primitives: vec![FootprintPrimitive::FaderSlot {
                    center_mm: Vec2Mm::ZERO,
                    length_mm: 36.0,
                    cap_width_mm: 10.0,
                    cap_height_mm: 8.0,
                }],
                led_emitters: vec![],
            },
            capabilities: vec![CapabilitySlot {
                id: "wiper".to_owned(),
                label: "Virtual Value".to_owned(),
                kind: CapabilityKind::AnalogInput {
                    resolution_bits: 12,
                    bipolar: false,
                },
                local_offset_mm: Vec2Mm::ZERO,
            }],
            params: vec![],
            kicad_match: KicadMatchRules::default(),
            pin_roles: vec![],
            circuit_requirements: CircuitRequirements::default(),
            mcu_pins: vec![],
        },
        // Explicit Unclassified Fallback
        ComponentDefinition {
            id: DefinitionId::new("somatic.unclassified"),
            name: "Unclassified KiCad Symbol".to_owned(),
            short_name: "UNK".to_owned(),
            class: ComponentClass::Unclassified,
            mounting: MountingPlane::InternalPcb,
            description: "Imported KiCad component with no matching Somatic definition yet."
                .to_owned(),
            footprint: Footprint {
                width_mm: 14.0,
                height_mm: 14.0,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 1.5,
                },
                primitives: vec![FootprintPrimitive::Rect {
                    center_mm: Vec2Mm::ZERO,
                    width_mm: 11.0,
                    height_mm: 11.0,
                    corner_radius_mm: 1.0,
                    fill: Some([56, 42, 34]),
                    stroke: Some([245, 158, 11]),
                }],
                led_emitters: vec![],
            },
            capabilities: vec![],
            params: vec![],
            kicad_match: KicadMatchRules {
                somatic_roles: vec!["ignore".to_owned()],
                ..Default::default()
            },
            pin_roles: vec![],
            circuit_requirements: CircuitRequirements::default(),
            mcu_pins: vec![],
        },
    ]
}

fn passive_def(
    id: &str,
    name: &str,
    short: &str,
    passive_kind: PassiveKind,
    lib_patterns: &[&str],
    ref_prefixes: &[&str],
) -> ComponentDefinition {
    ComponentDefinition {
        id: DefinitionId::new(id),
        name: name.to_owned(),
        short_name: short.to_owned(),
        class: ComponentClass::SupportPassive,
        mounting: MountingPlane::InternalPcb,
        description: format!("Support passive component ({name}) used during circuit derivation."),
        footprint: Footprint {
            width_mm: 6.0,
            height_mm: 3.0,
            outline: OutlineShape::Rect {
                corner_radius_mm: 0.4,
            },
            primitives: vec![],
            led_emitters: vec![],
        },
        capabilities: vec![CapabilitySlot {
            id: "passive".to_owned(),
            label: name.to_owned(),
            kind: CapabilityKind::SupportPassive { passive_kind },
            local_offset_mm: Vec2Mm::ZERO,
        }],
        params: vec![],
        kicad_match: KicadMatchRules {
            somatic_roles: vec![],
            lib_id_patterns: lib_patterns.iter().map(|s| (*s).to_owned()).collect(),
            value_or_footprint_patterns: vec![],
            ref_prefixes: ref_prefixes.iter().map(|s| (*s).to_owned()).collect(),
        },
        pin_roles: vec![],
        circuit_requirements: CircuitRequirements {
            driver_pattern: DriverPattern::Passive,
            ..Default::default()
        },
        mcu_pins: vec![],
    }
}
