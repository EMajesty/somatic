use crate::behaviour::{
    BehaviourConfig, CcMode, ComponentBinding, FeedbackRule, FeedbackSource, FeedbackTargetMode,
    LayerDefinition, LayerSwitchMode, MidiAction, ModifierDefinition, TriggerMode,
};
use crate::geometry::{EnclosureSpec, MountingHole, Vec2Mm};
use crate::ids::{
    BusId, ChainId, ComponentId, DefinitionId, EffectId, GroupId, HardwareNodeId, LayerId,
    MatrixId, ModifierId,
};
use crate::layout::{ComponentGroup, ComponentInstance, PhysicalLayout};
use crate::project::{PROJECT_FORMAT_VERSION, ProjectMetadata, SomaticProject};
use crate::runtime::{
    BlendMode, ColorStop, DeviceRuntimePrefs, EffectTrigger, GradientShape, RuntimeConfig,
    SpatialEffectKind, SpatialLedEffect, Waveform,
};
use crate::topology::{
    BusDefinition, BusDeviceAttachment, BusProtocol, DaisyChainConfig, DaisyChainEntry,
    DaisyChainKind, DiodeDirection, ElectricalConfig, HardwareNode, HardwareTopology,
    MatrixCellMapping, MatrixConfig, MatrixKind, PinAssignment, PullMode,
};
use chrono::Utc;
use std::collections::BTreeMap;

