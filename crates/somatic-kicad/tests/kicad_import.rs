use somatic_core::{
    BoardDesignId, BoardInstance, BoardInstanceId, BoardOrientation, CircuitIssueSeverity,
    ComponentRegistry, ControllerEngine, ControllerOutput, EngineMidiEvent, ErcSeverity,
    HardwareEvent, HarnessId, HarnessLink, HarnessPinMapping, HarnessVerificationStatus, LayerId,
    SomaticProject, SpatialLedEngine, SpatialLedRuntimeState, Vec2Mm, apply_pcb_import,
    apply_schematic_reimport, derive_topology, plan_pcb_import, plan_schematic_reimport,
    validate_project,
};
use somatic_kicad::{
    KicadCli, build_kicad_example_project, build_modular_example_project, import_erc_path,
    import_pcb_path, import_schematic_path, parse_kicad_netlist,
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

    let src = &project.system.designs[0].hardware.sources[0];
    assert_eq!(src.revision.as_deref(), Some("2.0"));
    assert_eq!(src.sheet_count, 3);
    assert!(src.sheet_paths.iter().any(|p| p == "/Channel_1/"));
    assert!(src.sheet_paths.iter().any(|p| p == "/Channel_2/"));

    assert_eq!(derived.mcus.len(), 1);
    assert_eq!(derived.mcus[0].reference, "U1");
    assert_eq!(derived.direct_inputs.len(), 4);

    assert_eq!(derived.matrices.len(), 1);
    assert_eq!(derived.matrices[0].row_pins.len(), 2);
    assert_eq!(derived.matrices[0].col_pins.len(), 2);
    assert_eq!(derived.matrices[0].cells.len(), 4);
    assert!(derived.matrices[0].has_all_diodes);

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

    assert_eq!(derived.multiplexers.len(), 1);
    assert_eq!(derived.multiplexers[0].reference, "U4");
    assert_eq!(derived.multiplexers[0].connected_channels, 3);
    assert!(derived.multiplexers[0].enable_tied_low);

    assert_eq!(derived.encoders.len(), 2);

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

    assert_eq!(derived.pwm_led_drivers.len(), 1);
    assert_eq!(derived.pwm_led_drivers[0].chip_refs, vec!["U5"]);
    assert_eq!(derived.pwm_led_drivers[0].outputs.len(), 2);

    assert_eq!(derived.led_chains.len(), 1);
    assert_eq!(derived.led_chains[0].pixels.len(), 4);
    let refs: Vec<&str> = derived.led_chains[0]
        .pixels
        .iter()
        .map(|p| p.reference.as_str())
        .collect();
    assert_eq!(refs, vec!["D1", "D2", "D3", "D4"]);

    assert_eq!(derived.buses.len(), 1);
    assert_eq!(derived.buses[0].has_pullups, Some(true));
    assert_eq!(derived.buses[0].devices[0].reference, "DISP1");

    // 2 PCB templates rendered (Main Control Board + Analog Fader Wing)
    assert_eq!(project.system.rendered_boards().len(), 2);

    // Per-sheet scoped metadata composites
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

    let engine = ControllerEngine::new(LayerId::new("layer_main"));
    let led_state = SpatialLedRuntimeState::default();
    let leds = SpatialLedEngine::evaluate(&project, &reg, &led_state, &engine);
    assert_eq!(leds.len(), 7);
}

