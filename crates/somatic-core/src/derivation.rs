use crate::hardware::{
    CircuitIssue, CircuitIssueSeverity, DerivedAnalogInput, DerivedBus, DerivedBusDevice,
    DerivedDirectInput, DerivedDirectLed, DerivedEncoder, DerivedLedChain, DerivedLedPixel,
    DerivedMatrixCell, DerivedMcu, DerivedMcuPinUsage, DerivedMultiplexer, DerivedPullMode,
    DerivedPwmLedDriver, DerivedPwmOutput, DerivedShiftBit, DerivedShiftChain, DerivedSignalSource,
    DerivedSwitchMatrix, DerivedTopology, ImportedComponent, ImportedHardware, ImportedNet,
    NetNode,
};
use crate::ids::ComponentId;
use crate::library::{
    ComponentClass, ComponentDefinition, ComponentRegistry, DriverPattern, McuPinCap, McuPinSpec,
    PassiveKind, PinRole, ShiftDirection, kicad_props,
};
use std::collections::{BTreeMap, BTreeSet};

type McuPinRoles = BTreeMap<(ComponentId, String), (String, String, Option<u8>, String)>;
type McuNetEntry = (ComponentId, String, McuPinSpec, Option<f32>);
type MuxNetEntry = (ComponentId, String, u8, ComponentId, String, McuPinSpec);
type BusGroupEntry = (
    ComponentId,
    String,
    String,
    String,
    bool,
    Vec<DerivedBusDevice>,
);

#[derive(Clone, Debug)]
struct TracedMcuSignal {
    mcu: McuNetEntry,
    mcu_net_name: String,
    series_resistor: Option<String>,
    level_shifter: Option<(String, Option<f32>)>,
    via_unverified_harness: bool,
}

/// Data-driven circuit derivation engine.
///
/// Uses `ComponentRegistry` (`pin_roles` & `circuit_requirements`) as the single source of truth
/// to derive Raspberry Pi Pico direct GPIO, analog/FSR dividers, encoders, switch matrices,
/// 74HC165, 74HC595, CD74HC4067, TLC5947, SK6812/WS2812B, and I2C OLED topologies while
/// explicitly reporting pull-up, floating-pin, voltage-domain, driver, and unsupported issues.
pub fn derive_topology(
    hardware: &ImportedHardware,
    registry: &ComponentRegistry,
) -> DerivedTopology {
    let mut topo = DerivedTopology::default();
    if hardware.components.is_empty() {
        return topo;
    }

    let mut defs: BTreeMap<ComponentId, &ComponentDefinition> = BTreeMap::new();
    let mut mcu_components: Vec<&ImportedComponent> = Vec::new();
    let mut resistors: BTreeSet<ComponentId> = BTreeSet::new();
    let mut diodes: BTreeSet<ComponentId> = BTreeSet::new();
    let mut connectors: BTreeSet<ComponentId> = BTreeSet::new();
    let mut buffers: Vec<(&ImportedComponent, &ComponentDefinition)> = Vec::new();

    for comp in &hardware.components {
        let def = registry
            .get(comp.effective_definition_id())
            .or_else(|| registry.get(&crate::ids::DefinitionId::new("somatic.unclassified")));
        if let Some(d) = def {
            defs.insert(comp.id.clone(), d);
            match d.circuit_requirements.driver_pattern {
                DriverPattern::McuHost => mcu_components.push(comp),
                DriverPattern::LevelShifterBuffer => buffers.push((comp, d)),
                DriverPattern::Passive => match d.passive_kind() {
                    Some(PassiveKind::Resistor) => {
                        resistors.insert(comp.id.clone());
                    }
                    Some(PassiveKind::Diode) => {
                        diodes.insert(comp.id.clone());
                    }
                    Some(PassiveKind::Connector) => {
                        connectors.insert(comp.id.clone());
                    }
                    _ => {}
                },
                _ => {
                    if d.class == ComponentClass::Unclassified {
                        topo.issues.push(CircuitIssue {
                            code: "HW001".to_owned(),
                            severity: CircuitIssueSeverity::Unsupported,
                            message: format!(
                                "Unclassified KiCad component '{}' ({} / '{}')",
                                comp.reference, comp.lib_id, comp.value
                            ),
                            hint: Some(
                                "Use a Somatic KiCad symbol, add Somatic_Role in KiCad, or assign an override."
                                    .to_owned(),
                            ),
                            component_ids: vec![comp.id.clone()],
                            net_name: None,
                        });
                    }
                }
            }
        }
    }

    if mcu_components.is_empty() {
        topo.issues.push(CircuitIssue {
            code: "HW002".to_owned(),
            severity: CircuitIssueSeverity::Error,
            message: "No supported MCU found in imported KiCad schematic".to_owned(),
            hint: Some(
                "Add a Raspberry Pi Pico (Somatic:RaspberryPi_Pico or MCU_Module:RaspberryPi_Pico)."
                    .to_owned(),
            ),
            component_ids: vec![],
            net_name: None,
        });
        return topo;
    }

    // 1. Validate required pins (floating pins) & power supply rails on all active components
    validate_required_pins_and_power(hardware, &defs, &mut topo);

    // 2. Map every net connected directly to an MCU GPIO/ADC pin
    let mut mcu_net_map: BTreeMap<String, McuNetEntry> = BTreeMap::new();
    let mut mcu_pin_roles: McuPinRoles = BTreeMap::new();

    for mcu in &mcu_components {
        let mcu_def = defs[&mcu.id];
        let max_v = mcu_def.circuit_requirements.max_signal_voltage_v;
        for (net, node) in hardware.nets_for_component(&mcu.id) {
            if net.is_power || net.is_ground || is_synthetic_unconnected_net(net) {
                continue;
            }
            if let Some(pin_spec) = mcu_def.find_mcu_pin(&node.pin_number, &node.pin_name) {
                if pin_spec.has(McuPinCap::Power) || pin_spec.has(McuPinCap::Ground) {
                    continue;
                }
                mcu_net_map.insert(
                    net.name.clone(),
                    (
                        mcu.id.clone(),
                        mcu.reference.clone(),
                        pin_spec.clone(),
                        max_v,
                    ),
                );
                mcu_pin_roles.insert(
                    (mcu.id.clone(), pin_spec.physical_pin.clone()),
                    (
                        pin_spec.gpio_name.clone(),
                        net.name.clone(),
                        pin_spec.adc_channel,
                        "Connected".to_owned(),
                    ),
                );
            }
        }
    }

    // Validate enabled/disabled channels on voltage-level translator / bus buffer ICs
    // Build reverse map: output_net_name -> (input_net, buf_ref, vdd_voltage, oe_valid)
    let mut buffer_out_to_in: BTreeMap<
        String,
        (&ImportedNet, String, Option<f32>, bool, ComponentId),
    > = BTreeMap::new();
    for &(buf, bdef) in &buffers {
        let vdd_v =
            find_role_net(hardware, buf, bdef, PinRole::PowerVdd).and_then(|(n, _)| n.voltage_v);
        for ch in 0..4u8 {
            let Some((out_net, _)) = find_role_net(hardware, buf, bdef, PinRole::BufferOut(ch))
            else {
                continue;
            };
            let Some((in_net, _)) = find_role_net(hardware, buf, bdef, PinRole::BufferIn(ch))
            else {
                continue;
            };
            let oe_net = find_role_net(hardware, buf, bdef, PinRole::BufferOe(ch)).map(|(n, _)| n);
            let oe_enabled =
                oe_net.is_some_and(|n| n.is_ground || mcu_net_map.contains_key(&n.name));
            if !oe_enabled {
                topo.issues.push(CircuitIssue {
                    code: "HW084".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Buffer / level shifter '{}' channel {} active-low /OE is disabled or floating",
                        buf.reference,
                        ch + 1
                    ),
                    hint: Some("Tie /OE to GND (or an MCU enable GPIO) to enable the level shifter output.".to_owned()),
                    component_ids: vec![buf.id.clone()],
                    net_name: oe_net.map(|n| n.name.clone()),
                });
            }
            buffer_out_to_in.insert(
                out_net.name.clone(),
                (
                    in_net,
                    buf.reference.clone(),
                    vdd_v,
                    oe_enabled,
                    buf.id.clone(),
                ),
            );
        }
    }

    struct TraceState<'a> {
        net: &'a ImportedNet,
        series_resistor: Option<String>,
        level_shifter: Option<(String, Option<f32>)>,
        via_unverified_harness: bool,
        depth: u8,
    }

    // Generalized BFS tracer: traces a signal net directly, across 2-pin series damping/protection
    // resistors (e.g. 33Ω SCAN_CLK/SCAN_LOAD, 220Ω RGB_DIN), and/or backwards through enabled
    // voltage-level translators / bus buffers (e.g. 74AHCT125) to an MCU GPIO!
    let trace_to_mcu = |start_net: &ImportedNet| -> Option<TracedMcuSignal> {
        let mut queue: std::collections::VecDeque<TraceState<'_>> =
            std::collections::VecDeque::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        seen.insert(start_net.name.as_str());
        queue.push_back(TraceState {
            net: start_net,
            series_resistor: None,
            level_shifter: None,
            via_unverified_harness: start_net.provenance.is_unverified_harness(),
            depth: 0,
        });

        while let Some(state) = queue.pop_front() {
            let cur_net = state.net;
            let series_r = state.series_resistor;
            let shifter = state.level_shifter;
            let unverified = state.via_unverified_harness;
            let depth = state.depth;
            if let Some(entry) = mcu_net_map.get(&cur_net.name) {
                return Some(TracedMcuSignal {
                    mcu: entry.clone(),
                    mcu_net_name: cur_net.name.clone(),
                    series_resistor: series_r,
                    level_shifter: shifter,
                    via_unverified_harness: unverified,
                });
            }
            if depth >= 4 {
                continue;
            }
            // Traverse across 2-pin series resistors
            for node in &cur_net.nodes {
                if resistors.contains(&node.component_id) {
                    for (other_net, other_node) in hardware.nets_for_component(&node.component_id) {
                        if other_node.pin_number != node.pin_number
                            && !other_net.is_power
                            && !other_net.is_ground
                            && seen.insert(other_net.name.as_str())
                        {
                            queue.push_back(TraceState {
                                net: other_net,
                                series_resistor: series_r
                                    .clone()
                                    .or_else(|| Some(node.reference.clone())),
                                level_shifter: shifter.clone(),
                                via_unverified_harness: unverified
                                    || other_net.provenance.is_unverified_harness(),
                                depth: depth + 1,
                            });
                        }
                    }
                }
            }
            // Traverse backwards through enabled buffer / level-shifter channels (Y -> A)
            if let Some((in_net, buf_ref, vdd_v, oe_enabled, _)) =
                buffer_out_to_in.get(&cur_net.name)
                && *oe_enabled
                && seen.insert(in_net.name.as_str())
            {
                queue.push_back(TraceState {
                    net: in_net,
                    series_resistor: series_r.clone(),
                    level_shifter: shifter.clone().or_else(|| Some((buf_ref.clone(), *vdd_v))),
                    via_unverified_harness: unverified || in_net.provenance.is_unverified_harness(),
                    depth: depth + 1,
                });
            }
        }
        None
    };

    // Helper: detect pull-up or pull-down resistor on a signal net
    let detect_pull_resistor = |sig_net: &ImportedNet| -> (DerivedPullMode, Option<String>) {
        for node in &sig_net.nodes {
            if resistors.contains(&node.component_id) {
                for (other_net, other_node) in hardware.nets_for_component(&node.component_id) {
                    if other_node.pin_number != node.pin_number {
                        if other_net.is_power {
                            return (
                                DerivedPullMode::ExternalPullUp,
                                Some(node.reference.clone()),
                            );
                        }
                        if other_net.is_ground {
                            return (
                                DerivedPullMode::ExternalPullDown,
                                Some(node.reference.clone()),
                            );
                        }
                    }
                }
            }
        }
        (DerivedPullMode::InternalRecommended, None)
    };

    // 3. Derive Expanders & Drivers
    let mut sr_in_net_map: BTreeMap<String, DerivedSignalSource> = BTreeMap::new();
    derive_shift_in_chains(
        hardware,
        &defs,
        &resistors,
        &connectors,
        &trace_to_mcu,
        &mut mcu_pin_roles,
        &mut sr_in_net_map,
        &mut topo,
    );

    let mut sr_out_net_map: BTreeMap<String, DerivedSignalSource> = BTreeMap::new();
    derive_shift_out_chains(
        hardware,
        &defs,
        &trace_to_mcu,
        &mut mcu_pin_roles,
        &mut sr_out_net_map,
        &mut topo,
    );

    let mut mux_net_map: BTreeMap<String, MuxNetEntry> = BTreeMap::new();
    derive_multiplexers(
        hardware,
        &defs,
        &mcu_net_map,
        &mut mcu_pin_roles,
        &mut mux_net_map,
        &mut topo,
    );

    let mut pwm_out_net_map: BTreeMap<String, DerivedSignalSource> = BTreeMap::new();
    derive_spi_pwm_led_drivers(
        hardware,
        &defs,
        &resistors,
        &trace_to_mcu,
        &mut mcu_pin_roles,
        &mut pwm_out_net_map,
        &mut topo,
    );

    derive_addressable_led_chains(
        hardware,
        &defs,
        &connectors,
        &trace_to_mcu,
        &mut mcu_pin_roles,
        &mut topo,
    );

    derive_i2c_buses(
        hardware,
        &defs,
        &mcu_net_map,
        &detect_pull_resistor,
        &mut mcu_pin_roles,
        &mut topo,
    );

    // 4. Derive Switch Matrices (diode-isolated or un-dioded two-GPIO switches)
    let mut matrix_switch_ids: BTreeSet<ComponentId> = BTreeSet::new();
    derive_switch_matrices(
        hardware,
        &defs,
        &diodes,
        &mcu_net_map,
        &mut mcu_pin_roles,
        &mut matrix_switch_ids,
        &mut topo,
    );

    // 5. Derive User Controls & Discrete LEDs via DriverPattern (zero hardcoded part IDs!)
    for comp in &hardware.components {
        let Some(&def) = defs.get(&comp.id) else {
            continue;
        };
        match def.circuit_requirements.driver_pattern {
            DriverPattern::DigitalSwitch => {
                if !matrix_switch_ids.contains(&comp.id) {
                    derive_button(
                        comp,
                        hardware,
                        &resistors,
                        &trace_to_mcu,
                        &detect_pull_resistor,
                        &sr_in_net_map,
                        &mut mcu_pin_roles,
                        &mut topo,
                    );
                }
            }
            DriverPattern::QuadratureEncoder => {
                derive_encoder(
                    comp,
                    def,
                    hardware,
                    &resistors,
                    &trace_to_mcu,
                    &detect_pull_resistor,
                    &sr_in_net_map,
                    &mut mcu_pin_roles,
                    &mut topo,
                );
            }
            DriverPattern::AnalogControl => {
                derive_analog_control(
                    comp,
                    def,
                    hardware,
                    &trace_to_mcu,
                    &detect_pull_resistor,
                    &mux_net_map,
                    &mut mcu_pin_roles,
                    &mut topo,
                );
            }
            DriverPattern::DirectLed => {
                derive_discrete_led(
                    comp,
                    def,
                    hardware,
                    &resistors,
                    &trace_to_mcu,
                    &sr_out_net_map,
                    &pwm_out_net_map,
                    &mut mcu_pin_roles,
                    &mut topo,
                );
            }
            _ => {}
        }
    }

    // 6. Populate DerivedMcu pin usage tables
    for mcu in &mcu_components {
        let mcu_def = defs[&mcu.id];
        let mut pin_usage = Vec::new();
        for ((mid, phys), (gpio, net_name, adc_ch, role)) in &mcu_pin_roles {
            if mid == &mcu.id {
                pin_usage.push(DerivedMcuPinUsage {
                    physical_pin: phys.clone(),
                    gpio_name: gpio.clone(),
                    adc_channel: *adc_ch,
                    net_name: net_name.clone(),
                    assigned_role: role.clone(),
                });
            }
        }
        pin_usage.sort_by(|a, b| {
            let pa = a.physical_pin.parse::<u32>().unwrap_or(u32::MAX);
            let pb = b.physical_pin.parse::<u32>().unwrap_or(u32::MAX);
            pa.cmp(&pb)
                .then_with(|| a.physical_pin.cmp(&b.physical_pin))
        });
        topo.mcus.push(DerivedMcu {
            component_id: mcu.id.clone(),
            reference: mcu.reference.clone(),
            model: mcu_def.name.clone(),
            pin_usage,
        });
    }

    topo
}

