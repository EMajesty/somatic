use somatic_core::{
    CircuitIssueSeverity, ComponentRegistry, ControllerEngine, ControllerOutput, EngineMidiEvent,
    ErcSeverity, HardwareEvent, LayerId, SomaticProject, SpatialLedEngine, SpatialLedRuntimeState,
    Vec2Mm, apply_pcb_import, apply_schematic_reimport, derive_topology, plan_pcb_import,
    plan_schematic_reimport, validate_project,
};
use somatic_kicad::{
    KicadCli, build_kicad_example_project, import_erc_path, import_pcb_path, import_schematic_path,
    parse_kicad_netlist,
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

    // Schematic metadata: revision + 3 sheets (root + repeated Channel_1 & Channel_2)
    let src = &project.hardware.sources[0];
    assert_eq!(src.revision.as_deref(), Some("2.0"));
    assert_eq!(src.sheet_count, 3);
    assert!(src.sheet_paths.iter().any(|p| p == "/Channel_1/"));
    assert!(src.sheet_paths.iter().any(|p| p == "/Channel_2/"));

    // MCU derived
    assert_eq!(derived.mcus.len(), 1);
    assert_eq!(derived.mcus[0].reference, "U1");

    // Direct & shift-registered digital buttons (SW1, SW2 direct + SW3, SW4 on 74HC165)
    assert_eq!(derived.direct_inputs.len(), 4);

    // 2x2 diode-isolated switch matrix (SW10..SW13 + D10..D13)
    assert_eq!(derived.matrices.len(), 1);
    assert_eq!(derived.matrices[0].row_pins.len(), 2);
    assert_eq!(derived.matrices[0].col_pins.len(), 2);
    assert_eq!(derived.matrices[0].cells.len(), 4);
    assert!(derived.matrices[0].has_all_diodes);

    // Analog inputs: RV1 (direct ADC0), FSR2 (direct ADC2 with R31), RV2 (mux C0), FSR1 (mux C1 with R30), RV3 (mux C2)
    assert_eq!(derived.analog_inputs.len(), 5);
    assert!(
        derived
            .analog_inputs
            .iter()
            .any(|a| a.reference == "FSR1" && a.divider_resistor_ref.as_deref() == Some("R30"))
    );
    assert!(
        derived
            .analog_inputs
            .iter()
            .any(|a| a.reference == "FSR2" && a.divider_resistor_ref.as_deref() == Some("R31"))
    );

    // CD74HC4067 Analog Multiplexer
    assert_eq!(derived.multiplexers.len(), 1);
    assert_eq!(derived.multiplexers[0].reference, "U4");
    assert_eq!(derived.multiplexers[0].connected_channels, 3);
    assert!(derived.multiplexers[0].enable_tied_low);

    // 2 quadrature encoders from repeated hierarchical sheets (ENC1 direct, ENC2 via 74HC165)
    assert_eq!(derived.encoders.len(), 2);

    // Shift register chains: 1x 74HC165 input chain (U2) + 1x 74HC595 output chain (U3)
    assert_eq!(derived.shift_chains.len(), 2);
    assert!(
        derived
            .shift_chains
            .iter()
            .any(|c| c.chip_refs == vec!["U2"])
    );
    assert!(
        derived
            .shift_chains
            .iter()
            .any(|c| c.chip_refs == vec!["U3"])
    );

    // TLC5947 SPI PWM LED driver (U5) driving D30, D31
    assert_eq!(derived.pwm_led_drivers.len(), 1);
    assert_eq!(derived.pwm_led_drivers[0].chip_refs, vec!["U5"]);
    assert_eq!(derived.pwm_led_drivers[0].outputs.len(), 2);

    // SK6812 LED chain with 4 pixels across hierarchical sheets & root (D1 -> D2 -> D3 -> D4)
    assert_eq!(derived.led_chains.len(), 1);
    assert_eq!(derived.led_chains[0].pixels.len(), 4);
    let refs: Vec<&str> = derived.led_chains[0]
        .pixels
        .iter()
        .map(|p| p.reference.as_str())
        .collect();
    assert_eq!(refs, vec!["D1", "D2", "D3", "D4"]);

    // I2C bus with SSD1306 OLED + 4.7k pull-ups
    assert_eq!(derived.buses.len(), 1);
    assert_eq!(derived.buses[0].has_pullups, Some(true));
    assert_eq!(derived.buses[0].devices[0].reference, "DISP1");

    // 2 PCB assemblies imported (Main Board + Analog Fader Wing)
    assert_eq!(project.layout.assemblies.len(), 2);

    // Per-sheet scoped metadata composites: Channel_1/strip_enc, Channel_2/strip_enc, pad_kick
    assert_eq!(project.layout.composites.len(), 3);
    assert!(
        project
            .layout
            .composites
            .iter()
            .any(|c| c.name == "Channel_1/strip_enc")
    );
    assert!(
        project
            .layout
            .composites
            .iter()
            .any(|c| c.name == "Channel_2/strip_enc")
    );
    assert!(
        project
            .layout
            .composites
            .iter()
            .any(|c| c.name == "pad_kick")
    );

    // Real-time spatial LED evaluation covers all 7 physical LEDs (4 SK6812 + D20 on 74HC595 + D30/D31 on TLC5947)
    let engine = ControllerEngine::new(LayerId::new("layer_main"));
    let led_state = SpatialLedRuntimeState::default();
    let leds = SpatialLedEngine::evaluate(&project, &reg, &led_state, &engine);
    assert_eq!(leds.len(), 7);
}

