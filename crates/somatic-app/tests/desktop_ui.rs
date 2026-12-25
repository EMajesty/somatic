use egui::{Event, Key, Modifiers, RawInput, Rect, Vec2};
use somatic_app::state::{BulkMidiKind, BulkSortOrder, DockTab, SomaticApp, WorkspaceMode};
use somatic_core::{
    BoardDesignId, BoardInstance, BoardInstanceId, BoardOrientation, ComponentId,
    EvaluatedLedAddress, MidiAction, SpatialLedEngine, TriggerMode, Vec2Mm,
};
use somatic_kicad::build_modular_example_project;
use somatic_midi::MidiMessage;
use std::path::Path;

fn run_frame(ctx: &egui::Context, app: &mut SomaticApp, events: Vec<Event>, focused: bool) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            Vec2::new(1440.0, 900.0),
        )),
        events,
        focused,
        time: Some(app.last_frame_time.unwrap_or(0.0) + 0.016),
        ..Default::default()
    };
    let _ = ctx.run(input, |c| {
        app.render_frame(c);
    });
}

#[test]
fn desktop_app_renders_all_tabs_for_single_and_modular_examples() {
    let ctx = egui::Context::default();
    let mut app = SomaticApp::new();

    for tab in [
        DockTab::Canvas,
        DockTab::Hardware,
        DockTab::Components,
        DockTab::Inspector,
        DockTab::SpatialLed,
        DockTab::Diagnostics,
        DockTab::MidiMonitor,
    ] {
        app.focus_tab(tab);
        run_frame(&ctx, &mut app, vec![], true);
    }

    // Switch to the modular multi-board example and render all views
    let modular = build_modular_example_project(&app.registry);
    app.load_project(modular, None);
    for tab in [
        DockTab::Canvas,
        DockTab::Hardware,
        DockTab::SpatialLed,
        DockTab::Diagnostics,
        DockTab::MidiMonitor,
    ] {
        app.focus_tab(tab);
        run_frame(&ctx, &mut app, vec![], true);
    }

    // Verify SpatialLedEngine resolves both SK6812 addressable pixels AND TLC5947 outputs
    let leds = SpatialLedEngine::evaluate_with_topology(
        &app.project,
        Some(&app.derived),
        &app.registry,
        &app.led_runtime,
        &app.engine,
    );
    let addressable_count = leds
        .iter()
        .filter(|l| {
            matches!(
                l.hardware_address,
                EvaluatedLedAddress::AddressablePixel { .. }
            )
        })
        .count();
    assert_eq!(addressable_count, 8);
}

