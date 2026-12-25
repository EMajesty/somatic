use crate::behaviour::BehaviourConfig;
use crate::derivation::derive_topology;
use crate::hardware::{DerivedTopology, ImportedHardware};
use crate::ids::ComponentId;
use crate::layout::PhysicalLayout;
use crate::library::ComponentRegistry;
use crate::runtime::RuntimeConfig;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

/// Project format v2.0.0: KiCad-authoritative hardware (`hardware`),
/// decoupled surface layout (`layout`), MIDI behaviour (`behaviour`),
/// and spatial LED runtime (`runtime`).
pub const PROJECT_FORMAT_VERSION: &str = "2.0.0";

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Unsupported project format version '{found}' (supported major: 2)")]
    UnsupportedVersion { found: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectMetadata {
    pub name: String,
    pub author: String,
    pub description: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Default for ProjectMetadata {
    fn default() -> Self {
        let now = Utc::now();
        Self {
            name: "Untitled Somatic Controller".to_owned(),
            author: "Somatic Designer".to_owned(),
            description: "DIY MIDI controller imported from KiCad and configured in Somatic."
                .to_owned(),
            created_at: now,
            updated_at: now,
            tags: vec!["kicad".to_owned(), "midi".to_owned()],
        }
    }
}

/// Top-level versioned Somatic project container (v2.0.0).
///
/// - `hardware`: Authoritative read-only electrical snapshot imported from KiCad (schematics + ERC).
/// - `layout`: Surface enclosure, optional multi-PCB assemblies, placements, virtual controls, composites, groups.
/// - `behaviour`: MIDI layers, modifiers, action mappings, bidirectional feedback, param overrides.
/// - `runtime`: Spatial LED effects stack, global brightness, BPM, device preferences.
///
/// Hardware topology is never manually authored; call `derive_topology(&registry)` to compute it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SomaticProject {
    pub format_version: String,
    pub metadata: ProjectMetadata,
    pub hardware: ImportedHardware,
    pub layout: PhysicalLayout,
    pub behaviour: BehaviourConfig,
    pub runtime: RuntimeConfig,
}

impl Default for SomaticProject {
    fn default() -> Self {
        Self {
            format_version: PROJECT_FORMAT_VERSION.to_owned(),
            metadata: ProjectMetadata::default(),
            hardware: ImportedHardware::default(),
            layout: PhysicalLayout::default(),
            behaviour: BehaviourConfig::default(),
            runtime: RuntimeConfig::default(),
        }
    }
}

impl SomaticProject {
    pub fn derive_topology(&self, registry: &ComponentRegistry) -> DerivedTopology {
        derive_topology(&self.hardware, registry)
    }

    pub fn to_json_pretty(&self) -> Result<String, ProjectError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, ProjectError> {
        let value: serde_json::Value = serde_json::from_str(raw)?;
        let version = value
            .get("format_version")
            .and_then(|v| v.as_str())
            .unwrap_or("0.0.0")
            .to_owned();
        let major = version
            .split('.')
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        if major != 2 {
            return Err(ProjectError::UnsupportedVersion { found: version });
        }
        Ok(serde_json::from_value(value)?)
    }

    pub fn save_to_path(&mut self, path: &Path) -> Result<(), ProjectError> {
        self.metadata.updated_at = Utc::now();
        let json = self.to_json_pretty()?;
        std::fs::write(path, format!("{json}\n"))?;
        Ok(())
    }

    pub fn load_from_path(path: &Path) -> Result<Self, ProjectError> {
        let raw = std::fs::read_to_string(path)?;
        Self::from_json_str(&raw)
    }

    /// Unplace imported components (returning them to Unplaced list) or delete virtual-only controls.
    /// Never mutates authoritative KiCad electrical hardware!
    pub fn unplace_or_delete_virtual(&mut self, ids: &[ComponentId]) {
        let deleted_virtuals = self.layout.unplace_or_delete_virtual(ids);
        for vid in &deleted_virtuals {
            self.behaviour.remove_references_to_component(vid);
            self.runtime.remove_references_to_component(vid);
        }
    }
}
