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
/// Somatic remains uncommitted to any single firmware framework; future backends consume
/// `ControllerIr` derived from KiCad schematics + Somatic behaviour.
pub trait FirmwareBackend: Send + Sync {
    fn info(&self) -> FirmwareBackendInfo;
    fn generate(&self, ir: &ControllerIr) -> Result<Vec<GeneratedArtifact>, FirmwareError>;
}

/// Framework-agnostic reference backend exporting `controller_ir.json` and a derived hardware summary.
pub struct NeutralIrExportBackend;

impl FirmwareBackend for NeutralIrExportBackend {
    fn info(&self) -> FirmwareBackendInfo {
        FirmwareBackendInfo {
            id: "somatic.ir_export".to_owned(),
            name: "Neutral Controller IR (JSON)".to_owned(),
            description:
                "Exports framework-agnostic Controller IR JSON and derived KiCad hardware summary."
                    .to_owned(),
            framework_agnostic: true,
            supported_mcus: vec!["Any".to_owned()],
        }
    }

    fn generate(&self, ir: &ControllerIr) -> Result<Vec<GeneratedArtifact>, FirmwareError> {
        let json = ir.to_json_pretty()?;
        let hw = &ir.derived_hardware;
        let mut summary = String::new();
        summary.push_str(&format!("# Somatic Controller IR: {}\n", ir.project_name));
        summary.push_str(&format!(
            "Enclosure: {:.1} x {:.1} mm\n",
            ir.enclosure_mm[0], ir.enclosure_mm[1]
        ));
        summary.push_str(&format!(
            "Board Designs: {} | Active Instances: {} | Harnesses: {} ({} provisional)\n",
            ir.board_design_count,
            ir.board_instance_count,
            ir.harness_link_count,
            ir.unverified_harness_count
        ));
        summary.push_str(&format!("MCUs: {}\n", hw.mcus.len()));
        summary.push_str(&format!("Digital Inputs: {}\n", hw.direct_inputs.len()));
        summary.push_str(&format!("Switch Matrices: {}\n", hw.matrices.len()));
        summary.push_str(&format!("Analog Inputs: {}\n", hw.analog_inputs.len()));
        summary.push_str(&format!("Analog Multiplexers: {}\n", hw.multiplexers.len()));
        summary.push_str(&format!("Rotary Encoders: {}\n", hw.encoders.len()));
        summary.push_str(&format!(
            "Shift Register Chains: {}\n",
            hw.shift_chains.len()
        ));
        summary.push_str(&format!("PWM LED Drivers: {}\n", hw.pwm_led_drivers.len()));
        summary.push_str(&format!(
            "Addressable LED Chains: {} ({} pixels)\n",
            hw.led_chains.len(),
            ir.led_map.len()
        ));
        summary.push_str(&format!("I2C/SPI Buses: {}\n", hw.buses.len()));
        summary.push_str(&format!("Composites: {}\n", ir.composites.len()));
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
