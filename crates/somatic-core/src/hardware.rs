use crate::geometry::Vec2Mm;
use crate::ids::{BoardInstanceId, ComponentId, DefinitionId, HarnessId};
use crate::library::ShiftDirection;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Authoritative provenance metadata for an imported KiCad schematic / netlist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchematicSource {
    pub path: String,
    pub importer: String,
    pub imported_at: DateTime<Utc>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub tool_version: Option<String>,
    pub sheet_count: usize,
    #[serde(default)]
    pub sheet_paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedPin {
    pub number: String,
    pub name: String,
    #[serde(default)]
    pub pin_type: String,
}

/// An electrical component imported authoritatively from KiCad (`kicad-cli`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedComponent {
    /// Stable identity anchored to `Somatic_Id` or full hierarchical KiCad UUID path.
    /// In resolved multi-board hardware, this is board-qualified (`"<instance_id>::<local_id>"`).
    pub id: ComponentId,
    /// Board instance owning this component in resolved multi-board hardware (`None` inside a `BoardDesign`).
    #[serde(default)]
    pub board_instance_id: Option<BoardInstanceId>,
    /// Unqualified schematic reference inside its owning board design (e.g. `"SW1"`).
    #[serde(default)]
    pub local_reference: String,
    /// Full hierarchical KiCad UUID path (e.g. `"/sheet-uuid/sym-uuid"`), unique across repeated sheets.
    #[serde(default)]
    pub kicad_path: Option<String>,
    /// Leaf symbol UUID (or primary unit UUID for multi-unit symbols).
    #[serde(default)]
    pub kicad_uuid: Option<String>,
    /// All unit UUIDs when a component is a multi-unit symbol.
    #[serde(default)]
    pub unit_uuids: Vec<String>,
    /// Human-readable hierarchical sheet path (e.g. `"/"`, `"/Channel_1/"`).
    #[serde(default)]
    pub sheet_path: String,
    pub reference: String,
    pub value: String,
    pub lib_id: String,
    #[serde(default)]
    pub footprint: String,
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
    #[serde(default)]
    pub pins: Vec<ImportedPin>,
    pub definition_id: DefinitionId,
    #[serde(default)]
    pub definition_override: Option<DefinitionId>,
    pub display_name: String,
}

