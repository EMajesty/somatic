use crate::sexpr::parse_sexpr;
use somatic_core::{
    AssemblyId, LineSegmentMm, MountingHole, PcbAssembly, PcbFootprintPlacement, Vec2Mm,
    normalize_kicad_path,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PcbError {
    #[error("S-expression parse error: {0}")]
    SExpr(#[from] crate::sexpr::SExprError),
    #[error("Invalid KiCad PCB: expected root `(kicad_pcb ...)`")]
    InvalidRoot,
}

#[derive(Clone, Debug)]
pub struct ParsedPcb {
    pub assembly: PcbAssembly,
    pub footprints: Vec<PcbFootprintPlacement>,
}

/// Parse a real KiCad 7/8/9/10 `.kicad_pcb` file for board geometry (`Edge.Cuts`),
/// mounting holes, and footprint coordinates/rotations/hierarchical UUID paths.
pub fn parse_kicad_pcb(
    source_path: &str,
    assembly_name: &str,
    content: &str,
    surface_origin_mm: Vec2Mm,
) -> Result<ParsedPcb, PcbError> {
    let root = parse_sexpr(content)?;
    if root.tag() != Some("kicad_pcb") {
        return Err(PcbError::InvalidRoot);
    }

    // 1. Extract Edge.Cuts outline geometry
    let mut raw_segments: Vec<LineSegmentMm> = Vec::new();
    for line in root.find_children("gr_line") {
        if is_edge_cuts(line)
            && let (Some(st), Some(en)) = (line.find_child("start"), line.find_child("end"))
            && let (Some(x1), Some(y1), Some(x2), Some(y2)) =
                (st.f32_arg(1), st.f32_arg(2), en.f32_arg(1), en.f32_arg(2))
        {
            raw_segments.push(LineSegmentMm {
                start: Vec2Mm::new(x1, y1),
                end: Vec2Mm::new(x2, y2),
            });
        }
    }
    for rect in root.find_children("gr_rect") {
        if is_edge_cuts(rect)
            && let (Some(st), Some(en)) = (rect.find_child("start"), rect.find_child("end"))
            && let (Some(x1), Some(y1), Some(x2), Some(y2)) =
                (st.f32_arg(1), st.f32_arg(2), en.f32_arg(1), en.f32_arg(2))
        {
            let a = Vec2Mm::new(x1, y1);
            let b = Vec2Mm::new(x2, y1);
            let c = Vec2Mm::new(x2, y2);
            let d = Vec2Mm::new(x1, y2);
            raw_segments.push(LineSegmentMm { start: a, end: b });
            raw_segments.push(LineSegmentMm { start: b, end: c });
            raw_segments.push(LineSegmentMm { start: c, end: d });
            raw_segments.push(LineSegmentMm { start: d, end: a });
        }
    }
    for poly in root.find_children("gr_poly") {
        if is_edge_cuts(poly)
            && let Some(pts) = poly.find_child("pts")
        {
            let coords: Vec<Vec2Mm> = pts
                .find_children("xy")
                .filter_map(|xy| Some(Vec2Mm::new(xy.f32_arg(1)?, xy.f32_arg(2)?)))
                .collect();
            for i in 0..coords.len() {
                let next = (i + 1) % coords.len();
                raw_segments.push(LineSegmentMm {
                    start: coords[i],
                    end: coords[next],
                });
            }
        }
    }

    // 2. Extract footprints & mounting holes
    struct RawFootprint {
        fp_lib: String,
        reference: String,
        kicad_path: Option<String>,
        pos: Vec2Mm,
        rot: f32,
        drill_mm: Option<f32>,
    }
    let mut raw_fps: Vec<RawFootprint> = Vec::new();
    for fp in root.find_children("footprint") {
        let fp_lib = fp.str_arg(1).unwrap_or("").to_owned();
        let (x, y, rot) = fp
            .find_child("at")
            .map(|at| {
                (
                    at.f32_arg(1).unwrap_or(0.0),
                    at.f32_arg(2).unwrap_or(0.0),
                    at.f32_arg(3).unwrap_or(0.0),
                )
            })
            .unwrap_or((0.0, 0.0, 0.0));

        // KiCad 8/9/10: `(property "Reference" "SW1" ...)`; KiCad 7: `(fp_text reference "SW1" ...)`
        let reference = fp
            .find_children("property")
            .find(|p| p.str_arg(1) == Some("Reference"))
            .and_then(|p| p.str_arg(2))
            .or_else(|| {
                fp.find_children("fp_text")
                    .find(|t| t.str_arg(1) == Some("reference"))
                    .and_then(|t| t.str_arg(2))
            })
            .unwrap_or("")
            .to_owned();

        // Preserve full hierarchical sheet+symbol path `(path "/<sheet_uuid>/<sym_uuid>")`
        let kicad_path = fp
            .find_child("path")
            .and_then(|p| p.str_arg(1))
            .map(normalize_kicad_path)
            .filter(|s| s != "/");

        let drill_mm = fp
            .find_children("pad")
            .find(|p| p.str_arg(2) == Some("np_thru_hole"))
            .and_then(|p| p.find_child("drill"))
            .and_then(|d| d.f32_arg(1));

        raw_fps.push(RawFootprint {
            fp_lib,
            reference,
            kicad_path,
            pos: Vec2Mm::new(x, y),
            rot,
            drill_mm,
        });
    }

    // Compute board bounding box (prefer Edge.Cuts, fall back to footprint bounds)
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for seg in &raw_segments {
        for p in [seg.start, seg.end] {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
    }
    if !min_x.is_finite() {
        for fp in &raw_fps {
            min_x = min_x.min(fp.pos.x - 10.0);
            min_y = min_y.min(fp.pos.y - 10.0);
            max_x = max_x.max(fp.pos.x + 10.0);
            max_y = max_y.max(fp.pos.y + 10.0);
        }
    }
    if !min_x.is_finite() {
        min_x = 0.0;
        min_y = 0.0;
        max_x = 100.0;
        max_y = 80.0;
    }

    let board_origin = Vec2Mm::new(min_x, min_y);
    let board_size = Vec2Mm::new((max_x - min_x).max(10.0), (max_y - min_y).max(10.0));

    let normalized_segments: Vec<LineSegmentMm> = raw_segments
        .into_iter()
        .map(|s| LineSegmentMm {
            start: s.start - board_origin,
            end: s.end - board_origin,
        })
        .collect();

    let mut footprints = Vec::new();
    let mut mounting_holes = Vec::new();

    for RawFootprint {
        fp_lib,
        reference,
        kicad_path,
        pos: abs_pos,
        rot,
        drill_mm,
    } in raw_fps
    {
        let local_pos = abs_pos - board_origin;
        if fp_lib.to_ascii_lowercase().contains("mountinghole")
            || (reference.starts_with('H') && drill_mm.is_some())
        {
            mounting_holes.push(MountingHole {
                label: if reference.is_empty() {
                    "MH".to_owned()
                } else {
                    reference
                },
                position_mm: local_pos,
                diameter_mm: drill_mm.unwrap_or(3.2),
            });
            continue;
        }
        if reference.is_empty() {
            continue;
        }
        footprints.push(PcbFootprintPlacement {
            reference,
            kicad_path,
            local_pos_mm: local_pos,
            local_rot_deg: rot,
        });
    }

    let slug: String = assembly_name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();

    let assembly = PcbAssembly {
        id: AssemblyId::new(format!("pcb_{slug}")),
        name: assembly_name.to_owned(),
        source_path: source_path.to_owned(),
        origin_mm: surface_origin_mm,
        rotation_deg: 0.0,
        board_size_mm: board_size,
        outline_segments_mm: normalized_segments,
        mounting_holes,
        visible: true,
        locked: false,
    };

    Ok(ParsedPcb {
        assembly,
        footprints,
    })
}

fn is_edge_cuts(node: &crate::sexpr::SExpr) -> bool {
    node.find_child("layer")
        .and_then(|l| l.str_arg(1))
        .is_some_and(|l| l.eq_ignore_ascii_case("Edge.Cuts"))
}
