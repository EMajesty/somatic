use crate::behaviour::BehaviourConfig;
use crate::ids::ComponentId;
use crate::layout::PhysicalLayout;
use crate::library::ComponentDefinition;
use crate::runtime::RuntimeConfig;
use crate::topology::HardwareTopology;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

pub const PROJECT_FORMAT_VERSION: &str = "1.0.0";

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Unsupported project format version '{found}' (supported major: 1)")]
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
            name: "Untitled Controller".to_owned(),
            author: "Somatic Designer".to_owned(),
            description: "Custom DIY MIDI controller designed in Somatic.".to_owned(),
            created_at: now,
            updated_at: now,
            tags: vec!["midi".to_owned(), "diy".to_owned()],
        }
    }
}

/// Top-level versioned Somatic project container.
///
/// The four core engineering domains (`layout`, `topology`, `behaviour`, `runtime`)
/// remain logically decoupled and reference one another exclusively through stable IDs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SomaticProject {
    pub format_version: String,
    pub metadata: ProjectMetadata,
    #[serde(default)]
    pub custom_definitions: Vec<ComponentDefinition>,
    pub layout: PhysicalLayout,
    pub topology: HardwareTopology,
    pub behaviour: BehaviourConfig,
    pub runtime: RuntimeConfig,
}

impl Default for SomaticProject {
    fn default() -> Self {
        Self {
            format_version: PROJECT_FORMAT_VERSION.to_owned(),
            metadata: ProjectMetadata::default(),
            custom_definitions: Vec::new(),
            layout: PhysicalLayout::default(),
            topology: HardwareTopology::default(),
            behaviour: BehaviourConfig::default(),
            runtime: RuntimeConfig::default(),
        }
    }
}

impl SomaticProject {
    pub fn to_json_pretty(&self) -> Result<String, ProjectError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, ProjectError> {
        let mut value: serde_json::Value = serde_json::from_str(raw)?;
        migrate_project_value(&mut value)?;
        let project: Self = serde_json::from_value(value)?;
        Ok(project)
    }

    pub fn save_to_path(&mut self, path: &Path) -> Result<(), ProjectError> {
        self.metadata.updated_at = Utc::now();
        let json = self.to_json_pretty()?;
        std::fs::write(path, json)?;
        Ok(())
    }

    pub fn load_from_path(path: &Path) -> Result<Self, ProjectError> {
        let raw = std::fs::read_to_string(path)?;
        Self::from_json_str(&raw)
    }

    /// Cleanly delete components from the layout and scrub dangling references across domains.
    pub fn delete_components(&mut self, ids: &[ComponentId]) {
        self.layout.remove_components(ids);
        for id in ids {
            self.topology.remove_references_to_component(id);
            self.behaviour.remove_references_to_component(id);
            self.runtime.remove_references_to_component(id);
        }
    }
}

/// Forward/backward migration hook for future project format versions.
fn migrate_project_value(value: &mut serde_json::Value) -> Result<(), ProjectError> {
    let version = value
        .get("format_version")
        .and_then(|v| v.as_str())
        .unwrap_or("1.0.0")
        .to_owned();

    let major = version
        .split('.')
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);

    if major != 1 {
        return Err(ProjectError::UnsupportedVersion { found: version });
    }

    // Future 1.x -> 1.y structural migrations happen here before deserialization.
    Ok(())
}
