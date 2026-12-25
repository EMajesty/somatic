use crate::ids::{BusId, ChainId, ComponentId, HardwareNodeId, MatrixId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardwareNodeRole {
    Mcu,
    Multiplexer,
    ShiftRegisterIn,
    ShiftRegisterOut,
    LedDriver,
}

impl HardwareNodeRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mcu => "MCU",
            Self::Multiplexer => "Multiplexer",
            Self::ShiftRegisterIn => "Shift Reg (In)",
            Self::ShiftRegisterOut => "Shift Reg (Out)",
            Self::LedDriver => "LED Driver",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinCapability {
    Gpio,
    Adc,
    Pwm,
    I2c,
    Spi,
    Uart,
    Pio,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HardwarePin {
    pub name: String,
    pub capabilities: Vec<PinCapability>,
}

impl HardwarePin {
    pub fn has(&self, cap: PinCapability) -> bool {
        self.capabilities.contains(&cap)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HardwareNode {
    pub id: HardwareNodeId,
    pub name: String,
    #[serde(default)]
    pub component_id: Option<ComponentId>,
    pub role: HardwareNodeRole,
    pub part_model: String,
    pub pins: Vec<HardwarePin>,
    #[serde(default)]
    pub diagram_pos: [f32; 2],
}

impl HardwareNode {
    pub fn pin(&self, name: &str) -> Option<&HardwarePin> {
        self.pins.iter().find(|p| p.name == name)
    }

    pub fn rp2040(
        id: HardwareNodeId,
        name: impl Into<String>,
        component_id: Option<ComponentId>,
        diagram_pos: [f32; 2],
    ) -> Self {
        let mut pins = Vec::new();
        for n in 0..=22 {
            let mut caps = vec![PinCapability::Gpio, PinCapability::Pwm, PinCapability::Pio];
            if matches!(n, 0 | 1 | 4 | 5 | 8 | 9 | 12 | 13) {
                caps.push(PinCapability::Uart);
            }
            if matches!(n, 0..=11) {
                caps.push(PinCapability::I2c);
            }
            if matches!(n, 2 | 3 | 4 | 5 | 10 | 11 | 12 | 13 | 16 | 17 | 18 | 19) {
                caps.push(PinCapability::Spi);
            }
            pins.push(HardwarePin {
                name: format!("GP{n}"),
                capabilities: caps,
            });
        }
        for n in 26..=28 {
            pins.push(HardwarePin {
                name: format!("GP{n}"),
                capabilities: vec![
                    PinCapability::Gpio,
                    PinCapability::Adc,
                    PinCapability::Pwm,
                    PinCapability::Pio,
                ],
            });
        }
        Self {
            id,
            name: name.into(),
            component_id,
            role: HardwareNodeRole::Mcu,
            part_model: "RP2040".to_owned(),
            pins,
            diagram_pos,
        }
    }

    pub fn cd74hc4067(
        id: HardwareNodeId,
        name: impl Into<String>,
        component_id: Option<ComponentId>,
        diagram_pos: [f32; 2],
    ) -> Self {
        let mut pins = Vec::new();
        for ch in 0..16 {
            pins.push(HardwarePin {
                name: format!("C{ch}"),
                capabilities: vec![PinCapability::Gpio, PinCapability::Adc],
            });
        }
        for ctrl in ["SIG", "S0", "S1", "S2", "S3"] {
            pins.push(HardwarePin {
                name: ctrl.to_owned(),
                capabilities: vec![PinCapability::Gpio, PinCapability::Adc],
            });
        }
        Self {
            id,
            name: name.into(),
            component_id,
            role: HardwareNodeRole::Multiplexer,
            part_model: "CD74HC4067".to_owned(),
            pins,
            diagram_pos,
        }
    }

    pub fn sr_74hc165(
        id: HardwareNodeId,
        name: impl Into<String>,
        component_id: Option<ComponentId>,
        diagram_pos: [f32; 2],
    ) -> Self {
        let mut pins = Vec::new();
        for bit in 0..8 {
            pins.push(HardwarePin {
                name: format!("D{bit}"),
                capabilities: vec![PinCapability::Gpio],
            });
        }
        Self {
            id,
            name: name.into(),
            component_id,
            role: HardwareNodeRole::ShiftRegisterIn,
            part_model: "74HC165".to_owned(),
            pins,
            diagram_pos,
        }
    }

    pub fn is31fl3731(
        id: HardwareNodeId,
        name: impl Into<String>,
        component_id: Option<ComponentId>,
        diagram_pos: [f32; 2],
    ) -> Self {
        let pins = vec![
            HardwarePin {
                name: "SDA".to_owned(),
                capabilities: vec![PinCapability::I2c],
            },
            HardwarePin {
                name: "SCL".to_owned(),
                capabilities: vec![PinCapability::I2c],
            },
        ];
        Self {
            id,
            name: name.into(),
            component_id,
            role: HardwareNodeRole::LedDriver,
            part_model: "IS31FL3731".to_owned(),
            pins,
            diagram_pos,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullMode {
    None,
    PullUp,
    PullDown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElectricalConfig {
    pub pull: PullMode,
    pub active_low: bool,
    pub adc_bits: Option<u8>,
}

impl Default for ElectricalConfig {
    fn default() -> Self {
        Self {
            pull: PullMode::PullUp,
            active_low: true,
            adc_bits: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinAssignment {
    pub id: String,
    pub component_id: ComponentId,
    pub terminal: String,
    pub target_node: HardwareNodeId,
    pub target_pin: String,
    pub electrical: ElectricalConfig,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "protocol", rename_all = "snake_case")]
pub enum BusProtocol {
    I2c { clock_khz: u32 },
    Spi { clock_mhz: f32, mode: u8 },
    Uart { baud: u32 },
    OneWireLed { chipset: String, timing_khz: u32 },
}

impl BusProtocol {
    pub fn label(&self) -> &'static str {
        match self {
            Self::I2c { .. } => "I2C",
            Self::Spi { .. } => "SPI",
            Self::Uart { .. } => "UART",
            Self::OneWireLed { .. } => "1-Wire LED",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BusDeviceAttachment {
    pub target_id: String,
    pub is_component: bool,
    pub address_or_cs: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BusDefinition {
    pub id: BusId,
    pub name: String,
    pub protocol: BusProtocol,
    pub host_node: HardwareNodeId,
    pub host_pins: BTreeMap<String, String>,
    pub devices: Vec<BusDeviceAttachment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatrixKind {
    SwitchMatrix,
    LedMatrix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiodeDirection {
    ColToRow,
    RowToCol,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MatrixCellMapping {
    pub row: usize,
    pub col: usize,
    pub component_id: ComponentId,
    pub terminal: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MatrixConfig {
    pub id: MatrixId,
    pub name: String,
    pub kind: MatrixKind,
    pub host_node: HardwareNodeId,
    pub row_pins: Vec<String>,
    pub col_pins: Vec<String>,
    pub diode_direction: DiodeDirection,
    pub cells: Vec<MatrixCellMapping>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DaisyChainKind {
    ShiftRegisterIn74Hc165,
    ShiftRegisterOut74Hc595,
    AddressableLedWs2812,
}

impl DaisyChainKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ShiftRegisterIn74Hc165 => "74HC165 Input Chain",
            Self::ShiftRegisterOut74Hc595 => "74HC595 Output Chain",
            Self::AddressableLedWs2812 => "WS2812B LED Chain",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DaisyChainEntry {
    pub index: usize,
    pub component_id: ComponentId,
    pub slot_or_terminal: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DaisyChainConfig {
    pub id: ChainId,
    pub name: String,
    pub kind: DaisyChainKind,
    pub host_node: HardwareNodeId,
    pub data_pin: String,
    pub clock_pin: Option<String>,
    pub latch_pin: Option<String>,
    pub chain_length: usize,
    pub entries: Vec<DaisyChainEntry>,
}

/// Domain 2: Hardware topology (MCU, expanders, pins, buses, matrices, daisy chains).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HardwareTopology {
    pub nodes: Vec<HardwareNode>,
    pub pin_assignments: Vec<PinAssignment>,
    pub buses: Vec<BusDefinition>,
    pub matrices: Vec<MatrixConfig>,
    pub daisy_chains: Vec<DaisyChainConfig>,
}

impl HardwareTopology {
    pub fn node(&self, id: &HardwareNodeId) -> Option<&HardwareNode> {
        self.nodes.iter().find(|n| &n.id == id)
    }

    pub fn node_mut(&mut self, id: &HardwareNodeId) -> Option<&mut HardwareNode> {
        self.nodes.iter_mut().find(|n| &n.id == id)
    }

    pub fn assignments_for_component(&self, id: &ComponentId) -> Vec<&PinAssignment> {
        self.pin_assignments
            .iter()
            .filter(|a| &a.component_id == id)
            .collect()
    }

    pub fn matrix_cells_for_component(
        &self,
        id: &ComponentId,
    ) -> Vec<(&MatrixConfig, &MatrixCellMapping)> {
        let mut res = Vec::new();
        for m in &self.matrices {
            for cell in &m.cells {
                if &cell.component_id == id {
                    res.push((m, cell));
                }
            }
        }
        res
    }

    pub fn chain_entries_for_component(
        &self,
        id: &ComponentId,
    ) -> Vec<(&DaisyChainConfig, &DaisyChainEntry)> {
        let mut res = Vec::new();
        for ch in &self.daisy_chains {
            for entry in &ch.entries {
                if &entry.component_id == id {
                    res.push((ch, entry));
                }
            }
        }
        res
    }

    pub fn is_component_wired(&self, id: &ComponentId) -> bool {
        self.pin_assignments.iter().any(|a| &a.component_id == id)
            || self
                .matrices
                .iter()
                .any(|m| m.cells.iter().any(|c| &c.component_id == id))
            || self
                .daisy_chains
                .iter()
                .any(|ch| ch.entries.iter().any(|e| &e.component_id == id))
            || self.buses.iter().any(|b| {
                b.devices
                    .iter()
                    .any(|d| d.is_component && d.target_id == id.as_str())
            })
            || self
                .nodes
                .iter()
                .any(|n| n.component_id.as_ref() == Some(id))
    }

    pub fn remove_references_to_component(&mut self, id: &ComponentId) {
        self.pin_assignments.retain(|a| &a.component_id != id);
        for m in &mut self.matrices {
            m.cells.retain(|c| &c.component_id != id);
        }
        for ch in &mut self.daisy_chains {
            ch.entries.retain(|e| &e.component_id != id);
        }
        for b in &mut self.buses {
            b.devices
                .retain(|d| !(d.is_component && d.target_id == id.as_str()));
        }
        for n in &mut self.nodes {
            if n.component_id.as_ref() == Some(id) {
                n.component_id = None;
            }
        }
    }
}
