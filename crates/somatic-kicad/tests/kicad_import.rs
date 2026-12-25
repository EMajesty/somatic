use somatic_core::{
    CircuitIssueSeverity, ComponentRegistry, ControllerEngine, ControllerOutput, EngineMidiEvent,
    HardwareEvent, LayerId, SomaticProject, SpatialLedEngine, SpatialLedRuntimeState, Vec2Mm,
    apply_pcb_import, apply_schematic_reimport, derive_topology, plan_pcb_import,
    plan_schematic_reimport, validate_project,
};
use somatic_kicad::{
    build_kicad_example_project, import_erc_path, import_pcb_path, import_schematic_path,
};
use std::path::Path;

#[test]
fn reference_kicad_example_derives_all_circuits_cleanly() {
    let reg = ComponentRegistry::with_builtins();
    let project = build_kicad_example_project(&reg);
    let (derived, report) = validate_project(&project, &reg);

    assert!(
        report.is_valid(),
        "Expected zero errors on reference KiCad project, got: {:#?}",
        report.diagnostics
    );
    assert_eq!(
        report.warning_count(),
        0,
        "Expected zero warnings on reference KiCad project, got: {:#?}",
        report.diagnostics
    );

    // MCU derived
    assert_eq!(derived.mcus.len(), 1);
    assert_eq!(derived.mcus[0].reference, "U1");

    // 2 direct GPIO buttons (SW1, SW2) + 4 shift-registered buttons (SW3..SW6) = 6 digital inputs
    assert_eq!(derived.direct_inputs.len(), 6);

    // 3 direct ADC inputs (RV1 pot, RV2 fader, FSR1 pad with R1 pull-down)
    assert_eq!(derived.analog_inputs.len(), 3);
    assert!(
        derived
            .analog_inputs
            .iter()
            .any(|a| a.reference == "FSR1" && a.divider_resistor_ref.as_deref() == Some("R1"))
    );

    // 2 quadrature encoders (ENC1 direct on GP12/13/14, ENC2 on 74HC165 U3 bits 8/9/10)
    assert_eq!(derived.encoders.len(), 2);

    // 1 daisy-chained 74HC165 chain with 2 chips (U2 -> U3)
    assert_eq!(derived.shift_chains.len(), 1);
    assert_eq!(derived.shift_chains[0].chip_refs, vec!["U2", "U3"]);

    // 1 WS2812B LED chain with 6 pixels (D1..D6) through series resistor R2
    assert_eq!(derived.led_chains.len(), 1);
    assert_eq!(
        derived.led_chains[0].series_resistor_ref.as_deref(),
        Some("R2")
    );
    assert_eq!(derived.led_chains[0].pixels.len(), 6);
    let refs: Vec<&str> = derived.led_chains[0]
        .pixels
        .iter()
        .map(|p| p.reference.as_str())
        .collect();
    assert_eq!(refs, vec!["D1", "D2", "D3", "D4", "D5", "D6"]);

    // 1 I2C bus with SSD1306 OLED + detected pull-up resistors
    assert_eq!(derived.buses.len(), 1);
    assert_eq!(derived.buses[0].has_pullups, Some(true));
    assert_eq!(derived.buses[0].devices[0].reference, "DISP1");

    // Multiple PCB assemblies imported (Main Board + Analog Fader Wing)
    assert_eq!(project.layout.assemblies.len(), 2);

    // Metadata composites automatically reference existing electrical components
    assert!(project.layout.composites.len() >= 4);

    // Real-time spatial LED evaluation covers all 6 physical WS2812B pixels
    let engine = ControllerEngine::new(LayerId::new("layer_main"));
    let led_state = SpatialLedRuntimeState::default();
    let leds = SpatialLedEngine::evaluate(&project, &reg, &led_state, &engine);
    assert_eq!(leds.len(), 6);
}

#[test]
fn ambiguous_and_invalid_kicad_circuits_are_reported_explicitly() {
    let reg = ComponentRegistry::with_builtins();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ambiguous_and_errors.kicad_sch");
    let hw = import_schematic_path(&fixture, &reg, false).expect("import fixture schematic");
    let derived = derive_topology(&hw, &reg);

    let codes: Vec<&str> = derived.issues.iter().map(|i| i.code.as_str()).collect();
    // Unclassified IC U99
    assert!(codes.contains(&"HW001"), "missing HW001 in {codes:?}");
    // Analog pot RV1 wired to non-ADC GP2
    assert!(codes.contains(&"HW061"), "missing HW061 in {codes:?}");
    // WS2812B DOUT branching fan-out to D2 & D3
    assert!(codes.contains(&"HW020"), "missing HW020 in {codes:?}");
    // Incomplete encoder missing B channel
    assert!(codes.contains(&"HW050"), "missing HW050 in {codes:?}");
    // Direct LED missing series resistor
    assert!(codes.contains(&"HW071"), "missing HW071 in {codes:?}");
    assert!(
        derived
            .issues
            .iter()
            .any(|i| i.severity == CircuitIssueSeverity::Ambiguous)
    );
    assert!(
        derived
            .issues
            .iter()
            .any(|i| i.severity == CircuitIssueSeverity::Unsupported)
    );
}

