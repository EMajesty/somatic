use crate::geometry::{AlignMode, DistributeAxis, EnclosureSpec, RectMm, Vec2Mm};
use crate::hardware::ImportedHardware;
use crate::ids::{AssemblyId, BoardInstanceId, ComponentId, CompositeId, DefinitionId, GroupId};
use crate::library::{ComponentDefinition, ComponentRegistry, LedColorMode};
use crate::multiboard::{BoardDesign, BoardInstance};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlacementSource {
    PcbImported {
        instance_id: BoardInstanceId,
        assembly_id: AssemblyId,
        local_pos_mm: Vec2Mm,
        local_rot_deg: f32,
    },
    Manual,
    Virtual,
}

/// Physical surface placement for either an imported KiCad component or a virtual-only control.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurfacePlacement {
    pub component_id: ComponentId,
    pub position_mm: Vec2Mm,
    pub rotation_deg: f32,
    pub source: PlacementSource,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub group_id: Option<GroupId>,
    #[serde(default)]
    pub notes: String,
}

/// Software/simulation-only control that carries zero electrical circuitry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualControl {
    pub id: ComponentId,
    pub definition_id: DefinitionId,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompositeKind {
    IlluminatedEncoder,
    RgbVelocityPad,
    IlluminatedButton,
    Custom,
}

impl CompositeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::IlluminatedEncoder => "Illuminated Encoder",
            Self::RgbVelocityPad => "RGB Velocity Pad",
            Self::IlluminatedButton => "Illuminated Button",
            Self::Custom => "Composite Control",
        }
    }
}

