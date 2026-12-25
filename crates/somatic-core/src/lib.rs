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
}
