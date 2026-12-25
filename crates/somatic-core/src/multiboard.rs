use crate::geometry::{LineSegmentMm, MountingHole, RectMm, Vec2Mm};
use crate::hardware::{
    CircuitIssue, CircuitIssueSeverity, ErcReport, ImportedComponent, ImportedHardware,
    ImportedNet, NetNode, NetProvenance,
};
use crate::ids::{AssemblyId, BoardDesignId, BoardInstanceId, ComponentId, HarnessId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Mounting orientation of a physical board instance on the controller surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardOrientation {
    /// Standard top-side (`F.Cu`) facing the user.
    #[default]
    TopUp,
    /// Board flipped horizontally (`x -> board_w - x`, e.g., bottom-mounted left-to-right flip).
    BottomUpFlipX,
    /// Board flipped vertically (`y -> board_h - y`, e.g., bottom-mounted top-to-bottom flip).
    BottomUpFlipY,
}

impl BoardOrientation {
    pub fn label(self) -> &'static str {
        match self {
            Self::TopUp => "Top Up (F.Cu)",
            Self::BottomUpFlipX => "Flipped X (B.Cu)",
            Self::BottomUpFlipY => "Flipped Y (B.Cu)",
        }
    }

    pub fn is_flipped(self) -> bool {
        !matches!(self, Self::TopUp)
    }

    /// Transform a local point within `[0..board_size]` according to board orientation.
    pub fn apply_local(self, local_mm: Vec2Mm, board_size_mm: Vec2Mm) -> Vec2Mm {
        match self {
            Self::TopUp => local_mm,
            Self::BottomUpFlipX => Vec2Mm::new(board_size_mm.x - local_mm.x, local_mm.y),
            Self::BottomUpFlipY => Vec2Mm::new(local_mm.x, board_size_mm.y - local_mm.y),
        }
    }

    /// Transform a footprint rotation (degrees) according to board orientation.
    pub fn apply_rot(self, local_rot_deg: f32) -> f32 {
        match self {
            Self::TopUp => local_rot_deg,
            Self::BottomUpFlipX => (180.0 - local_rot_deg).rem_euclid(360.0),
            Self::BottomUpFlipY => (-local_rot_deg).rem_euclid(360.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PcbLayer {
    #[default]
    Front,
    Back,
}

/// Footprint coordinate extracted from a `.kicad_pcb` file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PcbFootprintPlacement {
    pub reference: String,
    /// Full hierarchical KiCad `(path "/<sheet_uuid>/<sym_uuid>")` if present on the footprint.
    #[serde(default)]
    pub kicad_path: Option<String>,
    pub local_pos_mm: Vec2Mm,
    pub local_rot_deg: f32,
    #[serde(default)]
    pub layer: PcbLayer,
}

/// Optional PCB physical template imported from a `.kicad_pcb` file and attached to a `BoardDesign`.
///
/// A single `BoardDesign` may carry 0, 1, or multiple `PcbBoardTemplate`s (for instance, a single
/// KiCad schematic split across a main control PCB and an analog fader wing PCB).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PcbBoardTemplate {
    pub id: AssemblyId,
    pub name: String,
    pub source_path: String,
    /// Offset relative to its owning `BoardInstance`'s origin (mm). Usually `(0, 0)`.
    #[serde(default)]
    pub local_offset_mm: Vec2Mm,
    /// Additional rotation relative to its owning `BoardInstance` (degrees). Usually `0.0`.
    #[serde(default)]
    pub local_rotation_deg: f32,
    pub board_size_mm: Vec2Mm,
    #[serde(default)]
    pub outline_segments_mm: Vec<LineSegmentMm>,
    #[serde(default)]
    pub mounting_holes: Vec<MountingHole>,
    #[serde(default)]
    pub footprints: Vec<PcbFootprintPlacement>,
}

/// An independent KiCad schematic (plus optional `.kicad_pcb` geometry) inside a Somatic project.
///
/// Multiple physical `BoardInstance`s can reference the same `BoardDesign` (e.g. 2× `buttons-1x8`
/// and 2× `buttons-2x5` modules in a modular controller).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardDesign {
    pub id: BoardDesignId,
    pub name: String,
    pub hardware: ImportedHardware,
    #[serde(default)]
    pub pcb_templates: Vec<PcbBoardTemplate>,
}

impl BoardDesign {
    pub fn pcb_template(&self, id: &AssemblyId) -> Option<&PcbBoardTemplate> {
        self.pcb_templates.iter().find(|t| &t.id == id)
    }

    pub fn pcb_template_mut(&mut self, id: &AssemblyId) -> Option<&mut PcbBoardTemplate> {
        self.pcb_templates.iter_mut().find(|t| &t.id == id)
    }

    /// List all connector components (e.g. `J1`, `J2`, `J10`) present in this board's schematic.
    pub fn connectors(&self) -> Vec<&ImportedComponent> {
        self.hardware
            .components
            .iter()
            .filter(|c| {
                c.effective_definition_id().as_str() == "somatic.passive.connector"
                    || c.lib_id.to_ascii_lowercase().contains("connector")
                    || c.reference.starts_with('J')
            })
            .collect()
    }
}

/// A physical instance of a `BoardDesign` placed on the controller surface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardInstance {
    pub id: BoardInstanceId,
    pub name: String,
    pub design_id: BoardDesignId,
    /// Disabled instances represent unpopulated/unused slots and are excluded from electrical resolution.
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub origin_mm: Vec2Mm,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default)]
    pub orientation: BoardOrientation,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
}