/// A logical composite control referencing existing imported electrical components
/// (never inventing circuitry).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositeControl {
    pub id: CompositeId,
    pub name: String,
    pub kind: CompositeKind,
    /// Primary interactive electrical component (e.g., encoder, FSR pad, or button).
    pub primary_component: ComponentId,
    /// Associated imported indicator / addressable RGB LEDs bound to this composite.
    #[serde(default)]
    pub led_components: Vec<ComponentId>,
    /// All electrical components belonging to this composite (includes primary + LEDs).
    pub member_components: Vec<ComponentId>,
    #[serde(default)]
    pub from_kicad_metadata: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentGroup {
    pub id: GroupId,
    pub name: String,
    pub color: [u8; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorldLedEmitter {
    pub component_id: ComponentId,
    pub group_id: Option<GroupId>,
    pub slot_id: String,
    pub world_pos_mm: Vec2Mm,
    pub radius_mm: f32,
    pub color_mode: LedColorMode,
    pub fixed_color: Option<[u8; 3]>,
}

/// Physical controller surface layout: enclosure, component placements,
/// virtual-only controls, composites (referencing electrical parts), and visual groups.
///
/// Physical PCB geometry and per-instance transforms live cleanly in `HardwareSystem`
/// (`BoardDesign::pcb_templates` + `BoardInstance`), eliminating duplicated assembly state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhysicalLayout {
    pub enclosure: EnclosureSpec,
    pub grid_pitch_mm: f32,
    pub snap_to_grid: bool,
    pub snap_to_guides: bool,
    #[serde(default)]
    pub placements: Vec<SurfacePlacement>,
    #[serde(default)]
    pub virtual_controls: Vec<VirtualControl>,
    #[serde(default)]
    pub composites: Vec<CompositeControl>,
    #[serde(default)]
    pub groups: Vec<ComponentGroup>,
}

impl Default for PhysicalLayout {
    fn default() -> Self {
        Self {
            enclosure: EnclosureSpec::default(),
            grid_pitch_mm: 5.0,
            snap_to_grid: true,
            snap_to_guides: true,
            placements: Vec::new(),
            virtual_controls: Vec::new(),
            composites: Vec::new(),
            groups: Vec::new(),
        }
    }
}

impl PhysicalLayout {
    pub fn placement(&self, id: &ComponentId) -> Option<&SurfacePlacement> {
        self.placements.iter().find(|p| &p.component_id == id)
    }

    pub fn placement_mut(&mut self, id: &ComponentId) -> Option<&mut SurfacePlacement> {
        self.placements.iter_mut().find(|p| &p.component_id == id)
    }

    pub fn virtual_control(&self, id: &ComponentId) -> Option<&VirtualControl> {
        self.virtual_controls.iter().find(|v| &v.id == id)
    }

    pub fn virtual_control_mut(&mut self, id: &ComponentId) -> Option<&mut VirtualControl> {
        self.virtual_controls.iter_mut().find(|v| &v.id == id)
    }

    pub fn group(&self, id: &GroupId) -> Option<&ComponentGroup> {
        self.groups.iter().find(|g| &g.id == id)
    }

    /// Zero-allocation definition lookup against `HardwareSystem` + virtual controls.
    pub fn resolve_definition_in_system<'a>(
        &self,
        id: &ComponentId,
        system: &crate::multiboard::HardwareSystem,
        registry: &'a ComponentRegistry,
    ) -> Option<&'a ComponentDefinition> {
        if let Some(def) = system.resolve_component_definition(id, registry) {
            return Some(def);
        }
        if let Some(vc) = self.virtual_control(id) {
            return registry.get(&vc.definition_id);
        }
        None
    }

    /// Resolve a component's definition (whether imported from KiCad or virtual-only).
    pub fn resolve_definition<'a>(
        &self,
        id: &ComponentId,
        hardware: &ImportedHardware,
        registry: &'a ComponentRegistry,
    ) -> Option<&'a ComponentDefinition> {
        if let Some(imp) = hardware.component(id) {
            return registry.get(imp.effective_definition_id());
        }
        if let Some(vc) = self.virtual_control(id) {
            return registry.get(&vc.definition_id);
        }
        None
    }

    pub fn resolve_label(&self, id: &ComponentId, hardware: &ImportedHardware) -> String {
        if let Some(imp) = hardware.component(id) {
            return imp.display_name.clone();
        }
        if let Some(vc) = self.virtual_control(id) {
            return vc.name.clone();
        }
        id.0.clone()
    }

    pub fn component_bounds_mm(
        &self,
        id: &ComponentId,
        hardware: &ImportedHardware,
        registry: &ComponentRegistry,
    ) -> Option<RectMm> {
        let pl = self.placement(id)?;
        let (w, h) = self
            .resolve_definition(id, hardware, registry)
            .map(|d| (d.footprint.width_mm, d.footprint.height_mm))
            .unwrap_or((12.0, 12.0));
        Some(RectMm::from_rotated_center_size(
            pl.position_mm,
            w,
            h,
            pl.rotation_deg,
        ))
    }

    /// Place an existing imported KiCad component onto the physical surface (or move if already placed).
    pub fn place_imported_component(&mut self, id: ComponentId, pos_mm: Vec2Mm) {
        if let Some(existing) = self.placement_mut(&id) {
            existing.position_mm = pos_mm;
            existing.source = PlacementSource::Manual;
        } else {
            self.placements.push(SurfacePlacement {
                component_id: id,
                position_mm: pos_mm,
                rotation_deg: 0.0,
                source: PlacementSource::Manual,
                locked: false,
                group_id: None,
                notes: String::new(),
            });
        }
    }

    /// Add a virtual-only control (explicitly zero electrical circuitry).
    pub fn add_virtual_control(
        &mut self,
        definition_id: DefinitionId,
        name: impl Into<String>,
        pos_mm: Vec2Mm,
    ) -> ComponentId {
        let id = ComponentId::new(format!(
            "virt_{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        ));
        self.virtual_controls.push(VirtualControl {
            id: id.clone(),
            definition_id,
            name: name.into(),
        });
        self.placements.push(SurfacePlacement {
            component_id: id.clone(),
            position_mm: pos_mm,
            rotation_deg: 0.0,
            source: PlacementSource::Virtual,
            locked: false,
            group_id: None,
            notes: "Virtual control (no electrical hardware)".to_owned(),
        });
        id
    }

    /// Remove placements from the surface.
    /// For imported KiCad components, this returns them to the Unplaced list without deleting hardware.
    /// For virtual-only controls, this deletes the virtual control.
    pub fn unplace_or_delete_virtual(&mut self, ids: &[ComponentId]) -> Vec<ComponentId> {
        self.placements.retain(|p| !ids.contains(&p.component_id));
        let mut deleted_virtuals = Vec::new();
        self.virtual_controls.retain(|v| {
            if ids.contains(&v.id) {
                deleted_virtuals.push(v.id.clone());
                false
            } else {
                true
            }
        });
        self.prune_empty_groups();
        deleted_virtuals
    }

    /// Re-project all `PcbImported` placements belonging to `inst` after its origin, rotation,
    /// or mounting orientation changes.
    pub fn sync_instance_placements(&mut self, inst: &BoardInstance, design: &BoardDesign) {
        for pl in &mut self.placements {
            if let PlacementSource::PcbImported {
                instance_id,
                assembly_id,
                local_pos_mm,
                local_rot_deg,
            } = &pl.source
                && instance_id == &inst.id
                && let Some(tpl) = design.pcb_template(assembly_id)
            {
                pl.position_mm = inst.local_to_surface(tpl, *local_pos_mm);
                pl.rotation_deg = inst.local_rot_to_surface(tpl, *local_rot_deg);
            }
        }
    }

    pub fn group_components(
        &mut self,
        ids: &[ComponentId],
        name: impl Into<String>,
    ) -> Option<GroupId> {
        if ids.len() < 2 {
            return None;
        }
        let palette = [
            [78, 168, 222],
            [244, 162, 97],
            [82, 183, 136],
            [231, 111, 81],
            [181, 131, 141],
        ];
        let color = palette[self.groups.len() % palette.len()];
        let group_id = GroupId::generate();
        self.groups.push(ComponentGroup {
            id: group_id.clone(),
            name: name.into(),
            color,
        });
        for pl in &mut self.placements {
            if ids.contains(&pl.component_id) {
                pl.group_id = Some(group_id.clone());
            }
        }
        Some(group_id)
    }

    pub fn ungroup_components(&mut self, ids: &[ComponentId]) {
        for pl in &mut self.placements {
            if ids.contains(&pl.component_id) {
                pl.group_id = None;
            }
        }
        self.prune_empty_groups();
    }

    pub fn prune_empty_groups(&mut self) {
        self.groups.retain(|g| {
            self.placements
                .iter()
                .any(|p| p.group_id.as_ref() == Some(&g.id))
        });
    }

    /// Create a composite control strictly referencing existing imported electrical components.
    pub fn create_composite_from_electrical(
        &mut self,
        member_ids: &[ComponentId],
        name: impl Into<String>,
        hardware: &ImportedHardware,
        registry: &ComponentRegistry,
    ) -> Option<CompositeControl> {
        let valid_members: Vec<ComponentId> = member_ids
            .iter()
            .filter(|id| hardware.component(id).is_some())
            .cloned()
            .collect();
        if valid_members.len() < 2 {
            return None;
        }

        let mut primary: Option<ComponentId> = None;
        let mut leds = Vec::new();
        let mut kind = CompositeKind::Custom;

        for id in &valid_members {
            if let Some(imp) = hardware.component(id)
                && let Some(def) = registry.get(imp.effective_definition_id())
            {
                if def.has_led_emitters() && !def.has_midi_capabilities() {
                    leds.push(id.clone());
                } else if def.has_midi_capabilities() && primary.is_none() {
                    primary = Some(id.clone());
                    kind = match def.id.as_str() {
                        "somatic.input.encoder" | "somatic.input.rgb_encoder" => {
                            CompositeKind::IlluminatedEncoder
                        }
                        "somatic.input.fsr_pad" => CompositeKind::RgbVelocityPad,
                        "somatic.input.button" => CompositeKind::IlluminatedButton,
                        _ => CompositeKind::Custom,
                    };
                }
            }
        }

        let primary_component = primary.unwrap_or_else(|| valid_members[0].clone());
        let composite = CompositeControl {
            id: CompositeId::generate(),
            name: name.into(),
            kind,
            primary_component,
            led_components: leds,
            member_components: valid_members,
            from_kicad_metadata: false,
        };
        self.composites.push(composite.clone());
        Some(composite)
    }

    pub fn composite_for_member(&self, id: &ComponentId) -> Option<&CompositeControl> {
        self.composites
            .iter()
            .find(|c| c.member_components.contains(id))
    }

    pub fn align_components(
        &mut self,
        ids: &[ComponentId],
        mode: AlignMode,
        hardware: &ImportedHardware,
        registry: &ComponentRegistry,
    ) {
        if ids.len() < 2 {
            return;
        }
        let bounds: Vec<(ComponentId, RectMm)> = ids
            .iter()
            .filter_map(|id| {
                let pl = self.placement(id)?;
                if pl.locked {
                    return None;
                }
                Some((
                    id.clone(),
                    self.component_bounds_mm(id, hardware, registry)?,
                ))
            })
            .collect();
        if bounds.len() < 2 {
            return;
        }

        let target = match mode {
            AlignMode::Left => bounds
                .iter()
                .map(|(_, r)| r.min.x)
                .fold(f32::INFINITY, f32::min),
            AlignMode::Right => bounds
                .iter()
                .map(|(_, r)| r.max.x)
                .fold(f32::NEG_INFINITY, f32::max),
            AlignMode::CenterX => {
                let min_x = bounds
                    .iter()
                    .map(|(_, r)| r.min.x)
                    .fold(f32::INFINITY, f32::min);
                let max_x = bounds
                    .iter()
                    .map(|(_, r)| r.max.x)
                    .fold(f32::NEG_INFINITY, f32::max);
                (min_x + max_x) * 0.5
            }
            AlignMode::Top => bounds
                .iter()
                .map(|(_, r)| r.min.y)
                .fold(f32::INFINITY, f32::min),
            AlignMode::Bottom => bounds
                .iter()
                .map(|(_, r)| r.max.y)
                .fold(f32::NEG_INFINITY, f32::max),
            AlignMode::CenterY => {
                let min_y = bounds
                    .iter()
                    .map(|(_, r)| r.min.y)
                    .fold(f32::INFINITY, f32::min);
                let max_y = bounds
                    .iter()
                    .map(|(_, r)| r.max.y)
                    .fold(f32::NEG_INFINITY, f32::max);
                (min_y + max_y) * 0.5
            }
        };

        for (id, rect) in bounds {
            if let Some(pl) = self.placement_mut(&id) {
                match mode {
                    AlignMode::Left => pl.position_mm.x += target - rect.min.x,
                    AlignMode::Right => pl.position_mm.x += target - rect.max.x,
                    AlignMode::CenterX => pl.position_mm.x += target - rect.center().x,
                    AlignMode::Top => pl.position_mm.y += target - rect.min.y,
                    AlignMode::Bottom => pl.position_mm.y += target - rect.max.y,
                    AlignMode::CenterY => pl.position_mm.y += target - rect.center().y,
                }
                if matches!(pl.source, PlacementSource::PcbImported { .. }) {
                    pl.source = PlacementSource::Manual;
                }
            }
        }
    }

    pub fn distribute_components(&mut self, ids: &[ComponentId], axis: DistributeAxis) {
        if ids.len() < 3 {
            return;
        }
        let mut items: Vec<(ComponentId, Vec2Mm)> = ids
            .iter()
            .filter_map(|id| {
                let pl = self.placement(id)?;
                if pl.locked {
                    return None;
                }
                Some((id.clone(), pl.position_mm))
            })
            .collect();
        if items.len() < 3 {
            return;
        }

        match axis {
            DistributeAxis::Horizontal => {
                items.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
                let first = items.first().unwrap().1.x;
                let last = items.last().unwrap().1.x;
                let step = (last - first) / (items.len() - 1) as f32;
                for (i, (id, _)) in items.iter().enumerate() {
                    if let Some(pl) = self.placement_mut(id) {
                        pl.position_mm.x = first + step * i as f32;
                        if matches!(pl.source, PlacementSource::PcbImported { .. }) {
                            pl.source = PlacementSource::Manual;
                        }
                    }
                }
            }
            DistributeAxis::Vertical => {
                items.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
                let first = items.first().unwrap().1.y;
                let last = items.last().unwrap().1.y;
                let step = (last - first) / (items.len() - 1) as f32;
                for (i, (id, _)) in items.iter().enumerate() {
                    if let Some(pl) = self.placement_mut(id) {
                        pl.position_mm.y = first + step * i as f32;
                        if matches!(pl.source, PlacementSource::PcbImported { .. }) {
                            pl.source = PlacementSource::Manual;
                        }
                    }
                }
            }
        }
    }

    /// World-space mm coordinates for every placed LED emitter (zero-allocation against `HardwareSystem`).
    /// Respects board mounting orientation flips (`BottomUpFlipX`/`BottomUpFlipY`), component rotation,
    /// and inherits visual `group_id` from a parent `CompositeControl` when the LED itself is ungrouped.
    pub fn world_led_emitters_in_system(
        &self,
        system: &crate::multiboard::HardwareSystem,
        registry: &ComponentRegistry,
    ) -> Vec<WorldLedEmitter> {
        let mut out = Vec::new();
        for pl in &self.placements {
            let Some(def) = self.resolve_definition_in_system(&pl.component_id, system, registry)
            else {
                continue;
            };
            let flip_orient = match &pl.source {
                PlacementSource::PcbImported { instance_id, .. } => system
                    .instance(instance_id)
                    .map(|i| i.orientation)
                    .unwrap_or(crate::multiboard::BoardOrientation::TopUp),
                _ => crate::multiboard::BoardOrientation::TopUp,
            };
            let effective_group = pl.group_id.clone().or_else(|| {
                self.composite_for_member(&pl.component_id)
                    .and_then(|c| self.placement(&c.primary_component))
                    .and_then(|p| p.group_id.clone())
            });
            for emitter in &def.footprint.led_emitters {
                let mut local = emitter.local_offset_mm;
                match flip_orient {
                    crate::multiboard::BoardOrientation::TopUp => {}
                    crate::multiboard::BoardOrientation::BottomUpFlipX => local.x = -local.x,
                    crate::multiboard::BoardOrientation::BottomUpFlipY => local.y = -local.y,
                }
                let rotated = local.rotate_deg(pl.rotation_deg);
                out.push(WorldLedEmitter {
                    component_id: pl.component_id.clone(),
                    group_id: effective_group.clone(),
                    slot_id: emitter.slot_id.clone(),
                    world_pos_mm: pl.position_mm + rotated,
                    radius_mm: emitter.radius_mm,
                    color_mode: emitter.color_mode,
                    fixed_color: emitter.fixed_color,
                });
            }
        }
        out
    }

    /// World-space mm coordinates for every placed LED emitter on the controller surface.
    pub fn world_led_emitters(
        &self,
        hardware: &ImportedHardware,
        registry: &ComponentRegistry,
    ) -> Vec<WorldLedEmitter> {
        let mut out = Vec::new();
        for pl in &self.placements {
            let Some(def) = self.resolve_definition(&pl.component_id, hardware, registry) else {
                continue;
            };
            for emitter in &def.footprint.led_emitters {
                let rotated = emitter.local_offset_mm.rotate_deg(pl.rotation_deg);
                out.push(WorldLedEmitter {
                    component_id: pl.component_id.clone(),
                    group_id: pl.group_id.clone(),
                    slot_id: emitter.slot_id.clone(),
                    world_pos_mm: pl.position_mm + rotated,
                    radius_mm: emitter.radius_mm,
                    color_mode: emitter.color_mode,
                    fixed_color: emitter.fixed_color,
                });
            }
        }
        out
    }

    /// Return all imported KiCad components that are interactive/visible surface parts not yet placed.
    pub fn unplaced_components<'a>(
        &self,
        hardware: &'a ImportedHardware,
        registry: &ComponentRegistry,
        include_internal_ics: bool,
    ) -> Vec<&'a crate::hardware::ImportedComponent> {
        hardware
            .components
            .iter()
            .filter(|c| self.placement(&c.id).is_none())
            .filter(|c| {
                let Some(def) = registry.get(c.effective_definition_id()) else {
                    return true;
                };
                if def.is_passive() {
                    return false;
                }
                include_internal_ics || def.class.is_surface_control()
            })
            .collect()
    }
}
