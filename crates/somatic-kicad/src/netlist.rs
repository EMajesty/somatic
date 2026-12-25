use crate::sexpr::{SExpr, parse_sexpr};
use chrono::Utc;
use somatic_core::{
    ComponentId, ComponentRegistry, ImportedComponent, ImportedHardware, ImportedNet, ImportedPin,
    NetNode, SchematicSource, kicad_props,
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

/// Parse a KiCad S-expression netlist (`.net`, format `kicadsexpr` produced by `kicad-cli sch export netlist`).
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

    let title = root
        .find_child("design")
        .and_then(|d| d.find_child("sheet"))
        .and_then(|s| s.find_child("title_block"))
        .and_then(|tb| tb.find_child("title"))
        .and_then(|t| t.str_arg(1))
        .map(str::to_owned);

    let mut components = Vec::new();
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

            let mut properties = BTreeMap::new();
            if let Some(fields) = comp.find_child("fields") {
                for field in fields.find_children("field") {
                    if let Some(name) = field.find_child("name").and_then(|n| n.str_arg(1)) {
                        // KiCad field format: (field (name "Foo") "Bar")
                        let val = field
                            .as_list()
                            .and_then(|items| items.last())
                            .and_then(SExpr::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        properties.insert(name.to_owned(), val);
                    }
                }
            }
            for prop in comp.find_children("property") {
                if let (Some(k), Some(v)) = (
                    prop.find_child("name").and_then(|n| n.str_arg(1)),
                    prop.find_child("value").and_then(|n| n.str_arg(1)),
                ) {
                    properties.insert(k.to_owned(), v.to_owned());
                }
            }

            let kicad_uuid = comp
                .find_child("tstamps")
                .and_then(|n| n.str_arg(1))
                .or_else(|| {
                    comp.find_child("sheetpath")
                        .and_then(|sp| sp.find_child("tstamps"))
                        .and_then(|t| t.str_arg(1))
                })
                .map(|s| s.trim_start_matches('/').to_owned())
                .filter(|s| !s.is_empty());

            let stable_id = resolve_stable_id(&reference, kicad_uuid.as_deref(), &properties);
            let cls = registry.classify_kicad_symbol(
                &lib_id,
                &value,
                &footprint,
                &reference,
                &properties,
            );
            let display_name = properties
                .get(kicad_props::LABEL)
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| reference.clone());

            ref_to_id.insert(reference.clone(), stable_id.clone());

            components.push(ImportedComponent {
                id: stable_id,
                kicad_uuid,
                reference,
                value,
                lib_id,
                footprint,
                properties,
                pins: Vec::new(),
                definition_id: cls.definition_id,
                definition_override: None,
                display_name,
            });
        }
    }

    let mut nets = Vec::new();
    let mut comp_pins: BTreeMap<ComponentId, Vec<ImportedPin>> = BTreeMap::new();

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
            let (is_power, is_ground) = classify_power_net(&name);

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
                let pin_name = node
                    .find_child("pinfunction")
                    .and_then(|n| n.str_arg(1))
                    .unwrap_or("")
                    .to_owned();
                let pin_type = node
                    .find_child("pintype")
                    .and_then(|n| n.str_arg(1))
                    .unwrap_or("")
                    .to_owned();

                let Some(component_id) = ref_to_id.get(&reference).cloned() else {
                    continue;
                };

                let pin_list = comp_pins.entry(component_id.clone()).or_default();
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
                nodes,
            });
        }
    }

    for comp in &mut components {
        if let Some(pins) = comp_pins.remove(&comp.id) {
            comp.pins = pins;
        }
    }

    Ok(ImportedHardware {
        sources: vec![SchematicSource {
            path: source_path.to_owned(),
            importer: importer_name.to_owned(),
            imported_at: Utc::now(),
            title,
            sheet_count: 1,
        }],
        components,
        nets,
        erc_report: None,
    })
}

pub(crate) fn resolve_stable_id(
    reference: &str,
    kicad_uuid: Option<&str>,
    properties: &BTreeMap<String, String>,
) -> ComponentId {
    if let Some(explicit) = properties
        .get(kicad_props::ID)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return ComponentId::new(explicit);
    }
    if let Some(uuid) = kicad_uuid.filter(|u| !u.is_empty()) {
        return ComponentId::new(format!("kicad:{uuid}"));
    }
    ComponentId::new(format!("ref:{reference}"))
}

pub(crate) fn classify_power_net(name: &str) -> (bool, bool) {
    let norm = name.trim().trim_start_matches('/').to_ascii_uppercase();
    let is_gnd = matches!(
        norm.as_str(),
        "GND" | "AGND" | "DGND" | "VSS" | "GNDA" | "PGND"
    );
    let is_pwr = matches!(
        norm.as_str(),
        "+3V3"
            | "3V3"
            | "+3.3V"
            | "3.3V"
            | "+5V"
            | "5V"
            | "VCC"
            | "VDD"
            | "VBUS"
            | "VSYS"
            | "AVCC"
            | "DVCC"
    );
    (is_pwr, is_gnd)
}
