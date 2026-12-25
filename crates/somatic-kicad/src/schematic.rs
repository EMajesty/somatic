use crate::netlist::{classify_power_net, resolve_stable_id};
use crate::sexpr::{SExpr, parse_sexpr};
use chrono::Utc;
use somatic_core::{
    ComponentRegistry, ImportedComponent, ImportedHardware, ImportedNet, ImportedPin, NetNode,
    SchematicSource, kicad_props,
};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SchematicError {
    #[error("S-expression parse error: {0}")]
    SExpr(#[from] crate::sexpr::SExprError),
    #[error("Invalid KiCad schematic: expected root `(kicad_sch ...)`")]
    InvalidRoot,
}

#[derive(Clone, Debug)]
struct LibPinDef {
    number: String,
    name: String,
    pin_type: String,
    local_x: f32,
    local_y: f32,
}

#[derive(Clone, Debug)]
struct LibSymbolDef {
    is_power: bool,
    pins: Vec<LibPinDef>,
}

/// Quantize a schematic coordinate (in mm) to 0.01 mm integer units for robust endpoint matching.
type GridPt = (i32, i32);

fn quantize(x: f32, y: f32) -> GridPt {
    ((x * 100.0).round() as i32, (y * 100.0).round() as i32)
}

fn transform_lib_pin(
    pin_x: f32,
    pin_y: f32,
    sym_x: f32,
    sym_y: f32,
    rot_deg: f32,
    mirror: Option<&str>,
) -> GridPt {
    // KiCad lib_symbol Y-axis points UP while schematic sheet Y-axis points DOWN.
    let mut lx = pin_x;
    let mut ly = -pin_y;
    match mirror {
        Some("x") => ly = -ly,
        Some("y") => lx = -lx,
        _ => {}
    }
    // KiCad schematic symbol rotation is CCW in library space -> -rot_deg in sheet Y-down space
    let rad = (-rot_deg).to_radians();
    let (s, c) = rad.sin_cos();
    let rx = lx * c - ly * s;
    let ry = lx * s + ly * c;
    quantize(sym_x + rx, sym_y + ry)
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            let p = self.parent[x];
            self.parent[x] = self.parent[p];
            x = p;
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

/// Parse a real KiCad 7/8/9 `.kicad_sch` schematic natively and extract components + electrical nets.
///
/// Used as a deterministic fallback when `kicad-cli` is unavailable, and directly in headless tests.
pub fn parse_kicad_schematic(
    source_path: &str,
    content: &str,
    registry: &ComponentRegistry,
) -> Result<ImportedHardware, SchematicError> {
    let root = parse_sexpr(content)?;
    if root.tag() != Some("kicad_sch") {
        return Err(SchematicError::InvalidRoot);
    }

    let title = root
        .find_child("title_block")
        .and_then(|tb| tb.find_child("title"))
        .and_then(|t| t.str_arg(1))
        .map(str::to_owned);

    // 1. Parse embedded `(lib_symbols ...)` definitions
    let mut lib_symbols: BTreeMap<String, LibSymbolDef> = BTreeMap::new();
    if let Some(lib_block) = root.find_child("lib_symbols") {
        for sym in lib_block.find_children("symbol") {
            let Some(lib_id) = sym.str_arg(1) else {
                continue;
            };
            let is_power = sym.find_child("power").is_some()
                || lib_id.to_ascii_lowercase().starts_with("power:");
            let mut pins = Vec::new();
            collect_lib_pins(sym, &mut pins);
            lib_symbols.insert(lib_id.to_owned(), LibSymbolDef { is_power, pins });
        }
    }

    // 2. Collect wires, junctions, labels, and placed symbols
    let mut wires: Vec<(GridPt, GridPt)> = Vec::new();
    for wire in root.find_children("wire") {
        if let Some(pts) = wire.find_child("pts") {
            let coords: Vec<GridPt> = pts
                .find_children("xy")
                .filter_map(|xy| Some(quantize(xy.f32_arg(1)?, xy.f32_arg(2)?)))
                .collect();
            for win in coords.windows(2) {
                wires.push((win[0], win[1]));
            }
        }
    }

    let mut junctions: Vec<GridPt> = Vec::new();
    for j in root.find_children("junction") {
        if let Some(at) = j.find_child("at")
            && let (Some(x), Some(y)) = (at.f32_arg(1), at.f32_arg(2))
        {
            junctions.push(quantize(x, y));
        }
    }

    let mut labels: Vec<(String, GridPt)> = Vec::new();
    for tag in ["label", "global_label", "hierarchical_label"] {
        for lbl in root.find_children(tag) {
            if let Some(name) = lbl.str_arg(1)
                && let Some(at) = lbl.find_child("at")
                && let (Some(x), Some(y)) = (at.f32_arg(1), at.f32_arg(2))
            {
                labels.push((name.to_owned(), quantize(x, y)));
            }
        }
    }

    // Placed symbols + their sheet pin positions
    let mut components: Vec<ImportedComponent> = Vec::new();
    let mut pin_attachments: Vec<(GridPt, NetNode)> = Vec::new();
    let mut power_attachments: Vec<(String, GridPt)> = Vec::new();

    for sym in root.find_children("symbol") {
        let Some(lib_id) = sym.find_child("lib_id").and_then(|n| n.str_arg(1)) else {
            continue;
        };
        let (sym_x, sym_y, rot_deg) = sym
            .find_child("at")
            .map(|at| {
                (
                    at.f32_arg(1).unwrap_or(0.0),
                    at.f32_arg(2).unwrap_or(0.0),
                    at.f32_arg(3).unwrap_or(0.0),
                )
            })
            .unwrap_or((0.0, 0.0, 0.0));
        let mirror = sym.find_child("mirror").and_then(|m| m.str_arg(1));
        let uuid = sym
            .find_child("uuid")
            .and_then(|u| u.str_arg(1))
            .map(str::to_owned);

        let mut properties = BTreeMap::new();
        for prop in sym.find_children("property") {
            if let (Some(k), Some(v)) = (prop.str_arg(1), prop.str_arg(2)) {
                properties.insert(k.to_owned(), v.to_owned());
            }
        }

        let reference = properties
            .get("Reference")
            .cloned()
            .unwrap_or_else(|| "?".to_owned());
        let value = properties.get("Value").cloned().unwrap_or_default();
        let footprint = properties.get("Footprint").cloned().unwrap_or_default();

        let lib_def = lib_symbols.get(lib_id);
        let is_power_sym = lib_def.is_some_and(|d| d.is_power)
            || reference.starts_with("#PWR")
            || reference.starts_with("#FLG");

        if is_power_sym {
            let pwr_net_name = if !value.is_empty() {
                value.clone()
            } else {
                lib_id.rsplit(':').next().unwrap_or("PWR").to_owned()
            };
            if let Some(def) = lib_def {
                for pin in &def.pins {
                    let pt =
                        transform_lib_pin(pin.local_x, pin.local_y, sym_x, sym_y, rot_deg, mirror);
                    power_attachments.push((pwr_net_name.clone(), pt));
                }
            } else {
                power_attachments.push((pwr_net_name, quantize(sym_x, sym_y)));
            }
            continue;
        }

        let stable_id = resolve_stable_id(&reference, uuid.as_deref(), &properties);
        let cls =
            registry.classify_kicad_symbol(lib_id, &value, &footprint, &reference, &properties);
        let display_name = properties
            .get(kicad_props::LABEL)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| reference.clone());

        let mut imported_pins = Vec::new();
        if let Some(def) = lib_def {
            for pin in &def.pins {
                imported_pins.push(ImportedPin {
                    number: pin.number.clone(),
                    name: pin.name.clone(),
                    pin_type: pin.pin_type.clone(),
                });
                let pt = transform_lib_pin(pin.local_x, pin.local_y, sym_x, sym_y, rot_deg, mirror);
                pin_attachments.push((
                    pt,
                    NetNode {
                        component_id: stable_id.clone(),
                        reference: reference.clone(),
                        pin_number: pin.number.clone(),
                        pin_name: pin.name.clone(),
                    },
                ));
            }
        }

        components.push(ImportedComponent {
            id: stable_id,
            kicad_uuid: uuid,
            reference,
            value,
            lib_id: lib_id.to_owned(),
            footprint,
            properties,
            pins: imported_pins,
            definition_id: cls.definition_id,
            definition_override: None,
            display_name,
        });
    }

    // 3. Build connectivity graph over quantized coordinates
    let mut pt_index: BTreeMap<GridPt, usize> = BTreeMap::new();
    let mut ensure_pt = |pt: GridPt| -> usize {
        let next = pt_index.len();
        *pt_index.entry(pt).or_insert(next)
    };

    for &(a, b) in &wires {
        ensure_pt(a);
        ensure_pt(b);
    }
    for &j in &junctions {
        ensure_pt(j);
    }
    for (_, pt) in &labels {
        ensure_pt(*pt);
    }
    for (_, pt) in &power_attachments {
        ensure_pt(*pt);
    }
    for (pt, _) in &pin_attachments {
        ensure_pt(*pt);
    }

    let mut uf = UnionFind::new(pt_index.len());

    // Union wire endpoints
    for &(a, b) in &wires {
        let ia = pt_index[&a];
        let ib = pt_index[&b];
        uf.union(ia, ib);
    }

    // Union any junction, label, power pin, or symbol pin that lies directly ON a wire segment
    let all_pts: Vec<(GridPt, usize)> = pt_index.iter().map(|(&p, &i)| (p, i)).collect();
    for &(a, b) in &wires {
        let ia = pt_index[&a];
        for &(pt, ip) in &all_pts {
            if point_on_segment(pt, a, b) {
                uf.union(ia, ip);
            }
        }
    }

    // Union all points sharing the same net label or power net name
    let mut named_groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (name, pt) in &labels {
        named_groups
            .entry(name.clone())
            .or_default()
            .push(pt_index[pt]);
    }
    for (name, pt) in &power_attachments {
        named_groups
            .entry(name.clone())
            .or_default()
            .push(pt_index[pt]);
    }
    for indices in named_groups.values() {
        if let Some(&first) = indices.first() {
            for &other in &indices[1..] {
                uf.union(first, other);
            }
        }
    }

    // Resolve canonical net name for each connected component
    let mut root_names: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for (name, indices) in &named_groups {
        if let Some(&first) = indices.first() {
            let r = uf.find(first);
            root_names.entry(r).or_default().insert(name.clone());
        }
    }

    let mut root_nodes: BTreeMap<usize, Vec<NetNode>> = BTreeMap::new();
    for (pt, node) in pin_attachments {
        let r = uf.find(pt_index[&pt]);
        root_nodes.entry(r).or_default().push(node);
    }

    let mut nets = Vec::new();
    let mut code = 1i32;
    for (root_id, nodes) in root_nodes {
        let chosen_name = root_names
            .get(&root_id)
            .and_then(|names| {
                // Prefer GND/power name if present, else first alphabetical label
                names
                    .iter()
                    .find(|n| {
                        let (p, g) = classify_power_net(n);
                        p || g
                    })
                    .or_else(|| names.iter().next())
                    .cloned()
            })
            .unwrap_or_else(|| {
                if let Some(first) = nodes.first() {
                    format!("Net-({}-Pad{})", first.reference, first.pin_number)
                } else {
                    format!("Net-{code}")
                }
            });

        // Skip single unconnected pins unless explicitly named
        if nodes.len() < 2 && !root_names.contains_key(&root_id) {
            continue;
        }

        let (is_power, is_ground) = classify_power_net(&chosen_name);
        nets.push(ImportedNet {
            code,
            name: chosen_name,
            is_power,
            is_ground,
            nodes,
        });
        code += 1;
    }

    Ok(ImportedHardware {
        sources: vec![SchematicSource {
            path: source_path.to_owned(),
            importer: "somatic-kicad native .kicad_sch parser".to_owned(),
            imported_at: Utc::now(),
            title,
            sheet_count: 1,
        }],
        components,
        nets,
        erc_report: None,
    })
}

fn collect_lib_pins(sym: &SExpr, out: &mut Vec<LibPinDef>) {
    for pin in sym.find_children("pin") {
        let pin_type = pin.str_arg(1).unwrap_or("passive").to_owned();
        let (local_x, local_y) = pin
            .find_child("at")
            .map(|at| (at.f32_arg(1).unwrap_or(0.0), at.f32_arg(2).unwrap_or(0.0)))
            .unwrap_or((0.0, 0.0));
        let name = pin
            .find_child("name")
            .and_then(|n| n.str_arg(1))
            .unwrap_or("")
            .to_owned();
        let number = pin
            .find_child("number")
            .and_then(|n| n.str_arg(1))
            .unwrap_or("")
            .to_owned();
        if !number.is_empty() {
            out.push(LibPinDef {
                number,
                name,
                pin_type,
                local_x,
                local_y,
            });
        }
    }
    // Recurse into KiCad unit sub-symbols like `(symbol "Foo_1_1" ...)`
    for sub in sym.find_children("symbol") {
        collect_lib_pins(sub, out);
    }
}

fn point_on_segment(p: GridPt, a: GridPt, b: GridPt) -> bool {
    let (px, py) = p;
    let (ax, ay) = a;
    let (bx, by) = b;
    let min_x = ax.min(bx) - 2;
    let max_x = ax.max(bx) + 2;
    let min_y = ay.min(by) - 2;
    let max_y = ay.max(by) + 2;
    if px < min_x || px > max_x || py < min_y || py > max_y {
        return false;
    }
    let cross = (bx - ax) as i64 * (py - ay) as i64 - (by - ay) as i64 * (px - ax) as i64;
    let seg_len = (((bx - ax) as f64).hypot((by - ay) as f64)).max(1.0);
    (cross.abs() as f64 / seg_len) <= 2.0
}
