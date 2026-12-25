use serde::Deserialize;
use somatic_core::{ErcReport, ErcSeverity, ErcViolation, Vec2Mm};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ErcError {
    #[error("Failed to parse KiCad ERC JSON: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Deserialize)]
struct RawErcJson {
    #[serde(default)]
    source: String,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    sheets: Vec<RawErcSheet>,
}

#[derive(Deserialize)]
struct RawErcSheet {
    #[serde(default)]
    path: String,
    #[serde(default)]
    violations: Vec<RawErcViolation>,
}

#[derive(Deserialize)]
struct RawErcViolation {
    #[serde(rename = "type", default)]
    violation_type: String,
    #[serde(default)]
    severity: String,
    #[serde(default)]
    excluded: bool,
    #[serde(default)]
    description: String,
    #[serde(default)]
    items: Vec<RawErcItem>,
}

#[derive(Deserialize)]
struct RawErcItem {
    #[serde(default)]
    description: String,
    #[serde(default)]
    pos: Option<RawErcPos>,
}

#[derive(Deserialize)]
struct RawErcPos {
    x: f32,
    y: f32,
}

/// Parse JSON output produced by `kicad-cli sch erc --format json`.
pub fn parse_kicad_erc_json(raw: &str) -> Result<ErcReport, ErcError> {
    let parsed: RawErcJson = serde_json::from_str(raw)?;
    let mut violations = Vec::new();

    for sheet in parsed.sheets {
        let sheet_name = if sheet.path.is_empty() {
            "/".to_owned()
        } else {
            sheet.path
        };
        for v in sheet.violations {
            let severity = if v.excluded {
                ErcSeverity::Exclusion
            } else {
                match v.severity.to_ascii_lowercase().as_str() {
                    "error" => ErcSeverity::Error,
                    "exclusion" | "excluded" => ErcSeverity::Exclusion,
                    _ => ErcSeverity::Warning,
                }
            };
            let pos = v
                .items
                .first()
                .and_then(|i| i.pos.as_ref())
                .map(|p| Vec2Mm::new(p.x, p.y));
            let items = v
                .items
                .into_iter()
                .map(|i| i.description)
                .filter(|s| !s.is_empty())
                .collect();
            violations.push(ErcViolation {
                violation_type: v.violation_type,
                severity,
                description: v.description,
                sheet: sheet_name.clone(),
                position_mm: pos,
                items,
            });
        }
    }

    Ok(ErcReport {
        source: parsed.source,
        generated_at: parsed.date,
        violations,
    })
}
