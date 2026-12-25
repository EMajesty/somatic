use serde::{Deserialize, Serialize};
use somatic_core::{
    BehaviourConfig, BusDefinition, ComponentId, ComponentRegistry, DaisyChainConfig,
    DaisyChainKind, HardwareNode, MatrixConfig, PinAssignment, RuntimeConfig, SomaticProject,
    ValidationReport, Vec2Mm, validate_project,
};
use std::collections::BTreeMap;
use thiserror::Error;

pub const CONTROLLER_IR_VERSION: &str = "0.1.0";

#[derive(Debug, Error)]
pub enum IrCompileError {
    #[error(
        "Project failed validation with {error_count} error(s); fix errors before compiling IR"
    )]
    ValidationFailed { error_count: usize },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IrLedPixel {
    pub chain_id: String,
    pub pixel_index: usize,
    pub component_id: ComponentId,
    pub slot_id: String,
    pub position_mm: Vec2Mm,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IrControlDescriptor {
    pub component_id: ComponentId,
    pub name: String,
    pub definition_id: String,
    pub position_mm: Vec2Mm,
    pub capabilities: Vec<String>,
    pub params: BTreeMap<String, serde_json::Value>,
}

/// Framework-agnostic intermediate representation of a Somatic controller project.
///
/// Future firmware backends (Embassy/Rust, QMK, Arduino/Teensy, C++/Pico SDK, etc.)
/// consume this compiled IR without coupling to Somatic's editor state or UI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControllerIr {
    pub ir_version: String,
    pub project_name: String,
    pub enclosure_mm: [f32; 2],
    pub hardware_nodes: Vec<HardwareNode>,
    pub pin_assignments: Vec<PinAssignment>,
    pub buses: Vec<BusDefinition>,
    pub matrices: Vec<MatrixConfig>,
    pub daisy_chains: Vec<DaisyChainConfig>,
    pub controls: Vec<IrControlDescriptor>,
    pub led_map: Vec<IrLedPixel>,
    pub behaviour: BehaviourConfig,
    pub runtime: RuntimeConfig,
}

impl ControllerIr {
    pub fn compile(
        project: &SomaticProject,
        registry: &ComponentRegistry,
        allow_validation_errors: bool,
    ) -> Result<(Self, ValidationReport), IrCompileError> {
        let report = validate_project(project, registry);
        if !allow_validation_errors && !report.is_valid() {
            return Err(IrCompileError::ValidationFailed {
                error_count: report.error_count(),
            });
        }

        let emitters = project.layout.world_led_emitters(registry);

        let mut led_map = Vec::new();
        for chain in &project.topology.daisy_chains {
            if chain.kind != DaisyChainKind::AddressableLedWs2812 {
                continue;
            }
            for entry in &chain.entries {
                let pos = emitters
                    .iter()
                    .find(|e| {
                        e.component_id == entry.component_id && e.slot_id == entry.slot_or_terminal
                    })
                    .map(|e| e.world_pos_mm)
                    .or_else(|| {
                        project
                            .layout
                            .component(&entry.component_id)
                            .map(|c| c.position_mm)
                    })
                    .unwrap_or(Vec2Mm::ZERO);

                led_map.push(IrLedPixel {
                    chain_id: chain.id.0.clone(),
                    pixel_index: entry.index,
                    component_id: entry.component_id.clone(),
                    slot_id: entry.slot_or_terminal.clone(),
                    position_mm: pos,
                });
            }
        }
        led_map.sort_by_key(|p| (p.chain_id.clone(), p.pixel_index));

        let mut controls = Vec::new();
        for comp in &project.layout.components {
            let Some(def) = registry.get(&comp.definition_id) else {
                continue;
            };
            let mut merged_params = BTreeMap::new();
            for schema in &def.params {
                let val = project
                    .behaviour
                    .get_param(&comp.id, &schema.key)
                    .unwrap_or(&schema.default);
                if let Ok(json_val) = serde_json::to_value(val) {
                    merged_params.insert(schema.key.clone(), json_val);
                }
            }
            controls.push(IrControlDescriptor {
                component_id: comp.id.clone(),
                name: comp.name.clone(),
                definition_id: comp.definition_id.0.clone(),
                position_mm: comp.position_mm,
                capabilities: def
                    .capabilities
                    .iter()
                    .map(|c| format!("{}:{}", c.id, c.kind.short_badge()))
                    .collect(),
                params: merged_params,
            });
        }

        let ir = Self {
            ir_version: CONTROLLER_IR_VERSION.to_owned(),
            project_name: project.metadata.name.clone(),
            enclosure_mm: [
                project.layout.enclosure.width_mm,
                project.layout.enclosure.height_mm,
            ],
            hardware_nodes: project.topology.nodes.clone(),
            pin_assignments: project.topology.pin_assignments.clone(),
            buses: project.topology.buses.clone(),
            matrices: project.topology.matrices.clone(),
            daisy_chains: project.topology.daisy_chains.clone(),
            controls,
            led_map,
            behaviour: project.behaviour.clone(),
            runtime: project.runtime.clone(),
        };

        Ok((ir, report))
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}
