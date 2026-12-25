use crate::behaviour::MidiAction;
use crate::ids::{BusId, ChainId, ComponentId, EffectId, HardwareNodeId, MatrixId};
use crate::library::{ComponentRegistry, MountingPlane, TerminalKind};
use crate::project::SomaticProject;
use crate::topology::{BusProtocol, HardwareNodeRole, PinCapability};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticDomain {
    PhysicalLayout,
    HardwareTopology,
    Behaviour,
    Runtime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum DiagnosticTarget {
    Project,
    Component(ComponentId),
    HardwareNode(HardwareNodeId),
    Bus(BusId),
    Matrix(MatrixId),
    Chain(ChainId),
    Effect(EffectId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub domain: DiagnosticDomain,
    pub message: String,
    pub hint: Option<String>,
    pub target: DiagnosticTarget,
}

pub struct ValidationReport {
    pub diagnostics: Vec<Diagnostic>,
}

impl ValidationReport {
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }

    pub fn is_valid(&self) -> bool {
        self.error_count() == 0
    }
}

pub fn validate_project(
    project: &SomaticProject,
    registry: &ComponentRegistry,
) -> ValidationReport {
    let mut diagnostics = Vec::new();

    validate_layout(project, registry, &mut diagnostics);
    validate_topology(project, registry, &mut diagnostics);
    validate_behaviour(project, &mut diagnostics);
    validate_runtime(project, &mut diagnostics);

    diagnostics.sort_by_key(|d| d.severity);
    ValidationReport { diagnostics }
}

fn validate_layout(
    project: &SomaticProject,
    registry: &ComponentRegistry,
    out: &mut Vec<Diagnostic>,
) {
    let enc_bounds = project.layout.enclosure.bounds();
    let mut panel_rects = Vec::new();

    for comp in &project.layout.components {
        let Some(def) = registry.get(&comp.definition_id) else {
            out.push(Diagnostic {
                code: "LAY001".to_owned(),
                severity: Severity::Error,
                domain: DiagnosticDomain::PhysicalLayout,
                message: format!(
                    "Component '{}' references unknown definition '{}'",
                    comp.name, comp.definition_id
                ),
                hint: Some("Register the custom component definition or replace it.".to_owned()),
                target: DiagnosticTarget::Component(comp.id.clone()),
            });
            continue;
        };

        if let Some(bounds) = project.layout.component_bounds_mm(&comp.id, registry) {
            if !enc_bounds.contains_rect(&bounds) {
                out.push(Diagnostic {
                    code: "LAY002".to_owned(),
                    severity: Severity::Error,
                    domain: DiagnosticDomain::PhysicalLayout,
                    message: format!(
                        "Component '{}' extends outside enclosure bounds ({:.0}x{:.0} mm)",
                        comp.name,
                        project.layout.enclosure.width_mm,
                        project.layout.enclosure.height_mm
                    ),
                    hint: Some(
                        "Move the component inward or expand the enclosure dimensions.".to_owned(),
                    ),
                    target: DiagnosticTarget::Component(comp.id.clone()),
                });
            }

            if def.mounting == MountingPlane::FrontPanel {
                panel_rects.push((comp, bounds.shrink(0.5)));
            }
        }
    }

    // Check front-panel footprint overlaps
    for i in 0..panel_rects.len() {
        for j in (i + 1)..panel_rects.len() {
            let (a, ra) = panel_rects[i];
            let (b, rb) = panel_rects[j];
            if ra.intersects(&rb) {
                out.push(Diagnostic {
                    code: "LAY003".to_owned(),
                    severity: Severity::Warning,
                    domain: DiagnosticDomain::PhysicalLayout,
                    message: format!(
                        "Front-panel components '{}' and '{}' overlap physically",
                        a.name, b.name
                    ),
                    hint: Some("Adjust spacing or use alignment/distribution tools.".to_owned()),
                    target: DiagnosticTarget::Component(a.id.clone()),
                });
            }
        }
    }
}

fn validate_topology(
    project: &SomaticProject,
    registry: &ComponentRegistry,
    out: &mut Vec<Diagnostic>,
) {
    let topo = &project.topology;

    let has_mcu = topo.nodes.iter().any(|n| n.role == HardwareNodeRole::Mcu);
    if !has_mcu {
        out.push(Diagnostic {
            code: "TOP001".to_owned(),
            severity: Severity::Error,
            domain: DiagnosticDomain::HardwareTopology,
            message: "No MCU host node configured in hardware topology".to_owned(),
            hint: Some(
                "Add an MCU (e.g., RP2040 or Teensy 4.1) in the Topology Editor.".to_owned(),
            ),
            target: DiagnosticTarget::Project,
        });
    }

    // Track pin occupancy across direct pin assignments, buses, matrices, and daisy chains
    let mut used_pins: BTreeMap<(HardwareNodeId, String), Vec<String>> = BTreeMap::new();

    for pa in &topo.pin_assignments {
        let Some(node) = topo.node(&pa.target_node) else {
            out.push(Diagnostic {
                code: "TOP002".to_owned(),
                severity: Severity::Error,
                domain: DiagnosticDomain::HardwareTopology,
                message: format!(
                    "Pin assignment '{}' targets missing hardware node '{}'",
                    pa.id, pa.target_node
                ),
                hint: None,
                target: DiagnosticTarget::Component(pa.component_id.clone()),
            });
            continue;
        };

        let Some(pin) = node.pin(&pa.target_pin) else {
            out.push(Diagnostic {
                code: "TOP003".to_owned(),
                severity: Severity::Error,
                domain: DiagnosticDomain::HardwareTopology,
                message: format!(
                    "Pin '{}' does not exist on hardware node '{}'",
                    pa.target_pin, node.name
                ),
                hint: None,
                target: DiagnosticTarget::HardwareNode(node.id.clone()),
            });
            continue;
        };

        // Check analog requirement
        if let Some(comp) = project.layout.component(&pa.component_id)
            && let Some(def) = registry.get(&comp.definition_id)
            && let Some(term) = def.terminals.iter().find(|t| t.name == pa.terminal)
            && term.kind == TerminalKind::AnalogIn
            && !pin.has(PinCapability::Adc)
        {
            out.push(Diagnostic {
                code: "TOP004".to_owned(),
                severity: Severity::Error,
                domain: DiagnosticDomain::HardwareTopology,
                message: format!(
                    "Analog terminal '{}.{}' wired to non-ADC pin '{}.{}'",
                    comp.name, pa.terminal, node.name, pin.name
                ),
                hint: Some(
                    "Reassign to an ADC-capable MCU pin or analog multiplexer channel.".to_owned(),
                ),
                target: DiagnosticTarget::Component(comp.id.clone()),
            });
        }

        let owner_label = project
            .layout
            .component(&pa.component_id)
            .map(|c| format!("{}.{}", c.name, pa.terminal))
            .unwrap_or_else(|| format!("{}.{}", pa.component_id, pa.terminal));
        used_pins
            .entry((pa.target_node.clone(), pa.target_pin.clone()))
            .or_default()
            .push(owner_label);
    }

    // Buses: pin usage + I2C address uniqueness
    for bus in &topo.buses {
        for (sig, pin_name) in &bus.host_pins {
            used_pins
                .entry((bus.host_node.clone(), pin_name.clone()))
                .or_default()
                .push(format!("Bus {} ({})", bus.name, sig));
        }

        if matches!(bus.protocol, BusProtocol::I2c { .. }) {
            let mut seen_addrs = BTreeSet::new();
            for dev in &bus.devices {
                let norm = dev.address_or_cs.trim().to_uppercase();
                if !seen_addrs.insert(norm.clone()) {
                    out.push(Diagnostic {
                        code: "TOP005".to_owned(),
                        severity: Severity::Error,
                        domain: DiagnosticDomain::HardwareTopology,
                        message: format!("Duplicate I2C address '{}' on bus '{}'", norm, bus.name),
                        hint: Some(
                            "Change the device address strap or use a second I2C bus.".to_owned(),
                        ),
                        target: DiagnosticTarget::Bus(bus.id.clone()),
                    });
                }
            }
        }
    }

    // Matrices: pin usage + cell bounds + duplicate cells
    for matrix in &topo.matrices {
        for (i, pin_name) in matrix.row_pins.iter().enumerate() {
            used_pins
                .entry((matrix.host_node.clone(), pin_name.clone()))
                .or_default()
                .push(format!("Matrix {} R{}", matrix.name, i));
        }
        for (i, pin_name) in matrix.col_pins.iter().enumerate() {
            used_pins
                .entry((matrix.host_node.clone(), pin_name.clone()))
                .or_default()
                .push(format!("Matrix {} C{}", matrix.name, i));
        }
        let mut seen_cells = BTreeSet::new();
        for cell in &matrix.cells {
            if cell.row >= matrix.row_pins.len() || cell.col >= matrix.col_pins.len() {
                out.push(Diagnostic {
                    code: "TOP006".to_owned(),
                    severity: Severity::Error,
                    domain: DiagnosticDomain::HardwareTopology,
                    message: format!(
                        "Matrix '{}' cell ({},{}) exceeds matrix dimensions {}x{}",
                        matrix.name,
                        cell.row,
                        cell.col,
                        matrix.row_pins.len(),
                        matrix.col_pins.len()
                    ),
                    hint: None,
                    target: DiagnosticTarget::Matrix(matrix.id.clone()),
                });
            }
            if !seen_cells.insert((cell.row, cell.col)) {
                out.push(Diagnostic {
                    code: "TOP007".to_owned(),
                    severity: Severity::Error,
                    domain: DiagnosticDomain::HardwareTopology,
                    message: format!(
                        "Duplicate assignment at cell ({},{}) in matrix '{}'",
                        cell.row, cell.col, matrix.name
                    ),
                    hint: None,
                    target: DiagnosticTarget::Matrix(matrix.id.clone()),
                });
            }
        }
    }

    // Daisy chains: pin usage + duplicate/out-of-range indices
    for chain in &topo.daisy_chains {
        used_pins
            .entry((chain.host_node.clone(), chain.data_pin.clone()))
            .or_default()
            .push(format!("Chain {} DATA", chain.name));
        if let Some(ref clk) = chain.clock_pin {
            used_pins
                .entry((chain.host_node.clone(), clk.clone()))
                .or_default()
                .push(format!("Chain {} CLK", chain.name));
        }
        if let Some(ref latch) = chain.latch_pin {
            used_pins
                .entry((chain.host_node.clone(), latch.clone()))
                .or_default()
                .push(format!("Chain {} LATCH", chain.name));
        }
        let mut seen_idx = BTreeSet::new();
        for entry in &chain.entries {
            if entry.index >= chain.chain_length {
                out.push(Diagnostic {
                    code: "TOP008".to_owned(),
                    severity: Severity::Error,
                    domain: DiagnosticDomain::HardwareTopology,
                    message: format!(
                        "Daisy chain '{}' index {} exceeds chain length {}",
                        chain.name, entry.index, chain.chain_length
                    ),
                    hint: Some("Increase chain_length or adjust entry index.".to_owned()),
                    target: DiagnosticTarget::Chain(chain.id.clone()),
                });
            }
            if !seen_idx.insert(entry.index) {
                out.push(Diagnostic {
                    code: "TOP009".to_owned(),
                    severity: Severity::Error,
                    domain: DiagnosticDomain::HardwareTopology,
                    message: format!(
                        "Duplicate daisy-chain index {} in '{}'",
                        entry.index, chain.name
                    ),
                    hint: None,
                    target: DiagnosticTarget::Chain(chain.id.clone()),
                });
            }
        }
    }

    // Report pin conflicts
    for ((node_id, pin_name), owners) in used_pins {
        if owners.len() > 1 {
            let node_name = topo
                .node(&node_id)
                .map(|n| n.name.as_str())
                .unwrap_or(node_id.as_str());
            out.push(Diagnostic {
                code: "TOP010".to_owned(),
                severity: Severity::Error,
                domain: DiagnosticDomain::HardwareTopology,
                message: format!(
                    "Pin conflict on '{}.{}': shared by {}",
                    node_name,
                    pin_name,
                    owners.join(", ")
                ),
                hint: Some("Reassign one of the conflicting signals to an unused pin.".to_owned()),
                target: DiagnosticTarget::HardwareNode(node_id),
            });
        }
    }

    // Warn about front-panel components that have no electrical wiring yet
    for comp in &project.layout.components {
        let Some(def) = registry.get(&comp.definition_id) else {
            continue;
        };
        if def.mounting == MountingPlane::FrontPanel && !topo.is_component_wired(&comp.id) {
            out.push(Diagnostic {
                code: "TOP011".to_owned(),
                severity: Severity::Warning,
                domain: DiagnosticDomain::HardwareTopology,
                message: format!(
                    "Component '{}' is not wired in hardware topology",
                    comp.name
                ),
                hint: Some("Bind it to a pin, bus, matrix, or daisy chain.".to_owned()),
                target: DiagnosticTarget::Component(comp.id.clone()),
            });
        }
    }
}

fn validate_behaviour(project: &SomaticProject, out: &mut Vec<Diagnostic>) {
    let valid_layers: BTreeSet<_> = project.behaviour.layers.iter().map(|l| &l.id).collect();
    let mut seen_midi: BTreeMap<(String, String, String), ComponentId> = BTreeMap::new();

    for b in &project.behaviour.bindings {
        if !valid_layers.contains(&b.layer_id) {
            out.push(Diagnostic {
                code: "BEH001".to_owned(),
                severity: Severity::Error,
                domain: DiagnosticDomain::Behaviour,
                message: format!("Binding references unknown layer '{}'", b.layer_id),
                hint: None,
                target: DiagnosticTarget::Component(b.component_id.clone()),
            });
        }

        match &b.action {
            MidiAction::Note {
                channel,
                note,
                velocity,
                ..
            } => {
                if !(1..=16).contains(channel) || *note > 127 || *velocity > 127 {
                    out.push(Diagnostic {
                        code: "BEH002".to_owned(),
                        severity: Severity::Error,
                        domain: DiagnosticDomain::Behaviour,
                        message: format!(
                            "Invalid MIDI Note range (Ch {}, Note {}, Vel {})",
                            channel, note, velocity
                        ),
                        hint: Some(
                            "MIDI channels are 1-16; notes and velocity are 0-127.".to_owned(),
                        ),
                        target: DiagnosticTarget::Component(b.component_id.clone()),
                    });
                }
                let key = (
                    b.layer_id.0.clone(),
                    b.modifier_id
                        .as_ref()
                        .map(|m| m.0.clone())
                        .unwrap_or_default(),
                    format!("NOTE:{}:{}", channel, note),
                );
                if let Some(prev) = seen_midi.insert(key, b.component_id.clone())
                    && prev != b.component_id
                {
                    out.push(Diagnostic {
                        code: "BEH005".to_owned(),
                        severity: Severity::Info,
                        domain: DiagnosticDomain::Behaviour,
                        message: format!(
                            "Ch{} Note {} is mapped on multiple controls in layer '{}'",
                            channel, note, b.layer_id
                        ),
                        hint: None,
                        target: DiagnosticTarget::Component(b.component_id.clone()),
                    });
                }
            }
            MidiAction::ControlChange {
                channel,
                cc,
                min,
                max,
                ..
            } => {
                if !(1..=16).contains(channel) || *cc > 127 || *min > 127 || *max > 127 {
                    out.push(Diagnostic {
                        code: "BEH003".to_owned(),
                        severity: Severity::Error,
                        domain: DiagnosticDomain::Behaviour,
                        message: format!("Invalid MIDI CC range (Ch {}, CC {})", channel, cc),
                        hint: Some("MIDI channels are 1-16; CC and values are 0-127.".to_owned()),
                        target: DiagnosticTarget::Component(b.component_id.clone()),
                    });
                }
                let key = (
                    b.layer_id.0.clone(),
                    b.modifier_id
                        .as_ref()
                        .map(|m| m.0.clone())
                        .unwrap_or_default(),
                    format!("CC:{}:{}", channel, cc),
                );
                if let Some(prev) = seen_midi.insert(key, b.component_id.clone())
                    && prev != b.component_id
                {
                    out.push(Diagnostic {
                        code: "BEH006".to_owned(),
                        severity: Severity::Info,
                        domain: DiagnosticDomain::Behaviour,
                        message: format!(
                            "Ch{} CC {} is mapped on multiple controls in layer '{}'",
                            channel, cc, b.layer_id
                        ),
                        hint: None,
                        target: DiagnosticTarget::Component(b.component_id.clone()),
                    });
                }
            }
            MidiAction::LayerSwitch { target_layer, .. }
                if !valid_layers.contains(target_layer) =>
            {
                out.push(Diagnostic {
                    code: "BEH004".to_owned(),
                    severity: Severity::Error,
                    domain: DiagnosticDomain::Behaviour,
                    message: format!("Layer switch targets missing layer '{}'", target_layer),
                    hint: None,
                    target: DiagnosticTarget::Component(b.component_id.clone()),
                });
            }
            _ => {}
        }
    }
}

fn validate_runtime(project: &SomaticProject, out: &mut Vec<Diagnostic>) {
    for fx in &project.runtime.effects {
        if fx.palette.is_empty() {
            out.push(Diagnostic {
                code: "RUN001".to_owned(),
                severity: Severity::Warning,
                domain: DiagnosticDomain::Runtime,
                message: format!(
                    "Spatial LED effect '{}' has an empty color palette",
                    fx.name
                ),
                hint: Some("Add at least one color stop.".to_owned()),
                target: DiagnosticTarget::Effect(fx.id.clone()),
            });
        }
    }
}
