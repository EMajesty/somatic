use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum KicadCliError {
    #[error("kicad-cli executable not found in PATH or KICAD_CLI")]
    NotFound,
    #[error("Failed to launch kicad-cli: {0}")]
    Io(#[from] std::io::Error),
    #[error("kicad-cli exited with status {code}: {stderr}")]
    CommandFailed { code: i32, stderr: String },
}

/// Thin wrapper around `kicad-cli` for netlist export and ERC execution.
#[derive(Clone, Debug)]
pub struct KicadCli {
    binary: PathBuf,
}

impl KicadCli {
    pub fn detect() -> Option<Self> {
        if let Ok(explicit) = std::env::var("KICAD_CLI") {
            let p = PathBuf::from(explicit);
            if p.exists() {
                return Some(Self { binary: p });
            }
        }
        let candidate = PathBuf::from("kicad-cli");
        if Command::new(&candidate)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Some(Self { binary: candidate });
        }
        None
    }

    pub fn version(&self) -> Result<String, KicadCliError> {
        let out = Command::new(&self.binary).arg("--version").output()?;
        if !out.status.success() {
            return Err(KicadCliError::CommandFailed {
                code: out.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    /// Run `kicad-cli sch export netlist --format kicadsexpr -o <out_net> <sch_path>`.
    pub fn export_netlist(&self, sch_path: &Path, out_net: &Path) -> Result<(), KicadCliError> {
        let out = Command::new(&self.binary)
            .args(["sch", "export", "netlist", "--format", "kicadsexpr", "-o"])
            .arg(out_net)
            .arg(sch_path)
            .output()?;
        if !out.status.success() {
            return Err(KicadCliError::CommandFailed {
                code: out.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(())
    }

    /// Run `kicad-cli sch erc --format json -o <out_json> <sch_path>`.
    /// Note: KiCad ERC returns exit code 0 (or 5 with `--exit-code-violations`); we accept any output file produced.
    pub fn run_erc(&self, sch_path: &Path, out_json: &Path) -> Result<(), KicadCliError> {
        let out = Command::new(&self.binary)
            .args(["sch", "erc", "--format", "json", "-o"])
            .arg(out_json)
            .arg(sch_path)
            .output()?;
        if !out_json.exists() && !out.status.success() {
            return Err(KicadCliError::CommandFailed {
                code: out.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(())
    }
}
