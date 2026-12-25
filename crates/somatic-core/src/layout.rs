use crate::geometry::{AlignMode, DistributeAxis, EnclosureSpec, RectMm, Vec2Mm};
use crate::ids::{ComponentId, DefinitionId, GroupId};
use crate::library::{
    CapabilitySlot, ComponentCategory, ComponentDefinition, ComponentRegistry, CompositeMemberSpec,
    Footprint, FootprintPrimitive, LedColorMode, LedEmitterSpec, MountingPlane, OutlineShape,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentInstance {
    pub id: ComponentId,
    pub definition_id: DefinitionId,
    pub name: String,
    pub position_mm: Vec2Mm,
    pub rotation_deg: f32,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub group_id: Option<GroupId>,
    #[serde(default)]
    pub notes: String,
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

/// Domain 1: Physical layout in millimetres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhysicalLayout {
    pub enclosure: EnclosureSpec,
    pub grid_pitch_mm: f32,
    pub snap_to_grid: bool,
    pub snap_to_guides: bool,
    pub components: Vec<ComponentInstance>,
    pub groups: Vec<ComponentGroup>,
}

impl Default for PhysicalLayout {
    fn default() -> Self {
        Self {
            enclosure: EnclosureSpec::default(),
            grid_pitch_mm: 5.0,
            snap_to_grid: true,
            snap_to_guides: true,
            components: Vec::new(),
            groups: Vec::new(),
        }
    }
}

impl PhysicalLayout {
    pub fn component(&self, id: &ComponentId) -> Option<&ComponentInstance> {
        self.components.iter().find(|c| &c.id == id)
    }

    pub fn component_mut(&mut self, id: &ComponentId) -> Option<&mut ComponentInstance> {
        self.components.iter_mut().find(|c| &c.id == id)
    }

    pub fn group(&self, id: &GroupId) -> Option<&ComponentGroup> {
        self.groups.iter().find(|g| &g.id == id)
    }

    pub fn component_bounds_mm(
        &self,
        id: &ComponentId,
        registry: &ComponentRegistry,
    ) -> Option<RectMm> {
        let inst = self.component(id)?;
        let (w, h) = registry
            .get(&inst.definition_id)
            .map(|d| (d.footprint.width_mm, d.footprint.height_mm))
            .unwrap_or((12.0, 12.0));
        Some(RectMm::from_rotated_center_size(
            inst.position_mm,
            w,
            h,
            inst.rotation_deg,
        ))
    }

    pub fn add_component(
        &mut self,
        definition_id: DefinitionId,
        name: impl Into<String>,
        position_mm: Vec2Mm,
    ) -> ComponentId {
        let id = ComponentId::generate();
        self.components.push(ComponentInstance {
            id: id.clone(),
            definition_id,
            name: name.into(),
            position_mm,
            rotation_deg: 0.0,
            locked: false,
            group_id: None,
            notes: String::new(),
        });
        id
    }

    pub fn next_default_name(&self, short_name: &str) -> String {
        let mut idx = 1usize;
        loop {
            let candidate = format!("{}_{:02}", short_name, idx);
            if !self.components.iter().any(|c| c.name == candidate) {
                return candidate;
            }
            idx += 1;
        }
    }

    pub fn duplicate_components(
        &mut self,
        ids: &[ComponentId],
        offset_mm: Vec2Mm,
    ) -> Vec<ComponentId> {
        let mut created = Vec::new();
        let originals: Vec<ComponentInstance> = self
            .components
            .iter()
            .filter(|c| ids.contains(&c.id))
            .cloned()
            .collect();

        for orig in originals {
            let new_id = ComponentId::generate();
            let base = orig
                .name
                .trim_end_matches(|ch: char| ch.is_ascii_digit() || ch == '_');
            let prefix = if base.is_empty() { &orig.name } else { base };
            let new_name = self.next_default_name(prefix);
            self.components.push(ComponentInstance {
                id: new_id.clone(),
                definition_id: orig.definition_id,
                name: new_name,
                position_mm: orig.position_mm + offset_mm,
                rotation_deg: orig.rotation_deg,
                locked: false,
                group_id: orig.group_id,
                notes: orig.notes,
            });
            created.push(new_id);
        }
        created
    }

    pub fn remove_components(&mut self, ids: &[ComponentId]) {
        self.components.retain(|c| !ids.contains(&c.id));
        self.prune_empty_groups();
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
        for c in &mut self.components {
            if ids.contains(&c.id) {
                c.group_id = Some(group_id.clone());
            }
        }
        Some(group_id)
    }

    pub fn ungroup_components(&mut self, ids: &[ComponentId]) {
        for c in &mut self.components {
            if ids.contains(&c.id) {
                c.group_id = None;
            }
        }
        self.prune_empty_groups();
    }

    pub fn prune_empty_groups(&mut self) {
        self.groups.retain(|g| {
            self.components
                .iter()
                .any(|c| c.group_id.as_ref() == Some(&g.id))
        });
    }

    pub fn align_components(
        &mut self,
        ids: &[ComponentId],
        mode: AlignMode,
        registry: &ComponentRegistry,
    ) {
        if ids.len() < 2 {
            return;
        }
        let bounds: Vec<(ComponentId, RectMm)> = ids
            .iter()
            .filter_map(|id| {
                let inst = self.component(id)?;
                if inst.locked {
                    return None;
                }
                Some((id.clone(), self.component_bounds_mm(id, registry)?))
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
            if let Some(inst) = self.component_mut(&id) {
                match mode {
                    AlignMode::Left => inst.position_mm.x += target - rect.min.x,
                    AlignMode::Right => inst.position_mm.x += target - rect.max.x,
                    AlignMode::CenterX => inst.position_mm.x += target - rect.center().x,
                    AlignMode::Top => inst.position_mm.y += target - rect.min.y,
                    AlignMode::Bottom => inst.position_mm.y += target - rect.max.y,
                    AlignMode::CenterY => inst.position_mm.y += target - rect.center().y,
                }
            }
        }
    }

    pub fn distribute_components(
        &mut self,
        ids: &[ComponentId],
        axis: DistributeAxis,
        _registry: &ComponentRegistry,
    ) {
        if ids.len() < 3 {
            return;
        }
        let mut items: Vec<(ComponentId, Vec2Mm)> = ids
            .iter()
            .filter_map(|id| {
                let inst = self.component(id)?;
                if inst.locked {
                    return None;
                }
                Some((id.clone(), inst.position_mm))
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
                    if let Some(inst) = self.component_mut(id) {
                        inst.position_mm.x = first + step * i as f32;
                    }
                }
            }
            DistributeAxis::Vertical => {
                items.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
                let first = items.first().unwrap().1.y;
                let last = items.last().unwrap().1.y;
                let step = (last - first) / (items.len() - 1) as f32;
                for (i, (id, _)) in items.iter().enumerate() {
                    if let Some(inst) = self.component_mut(id) {
                        inst.position_mm.y = first + step * i as f32;
                    }
                }
            }
        }
    }

    /// Compute exact world-space mm coordinates for all LED emitters on the enclosure.
    pub fn world_led_emitters(&self, registry: &ComponentRegistry) -> Vec<WorldLedEmitter> {
        let mut out = Vec::new();
        for inst in &self.components {
            let Some(def) = registry.get(&inst.definition_id) else {
                continue;
            };
            for emitter in &def.footprint.led_emitters {
                let rotated = emitter.local_offset_mm.rotate_deg(inst.rotation_deg);
                out.push(WorldLedEmitter {
                    component_id: inst.id.clone(),
                    group_id: inst.group_id.clone(),
                    slot_id: emitter.slot_id.clone(),
                    world_pos_mm: inst.position_mm + rotated,
                    radius_mm: emitter.radius_mm,
                    color_mode: emitter.color_mode,
                    fixed_color: emitter.fixed_color,
                });
            }
        }
        out
    }

    /// Synthesize a reusable composite ComponentDefinition from selected instances on the canvas.
    pub fn create_composite_from_selection(
        &self,
        ids: &[ComponentId],
        name: impl Into<String>,
        registry: &ComponentRegistry,
    ) -> Option<ComponentDefinition> {
        if ids.len() < 2 {
            return None;
        }
        let selected: Vec<&ComponentInstance> = self
            .components
            .iter()
            .filter(|c| ids.contains(&c.id))
            .collect();
        if selected.len() < 2 {
            return None;
        }

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for inst in &selected {
            if let Some(r) = self.component_bounds_mm(&inst.id, registry) {
                min_x = min_x.min(r.min.x);
                min_y = min_y.min(r.min.y);
                max_x = max_x.max(r.max.x);
                max_y = max_y.max(r.max.y);
            }
        }
        let center = Vec2Mm::new((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
        let width_mm = (max_x - min_x).max(8.0);
        let height_mm = (max_y - min_y).max(8.0);

        let name = name.into();
        let slug: String = name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();

        let mut primitives = Vec::new();
        let mut led_emitters = Vec::new();
        let mut capabilities = Vec::new();
        let mut terminals = Vec::new();
        let mut params = Vec::new();
        let mut members = Vec::new();

        for (idx, inst) in selected.iter().enumerate() {
            let Some(def) = registry.get(&inst.definition_id) else {
                continue;
            };
            let rel = inst.position_mm - center;
            let prefix = format!("p{}", idx + 1);
            members.push(CompositeMemberSpec {
                sub_id: prefix.clone(),
                definition_id: def.id.clone(),
                local_offset_mm: rel,
                rotation_deg: inst.rotation_deg,
            });

            primitives.push(FootprintPrimitive::Rect {
                center_mm: rel,
                width_mm: def.footprint.width_mm * 0.92,
                height_mm: def.footprint.height_mm * 0.92,
                corner_radius_mm: 1.5,
                fill: Some([44, 50, 62]),
                stroke: Some([118, 132, 150]),
            });

            for emitter in &def.footprint.led_emitters {
                led_emitters.push(LedEmitterSpec {
                    slot_id: format!("{}_{}", prefix, emitter.slot_id),
                    local_offset_mm: rel + emitter.local_offset_mm.rotate_deg(inst.rotation_deg),
                    radius_mm: emitter.radius_mm,
                    color_mode: emitter.color_mode,
                    fixed_color: emitter.fixed_color,
                });
            }

            for cap in &def.capabilities {
                capabilities.push(CapabilitySlot {
                    id: format!("{}_{}", prefix, cap.id),
                    label: format!("{} {}", inst.name, cap.label),
                    kind: cap.kind.clone(),
                    local_offset_mm: rel + cap.local_offset_mm.rotate_deg(inst.rotation_deg),
                });
            }

            for t in &def.terminals {
                if t.required {
                    let mut cloned = t.clone();
                    cloned.name = format!("{}_{}", prefix.to_uppercase(), t.name);
                    terminals.push(cloned);
                }
            }

            for p in &def.params {
                let mut cloned = p.clone();
                cloned.key = format!("{}_{}", prefix, p.key);
                cloned.label = format!("{} {}", inst.name, p.label);
                cloned.slot_id = p.slot_id.as_ref().map(|s| format!("{}_{}", prefix, s));
                params.push(cloned);
            }
        }

        Some(ComponentDefinition {
            id: DefinitionId::new(format!("user.composite.{}", slug)),
            name: name.clone(),
            short_name: name.chars().take(6).collect::<String>().to_uppercase(),
            category: ComponentCategory::Composite,
            mounting: MountingPlane::FrontPanel,
            description: format!("User-defined composite ({} members).", selected.len()),
            footprint: Footprint {
                width_mm,
                height_mm,
                outline: OutlineShape::Rect {
                    corner_radius_mm: 2.0,
                },
                primitives,
                led_emitters,
            },
            capabilities,
            terminals,
            params,
            composite_members: members,
        })
    }
}
