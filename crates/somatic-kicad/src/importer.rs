use crate::cli::KicadCli;
use crate::erc::{ErcError, parse_kicad_erc_json};
use crate::netlist::{NetlistError, parse_kicad_netlist};
use crate::pcb::{ParsedPcb, PcbError, parse_kicad_pcb};
use crate::schematic::{SchematicError, parse_kicad_schematic};
use somatic_core::{ComponentRegistry, ErcReport, ImportedHardware, Vec2Mm};
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum KicadImportError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Unsupported KiCad file extension '{0}'")]
    UnsupportedExtension(String),
    #[error("Netlist import error: {0}")]
    Netlist(#[from] NetlistError),
    #[error("Schematic import error: {0}")]
    Schematic(#[from] SchematicError),
    #[error("PCB import error: {0}")]
    Pcb(#[from] PcbError),
    #[error("ERC JSON error: {0}")]
    Erc(#[from] ErcError),
}

/// Import authoritative electrical hardware from a KiCad schematic (`.kicad_sch`) or netlist (`.net`).
///
/// When importing `.kicad_sch` and `prefer_kicad_cli` is true, Somatic invokes `kicad-cli sch export netlist`
/// (and `kicad-cli sch erc --format json`) if `kicad-cli` is available; otherwise it transparently falls back
/// to the native Rust `.kicad_sch` S-expression parser and loads a sidecar `.erc.json` if present.
pub fn import_schematic_path(
    path: &Path,
    registry: &ComponentRegistry,
    prefer_kicad_cli: bool,
) -> Result<ImportedHardware, KicadImportError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let display_path = path.display().to_string();

    match ext.as_str() {
        "net" => {
            let raw = std::fs::read_to_string(path)?;
            let mut hw = parse_kicad_netlist(&display_path, "kicad .net import", &raw, registry)?;
            if let Some(erc) = try_load_sidecar_erc(path) {
                hw.erc_report = Some(erc);
            }
            Ok(hw)
        }
        "kicad_sch" => {
            if prefer_kicad_cli && let Some(cli) = KicadCli::detect() {
                let tmp_dir = std::env::temp_dir();
                let stamp = std::process::id();
                let net_out = tmp_dir.join(format!("somatic_export_{stamp}.net"));
                let erc_out = tmp_dir.join(format!("somatic_erc_{stamp}.json"));

                if cli.export_netlist(path, &net_out).is_ok()
                    && let Ok(net_raw) = std::fs::read_to_string(&net_out)
                {
                    let _ = std::fs::remove_file(&net_out);
                    let mut hw = parse_kicad_netlist(
                        &display_path,
                        "kicad-cli sch export netlist",
                        &net_raw,
                        registry,
                    )?;
                    if cli.run_erc(path, &erc_out).is_ok()
                        && let Ok(erc_raw) = std::fs::read_to_string(&erc_out)
                    {
                        let _ = std::fs::remove_file(&erc_out);
                        if let Ok(erc) = parse_kicad_erc_json(&erc_raw) {
                            hw.erc_report = Some(erc);
                        }
                    }
                    return Ok(hw);
                }
            }

            let raw = std::fs::read_to_string(path)?;
            let mut hw = parse_kicad_schematic(&display_path, &raw, registry)?;
            if let Some(erc) = try_load_sidecar_erc(path) {
                hw.erc_report = Some(erc);
            }
            Ok(hw)
        }
        other => Err(KicadImportError::UnsupportedExtension(other.to_owned())),
    }
}

pub fn import_pcb_path(
    path: &Path,
    surface_origin_mm: Vec2Mm,
) -> Result<ParsedPcb, KicadImportError> {
    let raw = std::fs::read_to_string(path)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("PCB Assembly");
    Ok(parse_kicad_pcb(
        &path.display().to_string(),
        name,
        &raw,
        surface_origin_mm,
    )?)
}

pub fn import_erc_path(path: &Path) -> Result<ErcReport, KicadImportError> {
    let raw = std::fs::read_to_string(path)?;
    Ok(parse_kicad_erc_json(&raw)?)
}

fn try_load_sidecar_erc(sch_path: &Path) -> Option<ErcReport> {
    let stem = sch_path.file_stem()?.to_str()?;
    let candidate = sch_path.with_file_name(format!("{stem}.erc.json"));
    if !candidate.exists() {
        return None;
    }
    let raw = std::fs::read_to_string(candidate).ok()?;
    parse_kicad_erc_json(&raw).ok()
}
