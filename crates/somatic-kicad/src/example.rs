use crate::erc::parse_kicad_erc_json;
use crate::netlist::parse_kicad_netlist;
use crate::pcb::parse_kicad_pcb;
use chrono::Utc;
use somatic_core::{
    BehaviourConfig, BlendMode, BoardDesignId, BoardInstance, BoardInstanceId, BoardOrientation,
    CcMode, ColorStop, ComponentBinding, ComponentId, ComponentRegistry, DeviceRuntimePrefs,
    EffectId, EffectTrigger, EnclosureSpec, FeedbackRule, FeedbackSource, FeedbackTargetMode,
    GradientShape, HarnessId, HarnessLink, HarnessPinMapping, HarnessVerificationStatus,
    LayerDefinition, LayerId, LayerSwitchMode, MidiAction, ModifierDefinition, ModifierId,
    MountingHole, PROJECT_FORMAT_VERSION, ProjectMetadata, RuntimeConfig, SomaticProject,
    SpatialEffectKind, SpatialLedEffect, TriggerMode, Vec2Mm, Waveform, apply_pcb_import,
    apply_schematic_reimport, plan_pcb_import, plan_schematic_reimport,
};
use std::collections::BTreeMap;

/// Authoritative `kicad-cli`-exported S-expression netlist for Somatic M1
/// (generated from `examples/kicad/somatic-m1/somatic-m1.kicad_sch` + repeated `channel_strip.kicad_sch`).
pub const EXAMPLE_NETLIST_SRC: &str =
    include_str!("../../../examples/kicad/somatic-m1/somatic-m1.net");
pub const EXAMPLE_MAIN_PCB_SRC: &str =
    include_str!("../../../examples/kicad/somatic-m1/somatic-m1.kicad_pcb");
pub const EXAMPLE_WING_PCB_SRC: &str =
    include_str!("../../../examples/kicad/somatic-m1/somatic-m1-fader-wing.kicad_pcb");
pub const EXAMPLE_ERC_SRC: &str =
    include_str!("../../../examples/kicad/somatic-m1/somatic-m1.erc.json");