/// Resolve the net attached to a specific `PinRole` on a component using `Somatic_PinMap` or registry `pin_roles`.
fn is_connected_net(net: &ImportedNet) -> bool {
    if net.is_power || net.is_ground {
        return true;
    }
    net.nodes.len() > 1 && !net.name.starts_with("unconnected-(")
}

fn find_role_net<'a>(
    hardware: &'a ImportedHardware,
    comp: &ImportedComponent,
    def: &ComponentDefinition,
    role: PinRole,
) -> Option<(&'a ImportedNet, &'a NetNode)> {
    // Check explicit Somatic_PinMap override first (e.g. "A=1,B=2,SW=4")
    if let Some(pmap) = comp.properties.get(kicad_props::PIN_MAP) {
        let role_key = match role {
            PinRole::EncoderA => Some("A"),
            PinRole::EncoderB => Some("B"),
            PinRole::EncoderSw1 => Some("SW"),
            PinRole::AnalogWiper => Some("WIPER"),
            PinRole::LedDataIn => Some("DIN"),
            PinRole::LedDataOut => Some("DOUT"),
            _ => None,
        };
        if let Some(rk) = role_key {
            for pair in pmap.split(',') {
                if let Some((k, v)) = pair.split_once('=')
                    && k.trim().eq_ignore_ascii_case(rk)
                {
                    let target = v.trim();
                    for (net, node) in hardware.nets_for_component(&comp.id) {
                        if !is_connected_net(net) {
                            continue;
                        }
                        if node.pin_number.eq_ignore_ascii_case(target)
                            || node.pin_name.eq_ignore_ascii_case(target)
                        {
                            return Some((net, node));
                        }
                    }
                }
            }
        }
    }

    let spec = def.pin_spec(role)?;
    for (net, node) in hardware.nets_for_component(&comp.id) {
        if !is_connected_net(net) {
            continue;
        }
        if spec.matches(&node.pin_number, &node.pin_name) {
            return Some((net, node));
        }
    }
    None
}

