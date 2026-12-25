use crate::behaviour::MidiAction;
use crate::derivation::derive_topology;
use crate::hardware::{CircuitIssueSeverity, DerivedTopology, ErcSeverity};
use crate::ids::{ComponentId, CompositeId, EffectId};
use crate::library::{ComponentRegistry, MountingPlane};
use crate::project::SomaticProject;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticDomain {
    KicadErc,
    HardwareCircuit,
    PhysicalLayout,
    Behaviour,
    Runtime,
}

impl DiagnosticDomain {
    pub fn label(self) -> &'static str {
        match self {
            Self::KicadErc => "KiCad ERC",
            Self::HardwareCircuit => "Hardware",
            Self::PhysicalLayout => "Layout",
            Self::Behaviour => "Behaviour",
            Self::Runtime => "Runtime",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum DiagnosticTarget {
    Project,
    Component(ComponentId),
    Composite(CompositeId),
    HardwarePanel,
    Effect(EffectId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub domain: DiagnosticDomain,
    pub message: String,
    pub hint: Option<String>,
    pub target: DiagnosticTarget,
}

#[derive(Clone, Debug, Default)]
pub struct ValidationReport {
    pub diagnostics: Vec<Diagnostic>,
}

impl ValidationReport {
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }

    pub fn erc_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.domain == DiagnosticDomain::KicadErc)
            .count()
    }

    pub fn is_valid(&self) -> bool {
        self.error_count() == 0
    }
}

pub fn validate_project(
    project: &SomaticProject,
    registry: &ComponentRegistry,
) -> (DerivedTopology, ValidationReport) {
    let derived = derive_topology(&project.hardware, registry);
    let report = validate_project_with_derived(project, &derived, registry);
    (derived, report)
}

pub fn validate_project_with_derived(
    project: &SomaticProject,
    derived: &DerivedTopology,
    registry: &ComponentRegistry,
) -> ValidationReport {
    let mut diagnostics = Vec::new();

    validate_kicad_erc(project, &mut diagnostics);
    validate_derived_hardware(derived, &mut diagnostics);
    validate_layout(project, registry, &mut diagnostics);
    validate_behaviour(project, &mut diagnostics);
    validate_runtime(project, &mut diagnostics);

    diagnostics.sort_by_key(|d| d.severity);
    ValidationReport { diagnostics }
}

fn validate_kicad_erc(project: &SomaticProject, out: &mut Vec<Diagnostic>) {
    let Some(ref erc) = project.hardware.erc_report else {
        return;
    };
    for v in &erc.violations {
        let severity = match v.severity {
            ErcSeverity::Error => Severity::Error,
            ErcSeverity::Warning => Severity::Warning,
            ErcSeverity::Exclusion => Severity::Info,
        };
        let items_hint = if v.items.is_empty() {
            None
        } else {
            Some(v.items.join(" | "))
        };
        out.push(Diagnostic {
            code: format!("ERC:{}", v.violation_type),
            severity,
            domain: DiagnosticDomain::KicadErc,
            message: format!("[{}] {}", v.sheet, v.description),
            hint: items_hint,
            target: DiagnosticTarget::HardwarePanel,
        });
    }
}

fn validate_derived_hardware(derived: &DerivedTopology, out: &mut Vec<Diagnostic>) {
    for issue in &derived.issues {
        let (severity, prefix) = match issue.severity {
            CircuitIssueSeverity::Error => (Severity::Error, ""),
            CircuitIssueSeverity::Unsupported => (Severity::Error, "[Unsupported] "),
            CircuitIssueSeverity::Ambiguous => (Severity::Warning, "[Ambiguous] "),
            CircuitIssueSeverity::Warning => (Severity::Warning, ""),
        };
        let target = issue
            .component_ids
            .first()
            .cloned()
            .map(DiagnosticTarget::Component)
            .unwrap_or(DiagnosticTarget::HardwarePanel);

        out.push(Diagnostic {
            code: issue.code.clone(),
            severity,
            domain: DiagnosticDomain::HardwareCircuit,
            message: format!("{prefix}{}", issue.message),
            hint: issue.hint.clone(),
            target,
        });
    }
}

