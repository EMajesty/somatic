pub mod behaviour;
pub mod derivation;
pub mod engine;
pub mod geometry;
pub mod hardware;
pub mod history;
pub mod ids;
pub mod layout;
pub mod library;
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

    #[test]
    fn reimport_preserves_layout_and_behaviour_across_reference_rename() {
        let reg = ComponentRegistry::with_builtins();
        let mut proj = SomaticProject::default();
        let stable_id = ComponentId::new("kicad:11111111-2222-3333-4444-555555555555");

        proj.hardware.components.push(ImportedComponent {
            id: stable_id.clone(),
            kicad_uuid: Some("11111111-2222-3333-4444-555555555555".to_owned()),
            kicad_path: Some("/11111111-2222-3333-4444-555555555555".to_owned()),
            unit_uuids: vec![],
            sheet_path: "/".to_owned(),
            reference: "SW1".to_owned(),
            value: "SW_Push".to_owned(),
            lib_id: "Switch:SW_Push".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new("somatic.input.button"),
            definition_override: None,
            display_name: "PLAY".to_owned(),
        });
        proj.layout
            .place_imported_component(stable_id.clone(), Vec2Mm::new(45.0, 30.0));
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: stable_id.clone(),
            slot_id: "switch".to_owned(),
            layer_id: LayerId::new("layer_main"),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 94,
                velocity: 127,
                mode: TriggerMode::Toggle,
            },
            feedback: None,
        });

        // Reimport where SW1 was renamed to SW_PLAY in KiCad (same UUID!) + SW2 added
        let mut incoming = ImportedHardware::default();
        incoming.components.push(ImportedComponent {
            id: stable_id.clone(),
            kicad_uuid: Some("11111111-2222-3333-4444-555555555555".to_owned()),
            kicad_path: Some("/11111111-2222-3333-4444-555555555555".to_owned()),
            unit_uuids: vec![],
            sheet_path: "/".to_owned(),
            reference: "SW_PLAY".to_owned(),
            value: "SW_Push".to_owned(),
            lib_id: "Switch:SW_Push".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new("somatic.input.button"),
            definition_override: None,
            display_name: "SW_PLAY".to_owned(),
        });
        incoming.components.push(ImportedComponent {
            id: ComponentId::new("kicad:aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
            kicad_uuid: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_owned()),
            kicad_path: Some("/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_owned()),
            unit_uuids: vec![],
            sheet_path: "/".to_owned(),
            reference: "SW2".to_owned(),
            value: "SW_Push".to_owned(),
            lib_id: "Switch:SW_Push".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new("somatic.input.button"),
            definition_override: None,
            display_name: "SW2".to_owned(),
        });

        let plan = plan_schematic_reimport(&proj, incoming, &reg);
        assert!(!plan.has_blocking_conflicts());
        assert_eq!(plan.added.len(), 1);
        assert_eq!(plan.updated.len(), 1);
        assert!(plan.replaced.is_empty());
        assert!(plan.updated[0].preserved_placement);
        assert_eq!(plan.updated[0].preserved_bindings, 1);
        assert!(plan.removed.is_empty());

        apply_schematic_reimport(&mut proj, plan);
        assert_eq!(
            proj.layout.placement(&stable_id).unwrap().position_mm,
            Vec2Mm::new(45.0, 30.0)
        );
        assert_eq!(proj.behaviour.bindings.len(), 1);
        assert_eq!(
            proj.hardware.component(&stable_id).unwrap().reference,
            "SW_PLAY"
        );
        assert_eq!(
            proj.hardware.component(&stable_id).unwrap().display_name,
            "PLAY"
        );
    }

    #[test]
    fn reimport_flags_replaced_component_and_duplicate_conflicts() {
        let reg = ComponentRegistry::with_builtins();
        let mut proj = SomaticProject::default();
        let id1 = ComponentId::new("custom:slot_a");
        proj.hardware.components.push(ImportedComponent {
            id: id1.clone(),
            kicad_uuid: Some("aaa".to_owned()),
            kicad_path: Some("/aaa".to_owned()),
            unit_uuids: vec![],
            sheet_path: "/".to_owned(),
            reference: "SW1".to_owned(),
            value: "SW_Push".to_owned(),
            lib_id: "Switch:SW_Push".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new("somatic.input.button"),
            definition_override: None,
            display_name: "SW1".to_owned(),
        });
        proj.behaviour.upsert_binding(ComponentBinding {
            component_id: id1.clone(),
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

        // Replace SW1 with a potentiometer at the same stable ID + introduce a duplicate reference
        let mut incoming = ImportedHardware::default();
        incoming.components.push(ImportedComponent {
            id: id1.clone(),
            kicad_uuid: Some("aaa".to_owned()),
            kicad_path: Some("/aaa".to_owned()),
            unit_uuids: vec![],
            sheet_path: "/".to_owned(),
            reference: "RV1".to_owned(),
            value: "10k".to_owned(),
            lib_id: "Device:R_Potentiometer".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new("somatic.input.potentiometer"),
            definition_override: None,
            display_name: "RV1".to_owned(),
        });
        incoming.components.push(ImportedComponent {
            id: ComponentId::new("kicad:bbb"),
            kicad_uuid: Some("bbb".to_owned()),
            kicad_path: Some("/bbb".to_owned()),
            unit_uuids: vec![],
            sheet_path: "/".to_owned(),
            reference: "RV1".to_owned(), // duplicate reference!
            value: "10k".to_owned(),
            lib_id: "Device:R_Potentiometer".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new("somatic.input.potentiometer"),
            definition_override: None,
            display_name: "RV1".to_owned(),
        });

        let plan = plan_schematic_reimport(&proj, incoming, &reg);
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
        // Two repeated hierarchical sheet instances sharing the same leaf symbol UUID!
        let c1 = ComponentId::new("kicad:sheet1/leaf-uuid");
        let c2 = ComponentId::new("kicad:sheet2/leaf-uuid");
        proj.hardware.components.push(ImportedComponent {
            id: c1.clone(),
            kicad_uuid: Some("leaf-uuid".to_owned()),
            kicad_path: Some("/sheet1/leaf-uuid".to_owned()),
            unit_uuids: vec![],
            sheet_path: "/Channel_1/".to_owned(),
            reference: "SW101".to_owned(),
            value: "SW_Push".to_owned(),
            lib_id: "Switch:SW_Push".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new("somatic.input.button"),
            definition_override: None,
            display_name: "SW101".to_owned(),
        });
        proj.hardware.components.push(ImportedComponent {
            id: c2.clone(),
            kicad_uuid: Some("leaf-uuid".to_owned()),
            kicad_path: Some("/sheet2/leaf-uuid".to_owned()),
            unit_uuids: vec![],
            sheet_path: "/Channel_2/".to_owned(),
            reference: "SW201".to_owned(),
            value: "SW_Push".to_owned(),
            lib_id: "Switch:SW_Push".to_owned(),
            footprint: String::new(),
            properties: BTreeMap::new(),
            pins: vec![],
            definition_id: DefinitionId::new("somatic.input.button"),
            definition_override: None,
            display_name: "SW201".to_owned(),
        });

        let assembly = PcbAssembly {
            id: AssemblyId::new("pcb_main"),
            name: "Main".to_owned(),
            source_path: "main.kicad_pcb".to_owned(),
            origin_mm: Vec2Mm::new(0.0, 0.0),
            rotation_deg: 0.0,
            board_size_mm: Vec2Mm::new(100.0, 80.0),
            outline_segments_mm: vec![],
            mounting_holes: vec![],
            visible: true,
            locked: false,
        };

        let footprints = vec![
            // Exact hierarchical path matches SW101 cleanly
            PcbFootprintPlacement {
                reference: "SW101".to_owned(),
                kicad_path: Some("/sheet1/leaf-uuid".to_owned()),
                local_pos_mm: Vec2Mm::new(20.0, 20.0),
                local_rot_deg: 0.0,
            },
            // Duplicate footprint claiming SW101 again -> flagged as duplicate
            PcbFootprintPlacement {
                reference: "SW101_DUP".to_owned(),
                kicad_path: Some("/sheet1/leaf-uuid".to_owned()),
                local_pos_mm: Vec2Mm::new(25.0, 20.0),
                local_rot_deg: 0.0,
            },
            // Ambiguous leaf-only UUID shared by both sheets -> rejected explicitly!
            PcbFootprintPlacement {
                reference: "SW_AMBIG".to_owned(),
                kicad_path: Some("/leaf-uuid".to_owned()),
                local_pos_mm: Vec2Mm::new(40.0, 20.0),
                local_rot_deg: 0.0,
            },
        ];

        let plan = plan_pcb_import(&proj, assembly, &footprints, &reg);
        assert_eq!(plan.matched.len(), 1);
        assert_eq!(plan.matched[0].component_id, c1);
        assert_eq!(plan.duplicate_footprints.len(), 1);
        assert_eq!(plan.ambiguous_matches.len(), 1);
        assert_eq!(plan.ambiguous_matches[0].footprint_ref, "SW_AMBIG");
    }
}
