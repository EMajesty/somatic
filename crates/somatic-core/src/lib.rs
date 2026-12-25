pub mod behaviour;
pub mod derivation;
pub mod engine;
pub mod geometry;
pub mod hardware;
pub mod history;
pub mod ids;
pub mod layout;
pub mod library;
pub mod multiboard;
pub mod project;
pub mod reimport;
pub mod runtime;
pub mod spatial_led;
pub mod validation;

pub use behaviour::*;
pub use derivation::*;
pub use engine::*;
pub use geometry::*;
pub use hardware::*;
pub use history::History;
pub use ids::*;
pub use layout::*;
pub use library::*;
pub use multiboard::*;
pub use project::*;
pub use reimport::*;
pub use runtime::*;
pub use spatial_led::*;
pub use validation::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sample_engine_project() -> (
        SomaticProject,
        ComponentId,
        ComponentId,
        ComponentId,
        ComponentId,
    ) {
        let mut proj = SomaticProject::default();
        let l_main = LayerId::new("layer_main");
        let l_alt = LayerId::new("layer_alt");
        let m_shift = ModifierId::new("mod_shift");

        proj.behaviour.layers.push(LayerDefinition {
            id: l_alt.clone(),
            name: "Alt".to_owned(),
            color: [250, 150, 50],
            description: "Alt layer".to_owned(),
        });

        let btn_mom = proj.layout.add_virtual_control(
            DefinitionId::new("somatic.virtual.button"),
            "V_MOM",
            Vec2Mm::new(20.0, 20.0),
        );
        let btn_tog = proj.layout.add_virtual_control(
            DefinitionId::new("somatic.virtual.button"),
            "V_TOG",
            Vec2Mm::new(40.0, 20.0),
        );
        let btn_layer = proj.layout.add_virtual_control(
            DefinitionId::new("somatic.virtual.button"),
            "V_LYR",
            Vec2Mm::new(60.0, 20.0),
        );
        let sld = proj.layout.add_virtual_control(
            DefinitionId::new("somatic.virtual.fader"),
            "V_SLD",
            Vec2Mm::new(80.0, 40.0),
        );

        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: btn_mom.clone(),
            slot_id: "switch".to_owned(),
            layer_id: l_main.clone(),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 60,
                velocity: 100,
                mode: TriggerMode::Momentary,
            },
            feedback: None,
        });
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: btn_mom.clone(),
            slot_id: "switch".to_owned(),
            layer_id: l_alt.clone(),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 72,
                velocity: 110,
                mode: TriggerMode::Momentary,
            },
            feedback: None,
        });
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: btn_tog.clone(),
            slot_id: "switch".to_owned(),
            layer_id: l_main.clone(),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 64,
                velocity: 120,
                mode: TriggerMode::Toggle,
            },
            feedback: None,
        });
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: btn_layer.clone(),
            slot_id: "switch".to_owned(),
            layer_id: l_main.clone(),
            modifier_id: None,
            action: MidiAction::LayerSwitch {
                target_layer: l_alt,
                mode: LayerSwitchMode::Momentary,
            },
            feedback: None,
        });
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: sld.clone(),
            slot_id: "wiper".to_owned(),
            layer_id: l_main,
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 7,
                min: 0,
                max: 127,
                mode: CcMode::Absolute,
            },
            feedback: None,
        });
        let _ = m_shift;
        (proj, btn_mom, btn_tog, btn_layer, sld)
    }

    #[test]
    fn engine_handles_press_release_toggle_momentary_layer_and_no_stuck_notes() {
        let registry = ComponentRegistry::with_builtins();
        let (proj, btn_mom, btn_tog, btn_layer, sld) = sample_engine_project();
        let mut engine = ControllerEngine::new(LayerId::new("layer_main"));

        // Press momentary button on Main -> NoteOn 60
        let out = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::DigitalChange {
                component_id: btn_mom.clone(),
                slot_id: "switch".to_owned(),
                pressed: true,
            },
        );
        assert!(
            out.contains(&ControllerOutput::Midi(EngineMidiEvent::NoteOn {
                channel: 1,
                note: 60,
                velocity: 100
            }))
        );

        // Hold momentary layer switch -> switches to Alt
        let out = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::DigitalChange {
                component_id: btn_layer.clone(),
                slot_id: "switch".to_owned(),
                pressed: true,
            },
        );
        assert_eq!(engine.active_layer, LayerId::new("layer_alt"));
        assert!(out.contains(&ControllerOutput::LayerChanged(LayerId::new("layer_alt"))));

        // Release momentary button WHILE on Alt -> MUST send NoteOff 60 (no stuck note!)
        let out = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::DigitalChange {
                component_id: btn_mom,
                slot_id: "switch".to_owned(),
                pressed: false,
            },
        );
        assert!(
            out.contains(&ControllerOutput::Midi(EngineMidiEvent::NoteOff {
                channel: 1,
                note: 60,
                velocity: 0
            }))
        );

        // Release momentary layer switch -> returns to Main
        let out = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::DigitalChange {
                component_id: btn_layer,
                slot_id: "switch".to_owned(),
                pressed: false,
            },
        );
        assert_eq!(engine.active_layer, LayerId::new("layer_main"));
        assert!(out.contains(&ControllerOutput::LayerChanged(LayerId::new("layer_main"))));

        // Toggle button: 1st press NoteOn 64, release does nothing, 2nd press NoteOff 64
        let out1 = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::DigitalChange {
                component_id: btn_tog.clone(),
                slot_id: "switch".to_owned(),
                pressed: true,
            },
        );
        assert!(
            out1.contains(&ControllerOutput::Midi(EngineMidiEvent::NoteOn {
                channel: 1,
                note: 64,
                velocity: 120
            }))
        );
        let out_rel = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::DigitalChange {
                component_id: btn_tog.clone(),
                slot_id: "switch".to_owned(),
                pressed: false,
            },
        );
        assert!(out_rel.is_empty());
        let out2 = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::DigitalChange {
                component_id: btn_tog,
                slot_id: "switch".to_owned(),
                pressed: true,
            },
        );
        assert!(
            out2.contains(&ControllerOutput::Midi(EngineMidiEvent::NoteOff {
                channel: 1,
                note: 64,
                velocity: 0
            }))
        );

        // Continuous analog fader deduplicates identical MIDI CC values
        let a1 = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::AnalogChange {
                component_id: sld.clone(),
                slot_id: "wiper".to_owned(),
                raw_value: 0.5,
            },
        );
        assert_eq!(a1.len(), 1);
        let a2 = engine.process_event(
            &proj,
            &registry,
            HardwareEvent::AnalogChange {
                component_id: sld,
                slot_id: "wiper".to_owned(),
                raw_value: 0.5,
            },
        );
        assert!(a2.is_empty());
    }

    #[test]
    fn registry_recognises_kicad_standard_and_somatic_metadata_symbols() {
        let reg = ComponentRegistry::with_builtins();
        let empty = BTreeMap::new();

        assert_eq!(
            reg.classify_kicad_symbol("Switch:SW_Push", "SW_Push", "", "SW1", &empty)
                .definition_id
                .as_str(),
            "somatic.input.button"
        );
        assert_eq!(
            reg.classify_kicad_symbol("LED:WS2812B", "WS2812B", "", "D1", &empty)
                .definition_id
                .as_str(),
            "somatic.output.ws2812b"
        );
        assert_eq!(
            reg.classify_kicad_symbol("MCU_Module:RaspberryPi_Pico", "Pico", "", "U1", &empty)
                .definition_id
                .as_str(),
            "somatic.mcu.rp2040_pico"
        );
        assert_eq!(
            reg.classify_kicad_symbol(
                "Device:R_Potentiometer",
                "10k SlidePot",
                "Potentiometer_Slide_60mm",
                "RV2",
                &empty
            )
            .definition_id
            .as_str(),
            "somatic.input.fader"
        );

        let mut meta = BTreeMap::new();
        meta.insert(kicad_props::ROLE.to_owned(), "fsr_pad".to_owned());
        let cls = reg.classify_kicad_symbol("CustomLib:MySensor", "Pad", "", "S1", &meta);
        assert_eq!(cls.definition_id.as_str(), "somatic.input.fsr_pad");
        assert_eq!(cls.match_source, MatchSource::SomaticMetadata);

        let unk = reg.classify_kicad_symbol("Mystery:WeirdChip", "FOO99", "", "U99", &empty);
        assert_eq!(unk.definition_id.as_str(), "somatic.unclassified");
        assert_eq!(unk.match_source, MatchSource::Unclassified);
    }

    fn mk_comp(
        id: &str,
        kpath: &str,
        kuuid: &str,
        sheet: &str,
        reference: &str,
        def: &str,
        display: &str,
    ) -> ImportedComponent {
        ImportedComponent {
            id: ComponentId::new(id),
            board_instance_id: None,
            local_reference: reference.to_owned(),
            kicad_uuid: Some(kuuid.to_owned()),
            kicad_path: Some(kpath.to_owned()),
            unit_uuids: vec![],
            sheet_path: sheet.to_owned(),
            reference: reference.to_owned(),
            value: "SW_Push".to_owned(),
            lib_id: "Switch:SW_Push".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new(def),
            definition_override: None,
            display_name: display.to_owned(),
        }
    }

    #[test]
    fn reimport_preserves_board_qualified_layout_and_behaviour_across_repeated_instances() {
        let reg = ComponentRegistry::with_builtins();
        let mut proj = SomaticProject::default();
        let design_id = BoardDesignId::new("brd_row");
        let local_id = ComponentId::new("kicad:11111111-2222-3333-4444-555555555555");

        let mut initial_hw = ImportedHardware::default();
        initial_hw.components.push(mk_comp(
            &local_id.0,
            "/11111111-2222-3333-4444-555555555555",
            "11111111-2222-3333-4444-555555555555",
            "/",
            "SW1",
            "somatic.input.button",
            "PLAY",
        ));
        let p0 = plan_schematic_reimport(&proj, design_id.clone(), "Row Board", initial_hw, &reg);
        apply_schematic_reimport(&mut proj, p0, &reg);

        // Add a SECOND repeated physical instance of the SAME board design!
        let inst_a = default_instance_id_for_design(&design_id);
        let inst_b = BoardInstanceId::new("inst_row_b");
        assert!(proj.add_board_instance(
            BoardInstance {
                id: inst_b.clone(),
                name: "Row B".to_owned(),
                design_id: design_id.clone(),
                enabled: true,
                origin_mm: Vec2Mm::new(10.0, 60.0),
                rotation_deg: 90.0,
                orientation: BoardOrientation::BottomUpFlipX,
                visible: true,
                locked: false,
            },
            &reg,
        ));

        let qid_a = ComponentId::board_qualified(&inst_a, &local_id);
        let qid_b = ComponentId::board_qualified(&inst_b, &local_id);
        proj.layout
            .place_imported_component(qid_a.clone(), Vec2Mm::new(45.0, 30.0));
        proj.layout
            .place_imported_component(qid_b.clone(), Vec2Mm::new(45.0, 90.0));

        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: qid_a.clone(),
            slot_id: "switch".to_owned(),
            layer_id: LayerId::new("layer_main"),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 60,
                velocity: 127,
                mode: TriggerMode::Toggle,
            },
            feedback: None,
        });
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: qid_b.clone(),
            slot_id: "switch".to_owned(),
            layer_id: LayerId::new("layer_main"),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 72,
                velocity: 127,
                mode: TriggerMode::Momentary,
            },
            feedback: None,
        });

        // Reimport board design where SW1 was renamed to SW_PLAY + SW2 added
        let mut incoming = ImportedHardware::default();
        incoming.components.push(mk_comp(
            &local_id.0,
            "/11111111-2222-3333-4444-555555555555",
            "11111111-2222-3333-4444-555555555555",
            "/",
            "SW_PLAY",
            "somatic.input.button",
            "SW_PLAY",
        ));
        incoming.components.push(mk_comp(
            "kicad:aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "/",
            "SW2",
            "somatic.input.button",
            "SW2",
        ));

        let plan = plan_schematic_reimport(&proj, design_id, "Row Board", incoming, &reg);
        assert!(!plan.has_blocking_conflicts());
        assert_eq!(plan.affected_instances.len(), 2);
        assert_eq!(plan.added.len(), 1);
        assert_eq!(plan.updated.len(), 1);
        assert_eq!(plan.updated[0].preserved_placements, 2);
        assert_eq!(plan.updated[0].preserved_bindings, 2);

        apply_schematic_reimport(&mut proj, plan, &reg);
        assert_eq!(
            proj.layout.placement(&qid_a).unwrap().position_mm,
            Vec2Mm::new(45.0, 30.0)
        );
        assert_eq!(
            proj.layout.placement(&qid_b).unwrap().position_mm,
            Vec2Mm::new(45.0, 90.0)
        );
        assert_eq!(proj.behaviour.bindings.len(), 2);
        let resolved = proj.resolve_hardware();
        assert_eq!(
            resolved.hardware.component(&qid_a).unwrap().local_reference,
            "SW_PLAY"
        );
        assert_eq!(
            resolved.hardware.component(&qid_b).unwrap().local_reference,
            "SW_PLAY"
        );
    }

    #[test]
    fn reimport_flags_replaced_component_and_duplicate_conflicts() {
        let reg = ComponentRegistry::with_builtins();
        let mut proj = SomaticProject::default();
        let design_id = BoardDesignId::new("brd_main");
        let id1 = ComponentId::new("custom:slot_a");

        let mut init_hw = ImportedHardware::default();
        init_hw.components.push(mk_comp(
            &id1.0,
            "/aaa",
            "aaa",
            "/",
            "SW1",
            "somatic.input.button",
            "SW1",
        ));
        let p0 = plan_schematic_reimport(&proj, design_id.clone(), "Main", init_hw, &reg);
        apply_schematic_reimport(&mut proj, p0, &reg);

        let inst_id = default_instance_id_for_design(&design_id);
        let qid1 = ComponentId::board_qualified(&inst_id, &id1);
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: qid1,
            slot_id: "switch".to_owned(),
            layer_id: LayerId::new("layer_main"),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 60,
                velocity: 100,
                mode: TriggerMode::Momentary,
            },
            feedback: None,
        });

        let mut incoming = ImportedHardware::default();
        incoming.components.push(mk_comp(
            &id1.0,
            "/aaa",
            "aaa",
            "/",
            "RV1",
            "somatic.input.potentiometer",
            "RV1",
        ));
        incoming.components.push(mk_comp(
            "kicad:bbb",
            "/bbb",
            "bbb",
            "/",
            "RV1",
            "somatic.input.potentiometer",
            "RV1",
        ));

        let plan = plan_schematic_reimport(&proj, design_id, "Main", incoming, &reg);
        assert!(plan.has_blocking_conflicts());
        assert_eq!(plan.conflicts.len(), 1);
        assert_eq!(plan.conflicts[0].kind, "duplicate_reference");
        assert_eq!(plan.replaced.len(), 1);
        assert_eq!(
            plan.replaced[0].old_definition.as_str(),
            "somatic.input.button"
        );
        assert_eq!(
            plan.replaced[0].new_definition.as_str(),
            "somatic.input.potentiometer"
        );
        assert_eq!(plan.replaced[0].affected_bindings, 1);
    }

    #[test]
    fn pcb_import_disambiguates_hierarchical_sheets_and_rejects_ambiguous_leaf_uuids() {
        let reg = ComponentRegistry::with_builtins();
        let mut proj = SomaticProject::default();
        let design_id = BoardDesignId::new("brd_main");
        let c1 = ComponentId::new("kicad:sheet1/leaf-uuid");
        let c2 = ComponentId::new("kicad:sheet2/leaf-uuid");

        let mut hw = ImportedHardware::default();
        hw.components.push(mk_comp(
            &c1.0,
            "/sheet1/leaf-uuid",
            "leaf-uuid",
            "/Channel_1/",
            "SW101",
            "somatic.input.button",
            "SW101",
        ));
        hw.components.push(mk_comp(
            &c2.0,
            "/sheet2/leaf-uuid",
            "leaf-uuid",
            "/Channel_2/",
            "SW201",
            "somatic.input.button",
            "SW201",
        ));
        let p0 = plan_schematic_reimport(&proj, design_id.clone(), "Main", hw, &reg);
        apply_schematic_reimport(&mut proj, p0, &reg);

        let template = PcbBoardTemplate {
            id: AssemblyId::new("pcb_main"),
            name: "Main".to_owned(),
            source_path: "main.kicad_pcb".to_owned(),
            local_offset_mm: Vec2Mm::ZERO,
            local_rotation_deg: 0.0,
            board_size_mm: Vec2Mm::new(100.0, 80.0),
            outline_segments_mm: vec![],
            mounting_holes: vec![],
            footprints: vec![
                PcbFootprintPlacement {
                    reference: "SW101".to_owned(),
                    kicad_path: Some("/sheet1/leaf-uuid".to_owned()),
                    local_pos_mm: Vec2Mm::new(20.0, 20.0),
                    local_rot_deg: 0.0,
                    layer: PcbLayer::Front,
                },
                PcbFootprintPlacement {
                    reference: "SW101_DUP".to_owned(),
                    kicad_path: Some("/sheet1/leaf-uuid".to_owned()),
                    local_pos_mm: Vec2Mm::new(25.0, 20.0),
                    local_rot_deg: 0.0,
                    layer: PcbLayer::Front,
                },
                PcbFootprintPlacement {
                    reference: "SW_AMBIG".to_owned(),
                    kicad_path: Some("/leaf-uuid".to_owned()),
                    local_pos_mm: Vec2Mm::new(40.0, 20.0),
                    local_rot_deg: 0.0,
                    layer: PcbLayer::Front,
                },
            ],
        };

        let plan = plan_pcb_import(&proj, &design_id, template, &reg);
        let inst_id = default_instance_id_for_design(&design_id);
        assert_eq!(plan.matched.len(), 1);
        assert_eq!(
            plan.matched[0].component_id,
            ComponentId::board_qualified(&inst_id, &c1)
        );
        assert_eq!(plan.duplicate_footprints.len(), 1);
        assert_eq!(plan.ambiguous_matches.len(), 1);
        assert_eq!(plan.ambiguous_matches[0].footprint_ref, "SW_AMBIG");
    }

    #[test]
    fn harness_detects_reversed_cable_power_short_and_flags_provisional_status() {
        let mut sys = HardwareSystem::default();
        let make_board = |id: &str| {
            let mut hw = ImportedHardware::default();
            let j1_id = ComponentId::new("kicad:j1");
            let mut j1 = mk_comp(
                "kicad:j1",
                "/j1",
                "j1",
                "/",
                "J1",
                "somatic.passive.connector",
                "J1",
            );
            j1.pins = vec![
                ImportedPin {
                    number: "1".to_owned(),
                    name: "Pin_1".to_owned(),
                    pin_type: "passive".to_owned(),
                },
                ImportedPin {
                    number: "2".to_owned(),
                    name: "Pin_2".to_owned(),
                    pin_type: "passive".to_owned(),
                },
            ];
            hw.components.push(j1);
            hw.nets.push(ImportedNet {
                code: 1,
                name: "GND".to_owned(),
                is_power: false,
                is_ground: true,
                voltage_v: Some(0.0),
                provenance: NetProvenance::SchematicAuthoritative,
                nodes: vec![NetNode {
                    component_id: j1_id.clone(),
                    reference: "J1".to_owned(),
                    pin_number: "1".to_owned(),
                    pin_name: "Pin_1".to_owned(),
                }],
            });
            hw.nets.push(ImportedNet {
                code: 2,
                name: "+5V".to_owned(),
                is_power: true,
                is_ground: false,
                voltage_v: Some(5.0),
                provenance: NetProvenance::SchematicAuthoritative,
                nodes: vec![NetNode {
                    component_id: j1_id,
                    reference: "J1".to_owned(),
                    pin_number: "2".to_owned(),
                    pin_name: "Pin_2".to_owned(),
                }],
            });
            BoardDesign {
                id: BoardDesignId::new(id),
                name: id.to_owned(),
                hardware: hw,
                pcb_templates: vec![],
            }
        };

        sys.designs.push(make_board("brd_a"));
        sys.instances.push(BoardInstance {
            id: BoardInstanceId::new("inst_a"),
            name: "BoardA".to_owned(),
            design_id: BoardDesignId::new("brd_a"),
            enabled: true,
            origin_mm: Vec2Mm::ZERO,
            rotation_deg: 0.0,
            orientation: BoardOrientation::TopUp,
            visible: true,
            locked: false,
        });
        sys.instances.push(BoardInstance {
            id: BoardInstanceId::new("inst_b"),
            name: "BoardB".to_owned(),
            design_id: BoardDesignId::new("brd_a"),
            enabled: true,
            origin_mm: Vec2Mm::new(50.0, 0.0),
            rotation_deg: 0.0,
            orientation: BoardOrientation::TopUp,
            visible: true,
            locked: false,
        });
        // Accidentally reversed cable shorts pin 1 (GND) <-> pin 2 (+5V)!
        sys.harness_links.push(HarnessLink {
            id: HarnessId::new("hrn_bad"),
            name: "Reversed Ribbon".to_owned(),
            from_instance: BoardInstanceId::new("inst_a"),
            from_connector_ref: "J1".to_owned(),
            to_instance: BoardInstanceId::new("inst_b"),
            to_connector_ref: "J1".to_owned(),
            pin_mapping: HarnessPinMapping::Reversed,
            status: HarnessVerificationStatus::Provisional,
            enabled: true,
            notes: String::new(),
        });

        let resolved = sys.resolve_hardware();
        let codes: Vec<&str> = resolved
            .harness_issues
            .iter()
            .map(|i| i.code.as_str())
            .collect();
        assert!(
            codes.contains(&"HRN001"),
            "missing provisional warning HRN001 in {codes:?}"
        );
        assert!(
            codes.contains(&"HRN005"),
            "missing power-short error HRN005 in {codes:?}"
        );
    }

    #[test]
    fn encoder_push_polarity_sw2_fallback_and_unconnected_net_filtering() {
        let reg = ComponentRegistry::with_builtins();
        let mut hw = ImportedHardware::default();
        let mk_pin = |n: &str, name: &str| ImportedPin {
            number: n.to_owned(),
            name: name.to_owned(),
            pin_type: "passive".to_owned(),
        };

        let mcu_id = ComponentId::new("kicad:u_mcu");
        hw.components.push(ImportedComponent {
            id: mcu_id.clone(),
            reference: "U1".to_owned(),
            value: "RaspberryPi_Pico".to_owned(),
            lib_id: "Somatic:RaspberryPi_Pico".to_owned(),
            footprint: "Module:RaspberryPi_Pico_Common_THT".to_owned(),
            kicad_uuid: Some("u_mcu".to_owned()),
            kicad_path: Some("u_mcu".to_owned()),
            unit_uuids: vec!["u_mcu".to_owned()],
            sheet_path: "/".to_owned(),
            definition_id: DefinitionId::new("somatic.mcu.rp2040_pico"),
            definition_override: None,
            display_name: "U1".to_owned(),
            properties: BTreeMap::new(),
            pins: vec![
                mk_pin("1", "GP0"),
                mk_pin("4", "GP2"),
                mk_pin("5", "GP3"),
                mk_pin("6", "GP4"),
                mk_pin("7", "GP5"),
                mk_pin("9", "GP6"),
                mk_pin("10", "GP7"),
            ],
            board_instance_id: None,
            local_reference: "U1".to_owned(),
        });

        let enc1_id = ComponentId::new("kicad:enc1");
        hw.components.push(ImportedComponent {
            id: enc1_id.clone(),
            reference: "ENC1".to_owned(),
            value: "PEL12T".to_owned(),
            lib_id: "majestic:Bourns_PEL12T".to_owned(),
            footprint: "Rotary_Encoder:Bourns_PEL12T".to_owned(),
            kicad_uuid: Some("enc1".to_owned()),
            kicad_path: Some("enc1".to_owned()),
            unit_uuids: vec!["enc1".to_owned()],
            sheet_path: "/".to_owned(),
            definition_id: DefinitionId::new("somatic.input.rgb_encoder"),
            definition_override: None,
            display_name: "ENC1".to_owned(),
            properties: BTreeMap::new(),
            pins: vec![
                mk_pin("6", "A"),
                mk_pin("7", "C"),
                mk_pin("8", "B"),
                mk_pin("3", "SW"),
            ],
            board_instance_id: None,
            local_reference: "ENC1".to_owned(),
        });
        let r_ser = ComponentId::new("kicad:r_ser");
        let r_pd = ComponentId::new("kicad:r_pd");
        for (rid, rref) in [(&r_ser, "R1"), (&r_pd, "R2")] {
            hw.components.push(ImportedComponent {
                id: rid.clone(),
                reference: rref.to_owned(),
                value: "10k".to_owned(),
                lib_id: "Device:R".to_owned(),
                footprint: "Resistor_SMD:R_0603".to_owned(),
                kicad_uuid: None,
                kicad_path: None,
                unit_uuids: vec![],
                sheet_path: "/".to_owned(),
                definition_id: DefinitionId::new("somatic.passive.resistor"),
                definition_override: None,
                display_name: rref.to_owned(),
                properties: BTreeMap::new(),
                pins: vec![mk_pin("1", ""), mk_pin("2", "")],
                board_instance_id: None,
                local_reference: rref.to_owned(),
            });
        }

        let enc2_id = ComponentId::new("kicad:enc2");
        hw.components.push(ImportedComponent {
            id: enc2_id.clone(),
            reference: "ENC2".to_owned(),
            value: "EC11".to_owned(),
            lib_id: "Somatic:Encoder_EC11_Switch".to_owned(),
            footprint: "Rotary_Encoder:EC11".to_owned(),
            kicad_uuid: Some("enc2".to_owned()),
            kicad_path: Some("enc2".to_owned()),
            unit_uuids: vec!["enc2".to_owned()],
            sheet_path: "/".to_owned(),
            definition_id: DefinitionId::new("somatic.input.encoder"),
            definition_override: None,
            display_name: "ENC2".to_owned(),
            properties: BTreeMap::new(),
            pins: vec![
                mk_pin("A", "A"),
                mk_pin("B", "B"),
                mk_pin("C", "C"),
                mk_pin("S1", "S1"),
                mk_pin("S2", "S2"),
            ],
            board_instance_id: None,
            local_reference: "ENC2".to_owned(),
        });

        let mk_node = |cid: &ComponentId, r: &str, p: &str, pn: &str| NetNode {
            component_id: cid.clone(),
            reference: r.to_owned(),
            pin_number: p.to_owned(),
            pin_name: pn.to_owned(),
        };
        let mk_net = |code: i32, name: &str, is_ground: bool, nodes: Vec<NetNode>| ImportedNet {
            code,
            name: name.to_owned(),
            is_power: false,
            is_ground,
            voltage_v: is_ground.then_some(0.0),
            nodes,
            provenance: NetProvenance::SchematicAuthoritative,
        };

        hw.nets = vec![
            mk_net(
                1,
                "unconnected-(U1-GPIO0-Pad1)",
                false,
                vec![mk_node(&mcu_id, "U1", "1", "GP0")],
            ),
            mk_net(
                2,
                "GND",
                true,
                vec![
                    mk_node(&enc1_id, "ENC1", "7", "C"),
                    mk_node(&enc2_id, "ENC2", "C", "C"),
                    mk_node(&enc2_id, "ENC2", "S1", "S1"),
                    mk_node(&r_pd, "R2", "2", ""),
                ],
            ),
            mk_net(
                3,
                "ENC1_A",
                false,
                vec![
                    mk_node(&mcu_id, "U1", "4", "GP2"),
                    mk_node(&enc1_id, "ENC1", "6", "A"),
                ],
            ),
            mk_net(
                4,
                "ENC1_B",
                false,
                vec![
                    mk_node(&mcu_id, "U1", "5", "GP3"),
                    mk_node(&enc1_id, "ENC1", "8", "B"),
                ],
            ),
            mk_net(
                5,
                "ENC1_SW_RAW",
                false,
                vec![
                    mk_node(&enc1_id, "ENC1", "3", "SW"),
                    mk_node(&r_ser, "R1", "1", ""),
                ],
            ),
            mk_net(
                6,
                "ENC1_SW_DIV",
                false,
                vec![
                    mk_node(&r_ser, "R1", "2", ""),
                    mk_node(&r_pd, "R2", "1", ""),
                    mk_node(&mcu_id, "U1", "6", "GP4"),
                ],
            ),
            mk_net(
                7,
                "ENC2_A",
                false,
                vec![
                    mk_node(&mcu_id, "U1", "7", "GP5"),
                    mk_node(&enc2_id, "ENC2", "A", "A"),
                ],
            ),
            mk_net(
                8,
                "ENC2_B",
                false,
                vec![
                    mk_node(&mcu_id, "U1", "9", "GP6"),
                    mk_node(&enc2_id, "ENC2", "B", "B"),
                ],
            ),
            mk_net(
                9,
                "ENC2_SW",
                false,
                vec![
                    mk_node(&mcu_id, "U1", "10", "GP7"),
                    mk_node(&enc2_id, "ENC2", "S2", "S2"),
                ],
            ),
        ];

        let derived = derive_topology(&hw, &reg);
        assert!(
            derived.mcus[0]
                .pin_usage
                .iter()
                .all(|p| !p.net_name.contains("unconnected"))
        );
        assert_eq!(derived.encoders.len(), 2);

        let e1 = derived
            .encoders
            .iter()
            .find(|e| e.reference == "ENC1")
            .unwrap();
        assert!(e1.push_switch.is_some());
        assert_eq!(e1.push_active_low, Some(false));

        let e2 = derived
            .encoders
            .iter()
            .find(|e| e.reference == "ENC2")
            .unwrap();
        assert!(e2.push_switch.is_some());
        assert_eq!(e2.push_active_low, Some(true));
    }

    #[test]
    fn spatial_led_audit_monochrome_tlc5947_composites_and_flipped_coords() {
        let reg = ComponentRegistry::with_builtins();
        let mut proj = SomaticProject::default();
        proj.runtime.device_prefs.global_brightness = 1.0;

        let design_id = BoardDesignId::new("brd_led_test");
        let inst_id = BoardInstanceId::new("inst_flipped");
        let mono_local = ComponentId::new("kicad:d1");
        let enc_local = ComponentId::new("kicad:enc1");
        let sw_local = ComponentId::new("kicad:sw1");

        let mut hw = ImportedHardware::default();
        hw.components.push(ImportedComponent {
            id: mono_local.clone(),
            reference: "D1".into(),
            value: "LED_Amber".into(),
            lib_id: "Device:LED".into(),
            footprint: "LED_SMD:LED_0805".into(),
            kicad_uuid: Some("d1".into()),
            kicad_path: Some("d1".into()),
            unit_uuids: vec!["d1".into()],
            sheet_path: "/".into(),
            definition_id: DefinitionId::new("somatic.output.led"),
            definition_override: None,
            display_name: "D1".into(),
            properties: BTreeMap::new(),
            pins: vec![],
            board_instance_id: None,
            local_reference: "D1".into(),
        });
        hw.components.push(ImportedComponent {
            id: enc_local.clone(),
            reference: "ENC1".into(),
            value: "PEL12T".into(),
            lib_id: "majestic:Bourns_PEL12T".into(),
            footprint: "Rotary_Encoder:Bourns_PEL12T".into(),
            kicad_uuid: Some("enc1".into()),
            kicad_path: Some("enc1".into()),
            unit_uuids: vec!["enc1".into()],
            sheet_path: "/".into(),
            definition_id: DefinitionId::new("somatic.input.rgb_encoder"),
            definition_override: None,
            display_name: "ENC1".into(),
            properties: BTreeMap::new(),
            pins: vec![],
            board_instance_id: None,
            local_reference: "ENC1".into(),
        });
        hw.components.push(ImportedComponent {
            id: sw_local.clone(),
            reference: "SW1".into(),
            value: "SW".into(),
            lib_id: "Somatic:Button_Tactile".into(),
            footprint: "Button_Switch_THT:SW_PUSH-12mm".into(),
            kicad_uuid: Some("sw1".into()),
            kicad_path: Some("sw1".into()),
            unit_uuids: vec!["sw1".into()],
            sheet_path: "/".into(),
            definition_id: DefinitionId::new("somatic.input.button"),
            definition_override: None,
            display_name: "SW1".into(),
            properties: BTreeMap::new(),
            pins: vec![],
            board_instance_id: None,
            local_reference: "SW1".into(),
        });

        let tpl = PcbBoardTemplate {
            id: AssemblyId::new("pcb_test"),
            name: "test".into(),
            source_path: "test.kicad_pcb".into(),
            local_offset_mm: Vec2Mm::ZERO,
            local_rotation_deg: 0.0,
            board_size_mm: Vec2Mm::new(100.0, 50.0),
            outline_segments_mm: vec![],
            mounting_holes: vec![],
            footprints: vec![
                PcbFootprintPlacement {
                    reference: "D1".into(),
                    kicad_path: Some("d1".into()),
                    local_pos_mm: Vec2Mm::new(20.0, 10.0),
                    local_rot_deg: 0.0,
                    layer: PcbLayer::Front,
                },
                PcbFootprintPlacement {
                    reference: "ENC1".into(),
                    kicad_path: Some("enc1".into()),
                    local_pos_mm: Vec2Mm::new(70.0, 25.0),
                    local_rot_deg: 0.0,
                    layer: PcbLayer::Front,
                },
                PcbFootprintPlacement {
                    reference: "SW1".into(),
                    kicad_path: Some("sw1".into()),
                    local_pos_mm: Vec2Mm::new(20.0, 10.0),
                    local_rot_deg: 0.0,
                    layer: PcbLayer::Front,
                },
            ],
        };

        proj.system.designs.push(BoardDesign {
            id: design_id.clone(),
            name: "test".into(),
            hardware: hw,
            pcb_templates: vec![tpl.clone()],
        });
        proj.system.instances.push(BoardInstance {
            id: inst_id.clone(),
            name: "flipped".into(),
            design_id: design_id.clone(),
            enabled: true,
            origin_mm: Vec2Mm::new(10.0, 10.0),
            rotation_deg: 0.0,
            orientation: BoardOrientation::BottomUpFlipX,
            visible: true,
            locked: false,
        });
        let pplan = plan_pcb_import(&proj, &design_id, tpl, &reg);
        apply_pcb_import(&mut proj, pplan, true);

        let d1_id = ComponentId::board_qualified(&inst_id, &mono_local);
        let enc_id = ComponentId::board_qualified(&inst_id, &enc_local);
        let sw_id = ComponentId::board_qualified(&inst_id, &sw_local);

        let d1_pos = proj.layout.placement(&d1_id).unwrap().position_mm;
        assert!((d1_pos.x - 90.0).abs() < 0.01);

        let resolved_hw = proj.resolve_hardware().hardware;
        proj.layout.create_composite_from_electrical(
            &[sw_id.clone(), d1_id.clone()],
            "LitBtn",
            &resolved_hw,
            &reg,
        );
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: sw_id.clone(),
            slot_id: "switch".into(),
            layer_id: LayerId::new("layer_main"),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 60,
                velocity: 127,
                mode: TriggerMode::Momentary,
            },
            feedback: Some(FeedbackRule {
                enabled: true,
                source: FeedbackSource::IncomingMidiNote {
                    channel: 1,
                    note: 60,
                },
                target_mode: FeedbackTargetMode::LedBrightness,
                on_color: [255, 255, 255],
                off_color: [0, 0, 0],
            }),
        });

        proj.runtime.effects = vec![SpatialLedEffect {
            id: EffectId::new("fx_blue"),
            name: "Solid Blue".into(),
            enabled: true,
            kind: SpatialEffectKind::SolidColor,
            palette: vec![ColorStop {
                position: 0.0,
                color: [0, 0, 255],
            }],
            blend_mode: BlendMode::Alpha,
            opacity: 1.0,
            target_group: None,
            trigger: EffectTrigger::Continuous,
        }];

        let mut derived = DerivedTopology::default();
        derived.pwm_led_drivers.push(DerivedPwmLedDriver {
            id: "tlc5947_chain_1".into(),
            model: "TLC5947".into(),
            mcu_id: ComponentId::new("mcu"),
            mcu_ref: "U1".into(),
            data_pin: "GP21".into(),
            clock_pin: "GP14".into(),
            latch_pin: "GP18".into(),
            blank_pin: Some("GP19".into()),
            iref_resistor_ref: Some("R33".into()),
            chip_refs: vec!["U3".into()],
            outputs: vec![
                DerivedPwmOutput {
                    channel: 0,
                    chip_ref: "U3".into(),
                    component_id: enc_id.clone(),
                    reference: "ENC1".into(),
                    channel_label: Some("B".into()),
                },
                DerivedPwmOutput {
                    channel: 1,
                    chip_ref: "U3".into(),
                    component_id: enc_id.clone(),
                    reference: "ENC1".into(),
                    channel_label: Some("G".into()),
                },
                DerivedPwmOutput {
                    channel: 2,
                    chip_ref: "U3".into(),
                    component_id: enc_id.clone(),
                    reference: "ENC1".into(),
                    channel_label: Some("R".into()),
                },
            ],
            via_unverified_harness: false,
        });

        let mut engine = ControllerEngine::new(LayerId::new("layer_main"));
        let led_state = SpatialLedRuntimeState::default();
        let eval = SpatialLedEngine::evaluate_with_topology(
            &proj,
            Some(&derived),
            &reg,
            &led_state,
            &engine,
        );

        let enc_led = eval.iter().find(|e| e.component_id == enc_id).unwrap();
        assert_eq!(
            enc_led.hardware_address,
            EvaluatedLedAddress::PwmRgbChannels {
                driver_id: "tlc5947_chain_1".into(),
                chip_ref: "U3".into(),
                r_channel: 2,
                g_channel: 1,
                b_channel: 0,
            }
        );
        assert_eq!(enc_led.pwm_12bit, [0, 0, 4095]);

        let mono_led = eval.iter().find(|e| e.component_id == d1_id).unwrap();
        assert_eq!(mono_led.color_mode, LedColorMode::Monochrome);
        assert!(mono_led.mono_level > 0.08 && mono_led.mono_level < 0.16);

        engine.process_event(
            &proj,
            &reg,
            HardwareEvent::IncomingMidi(EngineMidiEvent::NoteOn {
                channel: 1,
                note: 60,
                velocity: 127,
            }),
        );
        let eval_after = SpatialLedEngine::evaluate_with_topology(
            &proj,
            Some(&derived),
            &reg,
            &led_state,
            &engine,
        );
        let mono_lit = eval_after.iter().find(|e| e.component_id == d1_id).unwrap();
        assert!(mono_lit.mono_level > 0.95);
    }

    #[test]
    fn engine_release_all_inputs_prevents_stuck_notes() {
        let reg = ComponentRegistry::with_builtins();
        let mut proj = SomaticProject::default();
        let sw1 = ComponentId::new("v_sw1");
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: sw1.clone(),
            slot_id: "switch".into(),
            layer_id: LayerId::new("layer_main"),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 2,
                note: 48,
                velocity: 110,
                mode: TriggerMode::Momentary,
            },
            feedback: None,
        });
        let mut engine = ControllerEngine::new(LayerId::new("layer_main"));
        let on = engine.process_event(
            &proj,
            &reg,
            HardwareEvent::DigitalChange {
                component_id: sw1,
                slot_id: "switch".into(),
                pressed: true,
            },
        );
        assert!(
            on.contains(&ControllerOutput::Midi(EngineMidiEvent::NoteOn {
                channel: 2,
                note: 48,
                velocity: 110,
            }))
        );
        assert_eq!(engine.active_note_count(), 1);

        let released = engine.release_all_inputs();
        assert!(
            released.contains(&ControllerOutput::Midi(EngineMidiEvent::NoteOff {
                channel: 2,
                note: 48,
                velocity: 0,
            }))
        );
        assert_eq!(engine.active_note_count(), 0);
    }
}