fn validate_required_pins_and_power(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    topo: &mut DerivedTopology,
) {
    for comp in &hardware.components {
        let Some(&def) = defs.get(&comp.id) else {
            continue;
        };
        if def.is_passive()
            || def.class == ComponentClass::Unclassified
            || def.circuit_requirements.driver_pattern == DriverPattern::McuHost
        {
            continue;
        }

        // Check floating required pins
        for req in def.required_pin_roles() {
            let connected = find_role_net(hardware, comp, def, req.role);
            if connected.is_none() {
                // Power pins are checked separately with dedicated HW082 diagnostics
                if matches!(req.role, PinRole::PowerVdd | PinRole::PowerVss) {
                    continue;
                }
                topo.issues.push(CircuitIssue {
                    code: "HW090".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Floating required pin {:?} on '{}' ({})",
                        req.role, comp.reference, def.name
                    ),
                    hint: Some(format!(
                        "Connect pin {} ({}) on '{}'.",
                        req.pin_names.first().cloned().unwrap_or_default(),
                        req.pin_numbers.first().cloned().unwrap_or_default(),
                        comp.reference
                    )),
                    component_ids: vec![comp.id.clone()],
                    net_name: None,
                });
            }
        }

        // Check supply power rails & operating voltage range
        if def.circuit_requirements.requires_power_rails {
            let vdd = find_role_net(hardware, comp, def, PinRole::PowerVdd);
            let vss = find_role_net(hardware, comp, def, PinRole::PowerVss);
            if vdd.is_none() || vss.is_none() {
                topo.issues.push(CircuitIssue {
                    code: "HW082".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Active IC/device '{}' is missing {} power rail connection",
                        comp.reference,
                        match (vdd.is_none(), vss.is_none()) {
                            (true, true) => "VDD and GND",
                            (true, false) => "VDD/VCC",
                            (false, true) => "GND/VSS",
                            _ => "",
                        }
                    ),
                    hint: Some("Connect power and ground supply pins in KiCad.".to_owned()),
                    component_ids: vec![comp.id.clone()],
                    net_name: None,
                });
            } else if let Some((vdd_net, _)) = vdd
                && let (Some(rail_v), Some((min_v, max_v))) = (
                    vdd_net.voltage_v,
                    def.circuit_requirements.supply_voltage_range_v,
                )
                && (rail_v < min_v || rail_v > max_v)
            {
                topo.issues.push(CircuitIssue {
                    code: "HW083".to_owned(),
                    severity: CircuitIssueSeverity::Warning,
                    message: format!(
                        "'{}' powered by '{}' ({:.1}V), outside rated {:.1}V–{:.1}V supply range",
                        comp.reference, vdd_net.name, rail_v, min_v, max_v
                    ),
                    hint: Some(
                        "Verify supply rail voltage or use a compatible level/rail.".to_owned(),
                    ),
                    component_ids: vec![comp.id.clone()],
                    net_name: Some(vdd_net.name.clone()),
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn derive_shift_in_chains(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    resistors: &BTreeSet<ComponentId>,
    connectors: &BTreeSet<ComponentId>,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<TracedMcuSignal>,
    mcu_pin_roles: &mut McuPinRoles,
    sr_net_to_signal: &mut BTreeMap<String, DerivedSignalSource>,
    topo: &mut DerivedTopology,
) {
    let chips: Vec<(&ImportedComponent, &ComponentDefinition)> = hardware
        .components
        .iter()
        .filter_map(|c| {
            let &d = defs.get(&c.id)?;
            (d.circuit_requirements.driver_pattern == DriverPattern::ShiftRegisterIn)
                .then_some((c, d))
        })
        .collect();
    if chips.is_empty() {
        return;
    }

    let mut visited = BTreeSet::new();
    let mut chain_idx = 0usize;

    for &(chip, def) in &chips {
        let Some((qh_net, _)) = find_role_net(hardware, chip, def, PinRole::ShiftSerialOut) else {
            continue;
        };
        let Some(data_traced) = trace_to_mcu(qh_net) else {
            continue;
        };
        let (mcu_id, mcu_ref, data_spec, _) = data_traced.mcu;

        let clk_traced = find_role_net(hardware, chip, def, PinRole::ShiftClock)
            .and_then(|(n, _)| trace_to_mcu(n));
        let latch_traced = find_role_net(hardware, chip, def, PinRole::ShiftLatch)
            .and_then(|(n, _)| trace_to_mcu(n));

        let (Some(clk_t), Some(latch_t)) = (clk_traced, latch_traced) else {
            topo.issues.push(CircuitIssue {
                code: "HW010".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Input shift register '{}' on {}.{} is missing MCU CLK or SH/LD connection",
                    chip.reference, mcu_ref, data_spec.gpio_name
                ),
                hint: Some("Connect CLK and SH/LD pins to MCU GPIOs.".to_owned()),
                component_ids: vec![chip.id.clone()],
                net_name: Some(qh_net.name.clone()),
            });
            continue;
        };

        let clk_pin = clk_t.mcu.2;
        let latch_pin = latch_t.mcu.2;
        let mut series_resistor_refs = Vec::new();
        for sr in [
            data_traced.series_resistor,
            clk_t.series_resistor,
            latch_t.series_resistor,
        ]
        .into_iter()
        .flatten()
        {
            if !series_resistor_refs.contains(&sr) {
                series_resistor_refs.push(sr);
            }
        }
        let mut via_unverified_harness = data_traced.via_unverified_harness
            || clk_t.via_unverified_harness
            || latch_t.via_unverified_harness;

        let mut chain_chips = vec![(chip, def)];
        visited.insert(chip.id.clone());
        let mut current = (chip, def);
        while let Some((ser_net, _)) =
            find_role_net(hardware, current.0, current.1, PinRole::ShiftSerialIn)
        {
            if ser_net.is_ground || ser_net.is_power {
                break;
            }
            let next = chips.iter().copied().find(|(cand, cdef)| {
                !visited.contains(&cand.id)
                    && find_role_net(hardware, cand, cdef, PinRole::ShiftSerialOut)
                        .is_some_and(|(n, _)| n.name == ser_net.name)
            });
            if let Some(nc) = next {
                via_unverified_harness |= ser_net.provenance.is_unverified_harness();
                visited.insert(nc.0.id.clone());
                chain_chips.push(nc);
                current = nc;
            } else {
                break;
            }
        }

        // Validate ~{CE} clock-enable pin on every 74HC165 that exposes pin 15
        for &(sr_chip, sr_def) in &chain_chips {
            let has_ce_pin = sr_chip.pins.iter().any(|p| {
                sr_def
                    .pin_spec(PinRole::ShiftClockEnable)
                    .is_some_and(|spec| spec.matches(&p.number, &p.name))
            });
            if has_ce_pin {
                let ce_ok = find_role_net(hardware, sr_chip, sr_def, PinRole::ShiftClockEnable)
                    .is_some_and(|(n, _)| n.is_ground || trace_to_mcu(n).is_some());
                if !ce_ok {
                    topo.issues.push(CircuitIssue {
                        code: "HW044".to_owned(),
                        severity: CircuitIssueSeverity::Warning,
                        message: format!(
                            "Input shift register '{}' active-low ~CE clock-enable pin is not tied to GND or MCU GPIO",
                            sr_chip.reference
                        ),
                        hint: Some("Tie 74HC165 pin 15 (~CE / CLK_INH) to GND to enable shifting.".to_owned()),
                        component_ids: vec![sr_chip.id.clone()],
                        net_name: None,
                    });
                }
            }
        }

        chain_idx += 1;
        let chain_id = format!("sr165_chain_{chain_idx}");
        for (spec, role) in [
            (&data_spec, format!("{chain_id} DATA (Q7)")),
            (&clk_pin, "SCAN_CLK".to_owned()),
            (&latch_pin, "SCAN_LOAD".to_owned()),
        ] {
            if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), spec.physical_pin.clone()))
                && (e.3 == "Connected" || role.starts_with(&chain_id))
            {
                e.3 = role;
            }
        }

        // True 74HC165 serial transfer order: D7 (pin 6, H) shifts out FIRST at Q7 (bit 0),
        // followed by D6..D0 (bits 1..7), MCU-facing chip first.
        let mut bits = Vec::new();
        for (chip_pos, (sr_chip, sr_def)) in chain_chips.iter().enumerate() {
            for (transfer_pos, local_bit) in (0..8u8).rev().enumerate() {
                if let Some((net, _)) =
                    find_role_net(hardware, sr_chip, sr_def, PinRole::ShiftBit(local_bit))
                    && !net.is_ground
                    && !net.is_power
                {
                    let bit_index = chip_pos * 8 + transfer_pos;
                    via_unverified_harness |= net.provenance.is_unverified_harness();
                    sr_net_to_signal.insert(
                        net.name.clone(),
                        DerivedSignalSource::ShiftRegisterBit {
                            chain_id: chain_id.clone(),
                            chip_ref: sr_chip.reference.clone(),
                            bit_index,
                        },
                    );
                    let mut found_input = false;
                    // 1. Direct control input on the bit net
                    for node in &net.nodes {
                        if node.component_id == sr_chip.id {
                            continue;
                        }
                        if defs
                            .get(&node.component_id)
                            .is_some_and(|d| d.class == ComponentClass::ControlInput)
                        {
                            found_input = true;
                            bits.push(DerivedShiftBit {
                                bit_index,
                                chip_ref: sr_chip.reference.clone(),
                                chip_pin: format!("D{local_bit}"),
                                component_id: node.component_id.clone(),
                                component_ref: node.reference.clone(),
                                pin_label: if node.pin_name.is_empty() {
                                    node.pin_number.clone()
                                } else {
                                    node.pin_name.clone()
                                },
                                net_name: net.name.clone(),
                            });
                        }
                    }
                    // 2. Control input through a 2-pin series resistor / resistive divider (e.g. 5V->3.3V encoder push switch!)
                    if !found_input {
                        for node in &net.nodes {
                            if resistors.contains(&node.component_id) {
                                for (other_net, other_node) in
                                    hardware.nets_for_component(&node.component_id)
                                {
                                    if other_node.pin_number == node.pin_number
                                        || other_net.is_power
                                        || other_net.is_ground
                                    {
                                        continue;
                                    }
                                    for up_node in &other_net.nodes {
                                        if defs.get(&up_node.component_id).is_some_and(|d| {
                                            d.class == ComponentClass::ControlInput
                                        }) {
                                            found_input = true;
                                            bits.push(DerivedShiftBit {
                                                bit_index,
                                                chip_ref: sr_chip.reference.clone(),
                                                chip_pin: format!("D{local_bit}"),
                                                component_id: up_node.component_id.clone(),
                                                component_ref: up_node.reference.clone(),
                                                pin_label: if up_node.pin_name.is_empty() {
                                                    up_node.pin_number.clone()
                                                } else {
                                                    up_node.pin_name.clone()
                                                },
                                                net_name: net.name.clone(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // 3. External off-board switch header endpoint (e.g. pads.J2)
                    if !found_input {
                        for node in &net.nodes {
                            if connectors.contains(&node.component_id) {
                                bits.push(DerivedShiftBit {
                                    bit_index,
                                    chip_ref: sr_chip.reference.clone(),
                                    chip_pin: format!("D{local_bit}"),
                                    component_id: node.component_id.clone(),
                                    component_ref: node.reference.clone(),
                                    pin_label: format!("Pin {}", node.pin_number),
                                    net_name: net.name.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }

        topo.shift_chains.push(DerivedShiftChain {
            id: chain_id,
            direction: ShiftDirection::InputPiso,
            mcu_id: mcu_id.clone(),
            mcu_ref: mcu_ref.clone(),
            data_pin: data_spec.gpio_name.clone(),
            clock_pin: clk_pin.gpio_name.clone(),
            latch_pin: latch_pin.gpio_name.clone(),
            series_resistor_refs,
            chip_ids: chain_chips.iter().map(|(c, _)| c.id.clone()).collect(),
            chip_refs: chain_chips
                .iter()
                .map(|(c, _)| c.reference.clone())
                .collect(),
            bits,
            via_unverified_harness,
        });
    }

    for &(chip, _) in &chips {
        if !visited.contains(&chip.id) {
            topo.issues.push(CircuitIssue {
                code: "HW011".to_owned(),
                severity: CircuitIssueSeverity::Ambiguous,
                message: format!(
                    "Input shift register '{}' is not connected to an MCU QH/SER chain",
                    chip.reference
                ),
                hint: Some("Wire Q7/QH to an MCU GPIO or downstream 74HC165 DS/SER (or connect the board via a Harness Link).".to_owned()),
                component_ids: vec![chip.id.clone()],
                net_name: None,
            });
        }
    }
}

fn derive_shift_out_chains(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<TracedMcuSignal>,
    mcu_pin_roles: &mut McuPinRoles,
    sr_out_net_map: &mut BTreeMap<String, DerivedSignalSource>,
    topo: &mut DerivedTopology,
) {
    let chips: Vec<(&ImportedComponent, &ComponentDefinition)> = hardware
        .components
        .iter()
        .filter_map(|c| {
            let &d = defs.get(&c.id)?;
            (d.circuit_requirements.driver_pattern == DriverPattern::ShiftRegisterOut)
                .then_some((c, d))
        })
        .collect();
    if chips.is_empty() {
        return;
    }

    let mut visited = BTreeSet::new();
    let mut chain_idx = 0usize;

    for &(chip, def) in &chips {
        let Some((ser_net, _)) = find_role_net(hardware, chip, def, PinRole::ShiftSerialIn) else {
            continue;
        };
        let Some(data_t) = trace_to_mcu(ser_net) else {
            continue;
        };
        let (mcu_id, mcu_ref, data_spec, _) = data_t.mcu;
        let clk_t = find_role_net(hardware, chip, def, PinRole::ShiftClock)
            .and_then(|(n, _)| trace_to_mcu(n));
        let latch_t = find_role_net(hardware, chip, def, PinRole::ShiftLatch)
            .and_then(|(n, _)| trace_to_mcu(n));

        let (Some(clk_t), Some(latch_t)) = (clk_t, latch_t) else {
            topo.issues.push(CircuitIssue {
                code: "HW015".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Output shift register '{}' on {}.{} is missing MCU SRCLK or RCLK connection",
                    chip.reference, mcu_ref, data_spec.gpio_name
                ),
                hint: Some("Connect SRCLK and RCLK pins to MCU GPIOs.".to_owned()),
                component_ids: vec![chip.id.clone()],
                net_name: Some(ser_net.name.clone()),
            });
            continue;
        };

        let clk_pin = clk_t.mcu.2;
        let latch_pin = latch_t.mcu.2;
        let mut series_resistor_refs = Vec::new();
        for sr in [
            data_t.series_resistor,
            clk_t.series_resistor,
            latch_t.series_resistor,
        ]
        .into_iter()
        .flatten()
        {
            if !series_resistor_refs.contains(&sr) {
                series_resistor_refs.push(sr);
            }
        }
        let mut via_unverified_harness = data_t.via_unverified_harness
            || clk_t.via_unverified_harness
            || latch_t.via_unverified_harness;

        let mut chain_chips = vec![(chip, def)];
        visited.insert(chip.id.clone());
        let mut current = (chip, def);
        while let Some((qhs_net, _)) =
            find_role_net(hardware, current.0, current.1, PinRole::ShiftSerialOut)
        {
            if qhs_net.is_ground || qhs_net.is_power {
                break;
            }
            let next = chips.iter().copied().find(|(cand, cdef)| {
                !visited.contains(&cand.id)
                    && find_role_net(hardware, cand, cdef, PinRole::ShiftSerialIn)
                        .is_some_and(|(n, _)| n.name == qhs_net.name)
            });
            if let Some(nc) = next {
                via_unverified_harness |= qhs_net.provenance.is_unverified_harness();
                visited.insert(nc.0.id.clone());
                chain_chips.push(nc);
                current = nc;
            } else {
                break;
            }
        }

        chain_idx += 1;
        let chain_id = format!("sr595_chain_{chain_idx}");
        for (spec, role) in [
            (&data_spec, format!("{chain_id} SER")),
            (&clk_pin, format!("{chain_id} SRCLK")),
            (&latch_pin, format!("{chain_id} RCLK")),
        ] {
            if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), spec.physical_pin.clone())) {
                e.3 = role;
            }
        }

        let mut bits = Vec::new();
        for (chip_pos, (sr_chip, sr_def)) in chain_chips.iter().enumerate() {
            for local_bit in 0..8u8 {
                if let Some((net, _)) =
                    find_role_net(hardware, sr_chip, sr_def, PinRole::ShiftBit(local_bit))
                    && !net.is_ground
                    && !net.is_power
                {
                    let bit_index = chip_pos * 8 + local_bit as usize;
                    sr_out_net_map.insert(
                        net.name.clone(),
                        DerivedSignalSource::ShiftRegisterOutBit {
                            chain_id: chain_id.clone(),
                            chip_ref: sr_chip.reference.clone(),
                            bit_index,
                        },
                    );
                    for node in &net.nodes {
                        if node.component_id != sr_chip.id {
                            bits.push(DerivedShiftBit {
                                bit_index,
                                chip_ref: sr_chip.reference.clone(),
                                chip_pin: format!("Q{local_bit}"),
                                component_id: node.component_id.clone(),
                                component_ref: node.reference.clone(),
                                pin_label: node.pin_number.clone(),
                                net_name: net.name.clone(),
                            });
                        }
                    }
                }
            }
        }

        topo.shift_chains.push(DerivedShiftChain {
            id: chain_id,
            direction: ShiftDirection::OutputSipo,
            mcu_id: mcu_id.clone(),
            mcu_ref: mcu_ref.clone(),
            data_pin: data_spec.gpio_name.clone(),
            clock_pin: clk_pin.gpio_name.clone(),
            latch_pin: latch_pin.gpio_name.clone(),
            series_resistor_refs,
            chip_ids: chain_chips.iter().map(|(c, _)| c.id.clone()).collect(),
            chip_refs: chain_chips
                .iter()
                .map(|(c, _)| c.reference.clone())
                .collect(),
            bits,
            via_unverified_harness,
        });
    }
}

fn derive_multiplexers(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    mcu_net_map: &BTreeMap<String, McuNetEntry>,
    mcu_pin_roles: &mut McuPinRoles,
    mux_net_to_channel: &mut BTreeMap<String, MuxNetEntry>,
    topo: &mut DerivedTopology,
) {
    for comp in &hardware.components {
        let Some(&def) = defs.get(&comp.id) else {
            continue;
        };
        if def.circuit_requirements.driver_pattern != DriverPattern::AnalogMux {
            continue;
        }
        let sig = find_role_net(hardware, comp, def, PinRole::MuxCommon)
            .and_then(|(n, _)| mcu_net_map.get(&n.name));
        let Some((mcu_id, mcu_ref, sig_pin, _)) = sig else {
            topo.issues.push(CircuitIssue {
                code: "HW012".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Multiplexer '{}' SIG/COM output is not connected to an MCU pin",
                    comp.reference
                ),
                hint: Some("Wire SIG to an MCU ADC pin (e.g. GP26/ADC0).".to_owned()),
                component_ids: vec![comp.id.clone()],
                net_name: None,
            });
            continue;
        };

        // Check S0..S3 select lines
        let mut select_pins = Vec::new();
        for s in 0..4u8 {
            if let Some((snet, _)) = find_role_net(hardware, comp, def, PinRole::MuxSelect(s))
                && let Some((smcu, _, spin, _)) = mcu_net_map.get(&snet.name)
            {
                if let Some(e) = mcu_pin_roles.get_mut(&(smcu.clone(), spin.physical_pin.clone())) {
                    e.3 = format!("{} S{s}", comp.reference);
                }
                select_pins.push(spin.gpio_name.clone());
            } else {
                topo.issues.push(CircuitIssue {
                    code: "HW013".to_owned(),
                    severity: CircuitIssueSeverity::Error,
                    message: format!(
                        "Multiplexer '{}' select line S{s} is not connected to an MCU GPIO",
                        comp.reference
                    ),
                    hint: Some("Wire S0..S3 to 4 MCU GPIO pins.".to_owned()),
                    component_ids: vec![comp.id.clone()],
                    net_name: None,
                });
            }
        }

        // Check EN pin (active-low): should be tied to GND or MCU GPIO
        let en_net = find_role_net(hardware, comp, def, PinRole::MuxEnable).map(|(n, _)| n);
        let enable_tied_low = en_net.is_some_and(|n| n.is_ground);
        let en_driven_by_mcu = en_net.is_some_and(|n| mcu_net_map.contains_key(&n.name));
        if !enable_tied_low && !en_driven_by_mcu {
            topo.issues.push(CircuitIssue {
                code: "HW014".to_owned(),
                severity: CircuitIssueSeverity::Warning,
                message: format!(
                    "Multiplexer '{}' active-low EN pin is neither tied to GND nor controlled by MCU",
                    comp.reference
                ),
                hint: Some("Tie EN (pin 15) to GND to keep the multiplexer enabled.".to_owned()),
                component_ids: vec![comp.id.clone()],
                net_name: en_net.map(|n| n.name.clone()),
            });
        }

        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), sig_pin.physical_pin.clone())) {
            e.3 = format!("{} SIG", comp.reference);
        }

        let mut connected_channels = 0usize;
        for ch in 0..16u8 {
            if let Some((net, _)) = find_role_net(hardware, comp, def, PinRole::MuxChannel(ch))
                && !net.is_ground
                && !net.is_power
            {
                connected_channels += 1;
                mux_net_to_channel.insert(
                    net.name.clone(),
                    (
                        comp.id.clone(),
                        comp.reference.clone(),
                        ch,
                        mcu_id.clone(),
                        mcu_ref.clone(),
                        sig_pin.clone(),
                    ),
                );
            }
        }

        topo.multiplexers.push(DerivedMultiplexer {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            mcu_id: mcu_id.clone(),
            mcu_ref: mcu_ref.clone(),
            sig_gpio: sig_pin.gpio_name.clone(),
            adc_channel: sig_pin.adc_channel,
            select_pins,
            enable_tied_low,
            connected_channels,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn derive_spi_pwm_led_drivers(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    resistors: &BTreeSet<ComponentId>,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<TracedMcuSignal>,
    mcu_pin_roles: &mut McuPinRoles,
    pwm_out_net_map: &mut BTreeMap<String, DerivedSignalSource>,
    topo: &mut DerivedTopology,
) {
    let chips: Vec<(&ImportedComponent, &ComponentDefinition)> = hardware
        .components
        .iter()
        .filter_map(|c| {
            let &d = defs.get(&c.id)?;
            (d.circuit_requirements.driver_pattern == DriverPattern::SpiPwmLedDriver)
                .then_some((c, d))
        })
        .collect();
    if chips.is_empty() {
        return;
    }

    let mut visited = BTreeSet::new();
    let mut drv_idx = 0usize;

    for &(chip, def) in &chips {
        let Some((sin_net, _)) = find_role_net(hardware, chip, def, PinRole::SpiMosi) else {
            continue;
        };
        let Some(sin_t) = trace_to_mcu(sin_net) else {
            continue;
        };
        let (mcu_id, mcu_ref, data_spec, _) = sin_t.mcu;
        let clk_t =
            find_role_net(hardware, chip, def, PinRole::SpiSck).and_then(|(n, _)| trace_to_mcu(n));
        let lat_t = find_role_net(hardware, chip, def, PinRole::SpiLatch)
            .and_then(|(n, _)| trace_to_mcu(n));
        let (Some(clk_t), Some(lat_t)) = (clk_t, lat_t) else {
            topo.issues.push(CircuitIssue {
                code: "HW016".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "PWM LED driver '{}' is missing MCU SCLK or XLAT connection",
                    chip.reference
                ),
                hint: Some("Wire SIN, SCLK, and XLAT to MCU GPIO/SPI pins.".to_owned()),
                component_ids: vec![chip.id.clone()],
                net_name: Some(sin_net.name.clone()),
            });
            continue;
        };
        let clk_pin = clk_t.mcu.2;
        let lat_pin = lat_t.mcu.2;
        let blank_t = find_role_net(hardware, chip, def, PinRole::PwmBlank)
            .and_then(|(n, _)| trace_to_mcu(n));
        let blank_pin = blank_t.as_ref().map(|t| t.mcu.2.gpio_name.clone());

        // Check IREF constant-current resistor to GND when symbol exposes IREF pin
        let mut iref_resistor_ref = None;
        let has_iref_pin = chip.pins.iter().any(|p| {
            def.pin_spec(PinRole::PwmIref)
                .is_some_and(|spec| spec.matches(&p.number, &p.name))
        });
        if has_iref_pin {
            if let Some((iref_net, _)) = find_role_net(hardware, chip, def, PinRole::PwmIref) {
                for node in &iref_net.nodes {
                    if resistors.contains(&node.component_id)
                        && hardware
                            .nets_for_component(&node.component_id)
                            .iter()
                            .any(|(on, _)| on.is_ground)
                    {
                        iref_resistor_ref = Some(node.reference.clone());
                        break;
                    }
                }
            }
            if iref_resistor_ref.is_none() {
                topo.issues.push(CircuitIssue {
                    code: "HW073".to_owned(),
                    severity: CircuitIssueSeverity::Warning,
                    message: format!(
                        "PWM LED driver '{}' IREF pin has no detected current-setting resistor to GND",
                        chip.reference
                    ),
                    hint: Some("Connect an IREF resistor (e.g. 3.3kΩ–4.7kΩ) to GND to set LED current.".to_owned()),
                    component_ids: vec![chip.id.clone()],
                    net_name: None,
                });
            }
        }

        let mut via_unverified_harness = sin_t.via_unverified_harness
            || clk_t.via_unverified_harness
            || lat_t.via_unverified_harness
            || blank_t.as_ref().is_some_and(|t| t.via_unverified_harness);

        let mut chain_chips = vec![(chip, def)];
        visited.insert(chip.id.clone());
        let mut current = (chip, def);
        while let Some((sout_net, _)) =
            find_role_net(hardware, current.0, current.1, PinRole::SpiCascadeOut)
        {
            let next = chips.iter().copied().find(|(cand, cdef)| {
                !visited.contains(&cand.id)
                    && find_role_net(hardware, cand, cdef, PinRole::SpiMosi)
                        .is_some_and(|(n, _)| n.name == sout_net.name)
            });
            if let Some(nc) = next {
                via_unverified_harness |= sout_net.provenance.is_unverified_harness();
                visited.insert(nc.0.id.clone());
                chain_chips.push(nc);
                current = nc;
            } else {
                break;
            }
        }

        drv_idx += 1;
        let driver_id = format!("tlc5947_chain_{drv_idx}");
        for (spec, role) in [
            (&data_spec, format!("{driver_id} SIN")),
            (&clk_pin, format!("{driver_id} SCLK")),
            (&lat_pin, format!("{driver_id} XLAT")),
        ] {
            if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), spec.physical_pin.clone()))
                && e.3 == "Connected"
            {
                e.3 = role;
            }
        }
        if let Some(ref bt) = blank_t
            && let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), bt.mcu.2.physical_pin.clone()))
        {
            e.3 = format!("{driver_id} BLANK");
        }

        let mut outputs = Vec::new();
        for &(drv_chip, drv_def) in &chain_chips {
            for ch in 0..24u8 {
                if let Some((net, _)) =
                    find_role_net(hardware, drv_chip, drv_def, PinRole::DriverChannel(ch))
                    && !net.is_ground
                    && !net.is_power
                {
                    pwm_out_net_map.insert(
                        net.name.clone(),
                        DerivedSignalSource::PwmDriverChannel {
                            driver_id: driver_id.clone(),
                            chip_ref: drv_chip.reference.clone(),
                            channel: ch,
                        },
                    );
                    for node in &net.nodes {
                        if node.component_id != drv_chip.id
                            && let Some(&target_def) = defs.get(&node.component_id)
                            && target_def.has_led_emitters()
                        {
                            let channel_label = if target_def
                                .pin_spec(PinRole::LedRed)
                                .is_some_and(|s| s.matches(&node.pin_number, &node.pin_name))
                            {
                                Some("R".to_owned())
                            } else if target_def
                                .pin_spec(PinRole::LedGreen)
                                .is_some_and(|s| s.matches(&node.pin_number, &node.pin_name))
                            {
                                Some("G".to_owned())
                            } else if target_def
                                .pin_spec(PinRole::LedBlue)
                                .is_some_and(|s| s.matches(&node.pin_number, &node.pin_name))
                            {
                                Some("B".to_owned())
                            } else {
                                None
                            };
                            outputs.push(DerivedPwmOutput {
                                channel: ch,
                                chip_ref: drv_chip.reference.clone(),
                                component_id: node.component_id.clone(),
                                reference: node.reference.clone(),
                                channel_label,
                            });
                        }
                    }
                }
            }
        }

        topo.pwm_led_drivers.push(DerivedPwmLedDriver {
            id: driver_id,
            model: def
                .circuit_requirements
                .protocol_label
                .clone()
                .unwrap_or_else(|| def.short_name.clone()),
            mcu_id: mcu_id.clone(),
            mcu_ref: mcu_ref.clone(),
            data_pin: data_spec.gpio_name.clone(),
            clock_pin: clk_pin.gpio_name.clone(),
            latch_pin: lat_pin.gpio_name.clone(),
            blank_pin,
            iref_resistor_ref,
            chip_refs: chain_chips
                .iter()
                .map(|(c, _)| c.reference.clone())
                .collect(),
            outputs,
            via_unverified_harness,
        });
    }
}

fn derive_addressable_led_chains(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    connectors: &BTreeSet<ComponentId>,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<TracedMcuSignal>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let leds: Vec<(&ImportedComponent, &ComponentDefinition)> = hardware
        .components
        .iter()
        .filter_map(|c| {
            let &d = defs.get(&c.id)?;
            (d.circuit_requirements.driver_pattern == DriverPattern::AddressableLedChain)
                .then_some((c, d))
        })
        .collect();
    if leds.is_empty() {
        return;
    }

    let mut visited = BTreeSet::new();
    let mut chain_num = 0usize;

    for &(led, def) in &leds {
        let Some((din_net, _)) = find_role_net(hardware, led, def, PinRole::LedDataIn) else {
            continue;
        };
        let Some(traced) = trace_to_mcu(din_net) else {
            continue;
        };
        let (mcu_id, mcu_ref, mcu_pin, mcu_max_v) = traced.mcu;
        let series_r = traced.series_resistor;
        let (level_shifter_ref, shifted_v) = match traced.level_shifter {
            Some((r, v)) => (Some(r), v),
            None => (None, None),
        };
        let effective_drive_v = shifted_v.or(mcu_max_v);
        let mut via_unverified_harness = traced.via_unverified_harness;

        // Voltage-domain check: 5V LED driven directly by 3.3V MCU logic WITHOUT a 5V level shifter
        if let Some((vdd_net, _)) = find_role_net(hardware, led, def, PinRole::PowerVdd)
            && let (Some(vdd_v), Some(drive_v)) = (vdd_net.voltage_v, effective_drive_v)
            && vdd_v >= 4.5
            && drive_v <= 3.6
        {
            topo.issues.push(CircuitIssue {
                code: "HW081".to_owned(),
                severity: CircuitIssueSeverity::Warning,
                message: format!(
                    "5V addressable LED chain starting at '{}' is driven directly by 3.3V {}.{} without a level shifter",
                    led.reference, mcu_ref, mcu_pin.gpio_name
                ),
                hint: Some(
                    "SK6812/WS2812B at 5V expect VIH >= 0.7*VDD (3.5V); consider a 74AHCT125 level shifter or 3.3V–4.5V supply."
                        .to_owned(),
                ),
                component_ids: vec![led.id.clone()],
                net_name: Some(din_net.name.clone()),
            });
        }

        chain_num += 1;
        let proto = def
            .circuit_requirements
            .protocol_label
            .clone()
            .unwrap_or_else(|| "WS2812B".to_owned());
        let chain_id = format!("{}_chain_{chain_num}", proto.to_ascii_lowercase());
        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), mcu_pin.physical_pin.clone())) {
            e.3 = format!("{chain_id} DATA");
        }

        let mut pixels = Vec::new();
        let mut current = (led, def);
        visited.insert(current.0.id.clone());
        pixels.push(DerivedLedPixel {
            pixel_index: 0,
            component_id: current.0.id.clone(),
            reference: current.0.reference.clone(),
        });
        let mut external_tail_connector = None;

        while let Some((dout_net, _)) =
            find_role_net(hardware, current.0, current.1, PinRole::LedDataOut)
        {
            if dout_net.is_ground || dout_net.is_power {
                break;
            }
            let next_leds: Vec<(&ImportedComponent, &ComponentDefinition)> = leds
                .iter()
                .copied()
                .filter(|(cand, cdef)| {
                    cand.id != current.0.id
                        && find_role_net(hardware, cand, cdef, PinRole::LedDataIn)
                            .is_some_and(|(n, _)| n.name == dout_net.name)
                })
                .collect();

            if next_leds.len() > 1 {
                topo.issues.push(CircuitIssue {
                    code: "HW020".to_owned(),
                    severity: CircuitIssueSeverity::Ambiguous,
                    message: format!(
                        "Addressable LED '{}' DOUT fans out to {} LEDs ({}) on net '{}'",
                        current.0.reference,
                        next_leds.len(),
                        next_leds
                            .iter()
                            .map(|(l, _)| l.reference.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        dout_net.name
                    ),
                    hint: Some(
                        "Daisy-chain DOUT -> single DIN for deterministic pixel indexing."
                            .to_owned(),
                    ),
                    component_ids: next_leds.iter().map(|(l, _)| l.id.clone()).collect(),
                    net_name: Some(dout_net.name.clone()),
                });
                break;
            }

            if let Some(next) = next_leds.first().copied() {
                via_unverified_harness |= dout_net.provenance.is_unverified_harness();
                if !visited.insert(next.0.id.clone()) {
                    topo.issues.push(CircuitIssue {
                        code: "HW021".to_owned(),
                        severity: CircuitIssueSeverity::Error,
                        message: format!(
                            "Cycle detected in addressable LED chain at '{}'",
                            next.0.reference
                        ),
                        hint: None,
                        component_ids: vec![next.0.id.clone()],
                        net_name: Some(dout_net.name.clone()),
                    });
                    break;
                }
                pixels.push(DerivedLedPixel {
                    pixel_index: pixels.len(),
                    component_id: next.0.id.clone(),
                    reference: next.0.reference.clone(),
                });
                current = next;
            } else {
                for node in &dout_net.nodes {
                    if connectors.contains(&node.component_id) {
                        let is_led_header =
                            hardware.component(&node.component_id).is_some_and(|c| {
                                c.value.to_ascii_uppercase().contains("LED") || c.pins.len() <= 4
                            });
                        if is_led_header {
                            external_tail_connector =
                                Some(format!("{}.Pin_{}", node.reference, node.pin_number));
                            break;
                        }
                    }
                }
                break;
            }
        }

        topo.led_chains.push(DerivedLedChain {
            id: chain_id,
            protocol: proto,
            mcu_id,
            mcu_ref,
            data_pin: mcu_pin.gpio_name,
            series_resistor_ref: series_r,
            level_shifter_ref,
            external_tail_connector,
            pixels,
            via_unverified_harness,
        });
    }

    for &(led, _) in &leds {
        if !visited.contains(&led.id) {
            topo.issues.push(CircuitIssue {
                code: "HW022".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Addressable LED '{}' DIN is not reachable from any MCU GPIO pin",
                    led.reference
                ),
                hint: Some("Connect DIN to an MCU GPIO (or previous LED DOUT, or assign a board Harness Link).".to_owned()),
                component_ids: vec![led.id.clone()],
                net_name: None,
            });
        }
    }
}

fn derive_i2c_buses(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    mcu_net_map: &BTreeMap<String, McuNetEntry>,
    detect_pull_resistor: &impl Fn(&ImportedNet) -> (DerivedPullMode, Option<String>),
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let mut bus_groups: BTreeMap<(String, String), BusGroupEntry> = BTreeMap::new();

    for comp in &hardware.components {
        let Some(&def) = defs.get(&comp.id) else {
            continue;
        };
        if def.circuit_requirements.driver_pattern != DriverPattern::I2cPeripheral {
            continue;
        }
        let sda = find_role_net(hardware, comp, def, PinRole::I2cSda);
        let scl = find_role_net(hardware, comp, def, PinRole::I2cScl);

        let (Some((sda_net, _)), Some((scl_net, _))) = (sda, scl) else {
            continue; // Floating required pin already flagged by HW090
        };
        let (Some((mcu_id, mcu_ref, sda_pin, _)), Some((_, _, scl_pin, _))) = (
            mcu_net_map.get(&sda_net.name),
            mcu_net_map.get(&scl_net.name),
        ) else {
            topo.issues.push(CircuitIssue {
                code: "HW031".to_owned(),
                severity: CircuitIssueSeverity::Ambiguous,
                message: format!(
                    "I2C device '{}' nets ('{}', '{}') do not connect directly to MCU I2C pins",
                    comp.reference, sda_net.name, scl_net.name
                ),
                hint: None,
                component_ids: vec![comp.id.clone()],
                net_name: Some(sda_net.name.clone()),
            });
            continue;
        };

        let sda_pull = detect_pull_resistor(sda_net).0 == DerivedPullMode::ExternalPullUp;
        let scl_pull = detect_pull_resistor(scl_net).0 == DerivedPullMode::ExternalPullUp;
        let has_pullups = sda_pull && scl_pull;
        if def.circuit_requirements.requires_i2c_pullups && !has_pullups {
            topo.issues.push(CircuitIssue {
                code: "HW032".to_owned(),
                severity: CircuitIssueSeverity::Warning,
                message: format!(
                    "I2C bus for '{}' ({} / {}) has no detected external pull-up resistors to 3V3",
                    comp.reference, sda_net.name, scl_net.name
                ),
                hint: Some(
                    "Add 4.7kΩ pull-ups to +3V3 unless integrated on the OLED breakout.".to_owned(),
                ),
                component_ids: vec![comp.id.clone()],
                net_name: Some(sda_net.name.clone()),
            });
        }

        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), sda_pin.physical_pin.clone())) {
            e.3 = "I2C SDA".to_owned();
        }
        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), scl_pin.physical_pin.clone())) {
            e.3 = "I2C SCL".to_owned();
        }

        let addr_hint = comp
            .properties
            .get("I2C_Address")
            .cloned()
            .or_else(|| Some("0x3C".to_owned()));

        let key = (sda_pin.gpio_name.clone(), scl_pin.gpio_name.clone());
        let entry = bus_groups.entry(key).or_insert_with(|| {
            (
                mcu_id.clone(),
                mcu_ref.clone(),
                sda_pin.gpio_name.clone(),
                scl_pin.gpio_name.clone(),
                has_pullups,
                Vec::new(),
            )
        });
        entry.5.push(DerivedBusDevice {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            model: def.name.clone(),
            address_hint: addr_hint,
        });
    }

    for (idx, (_, (mcu_id, mcu_ref, sda_gp, scl_gp, pullups, devices))) in
        bus_groups.into_iter().enumerate()
    {
        let mut signal_pins = BTreeMap::new();
        signal_pins.insert("SDA".to_owned(), sda_gp);
        signal_pins.insert("SCL".to_owned(), scl_gp);
        topo.buses.push(DerivedBus {
            name: format!("I2C{idx}"),
            protocol: "I2C".to_owned(),
            mcu_id,
            mcu_ref,
            signal_pins,
            devices,
            has_pullups: Some(pullups),
        });
    }
}