#[test]
fn real_kicad_cli_imports_modular_multi_board_system_with_repeated_instances_and_harnesses() {
    assert!(
        KicadCli::detect().is_some(),
        "kicad-cli must be installed and available in PATH or KICAD_CLI"
    );
    let reg = ComponentRegistry::with_builtins();
    let mod_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/kicad/somatic-modular");

    let mut proj = SomaticProject::default();
    proj.layout.enclosure.width_mm = 260.0;
    proj.layout.enclosure.height_mm = 160.0;

    // 1. Import 3 independent KiCad schematics & rounded-corner PCBs directly through real kicad-cli
    for (did_s, dname, sub, origin) in [
        ("brd_brain", "brain", "brain", Vec2Mm::new(10.0, 10.0)),
        (
            "brd_button_strip",
            "row-a",
            "button-strip",
            Vec2Mm::new(10.0, 90.0),
        ),
        (
            "brd_encoder_wing",
            "enc-wing",
            "encoder-wing",
            Vec2Mm::new(110.0, 10.0),
        ),
    ] {
        let sch = mod_dir.join(sub).join(format!("{sub}.kicad_sch"));
        let pcb = mod_dir.join(sub).join(format!("{sub}.kicad_pcb"));
        let hw = import_schematic_path(&sch, &reg).expect("kicad-cli import modular board");
        assert_eq!(
            hw.erc_report
                .as_ref()
                .expect("ERC attached")
                .violations
                .iter()
                .filter(|v| v.severity == ErcSeverity::Error)
                .count(),
            0
        );
        let did = BoardDesignId::new(did_s);
        let plan = plan_schematic_reimport(&proj, did.clone(), dname, hw, &reg);
        assert!(!plan.has_blocking_conflicts());
        apply_schematic_reimport(&mut proj, plan, &reg);

        let inst_id = somatic_core::default_instance_id_for_design(&did);
        proj.transform_board_instance(&inst_id, origin, 0.0, BoardOrientation::TopUp);

        let tpl = import_pcb_path(&pcb, Vec2Mm::ZERO).expect("import rounded-corner PCB");
        // Verify gr_arc rounded corners were tessellated into smooth outline segments (> 4!)
        assert!(
            tpl.outline_segments_mm.len() > 8,
            "Expected tessellated gr_arc rounded outline on {sub}"
        );
        let pplan = plan_pcb_import(&proj, &did, tpl, &reg);
        assert!(pplan.ambiguous_matches.is_empty() && pplan.duplicate_footprints.is_empty());
        apply_pcb_import(&mut proj, pplan, true);
    }

    // 2. Add SECOND physical instance of `brd_button_strip` with independent rotation & flipped orientation!
    let inst_b = BoardInstanceId::new("inst_button_strip_b");
    assert!(proj.add_board_instance(
        BoardInstance {
            id: inst_b.clone(),
            name: "row-b".to_owned(),
            design_id: BoardDesignId::new("brd_button_strip"),
            enabled: true,
            origin_mm: Vec2Mm::new(120.0, 90.0),
            rotation_deg: 180.0,
            orientation: BoardOrientation::BottomUpFlipX,
            visible: true,
            locked: false,
        },
        &reg,
    ));

    // Verify independent physical transform on repeated instance (flipped + rotated 180°!)
    let resolved_pre = proj.resolve_hardware().hardware;
    let row_a_sw1 = resolved_pre
        .component_by_reference("row-a.SW1")
        .unwrap()
        .id
        .clone();
    let row_b_sw1 = resolved_pre
        .component_by_reference("row-b.SW1")
        .unwrap()
        .id
        .clone();
    assert_ne!(row_a_sw1, row_b_sw1);
    let pos_a = proj.layout.placement(&row_a_sw1).unwrap().position_mm;
    let pos_b = proj.layout.placement(&row_b_sw1).unwrap().position_mm;
    assert_ne!(pos_a, pos_b);

    // 3. Connect explicit connector-to-connector harness links (initially PROVISIONAL -> unverified!)
    for (id, name, fi, fc, ti, tc) in [
        (
            "hrn_mod1",
            "MOD1",
            "inst_brain",
            "J1",
            "inst_button_strip",
            "J1",
        ),
        (
            "hrn_mod2",
            "MOD2",
            "inst_brain",
            "J2",
            "inst_button_strip_b",
            "J1",
        ),
        (
            "hrn_enc",
            "ENC",
            "inst_brain",
            "J3",
            "inst_encoder_wing",
            "J1",
        ),
    ] {
        proj.system.harness_links.push(HarnessLink {
            id: HarnessId::new(id),
            name: name.to_owned(),
            from_instance: BoardInstanceId::new(fi),
            from_connector_ref: fc.to_owned(),
            to_instance: BoardInstanceId::new(ti),
            to_connector_ref: tc.to_owned(),
            pin_mapping: HarnessPinMapping::Direct1To1,
            status: HarnessVerificationStatus::Provisional,
            enabled: true,
            notes: String::new(),
        });
    }

    let (derived, report) = validate_project(&proj, &reg);
    assert!(
        report.is_valid(),
        "Unexpected errors: {:#?}",
        report.diagnostics
    );
    // All 3 provisional harness assignments MUST be explicitly flagged as unverified (HRN001)!
    assert_eq!(report.unverified_harness_count(), 3);

    // Shared SCAN_CLK / SCAN_LOAD across 33R brain.R4 / brain.R3 + 3 independent 74HC165 return chains!
    assert_eq!(derived.shift_chains.len(), 3);
    assert!(
        derived.shift_chains.iter().all(|sc| sc.clock_pin == "GP14"
            && sc.latch_pin == "GP15"
            && sc.via_unverified_harness)
    );
    assert_eq!(derived.direct_inputs.len(), 8); // 4 keys on row-a + 4 keys on row-b
    assert_eq!(derived.encoders.len(), 2); // ENC1 & ENC2 on enc-wing

    // Cascaded 8-pixel 5V SK6812 chain crossing brain (74AHCT125 U1 + 220R R1) -> row-a -> row-b!
    assert_eq!(derived.led_chains.len(), 1);
    let led_chain = &derived.led_chains[0];
    assert_eq!(led_chain.data_pin, "GP22");
    assert_eq!(led_chain.level_shifter_ref.as_deref(), Some("brain.U1"));
    assert_eq!(led_chain.series_resistor_ref.as_deref(), Some("brain.R1"));
    assert!(led_chain.via_unverified_harness);
    assert_eq!(led_chain.pixels.len(), 8);
    let px_refs: Vec<&str> = led_chain
        .pixels
        .iter()
        .map(|p| p.reference.as_str())
        .collect();
    assert_eq!(
        px_refs,
        vec![
            "row-a.D1", "row-a.D2", "row-a.D3", "row-a.D4", "row-b.D1", "row-b.D2", "row-b.D3",
            "row-b.D4",
        ]
    );
    // ZERO false HW081 warning because 74AHCT125 brain.U1 translates 3.3V -> 5V!
    assert!(
        !derived.issues.iter().any(|i| i.code == "HW081"),
        "74AHCT125 5V level shifter should suppress HW081"
    );

    // TLC5947 PWM driver sharing SCAN_CLK (GP14) with BLANK=GP19 and IREF=R10 driving 6 LEDs!
    assert_eq!(derived.pwm_led_drivers.len(), 1);
    let tlc = &derived.pwm_led_drivers[0];
    assert_eq!(tlc.data_pin, "GP21");
    assert_eq!(tlc.clock_pin, "GP14");
    assert_eq!(tlc.latch_pin, "GP18");
    assert_eq!(tlc.blank_pin.as_deref(), Some("GP19"));
    assert_eq!(tlc.iref_resistor_ref.as_deref(), Some("enc-wing.R10"));
    assert_eq!(tlc.outputs.len(), 6);
    assert!(tlc.via_unverified_harness);

    // 4. Mark all harnesses Verified -> unverified count drops to 0 and via_unverified_harness becomes false!
    for h in &mut proj.system.harness_links {
        h.status = HarnessVerificationStatus::Verified;
    }
    let (derived_v, report_v) = validate_project(&proj, &reg);
    assert_eq!(report_v.unverified_harness_count(), 0);
    assert!(!derived_v.led_chains[0].via_unverified_harness);

    // 5. Reversing a ribbon cable MUST trigger HRN005 power-to-ground short error!
    proj.system.harness_links[0].pin_mapping = HarnessPinMapping::Reversed;
    let (_, report_bad) = validate_project(&proj, &reg);
    assert!(!report_bad.is_valid());
    assert!(report_bad.diagnostics.iter().any(|d| d.code == "HRN005"));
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
    let did = BoardDesignId::new("brd_mini_pad");
    let plan = plan_schematic_reimport(&proj, did.clone(), "Mini Pad", hw, &reg);
    assert!(!plan.has_blocking_conflicts());
    apply_schematic_reimport(&mut proj, plan, &reg);

    let tpl = import_pcb_path(&pcb_path, Vec2Mm::ZERO).expect("import mini-pad PCB");
    let pcb_plan = plan_pcb_import(&proj, &did, tpl, &reg);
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

    for expected in [
        "HW001", "HW020", "HW032", "HW043", "HW050", "HW061", "HW062", "HW071", "HW080", "HW081",
        "HW090",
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
    let plan = plan_schematic_reimport(
        &project,
        BoardDesignId::new("brd_sample"),
        "Sample",
        hw,
        &reg,
    );
    apply_schematic_reimport(&mut project, plan, &reg);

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
    let did = BoardDesignId::new("brd_m1");
    let plan = plan_schematic_reimport(&project, did.clone(), "Somatic M1", hw, &reg);
    apply_schematic_reimport(&mut project, plan, &reg);

    let tpl = import_pcb_path(&pcb_path, Vec2Mm::ZERO).expect("import pcb");
    assert_eq!(tpl.mounting_holes.len(), 4);
    let pcb_plan = plan_pcb_import(&project, &did, tpl.clone(), &reg);
    assert!(pcb_plan.ambiguous_matches.is_empty());
    assert!(pcb_plan.duplicate_footprints.is_empty());
    apply_pcb_import(&mut project, pcb_plan, true);

    let sw1_id = project
        .resolve_hardware()
        .hardware
        .component_by_reference("SW1")
        .unwrap()
        .id
        .clone();
    project
        .layout
        .place_imported_component(sw1_id.clone(), Vec2Mm::new(99.0, 44.0));

    let pcb_plan_2 = plan_pcb_import(&project, &did, tpl, &reg);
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
        .resolve_hardware()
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
fn saved_v3_example_projects_load_and_validate() {
    let reg = ComponentRegistry::with_builtins();
    let m1_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/somatic-m1.somatic.json");
    let m1 =
        SomaticProject::load_from_path(&m1_path).expect("load examples/somatic-m1.somatic.json");
    assert_eq!(m1.format_version, somatic_core::PROJECT_FORMAT_VERSION);
    let (derived_m1, report_m1) = validate_project(&m1, &reg);
    assert!(
        report_m1.is_valid(),
        "M1 Errors: {:#?}",
        report_m1.diagnostics
    );
    assert_eq!(derived_m1.led_chains[0].pixels.len(), 4);
    assert_eq!(m1.system.rendered_boards().len(), 2);

    let mod_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/somatic-modular.somatic.json");
    let modular = SomaticProject::load_from_path(&mod_path)
        .expect("load examples/somatic-modular.somatic.json");
    assert_eq!(modular.format_version, somatic_core::PROJECT_FORMAT_VERSION);
    let (derived_mod, report_mod) = validate_project(&modular, &reg);
    assert!(
        report_mod.is_valid(),
        "Modular Errors: {:#?}",
        report_mod.diagnostics
    );
    assert_eq!(modular.system.designs.len(), 3);
    assert_eq!(modular.system.instances.len(), 4);
    assert_eq!(modular.system.harness_links.len(), 3);
    assert_eq!(derived_mod.shift_chains.len(), 3);
    assert_eq!(derived_mod.led_chains[0].pixels.len(), 8);
    assert_eq!(derived_mod.pwm_led_drivers[0].outputs.len(), 6);

    // Confirm embedded builder matches saved file validity
    let built = build_modular_example_project(&reg);
    assert_eq!(built.system.instances.len(), 4);
}

#[test]
fn pcb_parser_skips_unannotated_graphic_and_fiducial_footprints() {
    let pcb_src = r#"(kicad_pcb (version 20240108) (generator "pcbnew")
        (gr_rect (start 0 0) (end 60 30) (layer "Edge.Cuts"))
        (footprint "Button_Switch_THT:SW_PUSH-12mm"
            (layer "F.Cu")
            (at 20 15 0)
            (property "Reference" "SW1")
            (path "/11111111")
        )
        (footprint "Symbol:OSHW-Logo2_7.3x6mm_SilkScreen"
            (layer "F.Cu")
            (at 45 15 0)
            (property "Reference" "REF**")
        )
        (footprint "Fiducial:Fiducial_1mm_Mask2mm"
            (layer "F.Cu")
            (at 5 5 0)
            (property "Reference" "G***")
        )
    )"#;

    let tpl = somatic_kicad::parse_kicad_pcb("test.kicad_pcb", "test", pcb_src, Vec2Mm::ZERO)
        .expect("parse pcb");
    assert_eq!(tpl.footprints.len(), 1);
    assert_eq!(tpl.footprints[0].reference, "SW1");
}
