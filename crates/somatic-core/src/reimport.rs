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
    pub sheet_path: String,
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

/// Explicitly tracks when a component at the same stable identity (or same reference)
/// changed its electrical class / `ComponentDefinition` (e.g., Button replaced with Potentiometer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReimportReplacedItem {
    pub id: ComponentId,
    pub reference: String,
    pub old_definition: DefinitionId,
    pub new_definition: DefinitionId,
    pub affected_bindings: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReimportRemovedItem {
    pub id: ComponentId,
    pub reference: String,
    pub had_placement: bool,
    pub lost_bindings: usize,
    pub affected_composites: Vec<String>,
}

/// Hard conflict detected in the incoming schematic (duplicate `Somatic_Id`, UUID path, or Reference).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReimportConflict {
    pub kind: String,
    pub message: String,
    pub references: Vec<String>,
}

/// Reviewable schematic reimport diff & application plan.
#[derive(Clone, Debug)]
pub struct SchematicReimportPlan {
    pub incoming_hardware: ImportedHardware,
    pub added: Vec<ReimportAddedItem>,
    pub updated: Vec<ReimportUpdatedItem>,
    pub replaced: Vec<ReimportReplacedItem>,
    pub removed: Vec<ReimportRemovedItem>,
    pub conflicts: Vec<ReimportConflict>,
    pub derived_preview: DerivedTopology,
    pub metadata_composites: Vec<CompositeControl>,
}

impl SchematicReimportPlan {
    pub fn has_blocking_conflicts(&self) -> bool {
        !self.conflicts.is_empty()
    }

    pub fn has_changes(&self) -> bool {
        !self.added.is_empty()
            || !self.updated.is_empty()
            || !self.replaced.is_empty()
            || !self.removed.is_empty()
    }
}