/// Build the reference **Somatic M1** project directly by importing its `kicad-cli`-exported
/// hierarchical KiCad schematic netlist, two KiCad PCB assemblies (main control board + analog
/// fader wing), and KiCad ERC report, then layering Somatic MIDI behaviour and spatial LED effects.
pub fn build_kicad_example_project(registry: &ComponentRegistry) -> SomaticProject {
    let mut hw = parse_kicad_netlist(
        "examples/kicad/somatic-m1/somatic-m1.kicad_sch",
        "kicad-cli sch export netlist",
        EXAMPLE_NETLIST_SRC,
        registry,
    )
    .expect("parse embedded kicad-cli netlist for Somatic M1");
    hw.erc_report = parse_kicad_erc_json(EXAMPLE_ERC_SRC).ok();

    let now = Utc::now();
    let w = 252.0;
    let h = 130.0;
    let inset = 6.0;

    let mut project = SomaticProject {
        format_version: PROJECT_FORMAT_VERSION.to_owned(),
        metadata: ProjectMetadata {
            name: "Somatic M1 — RP2040 Hybrid Performance Controller".to_owned(),
            author: "Somatic Reference Design (somati.cc)".to_owned(),
            description: "Imported via kicad-cli from hierarchical KiCad schematics (somatic-m1.kicad_sch + repeated channel_strip.kicad_sch + 2 PCB assemblies). Demonstrates RP2040 Pico, repeated hierarchical channel strips, 2x2 diode switch matrix, 74HC165 input SR, 74HC595 output SR, CD74HC4067 analog mux, TLC5947 PWM LED driver, FSR velocity pads, SK6812 RGB chain, and I2C SSD1306 OLED.".to_owned(),
            created_at: now,
            updated_at: now,
            tags: vec![
                "kicad".to_owned(),
                "rp2040".to_owned(),
                "hierarchical".to_owned(),
                "74hc165".to_owned(),
                "74hc595".to_owned(),
                "cd74hc4067".to_owned(),
                "tlc5947".to_owned(),
                "sk6812".to_owned(),
            ],
        },
        ..Default::default()
    };
    project.layout.enclosure = EnclosureSpec {
        width_mm: w,
        height_mm: h,
        corner_radius_mm: 5.0,
        material: "Bead-Blasted 6061 Aluminum (2.0mm)".to_owned(),
        mounting_holes: vec![
            MountingHole {
                label: "M3-TL".to_owned(),
                position_mm: Vec2Mm::new(inset, inset),
                diameter_mm: 3.2,
            },
            MountingHole {
                label: "M3-TR".to_owned(),
                position_mm: Vec2Mm::new(w - inset, inset),
                diameter_mm: 3.2,
            },
            MountingHole {
                label: "M3-BL".to_owned(),
                position_mm: Vec2Mm::new(inset, h - inset),
                diameter_mm: 3.2,
            },
            MountingHole {
                label: "M3-BR".to_owned(),
                position_mm: Vec2Mm::new(w - inset, h - inset),
                diameter_mm: 3.2,
            },
        ],
    };

    // Apply schematic import into BoardDesign `brd_somatic_m1` (auto-builds per-sheet composites!)
    let design_id = BoardDesignId::new("brd_somatic_m1");
    let sch_plan = plan_schematic_reimport(&project, design_id.clone(), "Somatic M1", hw, registry);
    assert!(
        !sch_plan.has_blocking_conflicts(),
        "Somatic M1 schematic must have zero reimport conflicts"
    );
    apply_schematic_reimport(&mut project, sch_plan, registry);

    let inst_id = BoardInstanceId::new("inst_somatic_m1");
    project.transform_board_instance(
        &inst_id,
        Vec2Mm::new(10.0, 10.0),
        0.0,
        BoardOrientation::TopUp,
    );

    // Import PCB Template 1 (Main Control Board at local offset 0, 0 mm)
    let main_pcb = parse_kicad_pcb(
        "examples/kicad/somatic-m1/somatic-m1.kicad_pcb",
        "Main Control PCB",
        EXAMPLE_MAIN_PCB_SRC,
        Vec2Mm::ZERO,
    )
    .expect("parse main KiCad PCB");
    let pcb1_plan = plan_pcb_import(&project, &design_id, main_pcb, registry);
    assert!(
        pcb1_plan.ambiguous_matches.is_empty() && pcb1_plan.duplicate_footprints.is_empty(),
        "Main PCB footprint matching must be unambiguous"
    );
    apply_pcb_import(&mut project, pcb1_plan, true);

    // Import PCB Template 2 (Analog Fader Wing at local offset 176, 0 mm -> world 186, 10 mm)
    let wing_pcb = parse_kicad_pcb(
        "examples/kicad/somatic-m1/somatic-m1-fader-wing.kicad_pcb",
        "Analog Fader Wing PCB",
        EXAMPLE_WING_PCB_SRC,
        Vec2Mm::new(176.0, 0.0),
    )
    .expect("parse wing KiCad PCB");
    let pcb2_plan = plan_pcb_import(&project, &design_id, wing_pcb, registry);
    assert!(
        pcb2_plan.ambiguous_matches.is_empty() && pcb2_plan.duplicate_footprints.is_empty(),
        "Wing PCB footprint matching must be unambiguous"
    );
    apply_pcb_import(&mut project, pcb2_plan, true);

    // Helper to look up board-qualified stable ComponentId by KiCad Reference
    let resolved_hw = project.resolve_hardware().hardware;
    let id_of = |reference: &str| -> ComponentId {
        resolved_hw
            .component_by_reference(reference)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| panic!("expected reference {reference} in Somatic M1"))
    };

    // Visual groups
    project
        .layout
        .group_components(&[id_of("ENC1"), id_of("ENC2")], "Channel Strip Encoders");
    project
        .layout
        .group_components(&[id_of("FSR1"), id_of("FSR2")], "Velocity FSR Pads");
    project.layout.group_components(
        &[id_of("SW10"), id_of("SW11"), id_of("SW12"), id_of("SW13")],
        "2x2 Diode Switch Matrix",
    );
    project
        .layout
        .group_components(&[id_of("RV1"), id_of("RV2"), id_of("RV3")], "Analog Wing");

    // Configure MIDI Behaviour (3 Layers + Shift Modifier + Bidirectional Feedback)
    let layer_main = LayerId::new("layer_main");
    let layer_perform = LayerId::new("layer_perform");
    let layer_fx = LayerId::new("layer_fx");
    let mod_shift = ModifierId::new("mod_shift");
    let fx_ripple_id = EffectId::new("fx_pad_ripple");

    let mut behaviour = BehaviourConfig {
        layers: vec![
            LayerDefinition {
                id: layer_main.clone(),
                name: "Main Mix".to_owned(),
                color: [56, 189, 248],
                description: "Primary drum/synth control layer".to_owned(),
            },
            LayerDefinition {
                id: layer_perform.clone(),
                name: "Perform".to_owned(),
                color: [251, 146, 60],
                description: "Clip launch and scene trigger layer".to_owned(),
            },
            LayerDefinition {
                id: layer_fx.clone(),
                name: "FX Send".to_owned(),
                color: [167, 139, 250],
                description: "Aux sends & macro FX modulation".to_owned(),
            },
        ],
        modifiers: vec![ModifierDefinition {
            id: mod_shift.clone(),
            name: "Shift".to_owned(),
            description: "Hold for fine/alternate MIDI CCs".to_owned(),
        }],
        bindings: Vec::new(),
        param_overrides: BTreeMap::new(),
    };

    // Hierarchical Channel Strip Encoders (ENC1 direct GPIO, ENC2 via 74HC165)
    for (idx, r) in ["ENC1", "ENC2"].iter().enumerate() {
        let cid = id_of(r);
        behaviour.upsert_binding(ComponentBinding {
            component_id: cid.clone(),
            slot_id: "rotary".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 16 + idx as u8,
                min: 0,
                max: 127,
                mode: CcMode::RelativeTwosComp,
            },
            feedback: Some(FeedbackRule {
                enabled: true,
                source: FeedbackSource::LocalControlValue,
                target_mode: FeedbackTargetMode::EncoderRingMeter,
                on_color: [56, 210, 255],
                off_color: [16, 24, 36],
            }),
        });
        behaviour.upsert_binding(ComponentBinding {
            component_id: cid.clone(),
            slot_id: "rotary".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: Some(mod_shift.clone()),
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 48 + idx as u8,
                min: 0,
                max: 127,
                mode: CcMode::RelativeTwosComp,
            },
            feedback: None,
        });
        behaviour.upsert_binding(ComponentBinding {
            component_id: cid,
            slot_id: "push".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 24 + idx as u8,
                min: 0,
                max: 127,
                mode: CcMode::MomentaryToggle,
            },
            feedback: None,
        });
    }

    // Channel strip direct buttons: SW1 Play (Toggle Note 94), SW2 Shift (Momentary Modifier)
    behaviour.upsert_binding(ComponentBinding {
        component_id: id_of("SW1"),
        slot_id: "switch".to_owned(),
        layer_id: layer_main.clone(),
        modifier_id: None,
        action: MidiAction::Note {
            channel: 1,
            note: 94,
            velocity: 127,
            mode: TriggerMode::Toggle,
        },
        feedback: Some(FeedbackRule {
            enabled: true,
            source: FeedbackSource::LocalControlValue,
            target_mode: FeedbackTargetMode::LedBrightness,
            on_color: [52, 211, 153],
            off_color: [18, 24, 32],
        }),
    });
    behaviour.upsert_binding(ComponentBinding {
        component_id: id_of("SW2"),
        slot_id: "switch".to_owned(),
        layer_id: layer_main.clone(),
        modifier_id: None,
        action: MidiAction::ModifierAction {
            modifier_id: mod_shift,
            mode: TriggerMode::Momentary,
        },
        feedback: Some(FeedbackRule {
            enabled: true,
            source: FeedbackSource::LocalControlValue,
            target_mode: FeedbackTargetMode::LedBrightness,
            on_color: [250, 204, 21],
            off_color: [18, 24, 32],
        }),
    });

    // 74HC165 Shift-Registered buttons: SW3 (Scene A), SW4 (Toggle Perform Layer)
    behaviour.upsert_binding(ComponentBinding {
        component_id: id_of("SW3"),
        slot_id: "switch".to_owned(),
        layer_id: layer_main.clone(),
        modifier_id: None,
        action: MidiAction::Note {
            channel: 10,
            note: 49,
            velocity: 112,
            mode: TriggerMode::Momentary,
        },
        feedback: None,
    });
    behaviour.upsert_binding(ComponentBinding {
        component_id: id_of("SW4"),
        slot_id: "switch".to_owned(),
        layer_id: layer_main.clone(),
        modifier_id: None,
        action: MidiAction::LayerSwitch {
            target_layer: layer_perform,
            mode: LayerSwitchMode::Toggle,
        },
        feedback: None,
    });

    // FSR Velocity Pads: FSR1 (via CD74HC4067 mux, paired with D3), FSR2 (direct ADC2)
    behaviour.upsert_binding(ComponentBinding {
        component_id: id_of("FSR1"),
        slot_id: "fsr".to_owned(),
        layer_id: layer_main.clone(),
        modifier_id: None,
        action: MidiAction::Note {
            channel: 10,
            note: 36,
            velocity: 120,
            mode: TriggerMode::Momentary,
        },
        feedback: Some(FeedbackRule {
            enabled: true,
            source: FeedbackSource::IncomingMidiNote {
                channel: 10,
                note: 36,
            },
            target_mode: FeedbackTargetMode::TriggerSpatialEffect {
                effect_id: fx_ripple_id.clone(),
            },
            on_color: [255, 130, 50],
            off_color: [18, 22, 32],
        }),
    });
    behaviour.upsert_binding(ComponentBinding {
        component_id: id_of("FSR2"),
        slot_id: "fsr".to_owned(),
        layer_id: layer_main.clone(),
        modifier_id: None,
        action: MidiAction::Note {
            channel: 10,
            note: 38,
            velocity: 118,
            mode: TriggerMode::Momentary,
        },
        feedback: None,
    });

    // 2x2 Diode-Isolated Switch Matrix (SW10..SW13)
    for (r, note) in [("SW10", 42u8), ("SW11", 44), ("SW12", 46), ("SW13", 51)] {
        behaviour.upsert_binding(ComponentBinding {
            component_id: id_of(r),
            slot_id: "switch".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 10,
                note,
                velocity: 110,
                mode: TriggerMode::Momentary,
            },
            feedback: None,
        });
    }

    // Analog wing: RV1 Cutoff Pot (ADC0), RV2 Resonance Pot (Mux C0), RV3 Master Fader (Mux C2)
    for (r, cc) in [("RV1", 74u8), ("RV2", 71), ("RV3", 7)] {
        behaviour.upsert_binding(ComponentBinding {
            component_id: id_of(r),
            slot_id: "wiper".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc,
                min: 0,
                max: 127,
                mode: CcMode::Absolute,
            },
            feedback: None,
        });
    }

    project.behaviour = behaviour;

    // Spatial LED Effects over the physical SK6812 coordinates imported from KiCad PCB!
    project.runtime = RuntimeConfig {
        effects: vec![
            SpatialLedEffect {
                id: EffectId::new("fx_enclosure_gradient"),
                name: "Ambient Surface Gradient".to_owned(),
                enabled: true,
                kind: SpatialEffectKind::SpatialGradient {
                    shape: GradientShape::Linear,
                    angle_deg: 20.0,
                    center_mm: Vec2Mm::new(w * 0.5, h * 0.5),
                    scale_mm: 240.0,
                    drift_speed: 0.04,
                },
                palette: vec![
                    ColorStop {
                        position: 0.0,
                        color: [14, 52, 112],
                    },
                    ColorStop {
                        position: 0.5,
                        color: [16, 128, 140],
                    },
                    ColorStop {
                        position: 1.0,
                        color: [152, 68, 36],
                    },
                ],
                blend_mode: BlendMode::Alpha,
                opacity: 0.55,
                target_group: None,
                trigger: EffectTrigger::Continuous,
            },
            SpatialLedEffect {
                id: EffectId::new("fx_horizon_wave"),
                name: "Directional Horizon Wave".to_owned(),
                enabled: true,
                kind: SpatialEffectKind::DirectionalWave {
                    angle_deg: 28.0,
                    wavelength_mm: 140.0,
                    speed_mm_per_sec: 50.0,
                    waveform: Waveform::Sine,
                },
                palette: vec![
                    ColorStop {
                        position: 0.0,
                        color: [0, 12, 32],
                    },
                    ColorStop {
                        position: 0.6,
                        color: [0, 198, 255],
                    },
                    ColorStop {
                        position: 1.0,
                        color: [255, 138, 48],
                    },
                ],
                blend_mode: BlendMode::Add,
                opacity: 0.45,
                target_group: None,
                trigger: EffectTrigger::Continuous,
            },
            SpatialLedEffect {
                id: fx_ripple_id,
                name: "Pad Strike Ripple".to_owned(),
                enabled: true,
                kind: SpatialEffectKind::RadialRipple {
                    origin_mm: Vec2Mm::new(76.0, 94.0),
                    follow_trigger_position: true,
                    speed_mm_per_sec: 120.0,
                    ring_width_mm: 24.0,
                    decay_per_sec: 0.95,
                    repeat_period_sec: None,
                },
                palette: vec![
                    ColorStop {
                        position: 0.0,
                        color: [255, 240, 160],
                    },
                    ColorStop {
                        position: 0.5,
                        color: [255, 112, 42],
                    },
                    ColorStop {
                        position: 1.0,
                        color: [144, 48, 255],
                    },
                ],
                blend_mode: BlendMode::Add,
                opacity: 1.0,
                target_group: None,
                trigger: EffectTrigger::OnComponentActuated { component_id: None },
            },
        ],
        device_prefs: DeviceRuntimePrefs {
            preferred_midi_in: None,
            preferred_midi_out: None,
            global_brightness: 0.9,
            bpm: 124.0,
            default_layer: layer_main,
        },
    };

    project
}

