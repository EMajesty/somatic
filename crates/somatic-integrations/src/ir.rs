use serde::{Deserialize, Serialize};
use somatic_core::{
    BehaviourConfig, ComponentId, ComponentRegistry, CompositeControl, DerivedTopology,
    RuntimeConfig, SomaticProject, ValidationReport, Vec2Mm, validate_project,
};
use std::collections::BTreeMap;
use thiserror::Error;

pub const CONTROLLER_IR_VERSION: &str = "0.3.0";

#[derive(Debug, Error)]
pub enum IrCompileError {
    #[error(
        "Project failed validation with {error_count} error(s); resolve errors before compiling IR"
    )]
    ValidationFailed { error_count: usize },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IrLedPixel {
    pub chain_id: String,
    pub pixel_index: usize,
    pub component_id: ComponentId,
    pub reference: String,
    pub position_mm: Vec2Mm,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IrControlDescriptor {
    pub component_id: ComponentId,
    pub reference: String,
    pub display_name: String,
    pub definition_id: String,
    pub position_mm: Option<Vec2Mm>,
    pub capabilities: Vec<String>,
    pub params: BTreeMap<String, serde_json::Value>,
}

/// Framework-agnostic intermediate representation compiled from KiCad-derived hardware
/// topology, surface placements, MIDI behaviour, and spatial LED runtime configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControllerIr {
    pub ir_version: String,
    pub project_name: String,
    pub enclosure_mm: [f32; 2],
    pub board_design_count: usize,
    pub board_instance_count: usize,
    pub harness_link_count: usize,
    pub unverified_harness_count: usize,
    pub derived_hardware: DerivedTopology,
    pub controls: Vec<IrControlDescriptor>,
    pub composites: Vec<CompositeControl>,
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
        let resolved = project.resolve_hardware();
        let (derived, report) = validate_project(project, registry);
        if !allow_validation_errors && !report.is_valid() {
            return Err(IrCompileError::ValidationFailed {
                error_count: report.error_count(),
            });
        }

        let emitters = project
            .layout
            .world_led_emitters(&resolved.hardware, registry);

        let mut led_map = Vec::new();
        for chain in &derived.led_chains {
            for px in &chain.pixels {
                let pos = emitters
                    .iter()
                    .find(|e| e.component_id == px.component_id)
                    .map(|e| e.world_pos_mm)
                    .or_else(|| {
                        project
                            .layout
                            .placement(&px.component_id)
                            .map(|p| p.position_mm)
                    })
                    .unwrap_or(Vec2Mm::ZERO);
                led_map.push(IrLedPixel {
                    chain_id: chain.id.clone(),
                    pixel_index: px.pixel_index,
                    component_id: px.component_id.clone(),
                    reference: px.reference.clone(),
                    position_mm: pos,
                });
            }
        }

        let mut controls = Vec::new();
        for comp in &resolved.hardware.components {
            let Some(def) = registry.get(comp.effective_definition_id()) else {
                continue;
            };
            if def.is_passive() {
                continue;
            }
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
                reference: comp.reference.clone(),
                display_name: comp.display_name.clone(),
                definition_id: def.id.0.clone(),
                position_mm: project.layout.placement(&comp.id).map(|p| p.position_mm),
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
            board_design_count: project.system.designs.len(),
            board_instance_count: project
                .system
                .instances
                .iter()
                .filter(|i| i.enabled)
                .count(),
            harness_link_count: project
                .system
                .harness_links
                .iter()
                .filter(|h| h.enabled)
                .count(),
            unverified_harness_count: report.unverified_harness_count(),
            derived_hardware: derived,
            controls,
            composites: project.layout.composites.clone(),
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
