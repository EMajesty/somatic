use crate::derivation::derive_topology;
use crate::geometry::Vec2Mm;
use crate::hardware::{DerivedTopology, ImportedComponent, ImportedHardware};
use crate::ids::{BoardDesignId, BoardInstanceId, ComponentId, CompositeId, DefinitionId};
use crate::layout::{CompositeControl, CompositeKind, PlacementSource, SurfacePlacement};
use crate::library::{ComponentRegistry, kicad_props};
use crate::multiboard::{BoardDesign, BoardInstance, BoardOrientation, PcbBoardTemplate};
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
    pub preserved_placements: usize,
    pub preserved_bindings: usize,
}

/// Explicitly tracks when a component at the same stable identity changed its electrical class /
/// `ComponentDefinition` (e.g., Button replaced with Potentiometer).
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
    pub removed_placements: usize,
    pub lost_bindings: usize,
    pub affected_composites: Vec<String>,
}

/// Hard conflict detected in the incoming schematic (duplicate `Somatic_Id` or duplicate Reference).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReimportConflict {
    pub kind: String,
    pub message: String,
    pub references: Vec<String>,
}

/// Reviewable board-design schematic import/reimport diff & application plan.
///
/// Updates one `BoardDesign` and preserves board-qualified placements, composites, and MIDI
/// bindings across **all** physical `BoardInstance`s of that design.
#[derive(Clone, Debug)]
pub struct SchematicReimportPlan {
    pub target_design_id: BoardDesignId,
    pub design_name: String,
    pub is_new_design: bool,
    pub affected_instances: Vec<BoardInstanceId>,
    pub incoming_hardware: ImportedHardware,
    pub added: Vec<ReimportAddedItem>,
    pub updated: Vec<ReimportUpdatedItem>,
    pub replaced: Vec<ReimportReplacedItem>,
    pub removed: Vec<ReimportRemovedItem>,
    pub conflicts: Vec<ReimportConflict>,
    pub derived_preview: DerivedTopology,
}

impl SchematicReimportPlan {
    pub fn has_blocking_conflicts(&self) -> bool {
        !self.conflicts.is_empty()
    }

    pub fn has_changes(&self) -> bool {
        self.is_new_design
            || !self.added.is_empty()
            || !self.updated.is_empty()
            || !self.replaced.is_empty()
            || !self.removed.is_empty()
    }
}