/// Detect switch scan matrices where switches connect two non-power MCU GPIOs
/// (ideally through an anti-ghosting series diode).
fn derive_switch_matrices(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    diodes: &BTreeSet<ComponentId>,
    mcu_net_map: &BTreeMap<String, McuNetEntry>,
    mcu_pin_roles: &mut McuPinRoles,
    matrix_switch_ids: &mut BTreeSet<ComponentId>,
    topo: &mut DerivedTopology,
) {
    struct CandidateCell {
        comp_id: ComponentId,
        reference: String,
        mcu_id: ComponentId,
        mcu_ref: String,
        pin_a: McuPinSpec,
        pin_b: McuPinSpec,
        diode_ref: Option<String>,
    }

    let trace_through_diode = |net: &ImportedNet| -> Option<(McuNetEntry, Option<String>)> {
        if let Some(entry) = mcu_net_map.get(&net.name) {
            return Some((entry.clone(), None));
        }
        for node in &net.nodes {
            if diodes.contains(&node.component_id) {
                for (other_net, other_node) in hardware.nets_for_component(&node.component_id) {
                    if other_node.pin_number != node.pin_number
                        && !other_net.is_power
                        && !other_net.is_ground
                        && let Some(entry) = mcu_net_map.get(&other_net.name)
                    {
                        return Some((entry.clone(), Some(node.reference.clone())));
                    }
                }
            }
        }
        None
    };

    let mut cells = Vec::new();
    for comp in &hardware.components {
        let Some(&def) = defs.get(&comp.id) else {
            continue;
        };
        if def.circuit_requirements.driver_pattern != DriverPattern::DigitalSwitch {
            continue;
        }
        let nets = hardware.nets_for_component(&comp.id);
        if nets.iter().any(|(n, _)| n.is_ground || n.is_power) {
            continue;
        }
        let mut endpoints: Vec<(McuNetEntry, Option<String>)> = Vec::new();
        for (net, _) in nets {
            if let Some(ep) = trace_through_diode(net) {
                endpoints.push(ep);
            }
        }
        if endpoints.len() == 2 && endpoints[0].0.2.gpio_name != endpoints[1].0.2.gpio_name {
            let (e0, d0) = endpoints.remove(0);
            let (e1, d1) = endpoints.remove(0);
            let diode_ref = d0.or(d1);
            // Put non-diode side as Col and diode side as Row (or sorted consistently)
            let (pin_a, pin_b) = if d0_present_order(&e0.2.gpio_name, &e1.2.gpio_name) {
                (e0.2, e1.2)
            } else {
                (e1.2, e0.2)
            };
            cells.push(CandidateCell {
                comp_id: comp.id.clone(),
                reference: comp.reference.clone(),
                mcu_id: e0.0,
                mcu_ref: e0.1,
                pin_a,
                pin_b,
                diode_ref,
            });
        }
    }

    if cells.len() < 2 {
        return;
    }

    // Partition GPIO pins into rows and cols using bipartite 2-coloring over the switch edges!
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &cells {
        adj.entry(c.pin_a.gpio_name.clone())
            .or_default()
            .push(c.pin_b.gpio_name.clone());
        adj.entry(c.pin_b.gpio_name.clone())
            .or_default()
            .push(c.pin_a.gpio_name.clone());
    }

    let mut color: BTreeMap<String, u8> = BTreeMap::new();
    let mut bipartite_ok = true;
    for start in adj.keys() {
        if color.contains_key(start) {
            continue;
        }
        let mut queue = std::collections::VecDeque::new();
        color.insert(start.clone(), 0);
        queue.push_back(start.clone());
        while let Some(u) = queue.pop_front() {
            let cu = color[&u];
            if let Some(neighbors) = adj.get(&u) {
                for v in neighbors {
                    if let Some(&cv) = color.get(v) {
                        if cv == cu {
                            bipartite_ok = false;
                        }
                    } else {
                        color.insert(v.clone(), 1 - cu);
                        queue.push_back(v.clone());
                    }
                }
            }
        }
    }

    if !bipartite_ok {
        topo.issues.push(CircuitIssue {
            code: "HW046".to_owned(),
            severity: CircuitIssueSeverity::Ambiguous,
            message: "Switch interconnections form a non-bipartite graph; cannot derive a row/column matrix".to_owned(),
            hint: Some("Organize matrix switches strictly between distinct Row and Column nets.".to_owned()),
            component_ids: cells.iter().map(|c| c.comp_id.clone()).collect(),
            net_name: None,
        });
        return;
    }

    let mut row_pins: Vec<String> = color
        .iter()
        .filter_map(|(k, &c)| (c == 0).then_some(k.clone()))
        .collect();
    let mut col_pins: Vec<String> = color
        .iter()
        .filter_map(|(k, &c)| (c == 1).then_some(k.clone()))
        .collect();
    row_pins.sort();
    col_pins.sort();

    let mcu_id = cells[0].mcu_id.clone();
    let mcu_ref = cells[0].mcu_ref.clone();
    let matrix_name = "Switch Matrix 1".to_owned();
    let mut derived_cells = Vec::new();
    let mut all_diodes = true;

    for c in cells {
        matrix_switch_ids.insert(c.comp_id.clone());
        let (r_gpio, c_gpio) = if color[&c.pin_a.gpio_name] == 0 {
            (&c.pin_a, &c.pin_b)
        } else {
            (&c.pin_b, &c.pin_a)
        };
        let row = row_pins
            .iter()
            .position(|p| p == &r_gpio.gpio_name)
            .unwrap_or(0);
        let col = col_pins
            .iter()
            .position(|p| p == &c_gpio.gpio_name)
            .unwrap_or(0);

        if c.diode_ref.is_none() {
            all_diodes = false;
            topo.issues.push(CircuitIssue {
                code: "HW045".to_owned(),
                severity: CircuitIssueSeverity::Warning,
                message: format!(
                    "Matrix switch '{}' at [R{row}, C{col}] has no series anti-ghosting diode",
                    c.reference
                ),
                hint: Some(
                    "Add a 1N4148 diode in series with each switch to prevent key ghosting."
                        .to_owned(),
                ),
                component_ids: vec![c.comp_id.clone()],
                net_name: None,
            });
        }

        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), r_gpio.physical_pin.clone())) {
            e.3 = format!("Matrix R{row}");
        }
        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), c_gpio.physical_pin.clone())) {
            e.3 = format!("Matrix C{col}");
        }

        derived_cells.push(DerivedMatrixCell {
            row,
            col,
            component_id: c.comp_id,
            reference: c.reference,
            diode_ref: c.diode_ref,
        });
    }

    topo.matrices.push(DerivedSwitchMatrix {
        name: matrix_name,
        mcu_id,
        mcu_ref,
        row_pins,
        col_pins,
        has_all_diodes: all_diodes,
        cells: derived_cells,
    });
}