fn validate_layout(
    project: &SomaticProject,
    registry: &ComponentRegistry,
    out: &mut Vec<Diagnostic>,
) {
    let enc_bounds = project.layout.enclosure.bounds();
    let mut panel_rects = Vec::new();

    for pl in &project.layout.placements {
        let Some(def) =
            project
                .layout
                .resolve_definition(&pl.component_id, &project.hardware, registry)
        else {
            out.push(Diagnostic {
                code: "LAY001".to_owned(),
                severity: Severity::Error,
                domain: DiagnosticDomain::PhysicalLayout,
                message: format!(
                    "Surface placement '{}' references missing component",
                    pl.component_id
                ),
                hint: Some("Reimport KiCad schematic or remove orphaned placement.".to_owned()),
                target: DiagnosticTarget::Component(pl.component_id.clone()),
            });
            continue;
        };

        let label = project
            .layout
            .resolve_label(&pl.component_id, &project.hardware);
        if let Some(bounds) =
            project
                .layout
                .component_bounds_mm(&pl.component_id, &project.hardware, registry)
        {
            if !enc_bounds.contains_rect(&bounds) {
                out.push(Diagnostic {
                    code: "LAY002".to_owned(),
                    severity: Severity::Warning,
                    domain: DiagnosticDomain::PhysicalLayout,
                    message: format!(
                        "Placed control '{}' extends outside enclosure ({:.0}x{:.0} mm)",
                        label,
                        project.layout.enclosure.width_mm,
                        project.layout.enclosure.height_mm
                    ),
                    hint: Some("Move component inward or enlarge enclosure dimensions.".to_owned()),
                    target: DiagnosticTarget::Component(pl.component_id.clone()),
                });
            }

            if def.mounting == MountingPlane::FrontPanel {
                panel_rects.push((pl.component_id.clone(), label, bounds.shrink(0.5)));
            }
        }
    }

    // Warn on overlapping front-panel placements (skipping members of the same composite, e.g. LED under pad!)
    for i in 0..panel_rects.len() {
        for j in (i + 1)..panel_rects.len() {
            let (ref ida, ref la, ra) = panel_rects[i];
            let (ref idb, ref lb, rb) = panel_rects[j];
            let same_composite =
                project.layout.composites.iter().any(|c| {
                    c.member_components.contains(ida) && c.member_components.contains(idb)
                });
            if !same_composite && ra.intersects(&rb) {
                out.push(Diagnostic {
                    code: "LAY003".to_owned(),
                    severity: Severity::Warning,
                    domain: DiagnosticDomain::PhysicalLayout,
                    message: format!("Front-panel controls '{}' and '{}' overlap physically", la, lb),
                    hint: Some(
                        "Adjust positions or group them into a Composite Control if intentionally co-located (e.g., LED under pad)."
                            .to_owned(),
                    ),
                    target: DiagnosticTarget::Component(ida.clone()),
                });
            }
        }
    }

    // Validate composite references
    for comp in &project.layout.composites {
        for member in &comp.member_components {
            if project.hardware.component(member).is_none() {
                out.push(Diagnostic {
                    code: "LAY004".to_owned(),
                    severity: Severity::Error,
                    domain: DiagnosticDomain::PhysicalLayout,
                    message: format!(
                        "Composite '{}' references missing electrical component '{}'",
                        comp.name, member
                    ),
                    hint: Some("Reimport KiCad schematic or remove stale composite.".to_owned()),
                    target: DiagnosticTarget::Composite(comp.id.clone()),
                });
            }
        }
    }

    // Inform about unplaced interactive KiCad controls
    let unplaced = project
        .layout
        .unplaced_components(&project.hardware, registry, false);
    if !unplaced.is_empty() {
        out.push(Diagnostic {
            code: "LAY005".to_owned(),
            severity: Severity::Info,
            domain: DiagnosticDomain::PhysicalLayout,
            message: format!(
                "{} imported KiCad control(s) are not yet placed on the surface ({})",
                unplaced.len(),
                unplaced
                    .iter()
                    .take(5)
                    .map(|c| c.reference.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            hint: Some(
                "Drag unplaced components from the Imported Components browser or import a .kicad_pcb."
                    .to_owned(),
            ),
            target: DiagnosticTarget::Project,
        });
    }
}

fn validate_behaviour(project: &SomaticProject, out: &mut Vec<Diagnostic>) {
    let valid_layers: BTreeSet<_> = project.behaviour.layers.iter().map(|l| &l.id).collect();
    let mut seen_midi: BTreeMap<(String, String, String), ComponentId> = BTreeMap::new();

    for b in &project.behaviour.bindings {
        if !valid_layers.contains(&b.layer_id) {
            out.push(Diagnostic {
                code: "BEH001".to_owned(),
                severity: Severity::Error,
                domain: DiagnosticDomain::Behaviour,
                message: format!("Binding references unknown layer '{}'", b.layer_id),
                hint: None,
                target: DiagnosticTarget::Component(b.component_id.clone()),
            });
        }

        match &b.action {
            MidiAction::Note {
                channel,
                note,
                velocity,
                ..
            } => {
                if !(1..=16).contains(channel) || *note > 127 || *velocity > 127 {
                    out.push(Diagnostic {
                        code: "BEH002".to_owned(),
                        severity: Severity::Error,
                        domain: DiagnosticDomain::Behaviour,
                        message: format!(
                            "Invalid MIDI Note range (Ch {}, Note {}, Vel {})",
                            channel, note, velocity
                        ),
                        hint: Some(
                            "MIDI channels are 1–16; notes and velocity are 0–127.".to_owned(),
                        ),
                        target: DiagnosticTarget::Component(b.component_id.clone()),
                    });
                }
                let key = (
                    b.layer_id.0.clone(),
                    b.modifier_id
                        .as_ref()
                        .map(|m| m.0.clone())
                        .unwrap_or_default(),
                    format!("NOTE:{channel}:{note}"),
                );
                if let Some(prev) = seen_midi.insert(key, b.component_id.clone())
                    && prev != b.component_id
                {
                    out.push(Diagnostic {
                        code: "BEH005".to_owned(),
                        severity: Severity::Info,
                        domain: DiagnosticDomain::Behaviour,
                        message: format!(
                            "Ch{} Note {} is mapped on multiple controls in layer '{}'",
                            channel, note, b.layer_id
                        ),
                        hint: None,
                        target: DiagnosticTarget::Component(b.component_id.clone()),
                    });
                }
            }
            MidiAction::ControlChange {
                channel,
                cc,
                min,
                max,
                ..
            } => {
                if !(1..=16).contains(channel) || *cc > 127 || *min > 127 || *max > 127 {
                    out.push(Diagnostic {
                        code: "BEH003".to_owned(),
                        severity: Severity::Error,
                        domain: DiagnosticDomain::Behaviour,
                        message: format!("Invalid MIDI CC range (Ch {}, CC {})", channel, cc),
                        hint: Some("MIDI channels are 1–16; CC and values are 0–127.".to_owned()),
                        target: DiagnosticTarget::Component(b.component_id.clone()),
                    });
                }
                let key = (
                    b.layer_id.0.clone(),
                    b.modifier_id
                        .as_ref()
                        .map(|m| m.0.clone())
                        .unwrap_or_default(),
                    format!("CC:{channel}:{cc}"),
                );
                if let Some(prev) = seen_midi.insert(key, b.component_id.clone())
                    && prev != b.component_id
                {
                    out.push(Diagnostic {
                        code: "BEH006".to_owned(),
                        severity: Severity::Info,
                        domain: DiagnosticDomain::Behaviour,
                        message: format!(
                            "Ch{} CC {} is mapped on multiple controls in layer '{}'",
                            channel, cc, b.layer_id
                        ),
                        hint: None,
                        target: DiagnosticTarget::Component(b.component_id.clone()),
                    });
                }
            }
            MidiAction::LayerSwitch { target_layer, .. }
                if !valid_layers.contains(target_layer) =>
            {
                out.push(Diagnostic {
                    code: "BEH004".to_owned(),
                    severity: Severity::Error,
                    domain: DiagnosticDomain::Behaviour,
                    message: format!("Layer switch targets missing layer '{}'", target_layer),
                    hint: None,
                    target: DiagnosticTarget::Component(b.component_id.clone()),
                });
            }
            _ => {}
        }
    }
}

fn validate_runtime(project: &SomaticProject, out: &mut Vec<Diagnostic>) {
    for fx in &project.runtime.effects {
        if fx.palette.is_empty() {
            out.push(Diagnostic {
                code: "RUN001".to_owned(),
                severity: Severity::Warning,
                domain: DiagnosticDomain::Runtime,
                message: format!(
                    "Spatial LED effect '{}' has an empty color palette",
                    fx.name
                ),
                hint: Some("Add at least one color stop.".to_owned()),
                target: DiagnosticTarget::Effect(fx.id.clone()),
            });
        }
    }
}