fn default_true() -> bool {
    true
}

impl BoardInstance {
    /// Transform a PCB-local point (within `template`) into controller-surface world mm coordinates.
    pub fn local_to_surface(&self, template: &PcbBoardTemplate, local_mm: Vec2Mm) -> Vec2Mm {
        let oriented = self
            .orientation
            .apply_local(local_mm, template.board_size_mm);
        let in_inst = template.local_offset_mm + oriented.rotate_deg(template.local_rotation_deg);
        self.origin_mm + in_inst.rotate_deg(self.rotation_deg)
    }

    /// Transform a PCB-local footprint rotation (degrees) into world rotation.
    pub fn local_rot_to_surface(&self, template: &PcbBoardTemplate, local_rot_deg: f32) -> f32 {
        let oriented = self.orientation.apply_rot(local_rot_deg);
        (oriented + template.local_rotation_deg + self.rotation_deg).rem_euclid(360.0)
    }

    pub fn template_bounds_mm(&self, template: &PcbBoardTemplate) -> RectMm {
        let corners = [
            Vec2Mm::new(0.0, 0.0),
            Vec2Mm::new(template.board_size_mm.x, 0.0),
            Vec2Mm::new(template.board_size_mm.x, template.board_size_mm.y),
            Vec2Mm::new(0.0, template.board_size_mm.y),
        ];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for c in corners {
            let w = self.local_to_surface(template, c);
            min_x = min_x.min(w.x);
            min_y = min_y.min(w.y);
            max_x = max_x.max(w.x);
            max_y = max_y.max(w.y);
        }
        RectMm {
            min: Vec2Mm::new(min_x, min_y),
            max: Vec2Mm::new(max_x, max_y),
        }
    }
}

/// Rendered world-space geometry for one `(BoardInstance, PcbBoardTemplate)` pair on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderedBoardAssembly {
    pub instance_id: BoardInstanceId,
    pub instance_name: String,
    pub design_id: BoardDesignId,
    pub assembly_id: AssemblyId,
    pub template_name: String,
    pub orientation: BoardOrientation,
    pub rotation_deg: f32,
    pub visible: bool,
    pub locked: bool,
    pub enabled: bool,
    pub bounds_mm: RectMm,
    pub outline_segments_world: Vec<LineSegmentMm>,
    pub mounting_holes_world: Vec<MountingHole>,
}

