use crate::behaviour::BehaviourConfig;
use crate::derivation::derive_topology;
use crate::geometry::Vec2Mm;
use crate::hardware::DerivedTopology;
use crate::ids::{BoardInstanceId, ComponentId};
use crate::layout::PhysicalLayout;
use crate::library::ComponentRegistry;
use crate::multiboard::{BoardInstance, BoardOrientation, HardwareSystem, ResolvedSystemHardware};
use crate::reimport::{
    apply_pcb_import, extract_metadata_composites_for_instance, plan_pcb_import,
};
use crate::runtime::RuntimeConfig;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

/// Project format v3.0.0: Modular multi-board KiCad-authoritative hardware (`system`),
/// decoupled surface layout (`layout`), MIDI behaviour (`behaviour`),
/// and spatial LED runtime (`runtime`).
pub const PROJECT_FORMAT_VERSION: &str = "3.0.0";

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Unsupported project format version '{found}' (supported major: 3)")]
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
            description:
                "Modular DIY MIDI controller imported from KiCad and configured in Somatic."
                    .to_owned(),
            created_at: now,
            updated_at: now,
            tags: vec!["kicad".to_owned(), "midi".to_owned()],
        }
    }
}

/// Top-level versioned Somatic project container (v3.0.0).
///
/// - `system`: Authoritative KiCad board designs, physical board instances (including repeated
///   instances of the same design), and explicit connector-to-connector harness assignments.
/// - `layout`: Surface enclosure, component placements, virtual controls, composites, groups.
/// - `behaviour`: MIDI layers, modifiers, action mappings, bidirectional feedback, param overrides.
/// - `runtime`: Spatial LED effects stack, global brightness, BPM, device preferences.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SomaticProject {
    pub format_version: String,
    pub metadata: ProjectMetadata,
    pub system: HardwareSystem,
    pub layout: PhysicalLayout,
    pub behaviour: BehaviourConfig,
    pub runtime: RuntimeConfig,
}

impl Default for SomaticProject {
    fn default() -> Self {
        Self {
            format_version: PROJECT_FORMAT_VERSION.to_owned(),
            metadata: ProjectMetadata::default(),
            system: HardwareSystem::default(),
            layout: PhysicalLayout::default(),
            behaviour: BehaviourConfig::default(),
            runtime: RuntimeConfig::default(),
        }
    }
}

impl SomaticProject {
    /// Resolve all enabled board instances and connector-to-connector harness assignments into
    /// an interconnected electrical model without mutating any authoritative board design.
    pub fn resolve_hardware(&self) -> ResolvedSystemHardware {
        self.system.resolve_hardware()
    }

    /// Resolve cross-board connectivity and derive the complete controller hardware topology.
    pub fn derive_topology(&self, registry: &ComponentRegistry) -> DerivedTopology {
        let resolved = self.resolve_hardware();
        let mut topo = derive_topology(&resolved.hardware, registry);
        topo.issues.extend(resolved.harness_issues);
        topo
    }

    /// Update a board instance's origin, rotation, and orientation and re-project all its
    /// PCB-imported component placements onto the surface canvas.
    pub fn transform_board_instance(
        &mut self,
        instance_id: &BoardInstanceId,
        origin_mm: Vec2Mm,
        rotation_deg: f32,
        orientation: BoardOrientation,
    ) {
        let Some(inst) = self.system.instance_mut(instance_id) else {
            return;
        };
        inst.origin_mm = origin_mm;
        inst.rotation_deg = rotation_deg.rem_euclid(360.0);
        inst.orientation = orientation;
        let inst_snap = inst.clone();
        if let Some(design) = self.system.design(&inst_snap.design_id).cloned() {
            self.layout.sync_instance_placements(&inst_snap, &design);
        }
    }

