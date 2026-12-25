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

/// Authoritative `kicad-cli` runner for KiCad schematic netlist export and ERC execution.
#[derive(Clone, Debug)]
pub struct KicadCli {
    binary: PathBuf,
}

impl KicadCli {
    /// Detect `kicad-cli` from the `KICAD_CLI` environment variable or `PATH`.
    pub fn detect() -> Option<Self> {
        if let Ok(explicit) = std::env::var("KICAD_CLI") {
            let p = PathBuf::from(explicit);
            if p.exists() {
                let candidate = Self { binary: p };
                if candidate.version().is_ok() {
                    return Some(candidate);
                }
            }
        }
        let candidate = Self {
            binary: PathBuf::from("kicad-cli"),
        };
        if candidate.version().is_ok() {
            return Some(candidate);
        }
        None
    }

    pub fn binary_path(&self) -> &Path {
        &self.binary
    }

    /// Build a `Command` configured with writable XDG config/data directories so `kicad-cli`
    /// runs cleanly in headless CI, Nix sandboxes, or environments with a read-only `$HOME`.
    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.binary);
        if std::env::var_os("KICAD_USE_SYSTEM_CONFIG").is_none() {
            let base = std::env::temp_dir().join("somatic-kicad-xdg");
            let cfg = base.join("config");
            let data = base.join("data");
            let _ = std::fs::create_dir_all(&cfg);
            let _ = std::fs::create_dir_all(&data);
            cmd.env("XDG_CONFIG_HOME", cfg);
            cmd.env("XDG_DATA_HOME", data);
        }
        cmd
    }

    pub fn version(&self) -> Result<String, KicadCliError> {
        let out = self.command().arg("--version").output()?;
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
        let out = self
            .command()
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

    /// Run `kicad-cli sch erc --format json --severity-all -o <out_json> <sch_path>`.
    /// KiCad ERC writes the JSON report even when violations are present (exit code 0 or 5).
    pub fn run_erc(&self, sch_path: &Path, out_json: &Path) -> Result<(), KicadCliError> {
        let out = self
            .command()
            .args(["sch", "erc", "--format", "json", "--severity-all", "-o"])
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