/// Constructs the substantial bundled example project:
/// **Somatic M1 — Hybrid Performance Controller** (250 × 165 mm).
pub fn build_example_somatic_m1() -> SomaticProject {
    let now = Utc::now();

    // Stable group IDs
    let grp_encoders = GroupId::new("grp_encoders");
    let grp_pads = GroupId::new("grp_pads");
    let grp_mixer = GroupId::new("grp_mixer");
    let grp_transport = GroupId::new("grp_transport");

    // Stable layer & modifier IDs
    let layer_main = LayerId::new("layer_main");
    let layer_perform = LayerId::new("layer_perform");
    let layer_fx = LayerId::new("layer_fx");
    let mod_shift = ModifierId::new("mod_shift");

    // Stable hardware node IDs
    let hw_mcu = HardwareNodeId::new("hw_rp2040_main");
    let hw_mux = HardwareNodeId::new("hw_cd74hc4067_analog");
    let hw_sr = HardwareNodeId::new("hw_74hc165_encoders");

    let w = 250.0;
    let h = 165.0;
    let inset = 6.0;

    let mut layout = PhysicalLayout {
        enclosure: EnclosureSpec {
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
        },
        grid_pitch_mm: 5.0,
        snap_to_grid: true,
        snap_to_guides: true,
        components: Vec::new(),
        groups: vec![
            ComponentGroup {
                id: grp_encoders.clone(),
                name: "Macro Encoders".to_owned(),
                color: [56, 189, 248],
            },
            ComponentGroup {
                id: grp_pads.clone(),
                name: "Velocity FSR Pads".to_owned(),
                color: [251, 146, 60],
            },
            ComponentGroup {
                id: grp_mixer.clone(),
                name: "Channel Strip Mixer".to_owned(),
                color: [52, 211, 153],
            },
            ComponentGroup {
                id: grp_transport.clone(),
                name: "Transport & Layers".to_owned(),
                color: [167, 139, 250],
            },
        ],
    };

    let mut topology = HardwareTopology {
        nodes: vec![
            HardwareNode::rp2040(
                hw_mcu.clone(),
                "RP2040 Main MCU",
                Some(ComponentId::new("cmp_mcu_rp2040")),
                [280.0, 180.0],
            ),
            HardwareNode::cd74hc4067(
                hw_mux.clone(),
                "CD74HC4067 Analog Mux",
                Some(ComponentId::new("cmp_mux_analog")),
                [560.0, 90.0],
            ),
            HardwareNode::sr_74hc165(
                hw_sr.clone(),
                "74HC165 Encoder SR",
                Some(ComponentId::new("cmp_sr_encoders")),
                [560.0, 270.0],
            ),
        ],
        pin_assignments: Vec::new(),
        buses: Vec::new(),
        matrices: Vec::new(),
        daisy_chains: Vec::new(),
    };

    let mut behaviour = BehaviourConfig {
        layers: vec![
            LayerDefinition {
                id: layer_main.clone(),
                name: "Main Mix".to_owned(),
                color: [56, 189, 248],
                description: "Channel mixer, drum pads, and primary macro encoders".to_owned(),
            },
            LayerDefinition {
                id: layer_perform.clone(),
                name: "Perform / Clips".to_owned(),
                color: [251, 146, 60],
                description: "Clip launch grid and live performance macros".to_owned(),
            },
            LayerDefinition {
                id: layer_fx.clone(),
                name: "FX Send".to_owned(),
                color: [167, 139, 250],
                description: "Reverb/delay sends and filter sweep controls".to_owned(),
            },
        ],
        modifiers: vec![ModifierDefinition {
            id: mod_shift.clone(),
            name: "Shift".to_owned(),
            description: "Hold for fine adjustment and secondary parameter mappings".to_owned(),
        }],
        bindings: Vec::new(),
        param_overrides: BTreeMap::new(),
    };

    let fx_ripple_id = EffectId::new("fx_pad_ripple");
    let mut led_chain_entries = Vec::new();
    let mut led_idx = 0usize;
    let mut sr_chain_entries = Vec::new();
    let mut sr_idx = 0usize;

    // 1. Top-left: 4 Illuminated Rotary Encoders (Composite!)
    let enc_names = ["ENC_CUTOFF", "ENC_RESO", "ENC_DRIVE", "ENC_DECAY"];
    for (i, &label) in enc_names.iter().enumerate() {
        let cid = ComponentId::new(format!("cmp_enc_{:02}", i + 1));
        layout.components.push(ComponentInstance {
            id: cid.clone(),
            definition_id: DefinitionId::new("somatic.composite.illuminated_encoder"),
            name: label.to_owned(),
            position_mm: Vec2Mm::new(28.0 + i as f32 * 32.0, 26.0),
            rotation_deg: 0.0,
            locked: false,
            group_id: Some(grp_encoders.clone()),
            notes: format!("Macro encoder {} with 4-LED RGB halo ring", i + 1),
        });

        for term in ["A", "B", "SW"] {
            sr_chain_entries.push(DaisyChainEntry {
                index: sr_idx,
                component_id: cid.clone(),
                slot_or_terminal: term.to_owned(),
            });
            sr_idx += 1;
        }
        for ring in 0..4 {
            led_chain_entries.push(DaisyChainEntry {
                index: led_idx,
                component_id: cid.clone(),
                slot_or_terminal: format!("led_ring_{ring}"),
            });
            led_idx += 1;
        }

        // Main layer rotation + encoder ring feedback
        behaviour.bindings.push(ComponentBinding {
            component_id: cid.clone(),
            slot_id: "rotary".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 16 + i as u8,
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
        // Shift modifier fine CC override
        behaviour.bindings.push(ComponentBinding {
            component_id: cid.clone(),
            slot_id: "rotary".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: Some(mod_shift.clone()),
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 48 + i as u8,
                min: 0,
                max: 127,
                mode: CcMode::RelativeTwosComp,
            },
            feedback: None,
        });
        // FX layer rotation override
        behaviour.bindings.push(ComponentBinding {
            component_id: cid.clone(),
            slot_id: "rotary".to_owned(),
            layer_id: layer_fx.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 2,
                cc: 70 + i as u8,
                min: 0,
                max: 127,
                mode: CcMode::RelativeTwosComp,
            },
            feedback: None,
        });
        // Push switch resets / toggles parameter
        behaviour.bindings.push(ComponentBinding {
            component_id: cid.clone(),
            slot_id: "push".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 24 + i as u8,
                min: 0,
                max: 127,
                mode: CcMode::MomentaryToggle,
            },
            feedback: None,
        });
    }

    // 2. Top-right: SSD1306 OLED Display on I2C0
    let oled_id = ComponentId::new("cmp_oled_main");
    layout.components.push(ComponentInstance {
        id: oled_id.clone(),
        definition_id: DefinitionId::new("somatic.display.oled_128x64"),
        name: "OLED_STATUS".to_owned(),
        position_mm: Vec2Mm::new(174.0, 26.0),
        rotation_deg: 0.0,
        locked: false,
        group_id: Some(grp_transport.clone()),
        notes: "Active layer, BPM, and last parameter readout".to_owned(),
    });
    let mut i2c_pins = BTreeMap::new();
    i2c_pins.insert("SDA".to_owned(), "GP4".to_owned());
    i2c_pins.insert("SCL".to_owned(), "GP5".to_owned());
    topology.buses.push(BusDefinition {
        id: BusId::new("bus_i2c0"),
        name: "I2C0 Display Bus".to_owned(),
        protocol: BusProtocol::I2c { clock_khz: 400 },
        host_node: hw_mcu.clone(),
        host_pins: i2c_pins,
        devices: vec![BusDeviceAttachment {
            target_id: oled_id.0.clone(),
            is_component: true,
            address_or_cs: "0x3C".to_owned(),
            label: "OLED_STATUS (SSD1306)".to_owned(),
        }],
    });

    // 3. Top-right: 4 Illuminated Transport / Layer Buttons in 2x2 Switch Matrix
    let btn_specs = [
        ("cmp_btn_shift", "BTN_SHIFT", 210.0, 18.0, 0, 0),
        ("cmp_btn_layer", "BTN_LAYER", 230.0, 18.0, 0, 1),
        ("cmp_btn_play", "BTN_PLAY", 210.0, 36.0, 1, 0),
        ("cmp_btn_stop", "BTN_STOP", 230.0, 36.0, 1, 1),
    ];
    let mut matrix_cells = Vec::new();
    for (id_str, name, x, y, r, c) in btn_specs {
        let cid = ComponentId::new(id_str);
        layout.components.push(ComponentInstance {
            id: cid.clone(),
            definition_id: DefinitionId::new("somatic.composite.illuminated_button"),
            name: name.to_owned(),
            position_mm: Vec2Mm::new(x, y),
            rotation_deg: 0.0,
            locked: false,
            group_id: Some(grp_transport.clone()),
            notes: "Illuminated control button".to_owned(),
        });
        matrix_cells.push(MatrixCellMapping {
            row: r,
            col: c,
            component_id: cid.clone(),
            terminal: "SIG".to_owned(),
        });
        led_chain_entries.push(DaisyChainEntry {
            index: led_idx,
            component_id: cid.clone(),
            slot_or_terminal: "rgb_led".to_owned(),
        });
        led_idx += 1;

        let (action, on_color) = match id_str {
            "cmp_btn_shift" => (
                MidiAction::ModifierAction {
                    modifier_id: mod_shift.clone(),
                    mode: TriggerMode::Momentary,
                },
                [250, 204, 21],
            ),
            "cmp_btn_layer" => (
                MidiAction::LayerSwitch {
                    target_layer: layer_perform.clone(),
                    mode: LayerSwitchMode::Toggle,
                },
                [167, 139, 250],
            ),
            "cmp_btn_play" => (
                MidiAction::Note {
                    channel: 1,
                    note: 94,
                    velocity: 127,
                    mode: TriggerMode::Toggle,
                },
                [52, 211, 153],
            ),
            _ => (
                MidiAction::Note {
                    channel: 1,
                    note: 93,
                    velocity: 127,
                    mode: TriggerMode::Momentary,
                },
                [248, 113, 113],
            ),
        };
        behaviour.bindings.push(ComponentBinding {
            component_id: cid,
            slot_id: "switch".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action,
            feedback: Some(FeedbackRule {
                enabled: true,
                source: FeedbackSource::LocalControlValue,
                target_mode: FeedbackTargetMode::LedBrightness,
                on_color,
                off_color: [22, 26, 36],
            }),
        });
    }

    topology.matrices.push(MatrixConfig {
        id: MatrixId::new("mtx_transport_2x2"),
        name: "Transport 2x2 Switch Matrix".to_owned(),
        kind: MatrixKind::SwitchMatrix,
        host_node: hw_mcu.clone(),
        row_pins: vec!["GP10".to_owned(), "GP11".to_owned()],
        col_pins: vec!["GP12".to_owned(), "GP13".to_owned()],
        diode_direction: DiodeDirection::ColToRow,
        cells: matrix_cells,
    });

    // 4. Bottom-left: 4x2 Grid of RGB Velocity-Sensitive FSR Pads (Composite!)
    let pad_labels = [
        ("PAD_KICK", 36u8),
        ("PAD_SNARE", 38),
        ("PAD_CLAP", 39),
        ("PAD_CHH", 42),
        ("PAD_TOM_L", 45),
        ("PAD_TOM_H", 48),
        ("PAD_OHH", 46),
        ("PAD_CRASH", 49),
    ];
    for (idx, &(label, note)) in pad_labels.iter().enumerate() {
        let row = idx / 4;
        let col = idx % 4;
        let cid = ComponentId::new(format!("cmp_pad_{:02}", idx + 1));
        layout.components.push(ComponentInstance {
            id: cid.clone(),
            definition_id: DefinitionId::new("somatic.composite.rgb_fsr_pad"),
            name: label.to_owned(),
            position_mm: Vec2Mm::new(28.0 + col as f32 * 32.0, 76.0 + row as f32 * 34.0),
            rotation_deg: 0.0,
            locked: false,
            group_id: Some(grp_pads.clone()),
            notes: format!("Velocity-sensitive FSR pad (MIDI Note {note})"),
        });

        topology.pin_assignments.push(PinAssignment {
            id: format!("pa_pad_{:02}", idx + 1),
            component_id: cid.clone(),
            terminal: "FSR".to_owned(),
            target_node: hw_mux.clone(),
            target_pin: format!("C{idx}"),
            electrical: ElectricalConfig {
                pull: PullMode::None,
                active_low: false,
                adc_bits: Some(12),
            },
        });

        led_chain_entries.push(DaisyChainEntry {
            index: led_idx,
            component_id: cid.clone(),
            slot_or_terminal: "rgb_led".to_owned(),
        });
        led_idx += 1;

        behaviour.bindings.push(ComponentBinding {
            component_id: cid.clone(),
            slot_id: "fsr".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 10,
                note,
                velocity: 112,
                mode: TriggerMode::Momentary,
            },
            feedback: Some(FeedbackRule {
                enabled: true,
                source: FeedbackSource::IncomingMidiNote { channel: 10, note },
                target_mode: FeedbackTargetMode::TriggerSpatialEffect {
                    effect_id: fx_ripple_id.clone(),
                },
                on_color: [255, 130, 50],
                off_color: [18, 22, 32],
            }),
        });
        behaviour.bindings.push(ComponentBinding {
            component_id: cid,
            slot_id: "fsr".to_owned(),
            layer_id: layer_perform.clone(),
            modifier_id: None,
            action: MidiAction::Note {
                channel: 2,
                note: 60 + idx as u8,
                velocity: 100,
                mode: TriggerMode::Toggle,
            },
            feedback: None,
        });
    }

    // 5. Right section: 4 Rotary Pots + 4 Linear 60mm Faders (Channel Strip Mixer)
    for ch in 0..4 {
        let x = 160.0 + ch as f32 * 22.0;

        let pot_id = ComponentId::new(format!("cmp_pot_{:02}", ch + 1));
        layout.components.push(ComponentInstance {
            id: pot_id.clone(),
            definition_id: DefinitionId::new("somatic.pot.rotary_16mm"),
            name: format!("POT_PAN_{}", ch + 1),
            position_mm: Vec2Mm::new(x, 66.0),
            rotation_deg: 0.0,
            locked: false,
            group_id: Some(grp_mixer.clone()),
            notes: format!("Channel {} pan / send potentiometer", ch + 1),
        });
        topology.pin_assignments.push(PinAssignment {
            id: format!("pa_pot_{:02}", ch + 1),
            component_id: pot_id.clone(),
            terminal: "WIPER".to_owned(),
            target_node: hw_mux.clone(),
            target_pin: format!("C{}", 8 + ch),
            electrical: ElectricalConfig {
                pull: PullMode::None,
                active_low: false,
                adc_bits: Some(12),
            },
        });
        behaviour.bindings.push(ComponentBinding {
            component_id: pot_id,
            slot_id: "wiper".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 10 + ch as u8,
                min: 0,
                max: 127,
                mode: CcMode::Absolute,
            },
            feedback: None,
        });

        let fdr_id = ComponentId::new(format!("cmp_fdr_{:02}", ch + 1));
        layout.components.push(ComponentInstance {
            id: fdr_id.clone(),
            definition_id: DefinitionId::new("somatic.fader.linear_60mm"),
            name: format!("FDR_CH{}", ch + 1),
            position_mm: Vec2Mm::new(x, 118.0),
            rotation_deg: 0.0,
            locked: false,
            group_id: Some(grp_mixer.clone()),
            notes: format!("Channel {} 60mm volume fader", ch + 1),
        });
        topology.pin_assignments.push(PinAssignment {
            id: format!("pa_fdr_{:02}", ch + 1),
            component_id: fdr_id.clone(),
            terminal: "WIPER".to_owned(),
            target_node: hw_mux.clone(),
            target_pin: format!("C{}", 12 + ch),
            electrical: ElectricalConfig {
                pull: PullMode::None,
                active_low: false,
                adc_bits: Some(12),
            },
        });
        behaviour.bindings.push(ComponentBinding {
            component_id: fdr_id,
            slot_id: "wiper".to_owned(),
            layer_id: layer_main.clone(),
            modifier_id: None,
            action: MidiAction::ControlChange {
                channel: 1,
                cc: 7 + ch as u8,
                min: 0,
                max: 127,
                mode: CcMode::Absolute,
            },
            feedback: None,
        });
    }

    // 6. Internal PCB ICs (placed cleanly on PCB layer inside enclosure)
    let mcu_comp_id = ComponentId::new("cmp_mcu_rp2040");
    let mux_comp_id = ComponentId::new("cmp_mux_analog");
    let sr_comp_id = ComponentId::new("cmp_sr_encoders");

    layout.components.push(ComponentInstance {
        id: mcu_comp_id,
        definition_id: DefinitionId::new("somatic.mcu.rp2040_pico"),
        name: "U1_RP2040".to_owned(),
        position_mm: Vec2Mm::new(118.0, 146.0),
        rotation_deg: 90.0,
        locked: false,
        group_id: None,
        notes: "Main USB-MIDI MCU mounted on rear carrier PCB".to_owned(),
    });
    layout.components.push(ComponentInstance {
        id: mux_comp_id.clone(),
        definition_id: DefinitionId::new("somatic.mux.cd74hc4067"),
        name: "U2_MUX16".to_owned(),
        position_mm: Vec2Mm::new(66.0, 146.0),
        rotation_deg: 90.0,
        locked: false,
        group_id: None,
        notes: "16-ch analog multiplexer for pads, pots, and faders".to_owned(),
    });
    layout.components.push(ComponentInstance {
        id: sr_comp_id,
        definition_id: DefinitionId::new("somatic.sr.74hc165"),
        name: "U3_SR165".to_owned(),
        position_mm: Vec2Mm::new(26.0, 146.0),
        rotation_deg: 90.0,
        locked: false,
        group_id: None,
        notes: "Daisy-chained shift register for quadrature encoders".to_owned(),
    });

    // Wire CD74HC4067 control/ADC pins to RP2040
    for (term, pin, adc) in [
        ("SIG", "GP26", Some(12)),
        ("S0", "GP6", None),
        ("S1", "GP7", None),
        ("S2", "GP8", None),
        ("S3", "GP9", None),
    ] {
        topology.pin_assignments.push(PinAssignment {
            id: format!("pa_mux_{term}"),
            component_id: mux_comp_id.clone(),
            terminal: term.to_owned(),
            target_node: hw_mcu.clone(),
            target_pin: pin.to_owned(),
            electrical: ElectricalConfig {
                pull: PullMode::None,
                active_low: false,
                adc_bits: adc,
            },
        });
    }

    // Daisy chains: 74HC165 encoder chain + WS2812B spatial LED chain
    topology.daisy_chains.push(DaisyChainConfig {
        id: ChainId::new("chn_enc_165"),
        name: "Encoder 74HC165 Chain (2x IC)".to_owned(),
        kind: DaisyChainKind::ShiftRegisterIn74Hc165,
        host_node: hw_mcu.clone(),
        data_pin: "GP16".to_owned(),
        clock_pin: Some("GP18".to_owned()),
        latch_pin: Some("GP17".to_owned()),
        chain_length: 16,
        entries: sr_chain_entries,
    });

    topology.daisy_chains.push(DaisyChainConfig {
        id: ChainId::new("chn_ws2812_spatial"),
        name: "WS2812B Spatial LED Chain".to_owned(),
        kind: DaisyChainKind::AddressableLedWs2812,
        host_node: hw_mcu,
        data_pin: "GP2".to_owned(),
        clock_pin: None,
        latch_pin: None,
        chain_length: led_idx.max(28),
        entries: led_chain_entries,
    });

    // Spatial LED Effects Stack
    let runtime = RuntimeConfig {
        effects: vec![
            SpatialLedEffect {
                id: EffectId::new("fx_enclosure_gradient"),
                name: "Ambient Enclosure Gradient".to_owned(),
                enabled: true,
                kind: SpatialEffectKind::SpatialGradient {
                    shape: GradientShape::Linear,
                    angle_deg: 18.0,
                    center_mm: Vec2Mm::new(w * 0.5, h * 0.5),
                    scale_mm: 260.0,
                    drift_speed: 0.04,
                },
                palette: vec![
                    ColorStop {
                        position: 0.0,
                        color: [14, 52, 112],
                    },
                    ColorStop {
                        position: 0.5,
                        color: [16, 118, 134],
                    },
                    ColorStop {
                        position: 1.0,
                        color: [142, 64, 34],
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
                    angle_deg: 32.0,
                    wavelength_mm: 155.0,
                    speed_mm_per_sec: 48.0,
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
                    origin_mm: Vec2Mm::new(76.0, 95.0),
                    follow_trigger_position: true,
                    speed_mm_per_sec: 125.0,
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
                        position: 0.45,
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

    SomaticProject {
        format_version: PROJECT_FORMAT_VERSION.to_owned(),
        metadata: ProjectMetadata {
            name: "Somatic M1 — Hybrid Performance Controller".to_owned(),
            author: "Somatic Reference Design (somati.cc)".to_owned(),
            description: "250x165mm DIY MIDI controller featuring 8 RGB velocity FSR pads, 4 illuminated rotary encoders, 4 channel strips (pot + 60mm fader), SSD1306 OLED, RP2040 MCU, CD74HC4067 analog mux, 74HC165 shift register chain, 2x2 transport matrix, and spatial WS2812B LED effects.".to_owned(),
            created_at: now,
            updated_at: now,
            tags: vec![
                "rp2040".to_owned(),
                "fsr".to_owned(),
                "ws2812b".to_owned(),
                "reference".to_owned(),
            ],
        },
        custom_definitions: Vec::new(),
        layout,
        topology,
        behaviour,
        runtime,
    }
}
