pub mod behaviour;
pub mod example_project;
pub mod geometry;
pub mod history;
pub mod ids;
pub mod layout;
pub mod library;
pub mod project;
pub mod runtime;
pub mod spatial_led;
pub mod topology;
pub mod validation;

pub use behaviour::*;
pub use example_project::build_example_somatic_m1;
pub use geometry::*;
pub use history::History;
pub use ids::*;
pub use layout::*;
pub use library::*;
pub use project::*;
pub use runtime::*;
pub use spatial_led::*;
pub use topology::*;
pub use validation::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_project_validates_with_zero_errors() {
        let project = build_example_somatic_m1();
        let registry = ComponentRegistry::with_builtins();
        let report = validate_project(&project, &registry);
        assert!(
            report.is_valid(),
            "Expected zero validation errors, got: {:#?}",
            report.diagnostics
        );
        assert_eq!(
            report.warning_count(),
            0,
            "Expected zero warnings in reference design, got: {:#?}",
            report.diagnostics
        );
    }

    #[test]
    fn project_serialization_roundtrip_and_version_check() {
        let project = build_example_somatic_m1();
        let json = project.to_json_pretty().expect("serialize project");
        let loaded = SomaticProject::from_json_str(&json).expect("deserialize project");
        assert_eq!(project, loaded);

        let bad_version = json.replace("\"1.0.0\"", "\"2.0.0\"");
        let err = SomaticProject::from_json_str(&bad_version).unwrap_err();
        assert!(matches!(err, ProjectError::UnsupportedVersion { .. }));
    }

    #[test]
    fn layout_align_distribute_group_and_duplicate() {
        let registry = ComponentRegistry::with_builtins();
        let mut layout = PhysicalLayout::default();
        let def_btn = DefinitionId::new("somatic.btn.tactile_12mm");
        let a = layout.add_component(def_btn.clone(), "B1", Vec2Mm::new(20.0, 20.0));
        let b = layout.add_component(def_btn.clone(), "B2", Vec2Mm::new(50.0, 35.0));
        let c = layout.add_component(def_btn, "B3", Vec2Mm::new(110.0, 50.0));

        layout.align_components(
            &[a.clone(), b.clone(), c.clone()],
            AlignMode::Top,
            &registry,
        );
        assert!((layout.component(&a).unwrap().position_mm.y - 20.0).abs() < 0.01);
        assert!((layout.component(&b).unwrap().position_mm.y - 20.0).abs() < 0.01);
        assert!((layout.component(&c).unwrap().position_mm.y - 20.0).abs() < 0.01);

        layout.distribute_components(
            &[a.clone(), b.clone(), c.clone()],
            DistributeAxis::Horizontal,
            &registry,
        );
        assert!((layout.component(&b).unwrap().position_mm.x - 65.0).abs() < 0.01);

        let gid = layout
            .group_components(&[a.clone(), b.clone()], "Buttons")
            .unwrap();
        assert_eq!(layout.component(&a).unwrap().group_id, Some(gid.clone()));
        assert_eq!(layout.component(&b).unwrap().group_id, Some(gid));

        let dupes = layout.duplicate_components(std::slice::from_ref(&a), Vec2Mm::new(0.0, 15.0));
        assert_eq!(dupes.len(), 1);
        assert!((layout.component(&dupes[0]).unwrap().position_mm.y - 35.0).abs() < 0.01);
    }

    #[test]
    fn create_reusable_composite_from_selection() {
        let registry = ComponentRegistry::with_builtins();
        let mut layout = PhysicalLayout::default();
        let a = layout.add_component(
            DefinitionId::new("somatic.btn.tactile_12mm"),
            "SW1",
            Vec2Mm::new(40.0, 40.0),
        );
        let b = layout.add_component(
            DefinitionId::new("somatic.led.ws2812b"),
            "LED1",
            Vec2Mm::new(40.0, 30.0),
        );

        let composite = layout
            .create_composite_from_selection(&[a, b], "Status Key", &registry)
            .expect("composite creation");
        assert!(composite.is_composite());
        assert_eq!(composite.composite_members.len(), 2);
        assert_eq!(composite.footprint.led_emitters.len(), 1);
        assert!(composite.has_midi_capabilities());
    }

    #[test]
    fn validation_catches_pin_conflict_and_adc_mismatch() {
        let registry = ComponentRegistry::with_builtins();
        let mut project = SomaticProject::default();
        let hw_mcu = HardwareNodeId::new("mcu");
        project.topology.nodes.push(HardwareNode::rp2040(
            hw_mcu.clone(),
            "RP2040",
            None,
            [0.0, 0.0],
        ));

        let pot = project.layout.add_component(
            DefinitionId::new("somatic.pot.rotary_16mm"),
            "POT1",
            Vec2Mm::new(40.0, 40.0),
        );
        let btn = project.layout.add_component(
            DefinitionId::new("somatic.btn.tactile_12mm"),
            "BTN1",
            Vec2Mm::new(80.0, 40.0),
        );

        // Wire analog pot to non-ADC pin GP2, and also assign BTN1 to GP2 (pin conflict)
        project.topology.pin_assignments.push(PinAssignment {
            id: "pa1".to_owned(),
            component_id: pot,
            terminal: "WIPER".to_owned(),
            target_node: hw_mcu.clone(),
            target_pin: "GP2".to_owned(),
            electrical: ElectricalConfig::default(),
        });
        project.topology.pin_assignments.push(PinAssignment {
            id: "pa2".to_owned(),
            component_id: btn,
            terminal: "SIG".to_owned(),
            target_node: hw_mcu,
            target_pin: "GP2".to_owned(),
            electrical: ElectricalConfig::default(),
        });

        let report = validate_project(&project, &registry);
        assert!(report.diagnostics.iter().any(|d| d.code == "TOP004"));
        assert!(report.diagnostics.iter().any(|d| d.code == "TOP010"));
    }

    #[test]
    fn spatial_led_engine_evaluates_emitters_and_ripples() {
        let project = build_example_somatic_m1();
        let registry = ComponentRegistry::with_builtins();
        let mut state = SpatialLedRuntimeState::default();

        let initial = SpatialLedEngine::evaluate(&project, &registry, &state);
        // 4 encoders * 4 halo LEDs + 8 pads + 4 buttons = 28 emitters
        assert_eq!(initial.len(), 28);

        // Trigger a ripple at PAD_01 and advance slightly
        state.push_trigger(Vec2Mm::new(28.0, 76.0), 1.0, None, None);
        state.advance(0.15);
        let after = SpatialLedEngine::evaluate(&project, &registry, &state);
        assert_eq!(after.len(), 28);
        assert!(after.iter().any(|led| led.intensity > 0.2));
    }

    #[test]
    fn undo_redo_history_with_transactions() {
        let mut hist = History::new(32);
        let mut val = 10i32;

        hist.begin_transaction("Drag", val);
        val += 5;
        val += 7;
        hist.commit_transaction(&val);

        assert!(hist.can_undo());
        assert_eq!(hist.undo_label(), Some("Drag"));

        val = hist.undo(val).unwrap();
        assert_eq!(val, 10);
        assert!(hist.can_redo());

        val = hist.redo(val).unwrap();
        assert_eq!(val, 22);
    }

    #[test]
    fn cascading_delete_scrubs_topology_behaviour_and_runtime_refs() {
        let mut project = build_example_somatic_m1();
        let target = ComponentId::new("cmp_pad_01");
        assert!(project.layout.component(&target).is_some());
        assert!(project.topology.is_component_wired(&target));
        assert!(
            project
                .behaviour
                .bindings
                .iter()
                .any(|b| b.component_id == target)
        );

        project.delete_components(std::slice::from_ref(&target));

        assert!(project.layout.component(&target).is_none());
        assert!(!project.topology.is_component_wired(&target));
        assert!(
            !project
                .behaviour
                .bindings
                .iter()
                .any(|b| b.component_id == target)
        );
    }

    #[test]
    fn behaviour_layer_and_modifier_fallback_resolution() {
        let project = build_example_somatic_m1();
        let enc = ComponentId::new("cmp_enc_01");
        let l_main = LayerId::new("layer_main");
        let l_perform = LayerId::new("layer_perform");
        let l_fx = LayerId::new("layer_fx");
        let m_shift = ModifierId::new("mod_shift");

        // Exact modifier override on Main
        let b_shift = project
            .behaviour
            .resolve_binding(&enc, "rotary", &l_main, Some(&m_shift))
            .unwrap();
        assert!(matches!(
            b_shift.action,
            MidiAction::ControlChange { cc: 48, .. }
        ));

        // Exact layer override on FX
        let b_fx = project
            .behaviour
            .resolve_binding(&enc, "rotary", &l_fx, None)
            .unwrap();
        assert!(matches!(
            b_fx.action,
            MidiAction::ControlChange { cc: 70, .. }
        ));

        // Perform layer has no encoder override -> falls back to Main layer CC 16
        let b_perf = project
            .behaviour
            .resolve_binding(&enc, "rotary", &l_perform, None)
            .unwrap();
        assert!(matches!(
            b_perf.action,
            MidiAction::ControlChange { cc: 16, .. }
        ));
    }
}
