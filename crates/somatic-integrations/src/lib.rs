pub mod firmware;
pub mod ir;
pub mod live;

pub use firmware::*;
pub use ir::*;
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    use somatic_core::{ComponentId, ComponentRegistry};
    use somatic_kicad::{build_kicad_example_project, build_modular_example_project};

    #[test]
    fn compiles_kicad_example_into_neutral_controller_ir() {
        let reg = ComponentRegistry::with_builtins();
        let project = build_kicad_example_project(&reg);

        let (ir, report) = ControllerIr::compile(&project, &reg, false).expect("compile IR");
        assert!(report.is_valid());
        assert_eq!(ir.led_map.len(), 4);
        assert_eq!(ir.board_design_count, 1);
        assert_eq!(ir.board_instance_count, 1);
        assert_eq!(ir.derived_hardware.mcus.len(), 1);
        assert_eq!(ir.derived_hardware.encoders.len(), 2);
        assert_eq!(ir.derived_hardware.matrices.len(), 1);
        assert_eq!(ir.derived_hardware.multiplexers.len(), 1);
        assert_eq!(ir.derived_hardware.pwm_led_drivers.len(), 1);

        let backend = NeutralIrExportBackend;
        let files = backend.generate(&ir).expect("generate IR artifacts");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].relative_path, "controller_ir.json");
        assert!(
            files[1]
                .content
                .contains("Addressable LED Chains: 1 (4 pixels)")
        );
        assert!(files[1].content.contains("Switch Matrices: 1"));
        assert!(files[1].content.contains("Analog Multiplexers: 1"));
        assert!(files[1].content.contains("PWM LED Drivers: 1"));
    }

    #[test]
    fn compiles_modular_multi_board_example_into_neutral_controller_ir() {
        let reg = ComponentRegistry::with_builtins();
        let project = build_modular_example_project(&reg);

        let (ir, report) = ControllerIr::compile(&project, &reg, false).expect("compile IR");
        assert!(report.is_valid());
        assert_eq!(ir.board_design_count, 3);
        assert_eq!(ir.board_instance_count, 4);
        assert_eq!(ir.harness_link_count, 3);
        assert_eq!(ir.unverified_harness_count, 0);
        assert_eq!(ir.led_map.len(), 8);
        assert_eq!(ir.derived_hardware.shift_chains.len(), 3);
        assert_eq!(ir.derived_hardware.pwm_led_drivers.len(), 1);
        assert_eq!(ir.derived_hardware.encoders.len(), 2);
    }

    #[test]
    fn hardware_learn_session_transitions_cleanly() {
        let mut session = HardwareLearnSession::default();
        assert_eq!(session.state, HardwareLearnState::Idle);

        session.start_listening(ComponentId::new("kicad:20000000"), "switch");
        assert!(session.feed_event(HardwareLearnEvent::MidiActivity {
            channel: 1,
            summary: "Note 94 vel 127".to_owned(),
        }));
        assert!(matches!(session.state, HardwareLearnState::Captured { .. }));

        session.cancel();
        assert_eq!(session.state, HardwareLearnState::Idle);
    }
}
