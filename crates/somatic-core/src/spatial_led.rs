use crate::behaviour::{FeedbackSource, FeedbackTargetMode};
use crate::engine::ControllerEngine;
use crate::geometry::Vec2Mm;
use crate::hardware::{DerivedSignalSource, DerivedTopology};
use crate::ids::{ComponentId, EffectId};
use crate::library::{ComponentRegistry, LedColorMode};
use crate::project::SomaticProject;
use crate::runtime::{
    BlendMode, ColorStop, EffectTrigger, GradientShape, SpatialEffectKind, Waveform,
};

#[derive(Clone, Debug)]
pub struct TriggerEvent {
    pub origin_mm: Vec2Mm,
    pub started_at_sec: f32,
    pub intensity: f32,
    pub source_component: Option<ComponentId>,
    pub target_effect: Option<EffectId>,
}

#[derive(Clone, Debug)]
pub struct SpatialLedRuntimeState {
    pub time_sec: f32,
    pub playing: bool,
    pub triggers: Vec<TriggerEvent>,
}

impl Default for SpatialLedRuntimeState {
    fn default() -> Self {
        Self {
            time_sec: 0.0,
            playing: true,
            triggers: Vec::new(),
        }
    }
}

impl SpatialLedRuntimeState {
    pub fn advance(&mut self, dt_sec: f32) {
        if self.playing {
            self.time_sec += dt_sec.max(0.0);
        }
        let now = self.time_sec;
        self.triggers.retain(|t| now - t.started_at_sec < 6.0);
    }

    pub fn push_trigger(
        &mut self,
        origin_mm: Vec2Mm,
        intensity: f32,
        source_component: Option<ComponentId>,
        target_effect: Option<EffectId>,
    ) {
        self.triggers.push(TriggerEvent {
            origin_mm,
            started_at_sec: self.time_sec,
            intensity: intensity.clamp(0.0, 1.0),
            source_component,
            target_effect,
        });
        if self.triggers.len() > 32 {
            self.triggers.remove(0);
        }
    }
}

/// Resolved electrical output address for an evaluated LED emitter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvaluatedLedAddress {
    AddressablePixel {
        chain_id: String,
        pixel_index: usize,
    },
    PwmRgbChannels {
        driver_id: String,
        chip_ref: String,
        r_channel: u8,
        g_channel: u8,
        b_channel: u8,
    },
    PwmMonoChannel {
        driver_id: String,
        chip_ref: String,
        channel: u8,
    },
    ShiftRegOutput {
        chain_id: String,
        chip_ref: String,
        bit_index: usize,
    },
    DirectGpio {
        mcu_ref: String,
        gpio_name: String,
    },
    Unmapped,
}