pub const MODULAR_BRAIN_NET: &str =
    include_str!("../../../examples/kicad/somatic-modular/brain/brain.net");
pub const MODULAR_BRAIN_PCB: &str =
    include_str!("../../../examples/kicad/somatic-modular/brain/brain.kicad_pcb");
pub const MODULAR_BRAIN_ERC: &str =
    include_str!("../../../examples/kicad/somatic-modular/brain/brain.erc.json");

pub const MODULAR_STRIP_NET: &str =
    include_str!("../../../examples/kicad/somatic-modular/button-strip/button-strip.net");
pub const MODULAR_STRIP_PCB: &str =
    include_str!("../../../examples/kicad/somatic-modular/button-strip/button-strip.kicad_pcb");
pub const MODULAR_STRIP_ERC: &str =
    include_str!("../../../examples/kicad/somatic-modular/button-strip/button-strip.erc.json");

pub const MODULAR_ENC_NET: &str =
    include_str!("../../../examples/kicad/somatic-modular/encoder-wing/encoder-wing.net");
pub const MODULAR_ENC_PCB: &str =
    include_str!("../../../examples/kicad/somatic-modular/encoder-wing/encoder-wing.kicad_pcb");
pub const MODULAR_ENC_ERC: &str =
    include_str!("../../../examples/kicad/somatic-modular/encoder-wing/encoder-wing.erc.json");