fn d0_present_order(a: &str, b: &str) -> bool {
    a <= b
}

fn trace_to_sr_input<'a>(
    net: &'a ImportedNet,
    sr_net_to_signal: &BTreeMap<String, DerivedSignalSource>,
    hardware: &'a ImportedHardware,
    resistors: &BTreeSet<ComponentId>,
) -> Option<(DerivedSignalSource, &'a ImportedNet)> {
    if let Some(src) = sr_net_to_signal.get(&net.name) {
        return Some((src.clone(), net));
    }
    for node in &net.nodes {
        if resistors.contains(&node.component_id) {
            for (other_net, other_node) in hardware.nets_for_component(&node.component_id) {
                if other_node.pin_number != node.pin_number
                    && !other_net.is_power
                    && !other_net.is_ground
                    && let Some(src) = sr_net_to_signal.get(&other_net.name)
                {
                    return Some((src.clone(), other_net));
                }
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn derive_button(
    comp: &ImportedComponent,
    hardware: &ImportedHardware,
    resistors: &BTreeSet<ComponentId>,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<TracedMcuSignal>,
    detect_pull_resistor: &impl Fn(&ImportedNet) -> (DerivedPullMode, Option<String>),
    sr_net_to_signal: &BTreeMap<String, DerivedSignalSource>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let nets = hardware.nets_for_component(&comp.id);
    if nets.len() < 2 {
        return; // Floating required pin already flagged by HW090
    }
    let has_gnd = nets.iter().any(|(n, _)| n.is_ground);
    let has_pwr = nets.iter().any(|(n, _)| n.is_power);

    let sig_net = nets
        .iter()
        .find(|(n, _)| !n.is_ground && !n.is_power)
        .map(|(n, _)| *n);

    let Some(sig_net) = sig_net else {
        topo.issues.push(CircuitIssue {
            code: "HW040".to_owned(),
            severity: CircuitIssueSeverity::Error,
            message: format!("Switch '{}' has no signal net connected", comp.reference),
            hint: Some(
                "Wire one terminal to GND/3V3 and the other to MCU GPIO or 74HC165.".to_owned(),
            ),
            component_ids: vec![comp.id.clone()],
            net_name: None,
        });
        return;
    };

    if !has_gnd && !has_pwr {
        topo.issues.push(CircuitIssue {
            code: "HW041".to_owned(),
            severity: CircuitIssueSeverity::Ambiguous,
            message: format!(
                "Switch '{}' is neither referenced to GND/Power nor part of a valid switch matrix",
                comp.reference
            ),
            hint: Some(
                "Connect one terminal to GND for active-low input or wire into a row/col matrix."
                    .to_owned(),
            ),
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
        return;
    }

    let (pull_mode, pull_r) = detect_pull_resistor(sig_net);
    let active_low = has_gnd;

    if let Some(traced) = trace_to_mcu(sig_net) {
        let (mcu_id, mcu_ref, mcu_pin, _) = traced.mcu;
        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), mcu_pin.physical_pin.clone())) {
            e.3 = format!("BTN {}", comp.reference);
        }
        topo.direct_inputs.push(DerivedDirectInput {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            slot_id: "switch".to_owned(),
            source: DerivedSignalSource::McuGpio {
                mcu_id,
                mcu_ref,
                pin_number: mcu_pin.physical_pin,
                gpio_name: mcu_pin.gpio_name,
            },
            active_low,
            pull_mode,
            pull_resistor_ref: pull_r,
            net_name: sig_net.name.clone(),
        });
    } else if let Some((sr_src, sr_net)) =
        trace_to_sr_input(sig_net, sr_net_to_signal, hardware, resistors)
    {
        let (sr_pull_mode, sr_pull_r) = detect_pull_resistor(sr_net);
        if sr_pull_mode == DerivedPullMode::InternalRecommended {
            topo.issues.push(CircuitIssue {
                code: "HW043".to_owned(),
                severity: CircuitIssueSeverity::Warning,
                message: format!(
                    "Shift-register switch '{}' on net '{}' has no external pull-up/pull-down resistor",
                    comp.reference, sr_net.name
                ),
                hint: Some(
                    "74HC165 inputs lack internal pull-ups; add a 10kΩ pull-up resistor to +3V3."
                        .to_owned(),
                ),
                component_ids: vec![comp.id.clone()],
                net_name: Some(sr_net.name.clone()),
            });
        }
        topo.direct_inputs.push(DerivedDirectInput {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            slot_id: "switch".to_owned(),
            source: sr_src,
            active_low,
            pull_mode: sr_pull_mode,
            pull_resistor_ref: sr_pull_r,
            net_name: sr_net.name.clone(),
        });
    } else {
        topo.issues.push(CircuitIssue {
            code: "HW042".to_owned(),
            severity: CircuitIssueSeverity::Unsupported,
            message: format!(
                "Switch '{}' signal net '{}' does not trace to an MCU GPIO or 74HC165 input",
                comp.reference, sig_net.name
            ),
            hint: None,
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn derive_encoder<'a>(
    comp: &ImportedComponent,
    def: &ComponentDefinition,
    hardware: &'a ImportedHardware,
    resistors: &BTreeSet<ComponentId>,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<TracedMcuSignal>,
    detect_pull_resistor: &impl Fn(&ImportedNet) -> (DerivedPullMode, Option<String>),
    sr_net_to_signal: &BTreeMap<String, DerivedSignalSource>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let mut resolve_net = |net: &'a ImportedNet,
                           suffix: &str|
     -> Option<(DerivedSignalSource, &'a ImportedNet)> {
        if net.is_ground || net.is_power || is_synthetic_unconnected_net(net) {
            return None;
        }
        if let Some(traced) = trace_to_mcu(net) {
            let (mcu_id, mcu_ref, pin, _) = traced.mcu;
            if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), pin.physical_pin.clone())) {
                e.3 = format!("ENC {}.{}", comp.reference, suffix);
            }
            let resolved_net = hardware
                .nets
                .iter()
                .find(|n| n.name == traced.mcu_net_name)
                .unwrap_or(net);
            return Some((
                DerivedSignalSource::McuGpio {
                    mcu_id,
                    mcu_ref,
                    pin_number: pin.physical_pin,
                    gpio_name: pin.gpio_name,
                },
                resolved_net,
            ));
        }
        trace_to_sr_input(net, sr_net_to_signal, hardware, resistors)
    };

    let ch_a = find_role_net(hardware, comp, def, PinRole::EncoderA)
        .and_then(|(net, _)| resolve_net(net, "A"))
        .map(|(src, _)| src);
    let ch_b = find_role_net(hardware, comp, def, PinRole::EncoderB)
        .and_then(|(net, _)| resolve_net(net, "B"))
        .map(|(src, _)| src);

    // Support push switch signal on EITHER Sw1 or Sw2, and infer active-low vs active-high
    // from the opposing switch terminal rail or the pull resistor on the traced signal net.
    let sw1_net = find_role_net(hardware, comp, def, PinRole::EncoderSw1).map(|(n, _)| n);
    let sw2_net = find_role_net(hardware, comp, def, PinRole::EncoderSw2).map(|(n, _)| n);

    let infer_polarity = |other: Option<&ImportedNet>, traced_net: &ImportedNet| -> Option<bool> {
        if let Some(o) = other {
            if o.is_ground {
                return Some(true);
            }
            if o.is_power {
                return Some(false);
            }
        }
        match detect_pull_resistor(traced_net).0 {
            DerivedPullMode::ExternalPullUp => Some(true),
            DerivedPullMode::ExternalPullDown => Some(false),
            _ => None,
        }
    };

    let (push_switch, push_active_low) =
        if let Some((src, traced_net)) = sw1_net.and_then(|n| resolve_net(n, "SW")) {
            (Some(src), infer_polarity(sw2_net, traced_net))
        } else if let Some((src, traced_net)) = sw2_net.and_then(|n| resolve_net(n, "SW")) {
            (Some(src), infer_polarity(sw1_net, traced_net))
        } else {
            (None, None)
        };

    match (ch_a, ch_b) {
        (Some(a), Some(b)) => {
            topo.encoders.push(DerivedEncoder {
                component_id: comp.id.clone(),
                reference: comp.reference.clone(),
                channel_a: a,
                channel_b: b,
                push_switch,
                push_active_low,
            });
        }
        _ => {
            topo.issues.push(CircuitIssue {
                code: "HW050".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Rotary encoder '{}' is missing quadrature channel A or B connection to MCU / 74HC165",
                    comp.reference
                ),
                hint: Some("Wire both A and B to MCU GPIOs or 74HC165 inputs (and C to GND).".to_owned()),
                component_ids: vec![comp.id.clone()],
                net_name: None,
            });
        }
    }
}

fn is_synthetic_unconnected_net(net: &ImportedNet) -> bool {
    if net.nodes.len() > 1 {
        return false;
    }
    let local = net
        .name
        .rsplit_once("::")
        .map(|(_, tail)| tail)
        .unwrap_or(&net.name);
    local.starts_with("unconnected-(")
}

#[allow(clippy::too_many_arguments)]
fn derive_analog_control(
    comp: &ImportedComponent,
    def: &ComponentDefinition,
    hardware: &ImportedHardware,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<TracedMcuSignal>,
    detect_pull_resistor: &impl Fn(&ImportedNet) -> (DerivedPullMode, Option<String>),
    mux_net_to_channel: &BTreeMap<String, MuxNetEntry>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let slot_id = def.primary_midi_slot_id().unwrap_or("wiper");
    let Some((sig_net, _)) = find_role_net(hardware, comp, def, PinRole::AnalogWiper) else {
        return; // Floating required wiper already flagged by HW090
    };

    let top_net_v =
        find_role_net(hardware, comp, def, PinRole::AnalogTop).and_then(|(n, _)| n.voltage_v);
    let (pull_mode, divider_r) = detect_pull_resistor(sig_net);

    if def.circuit_requirements.requires_divider_resistor
        && pull_mode == DerivedPullMode::InternalRecommended
    {
        topo.issues.push(CircuitIssue {
            code: "HW062".to_owned(),
            severity: CircuitIssueSeverity::Warning,
            message: format!(
                "FSR pad '{}' on net '{}' has no detected pull-down/divider resistor",
                comp.reference, sig_net.name
            ),
            hint: Some(
                "Add a 10kΩ pull-down resistor to GND to complete the voltage divider.".to_owned(),
            ),
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
    }

    if let Some(traced) = trace_to_mcu(sig_net) {
        let (mcu_id, mcu_ref, mcu_pin, mcu_max_v) = traced.mcu;
        if let (Some(rail_v), Some(max_v)) = (top_net_v, mcu_max_v)
            && rail_v > max_v
        {
            topo.issues.push(CircuitIssue {
                code: "HW080".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Voltage-domain violation: analog control '{}' is powered by {:.1}V but drives {}.{} (max {:.1}V)",
                    comp.reference, rail_v, mcu_ref, mcu_pin.gpio_name, max_v
                ),
                hint: Some("Power potentiometers/FSRs from +3V3 (or ADC_VREF) when connected to RP2040 ADC inputs.".to_owned()),
                component_ids: vec![comp.id.clone()],
                net_name: Some(sig_net.name.clone()),
            });
        }

        let Some(adc_ch) = mcu_pin.adc_channel else {
            topo.issues.push(CircuitIssue {
                code: "HW061".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Analog control '{}' (net '{}') is wired to non-ADC pin {}.{}",
                    comp.reference, sig_net.name, mcu_ref, mcu_pin.gpio_name
                ),
                hint: Some(
                    "Rewire to an ADC-capable pin (GP26/ADC0..GP28/ADC2) or an analog multiplexer."
                        .to_owned(),
                ),
                component_ids: vec![comp.id.clone()],
                net_name: Some(sig_net.name.clone()),
            });
            return;
        };
        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), mcu_pin.physical_pin.clone())) {
            e.3 = format!("ADC {}", comp.reference);
        }
        topo.analog_inputs.push(DerivedAnalogInput {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            slot_id: slot_id.to_owned(),
            mcu_id,
            mcu_ref,
            gpio_name: mcu_pin.gpio_name,
            adc_channel: adc_ch,
            via_mux: None,
            divider_resistor_ref: divider_r,
            net_name: sig_net.name.clone(),
        });
    } else if let Some((mux_id, mux_ref, ch, mcu_id, mcu_ref, mcu_pin)) =
        mux_net_to_channel.get(&sig_net.name)
    {
        if let Some(rail_v) = top_net_v
            && rail_v > 3.6
        {
            topo.issues.push(CircuitIssue {
                code: "HW080".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Voltage-domain violation: analog control '{}' powered by {:.1}V feeds {} -> {}.{} (3.3V max)",
                    comp.reference, rail_v, mux_ref, mcu_ref, mcu_pin.gpio_name
                ),
                hint: Some("Power analog controls from +3V3 when muxed into RP2040 ADC inputs.".to_owned()),
                component_ids: vec![comp.id.clone(), mux_id.clone()],
                net_name: Some(sig_net.name.clone()),
            });
        }
        let Some(adc_ch) = mcu_pin.adc_channel else {
            topo.issues.push(CircuitIssue {
                code: "HW063".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Analog control '{}' connects via mux '{}' whose SIG pin {}.{} is not ADC-capable",
                    comp.reference, mux_ref, mcu_ref, mcu_pin.gpio_name
                ),
                hint: Some("Wire the multiplexer SIG output to an ADC-capable MCU pin.".to_owned()),
                component_ids: vec![comp.id.clone(), mux_id.clone()],
                net_name: Some(sig_net.name.clone()),
            });
            return;
        };
        topo.analog_inputs.push(DerivedAnalogInput {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            slot_id: slot_id.to_owned(),
            mcu_id: mcu_id.clone(),
            mcu_ref: mcu_ref.clone(),
            gpio_name: mcu_pin.gpio_name.clone(),
            adc_channel: adc_ch,
            via_mux: Some((mux_id.clone(), mux_ref.clone(), *ch)),
            divider_resistor_ref: divider_r,
            net_name: sig_net.name.clone(),
        });
    } else {
        topo.issues.push(CircuitIssue {
            code: "HW064".to_owned(),
            severity: CircuitIssueSeverity::Unsupported,
            message: format!(
                "Analog control '{}' net '{}' does not connect to an MCU ADC pin or supported analog mux",
                comp.reference, sig_net.name
            ),
            hint: None,
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn derive_discrete_led(
    comp: &ImportedComponent,
    def: &ComponentDefinition,
    hardware: &ImportedHardware,
    resistors: &BTreeSet<ComponentId>,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<TracedMcuSignal>,
    sr_out_net_map: &BTreeMap<String, DerivedSignalSource>,
    pwm_out_net_map: &BTreeMap<String, DerivedSignalSource>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let sig_net = hardware
        .nets_for_component(&comp.id)
        .into_iter()
        .find(|(n, _)| !n.is_ground && !n.is_power)
        .map(|(n, _)| n);

    let Some(sig_net) = sig_net else {
        return;
    };

    // 1. Constant-current PWM driver (TLC5947 — no series resistor required!)
    if let Some(pwm_src) = pwm_out_net_map.get(&sig_net.name) {
        topo.direct_leds.push(DerivedDirectLed {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            source: pwm_src.clone(),
            series_resistor_ref: None,
            net_name: sig_net.name.clone(),
        });
        return;
    }

    // 2. 74HC595 output shift register (direct or via series resistor)
    if let Some(sr_src) = sr_out_net_map.get(&sig_net.name) {
        if def.circuit_requirements.requires_series_resistor {
            topo.issues.push(CircuitIssue {
                code: "HW071".to_owned(),
                severity: CircuitIssueSeverity::Warning,
                message: format!(
                    "Indicator LED '{}' on {} has no detected series current-limiting resistor",
                    comp.reference,
                    sr_src.summary()
                ),
                hint: Some("Insert a 220Ω–1kΩ series resistor.".to_owned()),
                component_ids: vec![comp.id.clone()],
                net_name: Some(sig_net.name.clone()),
            });
        }
        topo.direct_leds.push(DerivedDirectLed {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            source: sr_src.clone(),
            series_resistor_ref: None,
            net_name: sig_net.name.clone(),
        });
        return;
    }
    for node in &sig_net.nodes {
        if resistors.contains(&node.component_id) {
            for (other_net, other_node) in hardware.nets_for_component(&node.component_id) {
                if other_node.pin_number != node.pin_number
                    && let Some(sr_src) = sr_out_net_map.get(&other_net.name)
                {
                    topo.direct_leds.push(DerivedDirectLed {
                        component_id: comp.id.clone(),
                        reference: comp.reference.clone(),
                        source: sr_src.clone(),
                        series_resistor_ref: Some(node.reference.clone()),
                        net_name: sig_net.name.clone(),
                    });
                    return;
                }
            }
        }
    }

    // 3. Direct MCU GPIO (with or without series resistor)
    if let Some(traced) = trace_to_mcu(sig_net) {
        let (mcu_id, mcu_ref, mcu_pin, _) = traced.mcu;
        let series_r = traced.series_resistor;
        if def.circuit_requirements.requires_series_resistor && series_r.is_none() {
            topo.issues.push(CircuitIssue {
                code: "HW071".to_owned(),
                severity: CircuitIssueSeverity::Warning,
                message: format!(
                    "Indicator LED '{}' on {}.{} has no detected series current-limiting resistor",
                    comp.reference, mcu_ref, mcu_pin.gpio_name
                ),
                hint: Some("Insert a 220Ω–1kΩ series resistor to protect the MCU GPIO.".to_owned()),
                component_ids: vec![comp.id.clone()],
                net_name: Some(sig_net.name.clone()),
            });
        }
        if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), mcu_pin.physical_pin.clone())) {
            e.3 = format!("LED {}", comp.reference);
        }
        topo.direct_leds.push(DerivedDirectLed {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            source: DerivedSignalSource::McuGpio {
                mcu_id,
                mcu_ref,
                pin_number: mcu_pin.physical_pin,
                gpio_name: mcu_pin.gpio_name,
            },
            series_resistor_ref: series_r,
            net_name: sig_net.name.clone(),
        });
    } else {
        topo.issues.push(CircuitIssue {
            code: "HW072".to_owned(),
            severity: CircuitIssueSeverity::Unsupported,
            message: format!(
                "Indicator LED '{}' net '{}' does not trace to MCU GPIO, 74HC595, or TLC5947",
                comp.reference, sig_net.name
            ),
            hint: None,
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
    }
}