#[test]
fn real_kicad_cli_imports_somatic_m1_hierarchical_schematic() {
    assert!(
        KicadCli::detect().is_some(),
        "kicad-cli must be installed and available in PATH or KICAD_CLI for integration tests"
    );
    let reg = ComponentRegistry::with_builtins();
    let sch_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/kicad/somatic-m1/somatic-m1.kicad_sch");

    let hw = import_schematic_path(&sch_path, &reg).expect("kicad-cli import somatic-m1.kicad_sch");
    assert_eq!(hw.sources[0].importer, "kicad-cli sch export netlist");
    assert_eq!(hw.sources[0].revision.as_deref(), Some("2.0"));
    assert_eq!(hw.sources[0].sheet_count, 3);

    // KiCad ERC ran and returned 0 errors
    let erc = hw
        .erc_report
        .as_ref()
        .expect("kicad-cli ERC report attached");
    let erc_errors = erc
        .violations
        .iter()
        .filter(|v| v.severity == ErcSeverity::Error)
        .count();
    assert_eq!(erc_errors, 0, "Expected 0 KiCad ERC errors on somatic-m1");

    // Repeated sheet instances ENC1 & ENC2 share the same leaf UUID but have distinct hierarchical kicad_paths & ComponentIds!
    let enc1 = hw.component_by_reference("ENC1").expect("ENC1 present");
    let enc2 = hw.component_by_reference("ENC2").expect("ENC2 present");
    assert_eq!(enc1.sheet_path, "/Channel_1/");
    assert_eq!(enc2.sheet_path, "/Channel_2/");
    assert_ne!(enc1.id, enc2.id);
    assert_ne!(enc1.kicad_path, enc2.kicad_path);
    assert_eq!(enc1.kicad_uuid, enc2.kicad_uuid);

    let derived = derive_topology(&hw, &reg);
    assert!(
        derived.issues.is_empty(),
        "Expected zero electrical derivation issues on somatic-m1, got: {:#?}",
        derived.issues
    );
    assert_eq!(derived.matrices.len(), 1);
    assert_eq!(derived.multiplexers.len(), 1);
    assert_eq!(derived.pwm_led_drivers.len(), 1);
    assert_eq!(derived.shift_chains.len(), 2);
    assert_eq!(derived.led_chains[0].pixels.len(), 4);
}

#[test]
fn real_kicad_cli_imports_somatic_mini_pad_example() {
    let reg = ComponentRegistry::with_builtins();
    let sch_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/kicad/somatic-mini-pad/somatic-mini-pad.kicad_sch");
    let pcb_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/kicad/somatic-mini-pad/somatic-mini-pad.kicad_pcb");

    let hw = import_schematic_path(&sch_path, &reg).expect("kicad-cli import somatic-mini-pad");
    assert_eq!(
        hw.erc_report
            .as_ref()
            .expect("ERC report")
            .violations
            .iter()
            .filter(|v| v.severity == ErcSeverity::Error)
            .count(),
        0
    );

    let mut proj = SomaticProject::default();
    let plan = plan_schematic_reimport(&proj, hw, &reg);
    assert!(!plan.has_blocking_conflicts());
    apply_schematic_reimport(&mut proj, plan);

    let parsed_pcb =
        import_pcb_path(&pcb_path, Vec2Mm::new(10.0, 10.0)).expect("import mini-pad PCB");
    let pcb_plan = plan_pcb_import(&proj, parsed_pcb.assembly, &parsed_pcb.footprints, &reg);
    assert!(pcb_plan.ambiguous_matches.is_empty());
    assert!(pcb_plan.duplicate_footprints.is_empty());
    assert_eq!(pcb_plan.matched.len(), 12);
    apply_pcb_import(&mut proj, pcb_plan, true);

    let (derived, report) = validate_project(&proj, &reg);
    assert!(report.is_valid(), "Errors: {:#?}", report.diagnostics);
    assert_eq!(derived.matrices.len(), 1);
    assert_eq!(derived.matrices[0].cells.len(), 4);
    assert_eq!(derived.encoders.len(), 1);
    assert_eq!(derived.analog_inputs.len(), 2);
    assert_eq!(derived.led_chains[0].pixels.len(), 4);
}