/// Compute a hardened, reviewable schematic import/reimport plan for a specific `BoardDesign`.
///
/// - If `target_design_id` does not yet exist in `project.system.designs`, creates a new design
///   (and an initial `BoardInstance` on apply).
/// - If `target_design_id` already exists, diffs against that board design and preserves every
///   physical instance's board-qualified placements, composites, and MIDI bindings across renames!
pub fn plan_schematic_reimport(
    project: &SomaticProject,
    target_design_id: BoardDesignId,
    design_name: impl Into<String>,
    mut incoming: ImportedHardware,
    registry: &ComponentRegistry,
) -> SchematicReimportPlan {
    let design_name = design_name.into();
    let mut conflicts = Vec::new();

    // 1. Detect duplicate stable IDs and duplicate non-power reference designators within this board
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

    let existing_design = project.system.design(&target_design_id);
    let is_new_design = existing_design.is_none();
    let affected_instances: Vec<BoardInstanceId> = project
        .system
        .instances_of_design(&target_design_id)
        .into_iter()
        .map(|i| i.id.clone())
        .collect();

    let empty_components = Vec::new();
    let prev_components = existing_design
        .map(|d| &d.hardware.components)
        .unwrap_or(&empty_components);

    let existing_by_id: BTreeMap<&ComponentId, &ImportedComponent> =
        prev_components.iter().map(|c| (&c.id, c)).collect();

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

    let count_across_instances = |local_id: &ComponentId| -> (usize, usize, Vec<String>) {
        let mut placements = 0usize;
        let mut bindings = 0usize;
        let mut composites = Vec::new();
        for inst_id in &affected_instances {
            let qid = ComponentId::board_qualified(inst_id, local_id);
            if project.layout.placement(&qid).is_some() {
                placements += 1;
            }
            bindings += project
                .behaviour
                .bindings
                .iter()
                .filter(|b| b.component_id == qid)
                .count();
            for c in &project.layout.composites {
                if c.member_components.contains(&qid) {
                    composites.push(c.name.clone());
                }
            }
        }
        (placements, bindings, composites)
    };

    let mut added = Vec::new();
    let mut updated = Vec::new();
    let mut replaced = Vec::new();
    let mut removed = Vec::new();

    for comp in &incoming.components {
        if let Some(prev) = existing_by_id.get(&comp.id) {
            let (placed_n, bindings_n, _) = count_across_instances(&comp.id);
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
                    preserved_placements: placed_n,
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

    for prev in prev_components {
        if !incoming_ids.contains(&prev.id) {
            let (removed_placements, lost_bindings, affected_composites) =
                count_across_instances(&prev.id);
            removed.push(ReimportRemovedItem {
                id: prev.id.clone(),
                reference: prev.reference.clone(),
                removed_placements,
                lost_bindings,
                affected_composites,
            });
        }
    }

    // Preview the full multi-board system topology after applying this board's incoming hardware
    let mut preview_system = project.system.clone();
    if let Some(d) = preview_system.design_mut(&target_design_id) {
        d.hardware = incoming.clone();
    } else {
        preview_system.designs.push(BoardDesign {
            id: target_design_id.clone(),
            name: design_name.clone(),
            hardware: incoming.clone(),
            pcb_templates: Vec::new(),
        });
        let default_inst_id = default_instance_id_for_design(&target_design_id);
        preview_system.instances.push(BoardInstance {
            id: default_inst_id,
            name: design_name.clone(),
            design_id: target_design_id.clone(),
            enabled: true,
            origin_mm: Vec2Mm::new(10.0, 10.0),
            rotation_deg: 0.0,
            orientation: BoardOrientation::TopUp,
            visible: true,
            locked: false,
        });
    }
    let resolved = preview_system.resolve_hardware();
    let mut derived_preview = derive_topology(&resolved.hardware, registry);
    derived_preview.issues.extend(resolved.harness_issues);

    SchematicReimportPlan {
        target_design_id,
        design_name,
        is_new_design,
        affected_instances,
        incoming_hardware: incoming,
        added,
        updated,
        replaced,
        removed,
        conflicts,
        derived_preview,
    }
}

pub fn apply_schematic_reimport(
    project: &mut SomaticProject,
    plan: SchematicReimportPlan,
    registry: &ComponentRegistry,
) {
    let design_id = plan.target_design_id.clone();
    let removed_local_ids: Vec<ComponentId> = plan.removed.iter().map(|r| r.id.clone()).collect();

    if let Some(existing) = project.system.design_mut(&design_id) {
        existing.hardware = plan.incoming_hardware;
    } else {
        project.system.designs.push(BoardDesign {
            id: design_id.clone(),
            name: plan.design_name.clone(),
            hardware: plan.incoming_hardware,
            pcb_templates: Vec::new(),
        });
    }

    // Ensure at least one physical instance exists for a newly imported board design
    if project.system.instances_of_design(&design_id).is_empty() {
        let next_x = project
            .system
            .rendered_boards()
            .iter()
            .map(|b| b.bounds_mm.max.x + 12.0)
            .fold(10.0_f32, f32::max);
        project.system.instances.push(BoardInstance {
            id: default_instance_id_for_design(&design_id),
            name: plan.design_name.clone(),
            design_id: design_id.clone(),
            enabled: true,
            origin_mm: Vec2Mm::new(next_x, 10.0),
            rotation_deg: 0.0,
            orientation: BoardOrientation::TopUp,
            visible: true,
            locked: false,
        });
    }

    let instances: Vec<BoardInstance> = project
        .system
        .instances_of_design(&design_id)
        .into_iter()
        .cloned()
        .collect();

    // Clean up removed components across ALL physical instances of this board design
    if !removed_local_ids.is_empty() {
        let mut removed_qualified = Vec::new();
        for inst in &instances {
            for lid in &removed_local_ids {
                removed_qualified.push(ComponentId::board_qualified(&inst.id, lid));
            }
        }
        project
            .layout
            .placements
            .retain(|p| !removed_qualified.contains(&p.component_id));
        for qid in &removed_qualified {
            project.behaviour.remove_references_to_component(qid);
            project.runtime.remove_references_to_component(qid);
        }
        for comp in &mut project.layout.composites {
            comp.member_components
                .retain(|m| !removed_qualified.contains(m));
            comp.led_components
                .retain(|m| !removed_qualified.contains(m));
        }
        project.layout.composites.retain(|c| {
            c.member_components.len() >= 2 && !removed_qualified.contains(&c.primary_component)
        });
        project.layout.prune_empty_groups();
    }

    // Rebuild metadata composites for every instance of this board design
    if let Some(design) = project.system.design(&design_id).cloned() {
        for inst in &instances {
            for meta_comp in
                extract_metadata_composites_for_instance(inst, &design.hardware, registry)
            {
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
    }
}

pub fn default_instance_id_for_design(design_id: &BoardDesignId) -> BoardInstanceId {
    let suffix = design_id.0.strip_prefix("brd_").unwrap_or(&design_id.0);
    BoardInstanceId::new(format!("inst_{suffix}"))
}

/// Discover composites declared in KiCad via `Somatic_Composite`, scoped per board instance AND
/// per hierarchical sheet so repeated boards & repeated sheets get independent composites!
pub fn extract_metadata_composites_for_instance(
    instance: &BoardInstance,
    design_hardware: &ImportedHardware,
    registry: &ComponentRegistry,
) -> Vec<CompositeControl> {
    let mut grouped: BTreeMap<String, Vec<&ImportedComponent>> = BTreeMap::new();
    for comp in &design_hardware.components {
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
            let qid = ComponentId::board_qualified(&instance.id, &m.id);
            if let Some(kind_str) = m.properties.get(kicad_props::COMPOSITE_KIND) {
                explicit_kind = match kind_str.trim().to_ascii_lowercase().as_str() {
                    "illuminated_encoder" => Some(CompositeKind::IlluminatedEncoder),
                    "rgb_pad" | "rgb_velocity_pad" => Some(CompositeKind::RgbVelocityPad),
                    "illuminated_button" => Some(CompositeKind::IlluminatedButton),
                    _ => explicit_kind,
                };
            }
            if let Some(def) = registry.get(m.effective_definition_id()) {
                if def.has_led_emitters() && !def.has_midi_capabilities() {
                    leds.push(qid);
                } else if def.has_midi_capabilities() && primary.is_none() {
                    primary = Some(qid);
                }
            }
        }

        let member_qids: Vec<ComponentId> = members
            .iter()
            .map(|m| ComponentId::board_qualified(&instance.id, &m.id))
            .collect();
        let primary_id = primary.unwrap_or_else(|| member_qids[0].clone());
        let kind = explicit_kind.unwrap_or_else(|| {
            let primary_local = members
                .iter()
                .find(|m| ComponentId::board_qualified(&instance.id, &m.id) == primary_id);
            if let Some(pcomp) = primary_local {
                match pcomp.effective_definition_id().as_str() {
                    "somatic.input.encoder" | "somatic.input.rgb_encoder" => {
                        CompositeKind::IlluminatedEncoder
                    }
                    "somatic.input.fsr_pad" => CompositeKind::RgbVelocityPad,
                    "somatic.input.button" => CompositeKind::IlluminatedButton,
                    _ => CompositeKind::Custom,
                }
            } else {
                CompositeKind::Custom
            }
        });

        out.push(CompositeControl {
            id: CompositeId::new(format!("comp_meta_{}_{}", instance.id.0, key)),
            name: key,
            kind,
            primary_component: primary_id,
            led_components: leds,
            member_components: member_qids,
            from_kicad_metadata: true,
        });
    }
    out
}

// ============================================================================
// HARDENED OPTIONAL PCB IMPORT (NEVER GUESSES ON AMBIGUOUS FOOTPRINTS)
// ============================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct PcbPlacementDelta {
    pub instance_id: BoardInstanceId,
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
    pub design_id: BoardDesignId,
    pub template: PcbBoardTemplate,
    pub matched: Vec<PcbPlacementDelta>,
    pub ambiguous_matches: Vec<PcbAmbiguousMatch>,
    pub duplicate_footprints: Vec<String>,
    pub unmatched_footprints: Vec<String>,
}

/// Match a `.kicad_pcb` template's footprints against a specific `BoardDesign`'s schematic
/// components with strict disambiguation, and project coordinates onto every `BoardInstance` of
/// that design:
/// 1. Exact hierarchical UUID path `(path "/<sheet_uuid>/<sym_uuid>")`
/// 2. Unambiguous leaf UUID (rejected if shared across repeated hierarchical sheet instances!)
/// 3. Unambiguous Reference designator (rejected if duplicated on PCB or schematic!)
pub fn plan_pcb_import(
    project: &SomaticProject,
    design_id: &BoardDesignId,
    template: PcbBoardTemplate,
    registry: &ComponentRegistry,
) -> PcbImportPlan {
    let mut matched = Vec::new();
    let mut ambiguous_matches = Vec::new();
    let mut duplicate_footprints = Vec::new();
    let mut unmatched_footprints = Vec::new();

    let Some(design) = project.system.design(design_id) else {
        return PcbImportPlan {
            design_id: design_id.clone(),
            template,
            matched,
            ambiguous_matches,
            duplicate_footprints,
            unmatched_footprints,
        };
    };

    let instances = project.system.instances_of_design(design_id);
    let mut claimed_local_components: BTreeSet<ComponentId> = BTreeSet::new();

    for fp in &template.footprints {
        let resolved: Result<Option<&ImportedComponent>, String> =
            if let Some(ref kpath) = fp.kicad_path {
                if let Some(exact) = design.hardware.component_by_kicad_path(kpath) {
                    Ok(Some(exact))
                } else {
                    let leaf_hits = design.hardware.components_by_leaf_uuid(kpath);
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
                        match_by_unique_reference(&design.hardware, &fp.reference)
                    }
                }
            } else {
                match_by_unique_reference(&design.hardware, &fp.reference)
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

        if !claimed_local_components.insert(comp.id.clone()) {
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

        for inst in &instances {
            let qid = ComponentId::board_qualified(&inst.id, &comp.id);
            let world_pos = inst.local_to_surface(&template, fp.local_pos_mm);
            let world_rot = inst.local_rot_to_surface(&template, fp.local_rot_deg);
            let existing = project.layout.placement(&qid);
            let display_ref = if instances.len() > 1 {
                format!("{}.{}", inst.name, comp.reference)
            } else {
                comp.reference.clone()
            };

            matched.push(PcbPlacementDelta {
                instance_id: inst.id.clone(),
                component_id: qid,
                reference: display_ref,
                old_pos_mm: existing.map(|p| p.position_mm),
                new_pos_mm: world_pos,
                new_local_pos_mm: fp.local_pos_mm,
                new_local_rot_deg: fp.local_rot_deg,
                new_rot_deg: world_rot,
                was_manual_override: existing
                    .is_some_and(|p| matches!(p.source, PlacementSource::Manual)),
            });
        }
    }

    PcbImportPlan {
        design_id: design_id.clone(),
        template,
        matched,
        ambiguous_matches,
        duplicate_footprints,
        unmatched_footprints,
    }
}

fn match_by_unique_reference<'a>(
    hardware: &'a ImportedHardware,
    reference: &str,
) -> Result<Option<&'a ImportedComponent>, String> {
    let hits = hardware.components_by_reference(reference);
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
    let assembly_id = plan.template.id.clone();
    if let Some(design) = project.system.design_mut(&plan.design_id) {
        if let Some(existing_tpl) = design.pcb_template_mut(&assembly_id) {
            *existing_tpl = plan.template;
        } else {
            design.pcb_templates.push(plan.template);
        }
    }

    for delta in plan.matched {
        if let Some(existing) = project.layout.placement_mut(&delta.component_id) {
            if !overwrite_manual_positions && matches!(existing.source, PlacementSource::Manual) {
                continue;
            }
            existing.position_mm = delta.new_pos_mm;
            existing.rotation_deg = delta.new_rot_deg;
            existing.source = PlacementSource::PcbImported {
                instance_id: delta.instance_id,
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
                    instance_id: delta.instance_id,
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
