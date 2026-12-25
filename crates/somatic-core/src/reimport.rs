use crate::derivation::derive_topology;
use crate::geometry::Vec2Mm;
use crate::hardware::{DerivedTopology, ImportedComponent, ImportedHardware};
use crate::ids::{ComponentId, CompositeId, DefinitionId};
use crate::layout::{
    CompositeControl, CompositeKind, PcbAssembly, PlacementSource, SurfacePlacement,
};
use crate::library::{ComponentRegistry, kicad_props};
use crate::project::SomaticProject;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReimportAddedItem {
    pub id: ComponentId,
    pub reference: String,
    pub value: String,
    pub definition_id: DefinitionId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReimportUpdatedItem {
    pub id: ComponentId,
    pub old_reference: String,
    pub new_reference: String,
    pub old_value: String,
    pub new_value: String,
    pub preserved_placement: bool,
    pub preserved_bindings: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReimportRemovedItem {
    pub id: ComponentId,
    pub reference: String,
    pub had_placement: bool,
    pub lost_bindings: usize,
    pub affected_composites: Vec<String>,
}

/// Reviewable schematic reimport diff & application plan.
#[derive(Clone, Debug)]
pub struct SchematicReimportPlan {
    pub incoming_hardware: ImportedHardware,
    pub added: Vec<ReimportAddedItem>,
    pub updated: Vec<ReimportUpdatedItem>,
    pub removed: Vec<ReimportRemovedItem>,
    pub derived_preview: DerivedTopology,
    pub metadata_composites: Vec<CompositeControl>,
}

impl SchematicReimportPlan {
    pub fn has_changes(&self) -> bool {
        !self.added.is_empty() || !self.updated.is_empty() || !self.removed.is_empty()
    }
}

/// Compute a reviewable schematic reimport plan that preserves stable identities,
/// layout placements, composites, and MIDI behaviour mappings.
pub fn plan_schematic_reimport(
    project: &SomaticProject,
    mut incoming: ImportedHardware,
    registry: &ComponentRegistry,
) -> SchematicReimportPlan {
    // Re-classify incoming components while preserving user definition overrides on matching IDs
    let existing_by_id: BTreeMap<&ComponentId, &ImportedComponent> = project
        .hardware
        .components
        .iter()
        .map(|c| (&c.id, c))
        .collect();

    for comp in &mut incoming.components {
        if let Some(prev) = existing_by_id.get(&comp.id) {
            if prev.definition_override.is_some() {
                comp.definition_override = prev.definition_override.clone();
            }
            // Preserve custom display name if user renamed it away from reference
            if prev.display_name != prev.reference && comp.display_name == comp.reference {
                comp.display_name = prev.display_name.clone();
            }
        }
    }

    let incoming_ids: BTreeSet<&ComponentId> = incoming.components.iter().map(|c| &c.id).collect();

    let mut added = Vec::new();
    let mut updated = Vec::new();
    let mut removed = Vec::new();

    for comp in &incoming.components {
        if let Some(prev) = existing_by_id.get(&comp.id) {
            if prev.reference != comp.reference
                || prev.value != comp.value
                || prev.lib_id != comp.lib_id
                || prev.footprint != comp.footprint
                || prev.definition_id != comp.definition_id
                || prev.pins != comp.pins
            {
                let bindings_n = project
                    .behaviour
                    .bindings
                    .iter()
                    .filter(|b| b.component_id == comp.id)
                    .count();
                updated.push(ReimportUpdatedItem {
                    id: comp.id.clone(),
                    old_reference: prev.reference.clone(),
                    new_reference: comp.reference.clone(),
                    old_value: prev.value.clone(),
                    new_value: comp.value.clone(),
                    preserved_placement: project.layout.placement(&comp.id).is_some(),
                    preserved_bindings: bindings_n,
                });
            }
        } else {
            added.push(ReimportAddedItem {
                id: comp.id.clone(),
                reference: comp.reference.clone(),
                value: comp.value.clone(),
                definition_id: comp.effective_definition_id().clone(),
            });
        }
    }

    for prev in &project.hardware.components {
        if !incoming_ids.contains(&prev.id) {
            let lost_bindings = project
                .behaviour
                .bindings
                .iter()
                .filter(|b| b.component_id == prev.id)
                .count();
            let affected_composites: Vec<String> = project
                .layout
                .composites
                .iter()
                .filter(|c| c.member_components.contains(&prev.id))
                .map(|c| c.name.clone())
                .collect();
            removed.push(ReimportRemovedItem {
                id: prev.id.clone(),
                reference: prev.reference.clone(),
                had_placement: project.layout.placement(&prev.id).is_some(),
                lost_bindings,
                affected_composites,
            });
        }
    }

    let derived_preview = derive_topology(&incoming, registry);
    let metadata_composites = extract_metadata_composites(&incoming, registry);

    SchematicReimportPlan {
        incoming_hardware: incoming,
        added,
        updated,
        removed,
        derived_preview,
        metadata_composites,
    }
}

/// Apply an approved schematic reimport plan to `project`.
pub fn apply_schematic_reimport(project: &mut SomaticProject, plan: SchematicReimportPlan) {
    let removed_ids: Vec<ComponentId> = plan.removed.iter().map(|r| r.id.clone()).collect();
    project.hardware = plan.incoming_hardware;

    // Clean up only removed electrical components while preserving all surviving ones!
    if !removed_ids.is_empty() {
        project
            .layout
            .placements
            .retain(|p| !removed_ids.contains(&p.component_id));
        for id in &removed_ids {
            project.behaviour.remove_references_to_component(id);
            project.runtime.remove_references_to_component(id);
        }
        for comp in &mut project.layout.composites {
            comp.member_components.retain(|m| !removed_ids.contains(m));
            comp.led_components.retain(|m| !removed_ids.contains(m));
        }
        project.layout.composites.retain(|c| {
            c.member_components.len() >= 2 && !removed_ids.contains(&c.primary_component)
        });
        project.layout.prune_empty_groups();
    }

    // Merge metadata-declared composites (without duplicating existing user/metadata ones)
    for meta_comp in plan.metadata_composites {
        if let Some(existing) = project
            .layout
            .composites
            .iter_mut()
            .find(|c| c.id == meta_comp.id)
        {
            *existing = meta_comp;
        } else {
            project.layout.composites.push(meta_comp);
        }
    }
}

/// Discover composites declared in KiCad via the `Somatic_Composite` symbol property.
pub fn extract_metadata_composites(
    hardware: &ImportedHardware,
    registry: &ComponentRegistry,
) -> Vec<CompositeControl> {
    let mut grouped: BTreeMap<String, Vec<&ImportedComponent>> = BTreeMap::new();
    for comp in &hardware.components {
        if let Some(key) = comp
            .properties
            .get(kicad_props::COMPOSITE)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            grouped.entry(key.to_owned()).or_default().push(comp);
        }
    }

    let mut out = Vec::new();
    for (key, members) in grouped {
        if members.len() < 2 {
            continue;
        }
        let mut primary: Option<ComponentId> = None;
        let mut leds = Vec::new();
        let mut explicit_kind: Option<CompositeKind> = None;

        for m in &members {
            if let Some(kind_str) = m.properties.get(kicad_props::COMPOSITE_KIND) {
                explicit_kind = match kind_str.trim().to_ascii_lowercase().as_str() {
                    "illuminated_encoder" => Some(CompositeKind::IlluminatedEncoder),
                    "rgb_pad" | "rgb_velocity_pad" => Some(CompositeKind::RgbVelocityPad),
                    "illuminated_button" => Some(CompositeKind::IlluminatedButton),
                    _ => explicit_kind,
                };
            }
            if let Some(def) = registry.get(m.effective_definition_id()) {
                if def.has_led_emitters() {
                    leds.push(m.id.clone());
                } else if def.has_midi_capabilities() && primary.is_none() {
                    primary = Some(m.id.clone());
                }
            }
        }

        let primary_id = primary.unwrap_or_else(|| members[0].id.clone());
        let kind = explicit_kind.unwrap_or_else(|| {
            if let Some(pcomp) = hardware.component(&primary_id) {
                match pcomp.effective_definition_id().as_str() {
                    "somatic.input.encoder" => CompositeKind::IlluminatedEncoder,
                    "somatic.input.fsr_pad" => CompositeKind::RgbVelocityPad,
                    "somatic.input.button" => CompositeKind::IlluminatedButton,
                    _ => CompositeKind::Custom,
                }
            } else {
                CompositeKind::Custom
            }
        });

        out.push(CompositeControl {
            id: CompositeId::new(format!("comp_meta_{key}")),
            name: key,
            kind,
            primary_component: primary_id,
            led_components: leds,
            member_components: members.iter().map(|m| m.id.clone()).collect(),
            from_kicad_metadata: true,
        });
    }
    out
}

// ============================================================================
// OPTIONAL PCB IMPORT & REVIEWABLE PLACEMENT UPDATE
// ============================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct PcbFootprintPlacement {
    pub reference: String,
    pub kicad_uuid: Option<String>,
    pub local_pos_mm: Vec2Mm,
    pub local_rot_deg: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbPlacementDelta {
    pub component_id: ComponentId,
    pub reference: String,
    pub old_pos_mm: Option<Vec2Mm>,
    pub new_pos_mm: Vec2Mm,
    pub new_local_pos_mm: Vec2Mm,
    pub new_local_rot_deg: f32,
    pub new_rot_deg: f32,
    pub was_manual_override: bool,
}

#[derive(Clone, Debug)]
pub struct PcbImportPlan {
    pub assembly: PcbAssembly,
    pub matched: Vec<PcbPlacementDelta>,
    pub unmatched_footprints: Vec<String>,
}

pub fn plan_pcb_import(
    project: &SomaticProject,
    assembly: PcbAssembly,
    footprints: &[PcbFootprintPlacement],
    registry: &ComponentRegistry,
) -> PcbImportPlan {
    let mut matched = Vec::new();
    let mut unmatched_footprints = Vec::new();

    for fp in footprints {
        let matched_comp = fp
            .kicad_uuid
            .as_deref()
            .and_then(|u| project.hardware.component_by_uuid(u))
            .or_else(|| project.hardware.component_by_reference(&fp.reference));

        let Some(comp) = matched_comp else {
            unmatched_footprints.push(fp.reference.clone());
            continue;
        };

        // Skip passive parts (resistors/caps/etc.) from cluttering the controller surface
        if let Some(def) = registry.get(comp.effective_definition_id())
            && def.is_passive()
        {
            continue;
        }

        let world_pos = assembly.local_to_surface(fp.local_pos_mm);
        let world_rot = (fp.local_rot_deg + assembly.rotation_deg).rem_euclid(360.0);
        let existing = project.layout.placement(&comp.id);

        matched.push(PcbPlacementDelta {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            old_pos_mm: existing.map(|p| p.position_mm),
            new_pos_mm: world_pos,
            new_local_pos_mm: fp.local_pos_mm,
            new_local_rot_deg: fp.local_rot_deg,
            new_rot_deg: world_rot,
            was_manual_override: existing
                .is_some_and(|p| matches!(p.source, PlacementSource::Manual)),
        });
    }

    PcbImportPlan {
        assembly,
        matched,
        unmatched_footprints,
    }
}

pub fn apply_pcb_import(
    project: &mut SomaticProject,
    plan: PcbImportPlan,
    overwrite_manual_positions: bool,
) {
    let assembly_id = plan.assembly.id.clone();
    if let Some(existing_asm) = project.layout.assembly_mut(&assembly_id) {
        *existing_asm = plan.assembly;
    } else {
        project.layout.assemblies.push(plan.assembly);
    }

    for delta in plan.matched {
        if let Some(existing) = project.layout.placement_mut(&delta.component_id) {
            if !overwrite_manual_positions && matches!(existing.source, PlacementSource::Manual) {
                continue;
            }
            existing.position_mm = delta.new_pos_mm;
            existing.rotation_deg = delta.new_rot_deg;
            existing.source = PlacementSource::PcbImported {
                assembly_id: assembly_id.clone(),
                local_pos_mm: delta.new_local_pos_mm,
                local_rot_deg: delta.new_local_rot_deg,
            };
        } else {
            project.layout.placements.push(SurfacePlacement {
                component_id: delta.component_id,
                position_mm: delta.new_pos_mm,
                rotation_deg: delta.new_rot_deg,
                source: PlacementSource::PcbImported {
                    assembly_id: assembly_id.clone(),
                    local_pos_mm: delta.new_local_pos_mm,
                    local_rot_deg: delta.new_local_rot_deg,
                },
                locked: false,
                group_id: None,
                notes: String::new(),
            });
        }
    }
}