#[test]
fn real_kicad_cli_electrical_faults_fixture_reports_all_validation_rules() {
    let reg = ComponentRegistry::with_builtins();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/electrical_faults/electrical_faults.kicad_sch");
    let hw = import_schematic_path(&fixture, &reg).expect("kicad-cli import electrical_faults");

    // Real KiCad ERC caught the floating pins on ENC1!
    let erc = hw.erc_report.as_ref().expect("ERC report present");
    let erc_errors = erc
        .violations
        .iter()
        .filter(|v| v.severity == ErcSeverity::Error)
        .count();
    assert!(
        erc_errors >= 1,
        "Expected KiCad ERC errors for unconnected encoder pins"
    );

    let derived = derive_topology(&hw, &reg);
    let codes: Vec<&str> = derived.issues.iter().map(|i| i.code.as_str()).collect();

    // Every targeted electrical validation rule must fire explicitly!
    for expected in [
        "HW001", // Unclassified IC U99
        "HW020", // SK6812 DOUT branching fan-out D2 -> D3 & D4
        "HW032", // I2C bus missing pull-ups
        "HW043", // 74HC165 input switch missing external pull-up
        "HW050", // Incomplete encoder missing channel B
        "HW061", // Analog pot wired to non-ADC pin GP2
        "HW062", // FSR pad missing voltage divider resistor
        "HW071", // Discrete LED missing series resistor
        "HW080", // Voltage domain error: 5V pot feeding 3.3V RP2040 ADC
        "HW081", // Voltage domain warning: 5V SK6812 driven directly by 3.3V GPIO
        "HW090", // Floating required pin (ENC1 B)
    ] {
        assert!(
            codes.contains(&expected),
            "Missing expected validation code {expected} in {codes:?}\nFull issues: {:#?}",
            derived.issues
        );
    }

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
fn multi_unit_symbol_netlist_preserves_all_unit_uuids_and_revision() {
    let reg = ComponentRegistry::with_builtins();
    let net = r#"(export (version "E")
      (design
        (source "multi.kicad_sch")
        (tool "Eeschema 10.0.4")
        (sheet (number "1") (name "/") (tstamps "/")
          (title_block (title "Multi-Unit Test") (rev "3.1"))))
      (components
        (comp (ref "U1") (value "74HC165")
          (libsource (lib "74xx") (part "74HC165"))
          (sheetpath (names "/SubSheet/") (tstamps "/11111111-1111-1111-1111-111111111111/"))
          (tstamps "aaaa-unit1 bbbb-unit2")))
      (nets)
    )"#;
    let hw = parse_kicad_netlist("multi.net", "test", net, &reg).expect("parse multi-unit netlist");
    assert_eq!(hw.sources[0].revision.as_deref(), Some("3.1"));
    assert_eq!(
        hw.sources[0].tool_version.as_deref(),
        Some("Eeschema 10.0.4")
    );
    let u1 = hw.component_by_reference("U1").expect("U1 parsed");
    assert_eq!(u1.sheet_path, "/SubSheet/");
    assert_eq!(u1.unit_uuids, vec!["aaaa-unit1", "bbbb-unit2"]);
    assert_eq!(
        u1.kicad_path.as_deref(),
        Some("11111111-1111-1111-1111-111111111111/aaaa-unit1")
    );
}

#[test]
fn kicad_netlist_and_erc_json_fixtures_import_cleanly() {
    let reg = ComponentRegistry::with_builtins();
    let net_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample_export.net");
    let erc_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample_erc_warnings.erc.json");

    let mut hw = import_schematic_path(&net_path, &reg).expect("import .net");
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

    let hw = import_schematic_path(&sch_path, &reg).expect("kicad-cli import sch");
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
    assert!(pcb_plan.ambiguous_matches.is_empty());
    assert!(pcb_plan.duplicate_footprints.is_empty());
    apply_pcb_import(&mut project, pcb_plan, true);

    // Manually move SW1 (from repeated Channel_1 sheet!) on surface, then reimport PCB with overwrite_manual = false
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
    assert_eq!(derived.led_chains[0].pixels.len(), 4);
    assert_eq!(project.layout.assemblies.len(), 2);
}