    /// Instantiate a new physical instance of an existing `BoardDesign`, automatically projecting
    /// any attached PCB templates' footprints and KiCad metadata composites onto the surface.
    pub fn add_board_instance(
        &mut self,
        mut instance: BoardInstance,
        registry: &ComponentRegistry,
    ) -> bool {
        let Some(design) = self.system.design(&instance.design_id).cloned() else {
            return false;
        };
        if self.system.instance(&instance.id).is_some() {
            return false;
        }
        instance.rotation_deg = instance.rotation_deg.rem_euclid(360.0);
        let design_id = instance.design_id.clone();
        self.system.instances.push(instance.clone());

        // Add per-instance metadata composites
        for meta_comp in
            extract_metadata_composites_for_instance(&instance, &design.hardware, registry)
        {
            if !self.layout.composites.iter().any(|c| c.id == meta_comp.id) {
                self.layout.composites.push(meta_comp);
            }
        }

        // Project all existing PCB templates onto the new instance
        for tpl in &design.pcb_templates {
            let plan = plan_pcb_import(self, &design_id, tpl.clone(), registry);
            apply_pcb_import(self, plan, false);
        }
        true
    }

    /// Remove a physical board instance and clean up its placements, composites, harness links,
    /// and MIDI bindings without touching the underlying `BoardDesign`.
    pub fn remove_board_instance(&mut self, instance_id: &BoardInstanceId) {
        self.system.instances.retain(|i| &i.id != instance_id);
        self.system
            .harness_links
            .retain(|h| &h.from_instance != instance_id && &h.to_instance != instance_id);

        let prefix = format!("{}::", instance_id.0);
        let removed_ids: Vec<ComponentId> = self
            .layout
            .placements
            .iter()
            .filter(|p| p.component_id.0.starts_with(&prefix))
            .map(|p| p.component_id.clone())
            .collect();

        self.layout
            .placements
            .retain(|p| !p.component_id.0.starts_with(&prefix));
        for id in &removed_ids {
            self.behaviour.remove_references_to_component(id);
            self.runtime.remove_references_to_component(id);
        }
        self.behaviour
            .bindings
            .retain(|b| !b.component_id.0.starts_with(&prefix));
        self.layout.composites.retain(|c| {
            !c.primary_component.0.starts_with(&prefix)
                && c.member_components
                    .iter()
                    .all(|m| !m.0.starts_with(&prefix))
        });
        self.layout.prune_empty_groups();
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
        if major != 3 {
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

    /// Resize the enclosure (and shift board instances/placements if any have negative coordinates)
    /// so all active board assemblies and placed controls fit comfortably inside with `margin_mm`.
    pub fn fit_enclosure_to_boards(&mut self, margin_mm: f32) {
        let margin = margin_mm.max(4.0);
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for brd in self.system.rendered_boards() {
            if !brd.enabled {
                continue;
            }
            min_x = min_x.min(brd.bounds_mm.min.x);
            min_y = min_y.min(brd.bounds_mm.min.y);
            max_x = max_x.max(brd.bounds_mm.max.x);
            max_y = max_y.max(brd.bounds_mm.max.y);
        }
        for pl in &self.layout.placements {
            min_x = min_x.min(pl.position_mm.x - 10.0);
            min_y = min_y.min(pl.position_mm.y - 10.0);
            max_x = max_x.max(pl.position_mm.x + 10.0);
            max_y = max_y.max(pl.position_mm.y + 10.0);
        }
        if !min_x.is_finite() {
            return;
        }

        let shift_x = if min_x < margin { margin - min_x } else { 0.0 };
        let shift_y = if min_y < margin { margin - min_y } else { 0.0 };
        if shift_x.abs() > 0.01 || shift_y.abs() > 0.01 {
            let delta = Vec2Mm::new(shift_x, shift_y);
            for inst in &mut self.system.instances {
                inst.origin_mm = inst.origin_mm + delta;
            }
            for pl in &mut self.layout.placements {
                pl.position_mm = pl.position_mm + delta;
            }
            max_x += shift_x;
            max_y += shift_y;
        }

        self.layout.enclosure.width_mm = (max_x + margin).max(60.0).ceil();
        self.layout.enclosure.height_mm = (max_y + margin).max(40.0).ceil();
    }
}