/// Compute a hardened, reviewable schematic reimport plan.
///
/// - Detects duplicate `Somatic_Id`, duplicate hierarchical UUID paths, and duplicate references.
/// - Preserves layout, composites, parameter overrides, and MIDI bindings across reference renames.
/// - Explicitly flags replaced components (definition/class changed) instead of silently reusing mismatched bindings.
pub fn plan_schematic_reimport(
    project: &SomaticProject,
    mut incoming: ImportedHardware,
    registry: &ComponentRegistry,
) -> SchematicReimportPlan {
    let mut conflicts = Vec::new();

    // 1. Detect duplicate stable IDs and duplicate non-power reference designators
    let mut seen_ids: BTreeMap<ComponentId, Vec<String>> = BTreeMap::new();
    let mut seen_refs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &incoming.components {
        seen_ids
            .entry(c.id.clone())
            .or_default()
            .push(c.reference.clone());
        if !c.reference.starts_with('#') {
            seen_refs
                .entry(c.reference.to_ascii_uppercase())
                .or_default()
                .push(c.id.0.clone());
        }
    }
    for (dup_id, refs) in seen_ids {
        if refs.len() > 1 {
            conflicts.push(ReimportConflict {
                kind: "duplicate_identity".to_owned(),
                message: format!(
                    "Duplicate stable ComponentId '{}' shared by references: {}",
                    dup_id,
                    refs.join(", ")
                ),
                references: refs,
            });
        }
    }
    for (dup_ref, ids) in seen_refs {
        if ids.len() > 1 {
            conflicts.push(ReimportConflict {
                kind: "duplicate_reference".to_owned(),
                message: format!(
                    "Duplicate reference designator '{}' appears {} times in KiCad netlist (annotate schematic in KiCad!)",
                    dup_ref,
                    ids.len()
                ),
                references: vec![dup_ref],
            });
        }
    }

    let existing_by_id: BTreeMap<&ComponentId, &ImportedComponent> = project
        .hardware
        .components
        .iter()
        .map(|c| (&c.id, c))
        .collect();

    // Carry forward user overrides & custom display labels ONLY when component definition wasn't replaced
    for comp in &mut incoming.components {
        if let Some(prev) = existing_by_id.get(&comp.id) {
            if prev.definition_id == comp.definition_id && prev.definition_override.is_some() {
                comp.definition_override = prev.definition_override.clone();
            }
            if prev.display_name != prev.reference && comp.display_name == comp.reference {
                comp.display_name = prev.display_name.clone();
            }
        }
    }

    let incoming_ids: BTreeSet<&ComponentId> = incoming.components.iter().map(|c| &c.id).collect();

    let mut added = Vec::new();
    let mut updated = Vec::new();
    let mut replaced = Vec::new();
    let mut removed = Vec::new();

    for comp in &incoming.components {
        if let Some(prev) = existing_by_id.get(&comp.id) {
            let bindings_n = project
                .behaviour
                .bindings
                .iter()
                .filter(|b| b.component_id == comp.id)
                .count();

            if prev.effective_definition_id() != comp.effective_definition_id() {
                replaced.push(ReimportReplacedItem {
                    id: comp.id.clone(),
                    reference: comp.reference.clone(),
                    old_definition: prev.effective_definition_id().clone(),
                    new_definition: comp.effective_definition_id().clone(),
                    affected_bindings: bindings_n,
                });
            } else if prev.reference != comp.reference
                || prev.value != comp.value
                || prev.lib_id != comp.lib_id
                || prev.footprint != comp.footprint
                || prev.sheet_path != comp.sheet_path
                || prev.pins != comp.pins
            {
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
                sheet_path: comp.sheet_path.clone(),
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
        replaced,
        removed,
        conflicts,
        derived_preview,
        metadata_composites,
    }
}

pub fn apply_schematic_reimport(project: &mut SomaticProject, plan: SchematicReimportPlan) {
    let removed_ids: Vec<ComponentId> = plan.removed.iter().map(|r| r.id.clone()).collect();
    project.hardware = plan.incoming_hardware;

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

/// Discover composites declared in KiCad via `Somatic_Composite`, scoped per hierarchical sheet
/// so repeated sheet instances automatically create independent composites (e.g. `Channel1/enc` vs `Channel2/enc`)!
pub fn extract_metadata_composites(
    hardware: &ImportedHardware,
    registry: &ComponentRegistry,
) -> Vec<CompositeControl> {
    let mut grouped: BTreeMap<String, Vec<&ImportedComponent>> = BTreeMap::new();
    for comp in &hardware.components {
        if let Some(raw_key) = comp
            .properties
            .get(kicad_props::COMPOSITE)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            let sheet_prefix = comp.sheet_path.trim_matches('/');
            let scoped_key = if sheet_prefix.is_empty() {
                raw_key.to_owned()
            } else {
                format!("{sheet_prefix}/{raw_key}")
            };
            grouped.entry(scoped_key).or_default().push(comp);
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
// HARDENED OPTIONAL PCB IMPORT (NEVER GUESSES ON AMBIGUOUS FOOTPRINTS)
// ============================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct PcbFootprintPlacement {
    pub reference: String,
    /// Full hierarchical KiCad `(path "/<sheet_uuid>/<sym_uuid>")` if present on the footprint.
    pub kicad_path: Option<String>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PcbAmbiguousMatch {
    pub footprint_ref: String,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct PcbImportPlan {
    pub assembly: PcbAssembly,
    pub matched: Vec<PcbPlacementDelta>,
    pub ambiguous_matches: Vec<PcbAmbiguousMatch>,
    pub duplicate_footprints: Vec<String>,
    pub unmatched_footprints: Vec<String>,
}

/// Match PCB footprints against imported schematic components with strict disambiguation:
/// 1. Exact hierarchical UUID path `(path "/<sheet_uuid>/<sym_uuid>")`
/// 2. Unambiguous leaf UUID (rejected if shared across repeated hierarchical sheet instances!)
/// 3. Unambiguous Reference designator (rejected if duplicated on PCB or schematic!)
pub fn plan_pcb_import(
    project: &SomaticProject,
    assembly: PcbAssembly,
    footprints: &[PcbFootprintPlacement],
    registry: &ComponentRegistry,
) -> PcbImportPlan {
    let mut matched = Vec::new();
    let mut ambiguous_matches = Vec::new();
    let mut duplicate_footprints = Vec::new();
    let mut unmatched_footprints = Vec::new();
    let mut claimed_components: BTreeSet<ComponentId> = BTreeSet::new();

    for fp in footprints {
        let resolved: Result<Option<&ImportedComponent>, String> =
            if let Some(ref kpath) = fp.kicad_path {
                if let Some(exact) = project.hardware.component_by_kicad_path(kpath) {
                    Ok(Some(exact))
                } else {
                    let leaf_hits = project.hardware.components_by_leaf_uuid(kpath);
                    if leaf_hits.len() == 1 {
                        Ok(Some(leaf_hits[0]))
                    } else if leaf_hits.len() > 1 {
                        Err(format!(
                            "Footprint '{}' UUID '{}' matches {} repeated-sheet components ({})",
                            fp.reference,
                            kpath,
                            leaf_hits.len(),
                            leaf_hits
                                .iter()
                                .map(|c| c.reference.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ))
                    } else {
                        match_by_unique_reference(project, &fp.reference)
                    }
                }
            } else {
                match_by_unique_reference(project, &fp.reference)
            };

        let comp = match resolved {
            Ok(Some(c)) => c,
            Ok(None) => {
                unmatched_footprints.push(fp.reference.clone());
                continue;
            }
            Err(reason) => {
                ambiguous_matches.push(PcbAmbiguousMatch {
                    footprint_ref: fp.reference.clone(),
                    reason,
                });
                continue;
            }
        };

        if !claimed_components.insert(comp.id.clone()) {
            duplicate_footprints.push(format!(
                "Multiple PCB footprints matched schematic component '{}' ({})",
                comp.reference, fp.reference
            ));
            continue;
        }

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
        ambiguous_matches,
        duplicate_footprints,
        unmatched_footprints,
    }
}

fn match_by_unique_reference<'a>(
    project: &'a SomaticProject,
    reference: &str,
) -> Result<Option<&'a ImportedComponent>, String> {
    let hits = project.hardware.components_by_reference(reference);
    match hits.len() {
        0 => Ok(None),
        1 => Ok(Some(hits[0])),
        n => Err(format!(
            "Reference '{}' matches {} schematic components",
            reference, n
        )),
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