#[test]
fn kicad_netlist_and_erc_json_fixtures_import_cleanly() {
    let reg = ComponentRegistry::with_builtins();
    let net_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample_export.net");
    let erc_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample_erc_warnings.erc.json");

    let mut hw = import_schematic_path(&net_path, &reg, false).expect("import .net");
    let erc = import_erc_path(&erc_path).expect("import .erc.json");
    assert_eq!(erc.violations.len(), 2);
    hw.erc_report = Some(erc);

    let mut project = SomaticProject::default();
    let plan = plan_schematic_reimport(&project, hw, &reg);
    apply_schematic_reimport(&mut project, plan);

    let (derived, report) = validate_project(&project, &reg);
    assert_eq!(derived.direct_inputs.len(), 1);
    assert_eq!(derived.analog_inputs.len(), 1);
    assert_eq!(report.erc_count(), 2);
}

#[test]
fn pcb_import_and_reviewable_reimport_preserve_manual_overrides() {
    let reg = ComponentRegistry::with_builtins();
    let sch_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/kicad/somatic-m1/somatic-m1.kicad_sch");
    let pcb_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/kicad/somatic-m1/somatic-m1.kicad_pcb");

    let hw = import_schematic_path(&sch_path, &reg, false).expect("import sch");
    let mut project = SomaticProject::default();
    let plan = plan_schematic_reimport(&project, hw, &reg);
    apply_schematic_reimport(&mut project, plan);

    let parsed_pcb = import_pcb_path(&pcb_path, Vec2Mm::new(10.0, 10.0)).expect("import pcb");
    assert_eq!(parsed_pcb.assembly.mounting_holes.len(), 4);
    let pcb_plan = plan_pcb_import(
        &project,
        parsed_pcb.assembly.clone(),
        &parsed_pcb.footprints,
        &reg,
    );
    apply_pcb_import(&mut project, pcb_plan, true);

    // Manually move SW1 on surface, then reimport PCB with overwrite_manual = false
    let sw1_id = project
        .hardware
        .component_by_reference("SW1")
        .unwrap()
        .id
        .clone();
    project
        .layout
        .place_imported_component(sw1_id.clone(), Vec2Mm::new(99.0, 44.0));

    let pcb_plan_2 = plan_pcb_import(&project, parsed_pcb.assembly, &parsed_pcb.footprints, &reg);
    assert!(
        pcb_plan_2
            .matched
            .iter()
            .any(|d| d.reference == "SW1" && d.was_manual_override)
    );
    apply_pcb_import(&mut project, pcb_plan_2, false);
    assert_eq!(
        project.layout.placement(&sw1_id).unwrap().position_mm,
        Vec2Mm::new(99.0, 44.0)
    );
}

#[test]
fn end_to_end_kicad_import_to_controller_engine_simulation() {
    let reg = ComponentRegistry::with_builtins();
    let project = build_kicad_example_project(&reg);
    let mut engine = ControllerEngine::new(LayerId::new("layer_main"));

    let fsr_id = project
        .hardware
        .component_by_reference("FSR1")
        .unwrap()
        .id
        .clone();
    let out_hit = engine.process_event(
        &project,
        &reg,
        HardwareEvent::PressureChange {
            component_id: fsr_id.clone(),
            slot_id: "fsr".to_owned(),
            force: 0.8,
        },
    );
    assert!(out_hit.iter().any(|o| matches!(
        o,
        ControllerOutput::Midi(EngineMidiEvent::NoteOn {
            channel: 10,
            note: 36,
            ..
        })
    )));
    assert!(
        out_hit
            .iter()
            .any(|o| matches!(o, ControllerOutput::SpatialTrigger { .. }))
    );

    let out_at = engine.process_event(
        &project,
        &reg,
        HardwareEvent::PressureChange {
            component_id: fsr_id.clone(),
            slot_id: "fsr".to_owned(),
            force: 0.9,
        },
    );
    assert!(out_at.iter().any(|o| matches!(
        o,
        ControllerOutput::Midi(EngineMidiEvent::PolyAftertouch {
            channel: 10,
            note: 36,
            ..
        })
    )));

    let out_rel = engine.process_event(
        &project,
        &reg,
        HardwareEvent::PressureChange {
            component_id: fsr_id,
            slot_id: "fsr".to_owned(),
            force: 0.0,
        },
    );
    assert!(out_rel.iter().any(|o| matches!(
        o,
        ControllerOutput::Midi(EngineMidiEvent::NoteOff {
            channel: 10,
            note: 36,
            ..
        })
    )));
}

#[test]
fn saved_v2_example_project_file_loads_and_validates() {
    let reg = ComponentRegistry::with_builtins();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/somatic-m1.somatic.json");
    let project =
        SomaticProject::load_from_path(&path).expect("load examples/somatic-m1.somatic.json");
    assert_eq!(project.format_version, somatic_core::PROJECT_FORMAT_VERSION);
    let (derived, report) = validate_project(&project, &reg);
    assert!(report.is_valid(), "Errors: {:#?}", report.diagnostics);
    assert_eq!(derived.led_chains[0].pixels.len(), 6);
    assert_eq!(project.layout.assemblies.len(), 2);
}
