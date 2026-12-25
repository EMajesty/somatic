use crate::cli::{KicadCli, KicadCliError};
use crate::erc::{ErcError, parse_kicad_erc_json};
use crate::netlist::{NetlistError, parse_kicad_netlist};
use crate::pcb::{PcbError, parse_kicad_pcb};
use somatic_core::{ComponentRegistry, ErcReport, ImportedHardware, PcbBoardTemplate, Vec2Mm};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum KicadImportError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Unsupported KiCad file extension '{0}' (expected .kicad_sch or .net)")]
    UnsupportedExtension(String),
    #[error(
        "kicad-cli is required to import .kicad_sch files directly (not found in PATH or KICAD_CLI). Install KiCad 8+ or export a KiCad S-expression netlist (.net)."
    )]
    KicadCliUnavailable,
    #[error("kicad-cli error: {0}")]
    KicadCli(#[from] KicadCliError),
    #[error("Netlist import error: {0}")]
    Netlist(#[from] NetlistError),
    #[error("PCB import error: {0}")]
    Pcb(#[from] PcbError),
    #[error("ERC JSON error: {0}")]
    Erc(#[from] ErcError),
}

/// Import authoritative electrical hardware from a KiCad schematic (`.kicad_sch`) or netlist (`.net`).
///
/// - `.kicad_sch` executes `kicad-cli sch export netlist --format kicadsexpr` and
///   `kicad-cli sch erc --format json --severity-all` as the single authoritative electrical backend.
/// - `.net` parses a KiCad S-expression netlist directly and loads a sidecar `.erc.json` if present.
pub fn import_schematic_path(
    path: &Path,
    registry: &ComponentRegistry,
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
            let cli = KicadCli::detect().ok_or(KicadImportError::KicadCliUnavailable)?;
            import_schematic_with_cli(path, &cli, registry)
        }
        other => Err(KicadImportError::UnsupportedExtension(other.to_owned())),
    }
}

/// Execute `kicad-cli` explicitly on a `.kicad_sch` root schematic to export its authoritative
/// netlist and ERC report.
pub fn import_schematic_with_cli(
    path: &Path,
    cli: &KicadCli,
    registry: &ComponentRegistry,
) -> Result<ImportedHardware, KicadImportError> {
    let display_path = path.display().to_string();
    let tmp_dir = std::env::temp_dir();
    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let net_out = tmp_dir.join(format!("somatic_export_{pid}_{seq}.net"));
    let erc_out = tmp_dir.join(format!("somatic_erc_{pid}_{seq}.json"));

    cli.export_netlist(path, &net_out)?;
    let net_raw = std::fs::read_to_string(&net_out)?;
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
        hw.erc_report = Some(parse_kicad_erc_json(&erc_raw)?);
    } else {
        let _ = std::fs::remove_file(&erc_out);
    }

    Ok(hw)
}

pub fn import_pcb_path(
    path: &Path,
    local_offset_mm: Vec2Mm,
) -> Result<PcbBoardTemplate, KicadImportError> {
    let raw = std::fs::read_to_string(path)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("PCB Assembly");
    Ok(parse_kicad_pcb(
        &path.display().to_string(),
        name,
        &raw,
        local_offset_mm,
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