impl EvaluatedLedAddress {
    pub fn summary(&self) -> String {
        match self {
            Self::AddressablePixel {
                chain_id,
                pixel_index,
            } => format!("{chain_id}[#{pixel_index}]"),
            Self::PwmRgbChannels {
                chip_ref,
                r_channel,
                g_channel,
                b_channel,
                ..
            } => format!("{chip_ref} R:OUT{r_channel} G:OUT{g_channel} B:OUT{b_channel}"),
            Self::PwmMonoChannel {
                chip_ref, channel, ..
            } => format!("{chip_ref}.OUT{channel}"),
            Self::ShiftRegOutput {
                chip_ref,
                bit_index,
                ..
            } => format!("{chip_ref}[out bit {bit_index}]"),
            Self::DirectGpio { mcu_ref, gpio_name } => format!("{mcu_ref}.{gpio_name}"),
            Self::Unmapped => "Unmapped".to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct EvaluatedLed {
    pub component_id: ComponentId,
    pub slot_id: String,
    pub world_pos_mm: Vec2Mm,
    pub radius_mm: f32,
    pub color_mode: LedColorMode,
    pub color: [u8; 3],
    pub intensity: f32,
    /// Scalar brightness (`0.0..=1.0`) for monochrome LEDs (or max channel for RGB).
    pub mono_level: f32,
    /// 12-bit PWM output values (`0..=4095`) suitable for TLC5947 or high-resolution PWM drivers.
    pub pwm_12bit: [u16; 3],
    pub hardware_address: EvaluatedLedAddress,
}

pub struct SpatialLedEngine;

impl SpatialLedEngine {
    pub fn evaluate(
        project: &SomaticProject,
        registry: &ComponentRegistry,
        led_state: &SpatialLedRuntimeState,
        engine: &ControllerEngine,
    ) -> Vec<EvaluatedLed> {
        Self::evaluate_with_topology(project, None, registry, led_state, engine)
    }

    pub fn evaluate_with_topology(
        project: &SomaticProject,
        derived: Option<&DerivedTopology>,
        registry: &ComponentRegistry,
        led_state: &SpatialLedRuntimeState,
        engine: &ControllerEngine,
    ) -> Vec<EvaluatedLed> {
        let emitters = project
            .layout
            .world_led_emitters_in_system(&project.system, registry);
        let brightness = project
            .runtime
            .device_prefs
            .global_brightness
            .clamp(0.0, 1.0);
        let bpm_scale = (project.runtime.device_prefs.bpm / 120.0).clamp(0.1, 4.0);
        let t = led_state.time_sec * bpm_scale;

        let mut results = Vec::with_capacity(emitters.len());

        for emitter in emitters {
            let mut accum = [0.0f32; 3];

            for effect in &project.runtime.effects {
                if !effect.enabled || effect.opacity <= 0.0 {
                    continue;
                }
                if let Some(ref target_group) = effect.target_group
                    && emitter.group_id.as_ref() != Some(target_group)
                {
                    continue;
                }

                let sample = evaluate_effect_at(
                    effect,
                    emitter.world_pos_mm,
                    t,
                    led_state,
                    project.layout.enclosure.width_mm,
                    project.layout.enclosure.height_mm,
                );

                if let Some((rgb, alpha)) = sample {
                    let a = (alpha * effect.opacity).clamp(0.0, 1.0);
                    accum = blend_rgb(accum, rgb, a, effect.blend_mode);
                }
            }

            // Resolve feedback rules targeting this LED directly OR via a CompositeControl
            let composite_parent = project.layout.composite_for_member(&emitter.component_id);
            let led_index_in_composite = composite_parent.and_then(|comp| {
                comp.led_components
                    .iter()
                    .position(|id| id == &emitter.component_id)
                    .map(|idx| (idx, comp.led_components.len().max(1)))
            });

            for binding in &project.behaviour.bindings {
                let targets_this_led = binding.component_id == emitter.component_id
                    || composite_parent
                        .is_some_and(|comp| comp.primary_component == binding.component_id);
                if !targets_this_led {
                    continue;
                }
                let Some(ref fb) = binding.feedback else {
                    continue;
                };
                if !fb.enabled {
                    continue;
                }

                let value = match &fb.source {
                    FeedbackSource::LocalControlValue => engine
                        .control_values
                        .get(&binding.component_id)
                        .copied()
                        .unwrap_or(0.0),
                    FeedbackSource::IncomingMidiCc { channel, cc } => engine
                        .midi_cc_feedback
                        .get(&(*channel, *cc))
                        .copied()
                        .unwrap_or(0.0),
                    FeedbackSource::IncomingMidiNote { channel, note } => engine
                        .midi_note_feedback
                        .get(&(*channel, *note))
                        .copied()
                        .unwrap_or(0.0),
                    FeedbackSource::ActiveLayerIndicator => {
                        if binding.layer_id == engine.active_layer {
                            1.0
                        } else {
                            0.12
                        }
                    }
                };

                match &fb.target_mode {
                    FeedbackTargetMode::LedBrightness => {
                        if value > 0.01 {
                            let c = rgb_u8_to_f32(fb.on_color);
                            accum = blend_rgb(accum, c, value.clamp(0.0, 1.0), BlendMode::Add);
                        }
                    }
                    FeedbackTargetMode::LedColorSwitch => {
                        let c = if value > 0.5 {
                            rgb_u8_to_f32(fb.on_color)
                        } else {
                            rgb_u8_to_f32(fb.off_color)
                        };
                        accum = blend_rgb(accum, c, 0.85, BlendMode::Alpha);
                    }
                    FeedbackTargetMode::EncoderRingMeter => {
                        let lit = if let Some((ring_idx, ring_total)) = led_index_in_composite
                            && ring_total > 1
                        {
                            let threshold = (ring_idx as f32 + 0.5) / ring_total as f32;
                            ((value - threshold + 0.3) / 0.3).clamp(0.0, 1.0)
                        } else {
                            // Single integrated RGB encoder LED (e.g. PEL12T): proportional brightness
                            value.clamp(0.0, 1.0)
                        };
                        if lit > 0.01 {
                            let c = rgb_u8_to_f32(fb.on_color);
                            accum = blend_rgb(accum, c, lit, BlendMode::Add);
                        }
                    }
                    FeedbackTargetMode::DisplayReadout { .. }
                    | FeedbackTargetMode::TriggerSpatialEffect { .. } => {}
                }
            }

            let (final_rgb, mono_level, pwm_12bit) = if emitter.color_mode
                == LedColorMode::Monochrome
            {
                let lum = ((0.299 * accum[0] + 0.587 * accum[1] + 0.114 * accum[2]) * brightness)
                    .clamp(0.0, 1.0);
                let tint = rgb_u8_to_f32(emitter.fixed_color.unwrap_or([255, 180, 50]));
                let pwm = (lum * 4095.0).round() as u16;
                (
                    [tint[0] * lum, tint[1] * lum, tint[2] * lum],
                    lum,
                    [pwm, pwm, pwm],
                )
            } else {
                let s = [
                    (accum[0] * brightness).clamp(0.0, 1.0),
                    (accum[1] * brightness).clamp(0.0, 1.0),
                    (accum[2] * brightness).clamp(0.0, 1.0),
                ];
                let max_c = s[0].max(s[1]).max(s[2]);
                (
                    s,
                    max_c,
                    [
                        (s[0] * 4095.0).round() as u16,
                        (s[1] * 4095.0).round() as u16,
                        (s[2] * 4095.0).round() as u16,
                    ],
                )
            };

            let intensity = final_rgb[0].max(final_rgb[1]).max(final_rgb[2]);
            let hardware_address = derived
                .map(|d| resolve_hardware_led_address(&emitter.component_id, d))
                .unwrap_or(EvaluatedLedAddress::Unmapped);

            results.push(EvaluatedLed {
                component_id: emitter.component_id,
                slot_id: emitter.slot_id,
                world_pos_mm: emitter.world_pos_mm,
                radius_mm: emitter.radius_mm,
                color_mode: emitter.color_mode,
                color: [
                    (final_rgb[0] * 255.0).round() as u8,
                    (final_rgb[1] * 255.0).round() as u8,
                    (final_rgb[2] * 255.0).round() as u8,
                ],
                intensity,
                mono_level,
                pwm_12bit,
                hardware_address,
            });
        }

        results
    }
}

fn resolve_hardware_led_address(
    component_id: &ComponentId,
    derived: &DerivedTopology,
) -> EvaluatedLedAddress {
    for chain in &derived.led_chains {
        for px in &chain.pixels {
            if &px.component_id == component_id {
                return EvaluatedLedAddress::AddressablePixel {
                    chain_id: chain.id.clone(),
                    pixel_index: px.pixel_index,
                };
            }
        }
    }
    for drv in &derived.pwm_led_drivers {
        let mut r_ch = None;
        let mut g_ch = None;
        let mut b_ch = None;
        let mut mono_ch = None;
        let mut chip_ref = None;
        for out in &drv.outputs {
            if &out.component_id == component_id {
                chip_ref = Some(out.chip_ref.clone());
                match out.channel_label.as_deref() {
                    Some("R") => r_ch = Some(out.channel),
                    Some("G") => g_ch = Some(out.channel),
                    Some("B") => b_ch = Some(out.channel),
                    _ => mono_ch = Some(out.channel),
                }
            }
        }
        if let (Some(c_ref), Some(r), Some(g), Some(b)) = (chip_ref.clone(), r_ch, g_ch, b_ch) {
            return EvaluatedLedAddress::PwmRgbChannels {
                driver_id: drv.id.clone(),
                chip_ref: c_ref,
                r_channel: r,
                g_channel: g,
                b_channel: b,
            };
        }
        if let (Some(c_ref), Some(ch)) = (chip_ref, mono_ch.or(r_ch).or(g_ch).or(b_ch)) {
            return EvaluatedLedAddress::PwmMonoChannel {
                driver_id: drv.id.clone(),
                chip_ref: c_ref,
                channel: ch,
            };
        }
    }
    for led in &derived.direct_leds {
        if &led.component_id == component_id {
            return match &led.source {
                DerivedSignalSource::ShiftRegisterOutBit {
                    chain_id,
                    chip_ref,
                    bit_index,
                } => EvaluatedLedAddress::ShiftRegOutput {
                    chain_id: chain_id.clone(),
                    chip_ref: chip_ref.clone(),
                    bit_index: *bit_index,
                },
                DerivedSignalSource::McuGpio {
                    mcu_ref, gpio_name, ..
                } => EvaluatedLedAddress::DirectGpio {
                    mcu_ref: mcu_ref.clone(),
                    gpio_name: gpio_name.clone(),
                },
                DerivedSignalSource::PwmDriverChannel {
                    driver_id,
                    chip_ref,
                    channel,
                } => EvaluatedLedAddress::PwmMonoChannel {
                    driver_id: driver_id.clone(),
                    chip_ref: chip_ref.clone(),
                    channel: *channel,
                },
                _ => EvaluatedLedAddress::Unmapped,
            };
        }
    }
    EvaluatedLedAddress::Unmapped
}

fn evaluate_effect_at(
    effect: &crate::runtime::SpatialLedEffect,
    pos: Vec2Mm,
    t: f32,
    state: &SpatialLedRuntimeState,
    enc_w: f32,
    enc_h: f32,
) -> Option<([f32; 3], f32)> {
    match &effect.kind {
        SpatialEffectKind::DirectionalWave {
            angle_deg,
            wavelength_mm,
            speed_mm_per_sec,
            waveform,
        } => {
            let rad = angle_deg.to_radians();
            let dir = Vec2Mm::new(rad.cos(), rad.sin());
            let proj = pos.x * dir.x + pos.y * dir.y;
            let wl = wavelength_mm.max(1.0);
            let phase = ((proj - speed_mm_per_sec * t) / wl).rem_euclid(1.0);
            let wave_val = eval_waveform(*waveform, phase);
            let rgb = sample_palette(&effect.palette, wave_val);
            Some((rgb, wave_val))
        }
        SpatialEffectKind::RadialRipple {
            origin_mm,
            follow_trigger_position,
            speed_mm_per_sec,
            ring_width_mm,
            decay_per_sec,
            repeat_period_sec,
        } => {
            let width = ring_width_mm.max(2.0);
            let mut best_rgb = [0.0f32; 3];
            let mut best_alpha = 0.0f32;

            let is_continuous = matches!(effect.trigger, EffectTrigger::Continuous);

            if is_continuous {
                let period = repeat_period_sec.unwrap_or(2.5).max(0.2);
                let age = state.time_sec.rem_euclid(period);
                let radius = age * speed_mm_per_sec.max(1.0);
                let dist = pos.distance(*origin_mm);
                let delta = (dist - radius) / width;
                let ring = (-delta * delta * 2.0).exp();
                let atten = (-age * decay_per_sec.max(0.0)).exp();
                let alpha = (ring * atten).clamp(0.0, 1.0);
                if alpha > 0.005 {
                    let norm_r = (radius / enc_w.hypot(enc_h).max(1.0)).clamp(0.0, 1.0);
                    best_rgb = sample_palette(&effect.palette, norm_r);
                    best_alpha = alpha;
                }
            } else {
                for trig in &state.triggers {
                    if let Some(ref te) = trig.target_effect
                        && te != &effect.id
                    {
                        continue;
                    }
                    if let EffectTrigger::OnComponentActuated {
                        component_id: Some(ref cid),
                    } = effect.trigger
                        && trig.source_component.as_ref() != Some(cid)
                    {
                        continue;
                    }
                    let age = state.time_sec - trig.started_at_sec;
                    if age < 0.0 {
                        continue;
                    }
                    let center = if *follow_trigger_position {
                        trig.origin_mm
                    } else {
                        *origin_mm
                    };
                    let radius = age * speed_mm_per_sec.max(1.0);
                    let dist = pos.distance(center);
                    let delta = (dist - radius) / width;
                    let ring = (-delta * delta * 2.0).exp();
                    let atten = (-age * decay_per_sec.max(0.0)).exp() * trig.intensity;
                    let alpha = (ring * atten).clamp(0.0, 1.0);
                    if alpha > 0.005 {
                        let p = (age * 0.6).clamp(0.0, 1.0);
                        let c = sample_palette(&effect.palette, p);
                        best_rgb = [
                            (best_rgb[0] + c[0] * alpha).min(1.0),
                            (best_rgb[1] + c[1] * alpha).min(1.0),
                            (best_rgb[2] + c[2] * alpha).min(1.0),
                        ];
                        best_alpha = (best_alpha + alpha).min(1.0);
                    }
                }
            }

            if best_alpha > 0.005 {
                Some((best_rgb, best_alpha))
            } else {
                None
            }
        }
        SpatialEffectKind::SpatialGradient {
            shape,
            angle_deg,
            center_mm,
            scale_mm,
            drift_speed,
        } => {
            let scale = scale_mm.max(10.0);
            let rel = pos - *center_mm;
            let raw_t = match shape {
                GradientShape::Linear => {
                    let rad = angle_deg.to_radians();
                    let proj = rel.x * rad.cos() + rel.y * rad.sin();
                    (proj / scale) + 0.5 + t * drift_speed
                }
                GradientShape::Radial => (rel.length() / scale) - t * drift_speed,
                GradientShape::Conical => {
                    let a = rel.y.atan2(rel.x) / std::f32::consts::TAU;
                    a + angle_deg / 360.0 + t * drift_speed
                }
            };
            let u = raw_t.rem_euclid(1.0);
            let rgb = sample_palette(&effect.palette, u);
            Some((rgb, 1.0))
        }
        SpatialEffectKind::ReactivePulse {
            radius_mm,
            decay_per_sec,
        } => {
            let rad = radius_mm.max(4.0);
            let mut accum = [0.0f32; 3];
            let mut max_a = 0.0f32;
            for trig in &state.triggers {
                if let Some(ref te) = trig.target_effect
                    && te != &effect.id
                {
                    continue;
                }
                if let EffectTrigger::OnComponentActuated {
                    component_id: Some(ref cid),
                } = effect.trigger
                    && trig.source_component.as_ref() != Some(cid)
                {
                    continue;
                }
                let age = state.time_sec - trig.started_at_sec;
                if age < 0.0 {
                    continue;
                }
                let d = pos.distance(trig.origin_mm);
                if d > rad * 1.5 {
                    continue;
                }
                let spatial = (1.0 - d / rad).clamp(0.0, 1.0);
                let temporal = (-age * decay_per_sec.max(0.1)).exp() * trig.intensity;
                let a = (spatial * temporal).clamp(0.0, 1.0);
                if a > 0.005 {
                    let c = sample_palette(&effect.palette, 1.0 - temporal);
                    accum = [
                        (accum[0] + c[0] * a).min(1.0),
                        (accum[1] + c[1] * a).min(1.0),
                        (accum[2] + c[2] * a).min(1.0),
                    ];
                    max_a = max_a.max(a);
                }
            }
            if max_a > 0.005 {
                Some((accum, max_a))
            } else {
                None
            }
        }
        SpatialEffectKind::SolidColor => {
            let rgb = sample_palette(&effect.palette, 0.0);
            Some((rgb, 1.0))
        }
    }
}

pub fn eval_waveform(waveform: Waveform, phase: f32) -> f32 {
    let p = phase.rem_euclid(1.0);
    match waveform {
        Waveform::Sine => 0.5 + 0.5 * (p * std::f32::consts::TAU).sin(),
        Waveform::Triangle => 1.0 - (2.0 * p - 1.0).abs(),
        Waveform::Sawtooth => p,
        Waveform::Pulse => {
            if p < 0.28 {
                1.0
            } else {
                0.0
            }
        }
    }
}

pub fn sample_palette(stops: &[ColorStop], t: f32) -> [f32; 3] {
    if stops.is_empty() {
        return [1.0, 1.0, 1.0];
    }
    if stops.len() == 1 {
        return rgb_u8_to_f32(stops[0].color);
    }
    let t = t.clamp(0.0, 1.0);
    let mut sorted: Vec<&ColorStop> = stops.iter().collect();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));

    if t <= sorted[0].position {
        return rgb_u8_to_f32(sorted[0].color);
    }
    if t >= sorted[sorted.len() - 1].position {
        return rgb_u8_to_f32(sorted[sorted.len() - 1].color);
    }
    for win in sorted.windows(2) {
        let a = win[0];
        let b = win[1];
        if t >= a.position && t <= b.position {
            let span = (b.position - a.position).max(0.0001);
            let f = (t - a.position) / span;
            let ca = rgb_u8_to_f32(a.color);
            let cb = rgb_u8_to_f32(b.color);
            return [
                ca[0] + (cb[0] - ca[0]) * f,
                ca[1] + (cb[1] - ca[1]) * f,
                ca[2] + (cb[2] - ca[2]) * f,
            ];
        }
    }
    rgb_u8_to_f32(sorted[0].color)
}

fn rgb_u8_to_f32(c: [u8; 3]) -> [f32; 3] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
    ]
}

