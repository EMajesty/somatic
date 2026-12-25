use crate::sexpr::{SExpr, parse_sexpr};
use chrono::Utc;
use somatic_core::{
    ComponentId, ComponentRegistry, ImportedComponent, ImportedHardware, ImportedNet, ImportedPin,
    NetNode, NetProvenance, SchematicSource, kicad_props, normalize_kicad_path,
};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum NetlistError {
    #[error("S-expression parse error: {0}")]
    SExpr(#[from] crate::sexpr::SExprError),
    #[error("Invalid KiCad netlist: expected root `(export ...)`")]
    InvalidRoot,
}

/// Parse an authoritative KiCad S-expression netlist (`.net`, format `kicadsexpr` produced by
/// `kicad-cli sch export netlist --format kicadsexpr`).
///
/// Correctly handles:
/// - Hierarchical sheets & repeated sheet instances via `(sheetpath (names ...) (tstamps ...))`
/// - Multi-unit symbols (space-separated UUIDs in `(tstamps "uuid1 uuid2 ...")`)
/// - Complete symbol pin lists from `(libparts ...)` so floating required pins are detected
/// - Schematic metadata: title, revision (`rev`), tool version, and sheet list
/// - Custom properties in both KiCad 7 `(fields ...)` and KiCad 8/9/10 `(property ...)` syntax
/// - Power/ground net classification and nominal rail voltage detection
pub fn parse_kicad_netlist(
    source_path: &str,
    importer_name: &str,
    content: &str,
    registry: &ComponentRegistry,
) -> Result<ImportedHardware, NetlistError> {
    let root = parse_sexpr(content)?;
    if root.tag() != Some("export") {
        return Err(NetlistError::InvalidRoot);
    }

    // 1. Parse design metadata (title, revision, tool version, hierarchical sheet paths)
    let mut title: Option<String> = None;
    let mut revision: Option<String> = None;
    let mut tool_version: Option<String> = None;
    let mut sheet_paths: Vec<String> = Vec::new();

    if let Some(design) = root.find_child("design") {
        tool_version = design
            .find_child("tool")
            .and_then(|t| t.str_arg(1))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        for sheet in design.find_children("sheet") {
            if let Some(sname) = sheet.find_child("name").and_then(|n| n.str_arg(1))
                && !sname.is_empty()
            {
                sheet_paths.push(sname.to_owned());
            }
            if let Some(tb) = sheet.find_child("title_block") {
                if title.is_none() {
                    title = tb
                        .find_child("title")
                        .and_then(|t| t.str_arg(1))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                }
                if revision.is_none() {
                    revision = tb
                        .find_child("rev")
                        .and_then(|r| r.str_arg(1))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                }
            }
        }
    }
    if sheet_paths.is_empty() {
        sheet_paths.push("/".to_owned());
    }

    // 2. Parse `(libparts ...)` pin definitions AND default symbol fields/properties
    //    (In KiCad 8/9/10 netlists, library-level custom properties like `Somatic_Definition`
    //    live in `(libpart (fields ...))` unless overridden on the component instance.)
    let mut libpart_pins: BTreeMap<String, Vec<ImportedPin>> = BTreeMap::new();
    let mut libpart_fields: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    if let Some(libparts) = root.find_child("libparts") {
        for lp in libparts.find_children("libpart") {
            let lib = lp
                .find_child("lib")
                .and_then(|n| n.str_arg(1))
                .unwrap_or("");
            let part = lp
                .find_child("part")
                .and_then(|n| n.str_arg(1))
                .unwrap_or("");
            let key = if lib.is_empty() {
                part.to_owned()
            } else {
                format!("{lib}:{part}")
            };
            let mut default_props = BTreeMap::new();
            if let Some(fields) = lp.find_child("fields") {
                for field in fields.find_children("field") {
                    if let Some(name) = field.find_child("name").and_then(|n| n.str_arg(1)) {
                        let val = field
                            .as_list()
                            .and_then(|items| items.last())
                            .and_then(SExpr::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        if !val.is_empty() {
                            default_props.insert(name.to_owned(), val);
                        }
                    }
                }
            }
            let mut pins = Vec::new();
            if let Some(pins_node) = lp.find_child("pins") {
                for pin in pins_node.find_children("pin") {
                    let num = pin
                        .find_child("num")
                        .and_then(|n| n.str_arg(1))
                        .unwrap_or("")
                        .to_owned();
                    let name = pin
                        .find_child("name")
                        .and_then(|n| n.str_arg(1))
                        .unwrap_or("")
                        .to_owned();
                    let pin_type = pin
                        .find_child("type")
                        .and_then(|n| n.str_arg(1))
                        .unwrap_or("")
                        .to_owned();
                    if !num.is_empty() && !pins.iter().any(|p: &ImportedPin| p.number == num) {
                        pins.push(ImportedPin {
                            number: num,
                            name,
                            pin_type,
                        });
                    }
                }
            }
            if !key.is_empty() {
                libpart_pins.insert(key.clone(), pins);
                libpart_fields.insert(key, default_props);
            }
        }
    }

    // 3. Parse `(components ...)`
    let mut components = Vec::new();
    // Map reference -> index into `components` (for net attachment).
    // Note: if a KiCad schematic wasn't properly annotated and has duplicate references,
    // `plan_schematic_reimport` will flag a blocking `duplicate_reference` conflict.
    let mut ref_to_id: BTreeMap<String, ComponentId> = BTreeMap::new();

    if let Some(comps_node) = root.find_child("components") {
        for comp in comps_node.find_children("comp") {
            let reference = comp
                .find_child("ref")
                .and_then(|n| n.str_arg(1))
                .unwrap_or("?")
                .to_owned();
            let value = comp
                .find_child("value")
                .and_then(|n| n.str_arg(1))
                .unwrap_or_default()
                .to_owned();
            let footprint = comp
                .find_child("footprint")
                .and_then(|n| n.str_arg(1))
                .unwrap_or_default()
                .to_owned();

            let lib_id = comp
                .find_child("libsource")
                .map(|ls| {
                    let lib = ls
                        .find_child("lib")
                        .and_then(|n| n.str_arg(1))
                        .unwrap_or("");
                    let part = ls
                        .find_child("part")
                        .and_then(|n| n.str_arg(1))
                        .unwrap_or("");
                    if lib.is_empty() {
                        part.to_owned()
                    } else {
                        format!("{lib}:{part}")
                    }
                })
                .unwrap_or_default();

            let mut properties = libpart_fields.get(&lib_id).cloned().unwrap_or_default();
            if let Some(fields) = comp.find_child("fields") {
                for field in fields.find_children("field") {
                    if let Some(name) = field.find_child("name").and_then(|n| n.str_arg(1)) {
                        let val = field
                            .as_list()
                            .and_then(|items| items.last())
                            .and_then(SExpr::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        if !val.is_empty() || !properties.contains_key(name) {
                            properties.insert(name.to_owned(), val);
                        }
                    }
                }
            }
            for prop in comp.find_children("property") {
                if let (Some(k), Some(v)) = (
                    prop.find_child("name").and_then(|n| n.str_arg(1)),
                    prop.find_child("value").and_then(|n| n.str_arg(1)),
                ) && (!v.is_empty() || !properties.contains_key(k))
                {
                    properties.insert(k.to_owned(), v.to_owned());
                }
            }

            // Hierarchical sheetpath & multi-unit UUID extraction
            let sheet_path = comp
                .find_child("sheetpath")
                .and_then(|sp| sp.find_child("names"))
                .and_then(|n| n.str_arg(1))
                .filter(|s| !s.is_empty())
                .unwrap_or("/")
                .to_owned();
            let sheet_tstamps = comp
                .find_child("sheetpath")
                .and_then(|sp| sp.find_child("tstamps"))
                .and_then(|t| t.str_arg(1))
                .unwrap_or("/")
                .trim_matches('/');

            // Multi-unit symbols emit space-separated UUIDs in `(tstamps "u1 u2 ...")`
            let raw_tstamps = comp
                .find_child("tstamps")
                .and_then(|n| n.str_arg(1))
                .unwrap_or("");
            let unit_uuids: Vec<String> = raw_tstamps
                .split_whitespace()
                .map(|tok| tok.trim_matches('/').to_owned())
                .filter(|tok| !tok.is_empty())
                .collect();

            let leaf_uuid = unit_uuids.first().cloned().or_else(|| {
                if sheet_tstamps.is_empty() {
                    None
                } else {
                    Some(sheet_tstamps.to_owned())
                }
            });

            let kicad_path = leaf_uuid.as_ref().map(|leaf| {
                if sheet_tstamps.is_empty() || leaf.starts_with(sheet_tstamps) {
                    normalize_kicad_path(leaf)
                } else {
                    normalize_kicad_path(&format!("/{sheet_tstamps}/{leaf}"))
                }
            });

            let stable_id = resolve_stable_id(&reference, kicad_path.as_deref(), &properties);
            let cls = registry.classify_kicad_symbol(
                &lib_id,
                &value,
                &footprint,
                &reference,
                &properties,
            );
            let display_name = resolve_display_name(&reference, &sheet_path, &properties);

            ref_to_id.insert(reference.clone(), stable_id.clone());

            let initial_pins = libpart_pins.get(&lib_id).cloned().unwrap_or_default();

            components.push(ImportedComponent {
                id: stable_id,
                board_instance_id: None,
                local_reference: reference.clone(),
                kicad_uuid: leaf_uuid,
                kicad_path,
                unit_uuids,
                sheet_path,
                reference,
                value,
                lib_id,
                footprint,
                properties,
                pins: initial_pins,
                definition_id: cls.definition_id,
                definition_override: None,
                display_name,
            });
        }
    }

    // 4. Parse `(nets ...)` and enrich component pin metadata
    // Index known clean pin names from `(libparts ...)` because KiCad 10 appends `_{pin_num}`
    // to `pinfunction` inside `(nets ...)` (e.g. `GP0_1`, `VDD_1`).
    let mut clean_pin_names: BTreeMap<(ComponentId, String), String> = BTreeMap::new();
    for comp in &components {
        for p in &comp.pins {
            if !p.name.is_empty() && p.name != "~" {
                clean_pin_names.insert((comp.id.clone(), p.number.clone()), p.name.clone());
            }
        }
    }

    let mut nets = Vec::new();
    let mut comp_pins_extra: BTreeMap<ComponentId, Vec<ImportedPin>> = BTreeMap::new();

    if let Some(nets_node) = root.find_child("nets") {
        for net in nets_node.find_children("net") {
            let code = net
                .find_child("code")
                .and_then(|n| n.arg(1))
                .and_then(SExpr::as_i32)
                .unwrap_or(0);
            let name = net
                .find_child("name")
                .and_then(|n| n.str_arg(1))
                .unwrap_or("")
                .to_owned();
            let (is_power, is_ground, voltage_v) = classify_power_net(&name);

            let mut nodes = Vec::new();
            for node in net.find_children("node") {
                let reference = node
                    .find_child("ref")
                    .and_then(|n| n.str_arg(1))
                    .unwrap_or("")
                    .to_owned();
                let pin_number = node
                    .find_child("pin")
                    .and_then(|n| n.str_arg(1))
                    .unwrap_or("")
                    .to_owned();
                let raw_pin_name = node
                    .find_child("pinfunction")
                    .and_then(|n| n.str_arg(1))
                    .unwrap_or("");
                let pin_type = node
                    .find_child("pintype")
                    .and_then(|n| n.str_arg(1))
                    .unwrap_or("")
                    .to_owned();

                let Some(component_id) = ref_to_id.get(&reference).cloned() else {
                    continue;
                };

                let pin_name = clean_pin_names
                    .get(&(component_id.clone(), pin_number.clone()))
                    .cloned()
                    .unwrap_or_else(|| normalize_pin_function(raw_pin_name, &pin_number));

                let pin_list = comp_pins_extra.entry(component_id.clone()).or_default();
                if !pin_list.iter().any(|p| p.number == pin_number) {
                    pin_list.push(ImportedPin {
                        number: pin_number.clone(),
                        name: pin_name.clone(),
                        pin_type,
                    });
                }

                nodes.push(NetNode {
                    component_id,
                    reference,
                    pin_number,
                    pin_name,
                });
            }

            nets.push(ImportedNet {
                code,
                name,
                is_power,
                is_ground,
                voltage_v,
                provenance: NetProvenance::SchematicAuthoritative,
                nodes,
            });
        }
    }

    for comp in &mut components {
        if let Some(extra_pins) = comp_pins_extra.remove(&comp.id) {
            for ep in extra_pins {
                if let Some(existing) = comp.pins.iter_mut().find(|p| p.number == ep.number) {
                    if existing.name.is_empty() && !ep.name.is_empty() {
                        existing.name = ep.name;
                    }
                    if existing.pin_type.is_empty() && !ep.pin_type.is_empty() {
                        existing.pin_type = ep.pin_type;
                    }
                } else {
                    comp.pins.push(ep);
                }
            }
        }
    }

    let sheet_count = sheet_paths.len().max(1);

    Ok(ImportedHardware {
        sources: vec![SchematicSource {
            path: source_path.to_owned(),
            importer: importer_name.to_owned(),
            imported_at: Utc::now(),
            title,
            revision,
            tool_version,
            sheet_count,
            sheet_paths,
        }],
        components,
        nets,
        erc_report: None,
    })
}

pub(crate) fn resolve_stable_id(
    reference: &str,
    kicad_path: Option<&str>,
    properties: &BTreeMap<String, String>,
) -> ComponentId {
    if let Some(explicit) = properties
        .get(kicad_props::ID)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return ComponentId::new(explicit);
    }
    if let Some(path) = kicad_path.filter(|u| !u.is_empty()) {
        let trimmed = path.trim_start_matches('/');
        if !trimmed.is_empty() {
            return ComponentId::new(format!("kicad:{trimmed}"));
        }
    }
    ComponentId::new(format!("ref:{reference}"))
}

fn resolve_display_name(
    reference: &str,
    sheet_path: &str,
    properties: &BTreeMap<String, String>,
) -> String {
    let Some(label) = properties
        .get(kicad_props::LABEL)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    else {
        return reference.to_owned();
    };
    let sheet_trim = sheet_path.trim_matches('/');
    if sheet_trim.is_empty() {
        label.to_owned()
    } else {
        let leaf_sheet = sheet_trim.rsplit('/').next().unwrap_or(sheet_trim);
        if label
            .to_ascii_lowercase()
            .contains(&leaf_sheet.to_ascii_lowercase())
        {
            label.to_owned()
        } else {
            format!("{leaf_sheet} {label}")
        }
    }
}

fn normalize_pin_function(raw: &str, pin_number: &str) -> String {
    if !pin_number.is_empty()
        && let Some(stripped) = raw.strip_suffix(&format!("_{pin_number}"))
        && !stripped.is_empty()
    {
        return stripped.to_owned();
    }
    raw.to_owned()
}

/// Classify a KiCad net as power/ground and extract its nominal DC rail voltage when unambiguous.
pub(crate) fn classify_power_net(name: &str) -> (bool, bool, Option<f32>) {
    let raw = name.trim().trim_start_matches('/');
    let norm = raw.to_ascii_uppercase();
    let leaf = norm.rsplit('/').next().unwrap_or(&norm);

    let is_gnd = matches!(
        leaf,
        "GND" | "AGND" | "DGND" | "VSS" | "GNDA" | "PGND" | "GNDD" | "GNDREF"
    );
    if is_gnd {
        return (false, true, Some(0.0));
    }

    match leaf {
        "+3V3" | "3V3" | "+3.3V" | "3.3V" | "VDD_3V3" | "3V3_OUT" | "ADC_VREF" => {
            (true, false, Some(3.3))
        }
        "+5V" | "5V" | "+5.0V" | "5.0V" | "VBUS" | "VSYS" | "5V_LED" | "+5V_LED" => {
            (true, false, Some(5.0))
        }
        "+1V8" | "1V8" | "+1.8V" | "1.8V" => (true, false, Some(1.8)),
        "+12V" | "12V" => (true, false, Some(12.0)),
        "VCC" | "VDD" | "AVCC" | "DVCC" | "V+" => (true, false, None),
        _ => (false, false, None),
    }
}