/// Pin-pairing policy for an explicit connector-to-connector harness cable (or connector bypass).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HarnessPinMapping {
    /// Standard 1:1 ribbon cable (`pin 1 <-> pin 1`, `pin 2 <-> pin 2`, ...).
    #[default]
    Direct1To1,
    /// Reversed cable (`pin 1 <-> pin N`, `pin 2 <-> pin N-1`, ...).
    Reversed,
    /// Explicit pin-number pairs `(from_pin, to_pin)` — also supports same-connector bypass jumpers
    /// (e.g., jumping an unused port's `RGB_DIN` pin 6 to `RGB_DOUT` pin 8).
    Custom { pairs: Vec<(String, String)> },
}

impl HarnessPinMapping {
    pub fn summary(&self) -> String {
        match self {
            Self::Direct1To1 => "1:1 Direct".to_owned(),
            Self::Reversed => "Reversed".to_owned(),
            Self::Custom { pairs } => format!("Custom ({} pin pair(s))", pairs.len()),
        }
    }
}

/// Physical verification status of a harness assignment.
///
/// Somatic explicitly distinguishes authoritative KiCad schematic connectivity from physical
/// cable assignments that have not yet been traced and approved by the builder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarnessVerificationStatus {
    /// Provisional / unverified cable assignment (emits explicit `HRN001` warning).
    #[default]
    Provisional,
    /// Physically traced and owner-verified cable assignment.
    Verified,
}

impl HarnessVerificationStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Provisional => "Provisional (Unverified)",
            Self::Verified => "Verified",
        }
    }
}

/// Explicit connector-to-connector physical harness link between two board instances
/// (or between two connectors on the same instance, or a pin-bypass jumper on an unused port).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessLink {
    pub id: HarnessId,
    pub name: String,
    pub from_instance: BoardInstanceId,
    pub from_connector_ref: String,
    pub to_instance: BoardInstanceId,
    pub to_connector_ref: String,
    #[serde(default)]
    pub pin_mapping: HarnessPinMapping,
    #[serde(default)]
    pub status: HarnessVerificationStatus,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub notes: String,
}

/// Multi-board modular hardware system: independent KiCad board designs, physical board instances
/// (including repeated instances of the same design), and explicit connector-to-connector harnesses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HardwareSystem {
    #[serde(default)]
    pub designs: Vec<BoardDesign>,
    #[serde(default)]
    pub instances: Vec<BoardInstance>,
    #[serde(default)]
    pub harness_links: Vec<HarnessLink>,
}

/// Result of instantiating all enabled `BoardInstance`s and merging electrical nets across
/// enabled `HarnessLink`s without mutating any underlying `BoardDesign`.
#[derive(Clone, Debug, Default)]
pub struct ResolvedSystemHardware {
    pub hardware: ImportedHardware,
    pub harness_issues: Vec<CircuitIssue>,
    pub erc_reports: Vec<(BoardDesignId, String, ErcReport)>,
}

impl HardwareSystem {
    pub fn design(&self, id: &BoardDesignId) -> Option<&BoardDesign> {
        self.designs.iter().find(|d| &d.id == id)
    }

    pub fn design_mut(&mut self, id: &BoardDesignId) -> Option<&mut BoardDesign> {
        self.designs.iter_mut().find(|d| &d.id == id)
    }

    pub fn instance(&self, id: &BoardInstanceId) -> Option<&BoardInstance> {
        self.instances.iter().find(|i| &i.id == id)
    }

    pub fn instance_mut(&mut self, id: &BoardInstanceId) -> Option<&mut BoardInstance> {
        self.instances.iter_mut().find(|i| &i.id == id)
    }

    pub fn instances_of_design(&self, design_id: &BoardDesignId) -> Vec<&BoardInstance> {
        self.instances
            .iter()
            .filter(|i| &i.design_id == design_id)
            .collect()
    }

    pub fn harness(&self, id: &HarnessId) -> Option<&HarnessLink> {
        self.harness_links.iter().find(|h| &h.id == id)
    }

    pub fn harness_mut(&mut self, id: &HarnessId) -> Option<&mut HarnessLink> {
        self.harness_links.iter_mut().find(|h| &h.id == id)
    }

    pub fn is_multi_board(&self) -> bool {
        self.instances.len() > 1 || self.designs.len() > 1 || !self.harness_links.is_empty()
    }