fn blend_rgb(dst: [f32; 3], src: [f32; 3], alpha: f32, mode: BlendMode) -> [f32; 3] {
    match mode {
        BlendMode::Add => [
            (dst[0] + src[0] * alpha).min(1.0),
            (dst[1] + src[1] * alpha).min(1.0),
            (dst[2] + src[2] * alpha).min(1.0),
        ],
        BlendMode::Alpha => [
            dst[0] * (1.0 - alpha) + src[0] * alpha,
            dst[1] * (1.0 - alpha) + src[1] * alpha,
            dst[2] * (1.0 - alpha) + src[2] * alpha,
        ],
        BlendMode::Screen => {
            let s = [src[0] * alpha, src[1] * alpha, src[2] * alpha];
            [
                1.0 - (1.0 - dst[0]) * (1.0 - s[0]),
                1.0 - (1.0 - dst[1]) * (1.0 - s[1]),
                1.0 - (1.0 - dst[2]) * (1.0 - s[2]),
            ]
        }
        BlendMode::Multiply => {
            let m = [
                1.0 - alpha + src[0] * alpha,
                1.0 - alpha + src[1] * alpha,
                1.0 - alpha + src[2] * alpha,
            ];
            [dst[0] * m[0], dst[1] * m[1], dst[2] * m[2]]
        }
    }
}
