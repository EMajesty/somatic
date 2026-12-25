use crate::ir::ControllerIr;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FirmwareError {
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("Backend error: {0}")]
    Backend(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareBackendInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub framework_agnostic: bool,
    pub supported_mcus: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedArtifact {
    pub relative_path: String,
    pub content: String,
}

/// Extension point for future firmware generation backends.
///
/// Somatic deliberately stays uncommitted to a single firmware framework;
/// any code generator (Rust/Embassy, C++/Pico SDK, Arduino/Teensy, QMK/ZMK, etc.)
/// implements this trait against the stable `ControllerIr`.
pub trait FirmwareBackend: Send + Sync {
    fn info(&self) -> FirmwareBackendInfo;
    fn generate(&self, ir: &ControllerIr) -> Result<Vec<GeneratedArtifact>, FirmwareError>;
}

/// Reference framework-agnostic backend that exports the compiled Controller IR JSON
/// and a pinout/bill-of-signals summary for downstream generators or custom firmware.
pub struct NeutralIrExportBackend;

impl FirmwareBackend for NeutralIrExportBackend {
    fn info(&self) -> FirmwareBackendInfo {
        FirmwareBackendInfo {
            id: "somatic.ir_export".to_owned(),
            name: "Neutral Controller IR (JSON)".to_owned(),
            description: "Exports framework-agnostic Controller IR JSON and hardware pinout table."
                .to_owned(),
            framework_agnostic: true,
            supported_mcus: vec!["Any".to_owned()],
        }
    }

    fn generate(&self, ir: &ControllerIr) -> Result<Vec<GeneratedArtifact>, FirmwareError> {
        let json = ir.to_json_pretty()?;
        let mut summary = String::new();
        summary.push_str(&format!(
            "# Somatic Controller IR Summary: {}\n",
            ir.project_name
        ));
        summary.push_str(&format!(
            "Enclosure: {:.1} x {:.1} mm\n",
            ir.enclosure_mm[0], ir.enclosure_mm[1]
        ));
        summary.push_str(&format!("Hardware Nodes: {}\n", ir.hardware_nodes.len()));
        summary.push_str(&format!("Pin Assignments: {}\n", ir.pin_assignments.len()));
        summary.push_str(&format!("Buses: {}\n", ir.buses.len()));
        summary.push_str(&format!("Matrices: {}\n", ir.matrices.len()));
        summary.push_str(&format!("Daisy Chains: {}\n", ir.daisy_chains.len()));
        summary.push_str(&format!("Spatial LED Pixels: {}\n", ir.led_map.len()));
        summary.push_str(&format!("MIDI Bindings: {}\n", ir.behaviour.bindings.len()));

        Ok(vec![
            GeneratedArtifact {
                relative_path: "controller_ir.json".to_owned(),
                content: json,
            },
            GeneratedArtifact {
                relative_path: "hardware_summary.txt".to_owned(),
                content: summary,
            },
        ])
    }
}
