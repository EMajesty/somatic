use serde::{Deserialize, Serialize};
use somatic_core::{DefinitionId, Vec2Mm};
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CadImportError {
    #[error("I/O error reading CAD file: {0}")]
    Io(#[from] std::io::Error),
    #[error("Unsupported CAD format: {0}")]
    UnsupportedFormat(String),
    #[error("CAD parser error: {0}")]
    Parse(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CadSourceFormat {
    KiCadPcb,
    KiCadSchematic,
    KiCadNetlist,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportedFootprint {
    pub reference: String,
    pub footprint_library_id: String,
    pub position_mm: Vec2Mm,
    pub rotation_deg: f32,
    pub suggested_definition: Option<DefinitionId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedNet {
    pub net_name: String,
    pub connected_pins: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CadImportPreview {
    pub source_format: CadSourceFormat,
    pub board_size_mm: Option<[f32; 2]>,
    pub footprints: Vec<ImportedFootprint>,
    pub nets: Vec<ImportedNet>,
    pub notes: Vec<String>,
}

/// Extension point for importing physical placements and electrical nets from EDA tools (e.g. KiCad).
pub trait CadImporter: Send + Sync {
    fn name(&self) -> &'static str;
    fn supported_extensions(&self) -> &'static [&'static str];
    fn preview_import(&self, path: &Path) -> Result<CadImportPreview, CadImportError>;
}

/// Foundation KiCad importer interface: detects `.kicad_pcb` / `.kicad_sch` S-expression headers
/// and prepares a structured `CadImportPreview` boundary for full footprint/netlist extraction.
pub struct KiCadImporter;

impl CadImporter for KiCadImporter {
    fn name(&self) -> &'static str {
        "KiCad S-Expression Importer (Interface Preview)"
    }

    fn supported_extensions(&self) -> &'static [&'static str] {
        &["kicad_pcb", "kicad_sch", "net"]
    }

    fn preview_import(&self, path: &Path) -> Result<CadImportPreview, CadImportError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let format = match ext.as_str() {
            "kicad_pcb" => CadSourceFormat::KiCadPcb,
            "kicad_sch" => CadSourceFormat::KiCadSchematic,
            "net" => CadSourceFormat::KiCadNetlist,
            other => return Err(CadImportError::UnsupportedFormat(other.to_owned())),
        };

        let content = std::fs::read_to_string(path)?;
        if !content.trim_start().starts_with('(') {
            return Err(CadImportError::Parse(
                "Expected KiCad S-expression starting with '('".to_owned(),
            ));
        }

        // Count footprint/symbol declarations as an initial structural scan.
        let fp_count = content.matches("(footprint ").count();
        let sym_count = content.matches("(symbol ").count();

        Ok(CadImportPreview {
            source_format: format,
            board_size_mm: None,
            footprints: Vec::new(),
            nets: Vec::new(),
            notes: vec![format!(
                "Validated KiCad S-expression container (detected {fp_count} footprints, {sym_count} symbols). Full geometry & netlist mapper plugs into CadImporter."
            )],
        })
    }
}