/// Build the reference **Somatic Modular** multi-board controller project:
/// - 3 independent KiCad board designs (`brain`, `button-strip`, `encoder-wing`)
/// - 4 physical board instances (including 2× repeated `button-strip` with independent positions & rotation!)
/// - 3 explicit connector-to-connector ribbon-cable harness assignments (`MOD1`, `MOD2`, `ENC`)
/// - Demonstrates shared `SCAN_CLK`/`SCAN_LOAD` via 33Ω damping resistors, 3 independent `74HC165`
///   return chains, `74AHCT125` 3.3V→5V level translation + cascaded 8-pixel `SK6812` RGB chain
///   across boards, and `TLC5947` shared-clock PWM LED driver with `BLANK` & `IREF`.
pub fn build_modular_example_project(registry: &ComponentRegistry) -> SomaticProject {
    let now = Utc::now();
    let w = 220.0;
    let h = 148.0;
    let mut project = SomaticProject {
        format_version: PROJECT_FORMAT_VERSION.to_owned(),
        metadata: ProjectMetadata {
            name: "Somatic Modular — Multi-Board RP2040 Surface".to_owned(),
            author: "Somatic Reference Design (somati.cc)".to_owned(),
            description: "Modular multi-board controller demonstrating 3 independent KiCad board designs, repeated physical instances of button-strip, explicit connector-to-connector harness links, 74AHCT125 3.3V->5V RGB level translation, independent 74HC165 shift-register returns, cascaded cross-board SK6812 LEDs, and TLC5947 PWM ring outputs.".to_owned(),
            created_at: now,
            updated_at: now,
            tags: vec![
                "kicad".to_owned(),
                "modular".to_owned(),
                "multi-board".to_owned(),
                "harness".to_owned(),
                "74ahct125".to_owned(),
                "tlc5947".to_owned(),
            ],
        },
        ..Default::default()
    };
    project.layout.enclosure = EnclosureSpec {
        width_mm: w,
        height_mm: h,
        corner_radius_mm: 5.0,
        material: "Anodized 6061 Aluminum (2.0mm)".to_owned(),
        mounting_holes: vec![
            MountingHole {
                label: "M3-TL".to_owned(),
                position_mm: Vec2Mm::new(6.0, 6.0),
                diameter_mm: 3.2,
            },
            MountingHole {
                label: "M3-TR".to_owned(),
                position_mm: Vec2Mm::new(w - 6.0, 6.0),
                diameter_mm: 3.2,
            },
            MountingHole {
                label: "M3-BL".to_owned(),
                position_mm: Vec2Mm::new(6.0, h - 6.0),
                diameter_mm: 3.2,
            },
            MountingHole {
                label: "M3-BR".to_owned(),
                position_mm: Vec2Mm::new(w - 6.0, h - 6.0),
                diameter_mm: 3.2,
            },
        ],
    };

    // 1. Import 3 independent KiCad board designs + their rounded-corner PCBs
    let board_specs = [
        (
            "brd_brain",
            "brain",
            "examples/kicad/somatic-modular/brain/brain.kicad_sch",
            MODULAR_BRAIN_NET,
            MODULAR_BRAIN_ERC,
            "examples/kicad/somatic-modular/brain/brain.kicad_pcb",
            MODULAR_BRAIN_PCB,
            Vec2Mm::new(14.0, 14.0),
            0.0_f32,
            BoardOrientation::TopUp,
        ),
        (
            "brd_button_strip",
            "row-a",
            "examples/kicad/somatic-modular/button-strip/button-strip.kicad_sch",
            MODULAR_STRIP_NET,
            MODULAR_STRIP_ERC,
            "examples/kicad/somatic-modular/button-strip/button-strip.kicad_pcb",
            MODULAR_STRIP_PCB,
            Vec2Mm::new(14.0, 92.0),
            0.0_f32,
            BoardOrientation::TopUp,
        ),
        (
            "brd_encoder_wing",
            "enc-wing",
            "examples/kicad/somatic-modular/encoder-wing/encoder-wing.kicad_sch",
            MODULAR_ENC_NET,
            MODULAR_ENC_ERC,
            "examples/kicad/somatic-modular/encoder-wing/encoder-wing.kicad_pcb",
            MODULAR_ENC_PCB,
            Vec2Mm::new(124.0, 18.0),
            0.0_f32,
            BoardOrientation::TopUp,
        ),
    ];

    for (did_s, dname, sch_p, net_src, erc_src, pcb_p, pcb_src, origin, rot, orient) in board_specs
    {
        let mut hw = parse_kicad_netlist(sch_p, "kicad-cli sch export netlist", net_src, registry)
            .expect("parse modular board netlist");
        hw.erc_report = parse_kicad_erc_json(erc_src).ok();
        let did = BoardDesignId::new(did_s);
        let plan = plan_schematic_reimport(&project, did.clone(), dname, hw, registry);
        assert!(!plan.has_blocking_conflicts());
        apply_schematic_reimport(&mut project, plan, registry);

        let inst_id = somatic_core::default_instance_id_for_design(&did);
        project.transform_board_instance(&inst_id, origin, rot, orient);

        let tpl = parse_kicad_pcb(pcb_p, dname, pcb_src, Vec2Mm::ZERO).expect("parse modular PCB");
        let pplan = plan_pcb_import(&project, &did, tpl, registry);
        apply_pcb_import(&mut project, pplan, true);
    }

    // 2. Add a SECOND repeated physical instance of `brd_button_strip` (placed beside row-a, rotated 0°)
    assert!(project.add_board_instance(
        BoardInstance {
            id: BoardInstanceId::new("inst_button_strip_b"),
            name: "row-b".to_owned(),
            design_id: BoardDesignId::new("brd_button_strip"),
            enabled: true,
            origin_mm: Vec2Mm::new(114.0, 92.0),
            rotation_deg: 0.0,
            orientation: BoardOrientation::TopUp,
            visible: true,
            locked: false,
        },
        registry,
    ));

    // 3. Explicit connector-to-connector harness links (brain.J1 -> row-a.J1, brain.J2 -> row-b.J1, brain.J3 -> enc-wing.J1)
    for (id, name, fi, fc, ti, tc, status) in [
        (
            "hrn_mod1",
            "MOD1 Ribbon (Row A)",
            "inst_brain",
            "J1",
            "inst_button_strip",
            "J1",
            HarnessVerificationStatus::Verified,
        ),
        (
            "hrn_mod2",
            "MOD2 Ribbon (Row B)",
            "inst_brain",
            "J2",
            "inst_button_strip_b",
            "J1",
            HarnessVerificationStatus::Verified,
        ),
        (
            "hrn_enc",
            "ENC Ribbon (Encoder Wing)",
            "inst_brain",
            "J3",
            "inst_encoder_wing",
            "J1",
            HarnessVerificationStatus::Verified,
        ),
    ] {
        project.system.harness_links.push(HarnessLink {
            id: HarnessId::new(id),
            name: name.to_owned(),
            from_instance: BoardInstanceId::new(fi),
            from_connector_ref: fc.to_owned(),
            to_instance: BoardInstanceId::new(ti),
            to_connector_ref: tc.to_owned(),
            pin_mapping: HarnessPinMapping::Direct1To1,
            status,
            enabled: true,
            notes: "10-pin 2x5 IDC 1:1 ribbon cable".to_owned(),
        });
    }

    // 4. MIDI Behaviour across repeated instances & encoder wing
    let resolved_hw = project.resolve_hardware().hardware;
    let id_of = |qref: &str| -> ComponentId {
        resolved_hw
            .component_by_reference(qref)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| panic!("expected {qref} in Somatic Modular"))
    };
    let layer_main = LayerId::new("layer_main");
    let mut behaviour = BehaviourConfig {
        layers: vec![LayerDefinition {
            id: layer_main.clone(),
            name: "Main".to_owned(),
            color: [56, 189, 248],
            description: "Modular performance layer".to_owned(),
        }],
        modifiers: vec![],
        bindings: vec![],
        param_overrides: BTreeMap::new(),
    };
    for (idx, qref) in [
        "row-a.SW1",
        "row-a.SW2",
        "row-a.SW3",
        "row-a.SW4",
        "row-b.SW1",
        "row-b.SW2",
        "row-b.SW3",
        "row-b.SW4",
    ]
    .iter()
    .enumerate()
    {
        behaviour.upsert_binding(ComponentBinding {
            component_id: id_of(qref),
            slot_id: "switch".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 1,
                note: 60 + idx as u8,
                velocity: 112,
                mode: TriggerMode::Momentary,
            },
            feedback: None,
        });
    }
    for (idx, qref) in ["enc-wing.ENC1", "enc-wing.ENC2"].iter().enumerate() {
        behaviour.upsert_binding(ComponentBinding {
            component_id: id_of(qref),
            slot_id: "rotary".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 16 + idx as u8,
                min: 0,
                max: 127,
                mode: CcMode::RelativeTwosComp,
            },
            feedback: None,
        });
    }
    project.behaviour = behaviour;

    project.runtime = RuntimeConfig {
        effects: vec![SpatialLedEffect {
            id: EffectId::new("fx_modular_wave"),
            name: "Cross-Board RGB Wave".to_owned(),
            enabled: true,
            kind: SpatialEffectKind::DirectionalWave {
                angle_deg: 0.0,
                wavelength_mm: 180.0,
                speed_mm_per_sec: 60.0,
                waveform: Waveform::Sine,
            },
            palette: vec![
                ColorStop {
                    position: 0.0,
                    color: [10, 40, 120],
                },
                ColorStop {
                    position: 0.5,
                    color: [0, 210, 255],
                },
                ColorStop {
                    position: 1.0,
                    color: [255, 110, 50],
                },
            ],
            blend_mode: BlendMode::Alpha,
            opacity: 0.9,
            target_group: None,
            trigger: EffectTrigger::Continuous,
        }],
        device_prefs: DeviceRuntimePrefs {
            preferred_midi_in: None,
            preferred_midi_out: None,
            global_brightness: 0.9,
            bpm: 120.0,
            default_layer: layer_main,
        },
    };

    project
}