impl ImportedComponent {
    pub fn effective_definition_id(&self) -> &DefinitionId {
        self.definition_override
            .as_ref()
            .unwrap_or(&self.definition_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetNode {
    pub component_id: ComponentId,
    pub reference: String,
    pub pin_number: String,
    #[serde(default)]
    pub pin_name: String,
}

/// Distinguishes authoritative KiCad schematic connectivity from cross-board harness assignments.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NetProvenance {
    /// Connectivity defined strictly within a single authoritative KiCad schematic.
    #[default]
    SchematicAuthoritative,
    /// Connectivity formed by merging nets across one or more connector-to-connector harness links.
    HarnessInterconnected {
        harness_ids: Vec<HarnessId>,
        all_verified: bool,
    },
}

impl NetProvenance {
    pub fn is_unverified_harness(&self) -> bool {
        matches!(
            self,
            Self::HarnessInterconnected {
                all_verified: false,
                ..
            }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportedNet {
    pub code: i32,
    pub name: String,
    #[serde(default)]
    pub is_power: bool,
    #[serde(default)]
    pub is_ground: bool,
    /// Parsed nominal rail voltage in volts (e.g., `Some(3.3)` for `+3V3`, `Some(5.0)` for `+5V`).
    #[serde(default)]
    pub voltage_v: Option<f32>,
    #[serde(default)]
    pub provenance: NetProvenance,
    pub nodes: Vec<NetNode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErcSeverity {
    Error,
    Warning,
    Exclusion,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErcViolation {
    pub violation_type: String,
    pub severity: ErcSeverity,
    pub description: String,
    pub sheet: String,
    #[serde(default)]
    pub position_mm: Option<Vec2Mm>,
    #[serde(default)]
    pub items: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ErcReport {
    pub source: String,
    #[serde(default)]
    pub generated_at: Option<String>,
    pub violations: Vec<ErcViolation>,
}

/// Authoritative electrical hardware snapshot imported from KiCad (read-only in Somatic).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportedHardware {
    #[serde(default)]
    pub sources: Vec<SchematicSource>,
    #[serde(default)]
    pub components: Vec<ImportedComponent>,
    #[serde(default)]
    pub nets: Vec<ImportedNet>,
    #[serde(default)]
    pub erc_report: Option<ErcReport>,
}

impl ImportedHardware {
    pub fn component(&self, id: &ComponentId) -> Option<&ImportedComponent> {
        self.components.iter().find(|c| &c.id == id)
    }

    pub fn component_mut(&mut self, id: &ComponentId) -> Option<&mut ImportedComponent> {
        self.components.iter_mut().find(|c| &c.id == id)
    }

    pub fn component_by_reference(&self, reference: &str) -> Option<&ImportedComponent> {
        self.components
            .iter()
            .find(|c| c.reference.eq_ignore_ascii_case(reference))
    }

    pub fn components_by_reference(&self, reference: &str) -> Vec<&ImportedComponent> {
        self.components
            .iter()
            .filter(|c| c.reference.eq_ignore_ascii_case(reference))
            .collect()
    }

    pub fn component_by_kicad_path(&self, path: &str) -> Option<&ImportedComponent> {
        let norm = normalize_kicad_path(path);
        self.components.iter().find(|c| {
            c.kicad_path
                .as_deref()
                .is_some_and(|p| normalize_kicad_path(p) == norm)
        })
    }

    pub fn components_by_leaf_uuid(&self, uuid: &str) -> Vec<&ImportedComponent> {
        let needle = uuid.trim().trim_matches('/').to_ascii_lowercase();
        let leaf = needle.rsplit('/').next().unwrap_or(&needle);
        self.components
            .iter()
            .filter(|c| {
                c.kicad_uuid
                    .as_deref()
                    .is_some_and(|u| u.trim_matches('/').eq_ignore_ascii_case(leaf))
                    || c.unit_uuids
                        .iter()
                        .any(|u| u.trim_matches('/').eq_ignore_ascii_case(leaf))
            })
            .collect()
    }

    pub fn nets_for_component(&self, id: &ComponentId) -> Vec<(&ImportedNet, &NetNode)> {
        let mut out = Vec::new();
        for net in &self.nets {
            for node in &net.nodes {
                if &node.component_id == id {
                    out.push((net, node));
                }
            }
        }
        out
    }
}

pub fn normalize_kicad_path(path: &str) -> String {
    let trimmed = path.trim().trim_matches('/');
    trimmed
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("/")
}

// ============================================================================
// READ-ONLY DERIVED HARDWARE TOPOLOGY (computed from ImportedHardware)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DerivedPullMode {
    InternalRecommended,
    ExternalPullUp,
    ExternalPullDown,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DerivedSignalSource {
    McuGpio {
        mcu_id: ComponentId,
        mcu_ref: String,
        pin_number: String,
        gpio_name: String,
    },
    ShiftRegisterBit {
        chain_id: String,
        chip_ref: String,
        bit_index: usize,
    },
    ShiftRegisterOutBit {
        chain_id: String,
        chip_ref: String,
        bit_index: usize,
    },
    MultiplexerChannel {
        mux_id: ComponentId,
        mux_ref: String,
        channel: u8,
    },
    PwmDriverChannel {
        driver_id: String,
        chip_ref: String,
        channel: u8,
    },
    SwitchMatrixCell {
        matrix_name: String,
        row: usize,
        col: usize,
    },
}

impl DerivedSignalSource {
    pub fn summary(&self) -> String {
        match self {
            Self::McuGpio {
                mcu_ref, gpio_name, ..
            } => format!("{mcu_ref}.{gpio_name}"),
            Self::ShiftRegisterBit {
                chip_ref,
                bit_index,
                ..
            } => format!("{chip_ref}[in bit {bit_index}]"),
            Self::ShiftRegisterOutBit {
                chip_ref,
                bit_index,
                ..
            } => format!("{chip_ref}[out bit {bit_index}]"),
            Self::MultiplexerChannel {
                mux_ref, channel, ..
            } => format!("{mux_ref}.C{channel}"),
            Self::PwmDriverChannel {
                chip_ref, channel, ..
            } => format!("{chip_ref}.OUT{channel}"),
            Self::SwitchMatrixCell {
                matrix_name,
                row,
                col,
            } => format!("{matrix_name}[R{row},C{col}]"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedMcuPinUsage {
    pub physical_pin: String,
    pub gpio_name: String,
    pub adc_channel: Option<u8>,
    pub net_name: String,
    pub assigned_role: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedMcu {
    pub component_id: ComponentId,
    pub reference: String,
    pub model: String,
    pub pin_usage: Vec<DerivedMcuPinUsage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedDirectInput {
    pub component_id: ComponentId,
    pub reference: String,
    pub slot_id: String,
    pub source: DerivedSignalSource,
    pub active_low: bool,
    pub pull_mode: DerivedPullMode,
    pub pull_resistor_ref: Option<String>,
    pub net_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedAnalogInput {
    pub component_id: ComponentId,
    pub reference: String,
    pub slot_id: String,
    pub mcu_id: ComponentId,
    pub mcu_ref: String,
    pub gpio_name: String,
    pub adc_channel: u8,
    pub via_mux: Option<(ComponentId, String, u8)>,
    pub divider_resistor_ref: Option<String>,
    pub net_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedEncoder {
    pub component_id: ComponentId,
    pub reference: String,
    pub channel_a: DerivedSignalSource,
    pub channel_b: DerivedSignalSource,
    pub push_switch: Option<DerivedSignalSource>,
    /// Polarity of the optional push switch (`Some(true)` = active-low to GND, `Some(false)` = active-high from power rail).
    #[serde(default)]
    pub push_active_low: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedMatrixCell {
    pub row: usize,
    pub col: usize,
    pub component_id: ComponentId,
    pub reference: String,
    pub diode_ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedSwitchMatrix {
    pub name: String,
    pub mcu_id: ComponentId,
    pub mcu_ref: String,
    pub row_pins: Vec<String>,
    pub col_pins: Vec<String>,
    pub has_all_diodes: bool,
    pub cells: Vec<DerivedMatrixCell>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedMultiplexer {
    pub component_id: ComponentId,
    pub reference: String,
    pub mcu_id: ComponentId,
    pub mcu_ref: String,
    pub sig_gpio: String,
    pub adc_channel: Option<u8>,
    pub select_pins: Vec<String>,
    pub enable_tied_low: bool,
    pub connected_channels: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedShiftBit {
    pub bit_index: usize,
    pub chip_ref: String,
    pub chip_pin: String,
    pub component_id: ComponentId,
    pub component_ref: String,
    pub pin_label: String,
    pub net_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedShiftChain {
    pub id: String,
    pub direction: ShiftDirection,
    pub mcu_id: ComponentId,
    pub mcu_ref: String,
    pub data_pin: String,
    pub clock_pin: String,
    pub latch_pin: String,
    #[serde(default)]
    pub series_resistor_refs: Vec<String>,
    pub chip_ids: Vec<ComponentId>,
    pub chip_refs: Vec<String>,
    pub bits: Vec<DerivedShiftBit>,
    #[serde(default)]
    pub via_unverified_harness: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedLedPixel {
    pub pixel_index: usize,
    pub component_id: ComponentId,
    pub reference: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedLedChain {
    pub id: String,
    pub protocol: String,
    pub mcu_id: ComponentId,
    pub mcu_ref: String,
    pub data_pin: String,
    pub series_resistor_ref: Option<String>,
    #[serde(default)]
    pub level_shifter_ref: Option<String>,
    #[serde(default)]
    pub external_tail_connector: Option<String>,
    pub pixels: Vec<DerivedLedPixel>,
    #[serde(default)]
    pub via_unverified_harness: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedPwmOutput {
    pub channel: u8,
    pub chip_ref: String,
    pub component_id: ComponentId,
    pub reference: String,
    /// Optional color/pin channel label (e.g. `"R"`, `"G"`, `"B"` on RGB encoders).
    #[serde(default)]
    pub channel_label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedPwmLedDriver {
    pub id: String,
    pub model: String,
    pub mcu_id: ComponentId,
    pub mcu_ref: String,
    pub data_pin: String,
    pub clock_pin: String,
    pub latch_pin: String,
    #[serde(default)]
    pub blank_pin: Option<String>,
    #[serde(default)]
    pub iref_resistor_ref: Option<String>,
    pub chip_refs: Vec<String>,
    pub outputs: Vec<DerivedPwmOutput>,
    #[serde(default)]
    pub via_unverified_harness: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedDirectLed {
    pub component_id: ComponentId,
    pub reference: String,
    pub source: DerivedSignalSource,
    pub series_resistor_ref: Option<String>,
    pub net_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedBusDevice {
    pub component_id: ComponentId,
    pub reference: String,
    pub model: String,
    pub address_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedBus {
    pub name: String,
    pub protocol: String,
    pub mcu_id: ComponentId,
    pub mcu_ref: String,
    pub signal_pins: BTreeMap<String, String>,
    pub devices: Vec<DerivedBusDevice>,
    pub has_pullups: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CircuitIssueSeverity {
    Error,
    Unsupported,
    Ambiguous,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CircuitIssue {
    pub code: String,
    pub severity: CircuitIssueSeverity,
    pub message: String,
    pub hint: Option<String>,
    #[serde(default)]
    pub component_ids: Vec<ComponentId>,
    #[serde(default)]
    pub net_name: Option<String>,
}

/// Complete read-only hardware topology derived deterministically from KiCad netlists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedTopology {
    pub mcus: Vec<DerivedMcu>,
    pub direct_inputs: Vec<DerivedDirectInput>,
    pub analog_inputs: Vec<DerivedAnalogInput>,
    pub encoders: Vec<DerivedEncoder>,
    pub matrices: Vec<DerivedSwitchMatrix>,
    pub multiplexers: Vec<DerivedMultiplexer>,
    pub shift_chains: Vec<DerivedShiftChain>,
    pub led_chains: Vec<DerivedLedChain>,
    pub pwm_led_drivers: Vec<DerivedPwmLedDriver>,
    pub direct_leds: Vec<DerivedDirectLed>,
    pub buses: Vec<DerivedBus>,
    pub issues: Vec<CircuitIssue>,
}

impl DerivedTopology {
    pub fn describe_component_wiring(&self, id: &ComponentId) -> Vec<String> {
        let mut lines = Vec::new();
        for inp in &self.direct_inputs {
            if &inp.component_id == id {
                lines.push(format!(
                    "DIG IN .{} ← {} ({:?}, net '{}')",
                    inp.slot_id,
                    inp.source.summary(),
                    inp.pull_mode,
                    inp.net_name
                ));
            }
        }
        for m in &self.matrices {
            for cell in &m.cells {
                if &cell.component_id == id {
                    let diode = cell
                        .diode_ref
                        .as_deref()
                        .map(|d| format!(" (diode {d})"))
                        .unwrap_or_else(|| " (no diode!)".to_owned());
                    lines.push(format!(
                        "MATRIX {} [R{}, C{}]{}",
                        m.name, cell.row, cell.col, diode
                    ));
                }
            }
        }
        for an in &self.analog_inputs {
            if &an.component_id == id {
                let via = an
                    .via_mux
                    .as_ref()
                    .map(|(_, r, ch)| format!(" via {r}.C{ch}"))
                    .unwrap_or_default();
                let div = an
                    .divider_resistor_ref
                    .as_ref()
                    .map(|r| format!(" (divider {r})"))
                    .unwrap_or_default();
                lines.push(format!(
                    "ADC IN .{} ← {}.{} (ADC{}){}{}",
                    an.slot_id, an.mcu_ref, an.gpio_name, an.adc_channel, via, div
                ));
            }
        }
        for enc in &self.encoders {
            if &enc.component_id == id {
                let sw = enc
                    .push_switch
                    .as_ref()
                    .map(|s| {
                        let pol = match enc.push_active_low {
                            Some(true) => " active-low",
                            Some(false) => " active-high",
                            None => "",
                        };
                        format!(", SW={}{pol}", s.summary())
                    })
                    .unwrap_or_default();
                lines.push(format!(
                    "ENCODER A={}, B={}{}",
                    enc.channel_a.summary(),
                    enc.channel_b.summary(),
                    sw
                ));
            }
        }
        for ch in &self.led_chains {
            for px in &ch.pixels {
                if &px.component_id == id {
                    lines.push(format!(
                        "{} pixel #{} ← {}.{} ({})",
                        ch.protocol, px.pixel_index, ch.mcu_ref, ch.data_pin, ch.id
                    ));
                }
            }
        }
        for drv in &self.pwm_led_drivers {
            for out in &drv.outputs {
                if &out.component_id == id {
                    let ch_lbl = out
                        .channel_label
                        .as_deref()
                        .map(|c| format!(" [{c}]"))
                        .unwrap_or_default();
                    lines.push(format!(
                        "{} {}.OUT{}{} ({})",
                        drv.model, out.chip_ref, out.channel, ch_lbl, drv.id
                    ));
                }
            }
        }
        for led in &self.direct_leds {
            if &led.component_id == id {
                let r = led
                    .series_resistor_ref
                    .as_ref()
                    .map(|r| format!(" via {r}"))
                    .unwrap_or_default();
                lines.push(format!("LED ← {}{}", led.source.summary(), r));
            }
        }
        for bus in &self.buses {
            for dev in &bus.devices {
                if &dev.component_id == id {
                    let addr = dev
                        .address_hint
                        .as_deref()
                        .map(|a| format!(" @ {a}"))
                        .unwrap_or_default();
                    lines.push(format!("{} bus '{}'{}", bus.protocol, bus.name, addr));
                }
            }
        }
        lines
    }
}
