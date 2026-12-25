use crate::sexpr::parse_sexpr;
use somatic_core::{
    AssemblyId, LineSegmentMm, MountingHole, PcbBoardTemplate, PcbFootprintPlacement, PcbLayer,
    Vec2Mm, normalize_kicad_path,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PcbError {
    #[error("S-expression parse error: {0}")]
    SExpr(#[from] crate::sexpr::SExprError),
    #[error("Invalid KiCad PCB: expected root `(kicad_pcb ...)`")]
    InvalidRoot,
}

/// Parse a real KiCad 7/8/9/10 `.kicad_pcb` file into a reusable `PcbBoardTemplate`:
/// - `Edge.Cuts` outline geometry (`gr_line`, `gr_rect`, `gr_poly`, and rounded-corner `gr_arc`!)
/// - Mounting holes (`MountingHole:*` / `np_thru_hole`)
/// - Footprint coordinates, rotations, copper layer (`F.Cu`/`B.Cu`), and full hierarchical `(path ...)`
pub fn parse_kicad_pcb(
    source_path: &str,
    template_name: &str,
    content: &str,
    local_offset_mm: Vec2Mm,
) -> Result<PcbBoardTemplate, PcbError> {
    let root = parse_sexpr(content)?;
    if root.tag() != Some("kicad_pcb") {
        return Err(PcbError::InvalidRoot);
    }

    // 1. Extract Edge.Cuts outline geometry (lines, rects, polys, and 3-point arcs!)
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
    for arc in root.find_children("gr_arc") {
        if is_edge_cuts(arc)
            && let (Some(st), Some(mid), Some(en)) = (
                arc.find_child("start"),
                arc.find_child("mid"),
                arc.find_child("end"),
            )
            && let (Some(x1), Some(y1), Some(xm), Some(ym), Some(x2), Some(y2)) = (
                st.f32_arg(1),
                st.f32_arg(2),
                mid.f32_arg(1),
                mid.f32_arg(2),
                en.f32_arg(1),
                en.f32_arg(2),
            )
        {
            tessellate_arc(
                Vec2Mm::new(x1, y1),
                Vec2Mm::new(xm, ym),
                Vec2Mm::new(x2, y2),
                8,
                &mut raw_segments,
            );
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
        layer: PcbLayer,
        drill_mm: Option<f32>,
    }
    let mut raw_fps: Vec<RawFootprint> = Vec::new();
    for fp in root.find_children("footprint") {
        let fp_lib = fp.str_arg(1).unwrap_or("").to_owned();
        let layer = if fp
            .find_child("layer")
            .and_then(|l| l.str_arg(1))
            .is_some_and(|l| l.eq_ignore_ascii_case("B.Cu"))
        {
            PcbLayer::Back
        } else {
            PcbLayer::Front
        };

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
            .filter(|s| !s.is_empty() && s != "/");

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
            layer,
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
        layer,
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
        let fp_lib_lc = fp_lib.to_ascii_lowercase();
        if reference.is_empty()
            || (kicad_path.is_none()
                && (reference == "REF**"
                    || reference == "G***"
                    || fp_lib_lc.contains("fiducial")
                    || fp_lib_lc.contains("symbol:")
                    || fp_lib_lc.contains("logo")))
        {
            continue;
        }
        footprints.push(PcbFootprintPlacement {
            reference,
            kicad_path,
            local_pos_mm: local_pos,
            local_rot_deg: rot,
            layer,
        });
    }

    let slug: String = template_name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();

    Ok(PcbBoardTemplate {
        id: AssemblyId::new(format!("pcb_{slug}")),
        name: template_name.to_owned(),
        source_path: source_path.to_owned(),
        local_offset_mm,
        local_rotation_deg: 0.0,
        board_size_mm: board_size,
        outline_segments_mm: normalized_segments,
        mounting_holes,
        footprints,
    })
}

fn is_edge_cuts(node: &crate::sexpr::SExpr) -> bool {
    node.find_child("layer")
        .and_then(|l| l.str_arg(1))
        .is_some_and(|l| l.eq_ignore_ascii_case("Edge.Cuts"))
}

/// Tessellate a KiCad 3-point circular arc `(start, mid, end)` into `steps` line segments.
fn tessellate_arc(p1: Vec2Mm, pm: Vec2Mm, p2: Vec2Mm, steps: usize, out: &mut Vec<LineSegmentMm>) {
    let ax = p1.x as f64;
    let ay = p1.y as f64;
    let bx = pm.x as f64;
    let by = pm.y as f64;
    let cx = p2.x as f64;
    let cy = p2.y as f64;

    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1e-6 {
        // Collinear fallback
        out.push(LineSegmentMm { start: p1, end: pm });
        out.push(LineSegmentMm { start: pm, end: p2 });
        return;
    }

    let a2 = ax * ax + ay * ay;
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d;
    let uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d;
    let r = ((ax - ux).hypot(ay - uy)) as f32;

    let a_start = (ay - uy).atan2(ax - ux);
    let a_mid = (by - uy).atan2(bx - ux);
    let a_end = (cy - uy).atan2(cx - ux);

    let norm_pos = |ang: f64| -> f64 {
        let mut x = ang % std::f64::consts::TAU;
        if x < 0.0 {
            x += std::f64::consts::TAU;
        }
        x
    };

    let ccw_end = norm_pos(a_end - a_start);
    let ccw_mid = norm_pos(a_mid - a_start);
    let sweep = if ccw_mid <= ccw_end {
        ccw_end
    } else {
        ccw_end - std::f64::consts::TAU
    };

    let mut prev = p1;
    for i in 1..=steps {
        let frac = i as f64 / steps as f64;
        let ang = a_start + sweep * frac;
        let pt = if i == steps {
            p2
        } else {
            Vec2Mm::new(
                ux as f32 + r * ang.cos() as f32,
                uy as f32 + r * ang.sin() as f32,
            )
        };
        out.push(LineSegmentMm {
            start: prev,
            end: pt,
        });
        prev = pt;
    }
}