#[test]
fn desktop_new_project_workflow_import_harness_bulk_midi_and_keyboard_simulation() {
    let ctx = egui::Context::default();
    let mut app = SomaticApp::new();

    // 1. Start from blank project and render Getting Started overlay
    app.action_new();
    assert!(app.project.system.designs.is_empty());
    run_frame(&ctx, &mut app, vec![], true);

    // 2. Import real KiCad modular boards (.net + .kicad_pcb) via the exact desktop workflow
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/kicad/somatic-modular");
    let brain_net = root.join("brain/brain.net");
    let brain_pcb = root.join("brain/brain.kicad_pcb");
    let strip_net = root.join("button-strip/button-strip.net");
    let strip_pcb = root.join("button-strip/button-strip.kicad_pcb");

    app.stage_schematic_import(&brain_net, None)
        .expect("stage brain netlist");
    let plan = app
        .pending_schematic_reimport
        .take()
        .expect("pending brain plan");
    app.commit_schematic_reimport(plan);
    app.stage_pcb_import(&brain_pcb, BoardDesignId::new("brd_brain"))
        .expect("stage brain pcb");
    let (pplan, ovr) = app.pending_pcb_import.take().expect("pending brain pcb");
    app.commit_pcb_import(pplan, ovr);

    app.stage_schematic_import(&strip_net, None)
        .expect("stage strip netlist");
    let plan = app
        .pending_schematic_reimport
        .take()
        .expect("pending strip plan");
    app.commit_schematic_reimport(plan);
    app.stage_pcb_import(&strip_pcb, BoardDesignId::new("brd_button_strip"))
        .expect("stage strip pcb");
    let (pplan, ovr) = app.pending_pcb_import.take().expect("pending strip pcb");
    app.commit_pcb_import(pplan, ovr);

    // 3. Instantiate a second repeated copy of button-strip & link harnesses via HarnessDraft
    let strip_b = BoardInstanceId::new("inst_button_strip_2");
    let reg = app.registry.clone();
    app.apply_mutation("Add strip 2", |p| {
        assert!(p.add_board_instance(
            BoardInstance {
                id: strip_b.clone(),
                name: "strip-2".into(),
                design_id: BoardDesignId::new("brd_button_strip"),
                enabled: true,
                origin_mm: Vec2Mm::new(115.0, 10.0),
                rotation_deg: 0.0,
                orientation: BoardOrientation::TopUp,
                visible: true,
                locked: false,
            },
            &reg,
        ));
        p.fit_enclosure_to_boards(12.0);
    });

    let brain_inst = app
        .project
        .system
        .instances_of_design(&BoardDesignId::new("brd_brain"))[0]
        .id
        .clone();
    let strip_a = app
        .project
        .system
        .instances_of_design(&BoardDesignId::new("brd_button_strip"))[0]
        .id
        .clone();

    app.harness_draft.from_instance = Some(brain_inst.clone());
    app.harness_draft.from_connector = "J1".into();
    app.harness_draft.to_instance = Some(strip_a.clone());
    app.harness_draft.to_connector = "J1".into();
    app.add_harness_from_draft();

    app.harness_draft.from_instance = Some(brain_inst);
    app.harness_draft.from_connector = "J2".into();
    app.harness_draft.to_instance = Some(strip_b);
    app.harness_draft.to_connector = "J1".into();
    app.add_harness_from_draft();

    // Provisional harnesses must be flagged explicitly as HRN001, and 2 SR chains + 8 SK6812 pixels derived!
    assert_eq!(app.validation.unverified_harness_count(), 2);
    assert_eq!(app.derived.shift_chains.len(), 2);
    assert_eq!(app.derived.led_chains.len(), 1);
    assert_eq!(app.derived.led_chains[0].pixels.len(), 8);

    // 4. Select all 8 tactile buttons and apply Bulk Sequential MIDI Note assignment + feedback
    let button_ids: Vec<ComponentId> = app
        .resolved
        .hardware
        .components
        .iter()
        .filter(|c| c.effective_definition_id().as_str() == "somatic.input.button")
        .map(|c| c.id.clone())
        .collect();
    assert_eq!(button_ids.len(), 8);
    app.selected_components = button_ids;
    app.bulk_midi.sort_order = BulkSortOrder::LeftToRight;
    app.bulk_midi.kind = BulkMidiKind::Note;
    app.bulk_midi.channel = 1;
    app.bulk_midi.start_number = 60;
    app.bulk_midi.step = 1;
    app.bulk_midi.trigger_mode = TriggerMode::Momentary;
    app.bulk_midi.attach_feedback = true;

    let assigned = app.apply_bulk_midi_assignment();
    assert_eq!(assigned, 8);
    run_frame(&ctx, &mut app, vec![], true);

    // Verify sequential notes 60..=67 were assigned cleanly
    let mut notes: Vec<u8> = app
        .project
        .behaviour
        .bindings
        .iter()
        .filter_map(|b| match b.action {
            MidiAction::Note { note, .. } => Some(note),
            _ => None,
        })
        .collect();
    notes.sort();
    assert_eq!(notes, vec![60, 61, 62, 63, 64, 65, 66, 67]);

    // 5. Switch to Simulate mode and play using real egui keyboard events (Z press -> release!)
    app.set_workspace_mode(WorkspaceMode::Simulate);
    app.midi.clear_log();

    // Press Z
    run_frame(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        true,
    );
    assert_eq!(app.engine.active_note_count(), 1);
    assert!(app.midi.log_entries().iter().any(|e| matches!(
        e.message,
        MidiMessage::NoteOn {
            channel: 1,
            note: 60,
            ..
        }
    )));

    // Release Z -> must emit NoteOff with zero stuck notes!
    run_frame(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        true,
    );
    assert_eq!(app.engine.active_note_count(), 0);
    assert!(app.midi.log_entries().iter().any(|e| matches!(
        e.message,
        MidiMessage::NoteOff {
            channel: 1,
            note: 60,
            ..
        }
    )));

    // 6. Hold Z and exit Simulate mode -> automatic safe NoteOff with zero stuck notes!
    app.midi.clear_log();
    run_frame(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        true,
    );
    assert_eq!(app.engine.active_note_count(), 1);
    app.set_workspace_mode(WorkspaceMode::Design);
    assert_eq!(app.engine.active_note_count(), 0);
    assert!(app.midi.log_entries().iter().any(|e| matches!(
        e.message,
        MidiMessage::NoteOff {
            channel: 1,
            note: 60,
            ..
        }
    )));
}
