pub mod cad;
pub mod firmware;
pub mod ir;
pub mod live;

pub use cad::*;
pub use firmware::*;
pub use ir::*;
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    use somatic_core::{ComponentId, ComponentRegistry, build_example_somatic_m1};

    #[test]
    fn compiles_example_project_into_neutral_controller_ir() {
        let project = build_example_somatic_m1();
        let registry = ComponentRegistry::with_builtins();

        let (ir, report) = ControllerIr::compile(&project, &registry, false).expect("compile IR");
        assert!(report.is_valid());
        assert_eq!(ir.led_map.len(), 28);
        assert_eq!(ir.hardware_nodes.len(), 3);

        let backend = NeutralIrExportBackend;
        let files = backend.generate(&ir).expect("generate artifacts");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].relative_path, "controller_ir.json");
        assert!(files[0].content.contains("Somatic M1"));
    }

    #[test]
    fn hardware_learn_session_transitions_cleanly() {
        let mut session = HardwareLearnSession::default();
        assert_eq!(session.state, HardwareLearnState::Idle);

        session.start_listening(ComponentId::new("cmp_pad_01"), "fsr");
        let captured = session.feed_event(HardwareLearnEvent::MidiActivity {
            channel: 10,
            summary: "Note 36 vel 112".to_owned(),
        });
        assert!(captured);
        assert!(matches!(session.state, HardwareLearnState::Captured { .. }));

        session.cancel();
        assert_eq!(session.state, HardwareLearnState::Idle);
    }

    #[test]
    fn kicad_importer_validates_sexpr_header() {
        let dir = std::env::temp_dir();
        let pcb_path = dir.join("somatic_test_board.kicad_pcb");
        std::fs::write(
            &pcb_path,
            "(kicad_pcb (version 20240108) (footprint \"Button:SW_Tactile\") (footprint \"LED:WS2812B\"))",
        )
        .expect("write temp kicad_pcb");

        let importer = KiCadImporter;
        let preview = importer
            .preview_import(&pcb_path)
            .expect("preview kicad_pcb");
        assert_eq!(preview.source_format, CadSourceFormat::KiCadPcb);
        assert!(preview.notes[0].contains("2 footprints"));

        let _ = std::fs::remove_file(&pcb_path);
    }
}