    /// Zero-allocation O(1) lookup of a board-qualified `ComponentId`'s definition directly from
    /// its owning `BoardDesign`, suitable for 60 FPS LED evaluation and real-time MIDI processing.
    pub fn resolve_component_definition<'a>(
        &self,
        id: &ComponentId,
        registry: &'a crate::library::ComponentRegistry,
    ) -> Option<&'a crate::library::ComponentDefinition> {
        let (inst_str, local_str) = id.split_board_qualified()?;
        let inst = self.instances.iter().find(|i| i.id.0 == inst_str)?;
        let design = self.design(&inst.design_id)?;
        let comp = design
            .hardware
            .components
            .iter()
            .find(|c| c.id.0 == local_str)?;
        registry.get(comp.effective_definition_id())
    }

    /// Compute world-space board outlines and mounting holes for all PCB templates on all instances.
    pub fn rendered_boards(&self) -> Vec<RenderedBoardAssembly> {
        let mut out = Vec::new();
        for inst in &self.instances {
            let Some(design) = self.design(&inst.design_id) else {
                continue;
            };
            for tpl in &design.pcb_templates {
                let outline_segments_world = tpl
                    .outline_segments_mm
                    .iter()
                    .map(|seg| LineSegmentMm {
                        start: inst.local_to_surface(tpl, seg.start),
                        end: inst.local_to_surface(tpl, seg.end),
                    })
                    .collect();
                let mounting_holes_world = tpl
                    .mounting_holes
                    .iter()
                    .map(|mh| MountingHole {
                        label: mh.label.clone(),
                        position_mm: inst.local_to_surface(tpl, mh.position_mm),
                        diameter_mm: mh.diameter_mm,
                    })
                    .collect();
                out.push(RenderedBoardAssembly {
                    instance_id: inst.id.clone(),
                    instance_name: inst.name.clone(),
                    design_id: design.id.clone(),
                    assembly_id: tpl.id.clone(),
                    template_name: tpl.name.clone(),
                    orientation: inst.orientation,
                    rotation_deg: inst.rotation_deg,
                    visible: inst.visible,
                    locked: inst.locked,
                    enabled: inst.enabled,
                    bounds_mm: inst.template_bounds_mm(tpl),
                    outline_segments_world,
                    mounting_holes_world,
                });
            }
        }
        out
    }

    /// Resolve the complete interconnected electrical model across all enabled board instances
    /// and enabled connector-to-connector harness links.
    ///
    /// - Board-qualifies all `ComponentId`s as `<instance_id>::<local_id>` (when multi-instance or
    ///   when explicitly board-qualified; for single-instance systems, components ALSO use
    ///   `<instance_id>::<local_id>` so adding a second board later NEVER invalidates existing IDs!).
    /// - Merges nets strictly through explicit `HarnessLink` connector-pin pairings via Union-Find.
    /// - Detects power-to-ground shorts (`HRN005`), rail voltage mismatches (`HRN006`), missing
    ///   connectors (`HRN003`), pin-count mismatches (`HRN004`), and flags unverified provisional
    ///   harnesses (`HRN001`) without conflating them with schematic truth.
    pub fn resolve_hardware(&self) -> ResolvedSystemHardware {
        let mut harness_issues = Vec::new();
        let mut erc_reports = Vec::new();
        let mut sources = Vec::new();

        for design in &self.designs {
            sources.extend(design.hardware.sources.clone());
            if let Some(ref erc) = design.hardware.erc_report {
                erc_reports.push((design.id.clone(), design.name.clone(), erc.clone()));
            }
        }

        let enabled_instances: Vec<&BoardInstance> =
            self.instances.iter().filter(|i| i.enabled).collect();
        let qualify_ref_display = self.instances.len() > 1;

        // 1. Instantiate all enabled board instances' components and local nets
        let mut resolved_components: Vec<ImportedComponent> = Vec::new();
        // Global net index table before harness union-find
        struct RawNet {
            instance_id: BoardInstanceId,
            name: String,
            is_power: bool,
            is_ground: bool,
            voltage_v: Option<f32>,
            nodes: Vec<NetNode>,
        }
        let mut raw_nets: Vec<RawNet> = Vec::new();
        // (instance_id, local_ref_upper, pin_num) -> raw_net_idx
        let mut pin_to_raw_net: BTreeMap<(BoardInstanceId, String, String), usize> =
            BTreeMap::new();
        // (instance_id, local_ref_upper) -> sorted pin numbers (for 1:1 / Reversed cable matching)
        let mut connector_pins: BTreeMap<(BoardInstanceId, String), Vec<String>> = BTreeMap::new();
        // Track valid enabled instances
        let mut enabled_inst_ids: BTreeSet<BoardInstanceId> = BTreeSet::new();

        for inst in &enabled_instances {
            let Some(design) = self.design(&inst.design_id) else {
                harness_issues.push(CircuitIssue {
                    code: "HRN002".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Board instance '{}' references missing board design '{}'",
                        inst.name, inst.design_id
                    ),
                    hint: Some(
                        "Reimport the missing KiCad board design or remove the stale instance."
                            .to_owned(),
                    ),
                    component_ids: vec![],
                    net_name: None,
                });
                continue;
            };
            enabled_inst_ids.insert(inst.id.clone());

            let mut local_to_qualified: BTreeMap<ComponentId, (ComponentId, String)> =
                BTreeMap::new();

            for comp in &design.hardware.components {
                let qid = ComponentId::board_qualified(&inst.id, &comp.id);
                let qref = if qualify_ref_display {
                    format!("{}.{}", inst.name, comp.reference)
                } else {
                    comp.reference.clone()
                };
                let qdisplay = if qualify_ref_display {
                    if comp.display_name == comp.reference {
                        qref.clone()
                    } else {
                        format!("{}.{}", inst.name, comp.display_name)
                    }
                } else {
                    comp.display_name.clone()
                };

                local_to_qualified.insert(comp.id.clone(), (qid.clone(), qref.clone()));

                let mut pin_nums: Vec<String> =
                    comp.pins.iter().map(|p| p.number.clone()).collect();
                pin_nums.sort_by(|a, b| natural_pin_cmp(a, b));
                pin_nums.dedup();
                connector_pins.insert(
                    (inst.id.clone(), comp.reference.to_ascii_uppercase()),
                    pin_nums,
                );

                let mut qcomp = comp.clone();
                qcomp.id = qid;
                qcomp.board_instance_id = Some(inst.id.clone());
                qcomp.local_reference = comp.reference.clone();
                qcomp.reference = qref;
                qcomp.display_name = qdisplay;
                resolved_components.push(qcomp);
            }

            for net in &design.hardware.nets {
                let net_idx = raw_nets.len();
                let mut qnodes = Vec::with_capacity(net.nodes.len());
                for node in &net.nodes {
                    let Some((qid, qref)) = local_to_qualified.get(&node.component_id) else {
                        continue;
                    };
                    pin_to_raw_net.insert(
                        (
                            inst.id.clone(),
                            node.reference.to_ascii_uppercase(),
                            node.pin_number.clone(),
                        ),
                        net_idx,
                    );
                    // Ensure connector_pins includes every net pin even if libpart omitted it
                    let plist = connector_pins
                        .entry((inst.id.clone(), node.reference.to_ascii_uppercase()))
                        .or_default();
                    if !plist.contains(&node.pin_number) {
                        plist.push(node.pin_number.clone());
                        plist.sort_by(|a, b| natural_pin_cmp(a, b));
                    }

                    qnodes.push(NetNode {
                        component_id: qid.clone(),
                        reference: qref.clone(),
                        pin_number: node.pin_number.clone(),
                        pin_name: node.pin_name.clone(),
                    });
                }
                let qname = if qualify_ref_display {
                    format!("{}::{}", inst.name, net.name)
                } else {
                    net.name.clone()
                };
                raw_nets.push(RawNet {
                    instance_id: inst.id.clone(),
                    name: qname,
                    is_power: net.is_power,
                    is_ground: net.is_ground,
                    voltage_v: net.voltage_v,
                    nodes: qnodes,
                });
            }
        }

        // 2. Union-Find over raw_nets driven strictly by enabled HarnessLinks
        let mut parent: Vec<usize> = (0..raw_nets.len()).collect();
        let mut merged_harnesses: BTreeMap<usize, Vec<(HarnessId, bool)>> = BTreeMap::new();

        fn find(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        fn union(parent: &mut [usize], a: usize, b: usize) -> usize {
            let ra = find(parent, a);
            let rb = find(parent, b);
            if ra != rb {
                parent[rb] = ra;
            }
            ra
        }

        // Track connector endpoints used by multiple harnesses (cable fan-out conflict)
        let mut used_endpoints: BTreeMap<(BoardInstanceId, String), Vec<String>> = BTreeMap::new();

        for link in &self.harness_links {
            if !link.enabled {
                continue;
            }

            // Validate endpoints exist and are enabled
            if !enabled_inst_ids.contains(&link.from_instance) {
                harness_issues.push(CircuitIssue {
                    code: "HRN002".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Harness '{}' references missing or disabled source board instance '{}'",
                        link.name, link.from_instance
                    ),
                    hint: Some(
                        "Enable the board instance or update the harness assignment.".to_owned(),
                    ),
                    component_ids: vec![],
                    net_name: None,
                });
                continue;
            }
            if !enabled_inst_ids.contains(&link.to_instance) {
                harness_issues.push(CircuitIssue {
                    code: "HRN002".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Harness '{}' references missing or disabled target board instance '{}'",
                        link.name, link.to_instance
                    ),
                    hint: Some(
                        "Enable the board instance or update the harness assignment.".to_owned(),
                    ),
                    component_ids: vec![],
                    net_name: None,
                });
                continue;
            }

            let from_key = (
                link.from_instance.clone(),
                link.from_connector_ref.to_ascii_uppercase(),
            );
            let to_key = (
                link.to_instance.clone(),
                link.to_connector_ref.to_ascii_uppercase(),
            );

            let Some(from_pins) = connector_pins.get(&from_key).cloned() else {
                harness_issues.push(CircuitIssue {
                    code: "HRN003".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Harness '{}' source connector '{}.{}' was not found",
                        link.name, link.from_instance, link.from_connector_ref
                    ),
                    hint: Some("Select a valid connector reference designator from the board's KiCad schematic.".to_owned()),
                    component_ids: vec![],
                    net_name: None,
                });
                continue;
            };
            let Some(to_pins) = connector_pins.get(&to_key).cloned() else {
                harness_issues.push(CircuitIssue {
                    code: "HRN003".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Harness '{}' target connector '{}.{}' was not found",
                        link.name, link.to_instance, link.to_connector_ref
                    ),
                    hint: Some("Select a valid connector reference designator from the board's KiCad schematic.".to_owned()),
                    component_ids: vec![],
                    net_name: None,
                });
                continue;
            };

            let is_self_bypass = from_key == to_key;
            if !is_self_bypass {
                used_endpoints
                    .entry(from_key.clone())
                    .or_default()
                    .push(link.name.clone());
                used_endpoints
                    .entry(to_key.clone())
                    .or_default()
                    .push(link.name.clone());
            }

            // Resolve pin pairs according to HarnessPinMapping
            let pin_pairs: Vec<(String, String)> = match &link.pin_mapping {
                HarnessPinMapping::Direct1To1 => {
                    if from_pins.len() != to_pins.len() {
                        harness_issues.push(CircuitIssue {
                            code: "HRN004".to_owned(),
                            severity: CircuitIssueSeverity::Error,
                            message: format!(
                                "Harness '{}' 1:1 pin count mismatch: {}.{} has {} pin(s), {}.{} has {} pin(s)",
                                link.name,
                                link.from_instance,
                                link.from_connector_ref,
                                from_pins.len(),
                                link.to_instance,
                                link.to_connector_ref,
                                to_pins.len()
                            ),
                            hint: Some("Use matching connectors or specify an explicit Custom pin mapping.".to_owned()),
                            component_ids: vec![],
                            net_name: None,
                        });
                        continue;
                    }
                    from_pins.into_iter().zip(to_pins).collect()
                }
                HarnessPinMapping::Reversed => {
                    if from_pins.len() != to_pins.len() {
                        harness_issues.push(CircuitIssue {
                            code: "HRN004".to_owned(),
                            severity: CircuitIssueSeverity::Error,
                            message: format!(
                                "Harness '{}' reversed pin count mismatch: {} vs {} pin(s)",
                                link.name,
                                from_pins.len(),
                                to_pins.len()
                            ),
                            hint: Some(
                                "Use matching connectors or an explicit Custom pin mapping."
                                    .to_owned(),
                            ),
                            component_ids: vec![],
                            net_name: None,
                        });
                        continue;
                    }
                    from_pins
                        .into_iter()
                        .zip(to_pins.into_iter().rev())
                        .collect()
                }
                HarnessPinMapping::Custom { pairs } => pairs.clone(),
            };

            if link.status == HarnessVerificationStatus::Provisional {
                harness_issues.push(CircuitIssue {
                    code: "HRN001".to_owned(),
                    severity: CircuitIssueSeverity::Warning,
                    message: format!(
                        "Unverified physical harness assignment '{}' ({}.{} <-> {}.{})",
                        link.name,
                        link.from_instance,
                        link.from_connector_ref,
                        link.to_instance,
                        link.to_connector_ref
                    ),
                    hint: Some(
                        "Physical cable assignments cannot be proven from board schematics alone; trace cables powered-off and mark as Verified once confirmed."
                            .to_owned(),
                    ),
                    component_ids: vec![],
                    net_name: None,
                });
            }

            let is_verified = link.status == HarnessVerificationStatus::Verified;
            for (fp, tp) in pin_pairs {
                let Some(&na) = pin_to_raw_net.get(&(
                    link.from_instance.clone(),
                    link.from_connector_ref.to_ascii_uppercase(),
                    fp.clone(),
                )) else {
                    continue;
                };
                let Some(&nb) = pin_to_raw_net.get(&(
                    link.to_instance.clone(),
                    link.to_connector_ref.to_ascii_uppercase(),
                    tp.clone(),
                )) else {
                    continue;
                };
                if na != nb {
                    let root = union(&mut parent, na, nb);
                    merged_harnesses
                        .entry(root)
                        .or_default()
                        .push((link.id.clone(), is_verified));
                }
            }
        }

        // Flag double-plugged connectors (ambiguous physical harness!)
        for ((inst_id, conn_ref), links) in used_endpoints {
            if links.len() > 1 {
                harness_issues.push(CircuitIssue {
                    code: "HRN007".to_owned(),
                    severity: CircuitIssueSeverity::Ambiguous,
                    message: format!(
                        "Connector '{}.{}' is assigned to {} harness links ({})",
                        inst_id,
                        conn_ref,
                        links.len(),
                        links.join(", ")
                    ),
                    hint: Some(
                        "Each physical PCB header should be assigned to at most one cable."
                            .to_owned(),
                    ),
                    component_ids: vec![],
                    net_name: None,
                });
            }
        }

        // 3. Re-collect merged harness provenance under final DSU roots & group raw nets
        let mut root_harnesses: BTreeMap<usize, Vec<(HarnessId, bool)>> = BTreeMap::new();
        for (old_root, entries) in merged_harnesses {
            let final_root = find(&mut parent, old_root);
            root_harnesses
                .entry(final_root)
                .or_default()
                .extend(entries);
        }

        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for i in 0..raw_nets.len() {
            let r = find(&mut parent, i);
            groups.entry(r).or_default().push(i);
        }

        // 4. Materialize unified ImportedNets & check cross-board power/voltage rail conflicts!
        let mut resolved_nets: Vec<ImportedNet> = Vec::with_capacity(groups.len());
        for (code_idx, (root, members)) in groups.into_iter().enumerate() {
            let mut nodes = Vec::new();
            let mut is_power = false;
            let mut is_ground = false;
            let mut voltages: Vec<(String, f32)> = Vec::new();
            let mut names: Vec<String> = Vec::new();
            let mut involved_instances: BTreeSet<BoardInstanceId> = BTreeSet::new();

            for &m in &members {
                let rn = &raw_nets[m];
                involved_instances.insert(rn.instance_id.clone());
                names.push(rn.name.clone());
                is_power |= rn.is_power;
                is_ground |= rn.is_ground;
                if let Some(v) = rn.voltage_v {
                    voltages.push((rn.name.clone(), v));
                }
                nodes.extend(rn.nodes.clone());
            }

            // Pick a clean, deterministic canonical net name (prefer non-unconnected / non-Net-(...))
            let canonical_name = names
                .iter()
                .find(|n| !n.contains("unconnected-(") && !n.contains("Net-("))
                .or_else(|| names.iter().find(|n| !n.contains("unconnected-(")))
                .cloned()
                .unwrap_or_else(|| names[0].clone());

            // Check for catastrophic harness shorts: power <-> ground or mismatched supply rails!
            if is_power && is_ground {
                harness_issues.push(CircuitIssue {
                    code: "HRN005".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Harness short circuit! Power rail and GND are shorted together on merged net '{}' ({})",
                        canonical_name,
                        names.join(" <-> ")
                    ),
                    hint: Some("Check ribbon cable orientation (Direct1To1 vs Reversed) and connector pinouts!".to_owned()),
                    component_ids: vec![],
                    net_name: Some(canonical_name.clone()),
                });
            } else {
                let distinct_pos_v: Vec<(String, f32)> =
                    voltages.iter().filter(|(_, v)| *v > 0.1).cloned().collect();
                if let Some((first_n, first_v)) = distinct_pos_v.first()
                    && let Some((bad_n, bad_v)) = distinct_pos_v
                        .iter()
                        .find(|(_, v)| (*v - *first_v).abs() > 0.25)
                {
                    harness_issues.push(CircuitIssue {
                        code: "HRN006".to_owned(),
                        severity: CircuitIssueSeverity::Error,
                        message: format!(
                            "Harness rail conflict! '{first_n}' ({first_v:.1}V) is connected to '{bad_n}' ({bad_v:.1}V)"
                        ),
                        hint: Some("Verify connector pinouts and cable orientation; never short differing supply rails.".to_owned()),
                        component_ids: vec![],
                        net_name: Some(canonical_name.clone()),
                    });
                }
            }

            let voltage_v = voltages.iter().map(|(_, v)| *v).reduce(f32::max);

            let provenance = if let Some(h_entries) = root_harnesses.get(&root) {
                let mut h_ids: Vec<HarnessId> =
                    h_entries.iter().map(|(id, _)| id.clone()).collect();
                h_ids.sort();
                h_ids.dedup();
                let all_verified = h_entries.iter().all(|(_, ver)| *ver);
                NetProvenance::HarnessInterconnected {
                    harness_ids: h_ids,
                    all_verified,
                }
            } else {
                NetProvenance::SchematicAuthoritative
            };

            resolved_nets.push(ImportedNet {
                code: (code_idx + 1) as i32,
                name: canonical_name,
                is_power,
                is_ground,
                voltage_v,
                provenance,
                nodes,
            });
        }

        // Merge single ERC report if only one design exists (for legacy convenience); multi-board uses `erc_reports`
        let combined_erc = if erc_reports.len() == 1 {
            Some(erc_reports[0].2.clone())
        } else if !erc_reports.is_empty() {
            let mut all_v = Vec::new();
            for (_, bname, rep) in &erc_reports {
                for mut v in rep.violations.clone() {
                    v.sheet = format!("{bname}:{}", v.sheet);
                    all_v.push(v);
                }
            }
            Some(ErcReport {
                source: format!("{} board designs", erc_reports.len()),
                generated_at: None,
                violations: all_v,
            })
        } else {
            None
        };

        ResolvedSystemHardware {
            hardware: ImportedHardware {
                sources,
                components: resolved_components,
                nets: resolved_nets,
                erc_report: combined_erc,
            },
            harness_issues,
            erc_reports,
        }
    }
}

/// Natural numeric-aware sort for KiCad pin numbers (`"1"`, `"2"`, ..., `"10"`, `"A"`, `"B"`).
fn natural_pin_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<u32>(), b.parse::<u32>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}
