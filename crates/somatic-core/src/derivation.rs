use crate::hardware::{
    CircuitIssue, CircuitIssueSeverity, DerivedAnalogInput, DerivedBus, DerivedBusDevice,
    DerivedDirectInput, DerivedDirectLed, DerivedEncoder, DerivedLedChain, DerivedLedPixel,
    DerivedMcu, DerivedMcuPinUsage, DerivedPullMode, DerivedShiftBit, DerivedShiftChain,
    DerivedSignalSource, DerivedTopology, ImportedComponent, ImportedHardware, ImportedNet,
    NetNode,
};
use crate::ids::ComponentId;
use crate::library::{
    CapabilityKind, ComponentClass, ComponentDefinition, ComponentRegistry, McuPinCap, McuPinSpec,
    PassiveKind, ShiftDirection,
};
use std::collections::{BTreeMap, BTreeSet};

type McuPinRoles = BTreeMap<(ComponentId, String), (String, String, Option<u8>, String)>;
type BusGroupEntry = (
    ComponentId,
    String,
    String,
    String,
    bool,
    Vec<DerivedBusDevice>,
);

/// Deterministically derive read-only hardware topology from an imported KiCad netlist.
///
/// Unsupported, ambiguous, or electrically invalid circuits are reported explicitly
/// via `DerivedTopology::issues` rather than guessed silently.
pub fn derive_topology(
    hardware: &ImportedHardware,
    registry: &ComponentRegistry,
) -> DerivedTopology {
    let mut topo = DerivedTopology::default();

    if hardware.components.is_empty() {
        return topo;
    }

    // Index definitions and net lookups
    let mut defs: BTreeMap<ComponentId, &ComponentDefinition> = BTreeMap::new();
    let mut mcu_components: Vec<&ImportedComponent> = Vec::new();
    let mut resistors: BTreeSet<ComponentId> = BTreeSet::new();

    for comp in &hardware.components {
        let def = registry
            .get(comp.effective_definition_id())
            .or_else(|| registry.get(&crate::ids::DefinitionId::new("somatic.unclassified")));
        if let Some(d) = def {
            defs.insert(comp.id.clone(), d);
            match d.class {
                ComponentClass::Mcu => mcu_components.push(comp),
                ComponentClass::SupportPassive => {
                    if d.capabilities.iter().any(|c| {
                        matches!(
                            c.kind,
                            CapabilityKind::SupportPassive {
                                passive_kind: PassiveKind::Resistor
                            }
                        )
                    }) {
                        resistors.insert(comp.id.clone());
                    }
                }
                ComponentClass::Unclassified => {
                    topo.issues.push(CircuitIssue {
                        code: "HW001".to_owned(),
                        severity: CircuitIssueSeverity::Unsupported,
                        message: format!(
                            "Unclassified KiCad component '{}' ({} / '{}')",
                            comp.reference, comp.lib_id, comp.value
                        ),
                        hint: Some(
                            "Add a Somatic_Role property in KiCad or assign a definition override in Inspector."
                                .to_owned(),
                        ),
                        component_ids: vec![comp.id.clone()],
                        net_name: None,
                    });
                }
                _ => {}
            }
        }
    }

    // Build net lookup maps
    let mut net_by_name: BTreeMap<&str, &ImportedNet> = BTreeMap::new();
    let mut comp_pin_to_net: BTreeMap<(ComponentId, String), &ImportedNet> = BTreeMap::new();
    for net in &hardware.nets {
        net_by_name.insert(net.name.as_str(), net);
        for node in &net.nodes {
            comp_pin_to_net.insert((node.component_id.clone(), node.pin_number.clone()), net);
            if !node.pin_name.is_empty() {
                comp_pin_to_net.insert((node.component_id.clone(), node.pin_name.clone()), net);
            }
        }
    }

    // Validate MCU presence
    if mcu_components.is_empty() {
        topo.issues.push(CircuitIssue {
            code: "HW002".to_owned(),
            severity: CircuitIssueSeverity::Error,
            message: "No supported MCU found in imported KiCad schematic".to_owned(),
            hint: Some(
                "Ensure the schematic contains a recognized MCU (e.g. Raspberry Pi Pico / RP2040) or set Somatic_Role=rp2040."
                    .to_owned(),
            ),
            component_ids: vec![],
            net_name: None,
        });
        return topo;
    }

    let primary_mcu = mcu_components[0];
    let primary_mcu_def = defs[&primary_mcu.id];

    // Map every net connected directly to an MCU GPIO/ADC pin
    let mut mcu_net_map: BTreeMap<String, (ComponentId, String, McuPinSpec)> = BTreeMap::new();
    let mut mcu_pin_roles: McuPinRoles = BTreeMap::new();

    for mcu in &mcu_components {
        let mcu_def = defs[&mcu.id];
        for (net, node) in hardware.nets_for_component(&mcu.id) {
            if net.is_power || net.is_ground {
                continue;
            }
            if let Some(pin_spec) = mcu_def.find_mcu_pin(&node.pin_number, &node.pin_name) {
                if pin_spec.has(McuPinCap::Power) || pin_spec.has(McuPinCap::Ground) {
                    continue;
                }
                mcu_net_map.insert(
                    net.name.clone(),
                    (mcu.id.clone(), mcu.reference.clone(), pin_spec.clone()),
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

    // Helper: trace a net across a single 2-pin series resistor to find an MCU pin
    let trace_to_mcu =
        |start_net: &ImportedNet| -> Option<(ComponentId, String, McuPinSpec, Option<String>)> {
            if let Some((mid, mref, pspec)) = mcu_net_map.get(&start_net.name) {
                return Some((mid.clone(), mref.clone(), pspec.clone(), None));
            }
            // Check if a 2-pin series resistor bridges start_net to an MCU net
            for node in &start_net.nodes {
                if resistors.contains(&node.component_id) {
                    for (other_net, other_node) in hardware.nets_for_component(&node.component_id) {
                        if other_node.pin_number != node.pin_number
                            && !other_net.is_power
                            && !other_net.is_ground
                            && let Some((mid, mref, pspec)) = mcu_net_map.get(&other_net.name)
                        {
                            return Some((
                                mid.clone(),
                                mref.clone(),
                                pspec.clone(),
                                Some(node.reference.clone()),
                            ));
                        }
                    }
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

    // 1. Derive 74HC165 Input Shift Register Daisy Chains
    let mut sr_net_to_signal: BTreeMap<String, DerivedSignalSource> = BTreeMap::new();
    derive_shift_register_chains(
        hardware,
        &defs,
        &mcu_net_map,
        &mut mcu_pin_roles,
        &mut sr_net_to_signal,
        &mut topo,
    );

    // 2. Derive CD74HC4067 Analog Multiplexers
    let mut mux_net_to_channel: BTreeMap<
        String,
        (ComponentId, String, u8, ComponentId, String, McuPinSpec),
    > = BTreeMap::new();
    derive_multiplexers(
        hardware,
        &defs,
        &mcu_net_map,
        &mut mcu_pin_roles,
        &mut mux_net_to_channel,
        &mut topo,
    );

    // 3. Derive WS2812B / SK6812 Addressable LED Daisy Chains
    derive_addressable_led_chains(
        hardware,
        &defs,
        &trace_to_mcu,
        &mut mcu_pin_roles,
        &mut topo,
    );

    // 4. Derive I2C Buses (OLED displays, I2C LED drivers)
    derive_i2c_buses(
        hardware,
        &defs,
        &mcu_net_map,
        &detect_pull_resistor,
        &mut mcu_pin_roles,
        &mut topo,
    );

    // 5. Derive User Controls: Buttons, Encoders, Pots, Faders, FSR Pads, Single LEDs
    for comp in &hardware.components {
        let Some(&def) = defs.get(&comp.id) else {
            continue;
        };
        match def.id.as_str() {
            "somatic.input.button" => {
                derive_button(
                    comp,
                    hardware,
                    &trace_to_mcu,
                    &detect_pull_resistor,
                    &sr_net_to_signal,
                    &mut mcu_pin_roles,
                    &mut topo,
                );
            }
            "somatic.input.encoder" => {
                derive_encoder(
                    comp,
                    hardware,
                    &trace_to_mcu,
                    &sr_net_to_signal,
                    &mut mcu_pin_roles,
                    &mut topo,
                );
            }
            "somatic.input.potentiometer" | "somatic.input.fader" | "somatic.input.fsr_pad" => {
                derive_analog_control(
                    comp,
                    def,
                    hardware,
                    &trace_to_mcu,
                    &detect_pull_resistor,
                    &mux_net_to_channel,
                    &mut mcu_pin_roles,
                    &mut topo,
                );
            }
            "somatic.output.led" => {
                derive_direct_led(comp, hardware, &trace_to_mcu, &mut mcu_pin_roles, &mut topo);
            }
            _ => {}
        }
    }

    // Build DerivedMcu summaries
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
        topo.mcus.push(DerivedMcu {
            component_id: mcu.id.clone(),
            reference: mcu.reference.clone(),
            model: mcu_def.name.clone(),
            pin_usage,
        });
    }

    let _ = (primary_mcu, primary_mcu_def, net_by_name, comp_pin_to_net);
    topo
}

fn find_pin_net<'a>(
    hardware: &'a ImportedHardware,
    comp_id: &ComponentId,
    names_or_nums: &[&str],
) -> Option<(&'a ImportedNet, &'a NetNode)> {
    for (net, node) in hardware.nets_for_component(comp_id) {
        if names_or_nums.iter().any(|cand| {
            node.pin_name.eq_ignore_ascii_case(cand) || node.pin_number.eq_ignore_ascii_case(cand)
        }) {
            return Some((net, node));
        }
    }
    None
}

fn derive_shift_register_chains(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    mcu_net_map: &BTreeMap<String, (ComponentId, String, McuPinSpec)>,
    mcu_pin_roles: &mut McuPinRoles,
    sr_net_to_signal: &mut BTreeMap<String, DerivedSignalSource>,
    topo: &mut DerivedTopology,
) {
    let sr_in_chips: Vec<&ImportedComponent> = hardware
        .components
        .iter()
        .filter(|c| {
            defs.get(&c.id)
                .is_some_and(|d| d.id.as_str() == "somatic.expander.74hc165")
        })
        .collect();

    if sr_in_chips.is_empty() {
        return;
    }

    // Find chain heads: 74HC165 chips whose QH (pin 9) connects to an MCU GPIO
    let mut visited = BTreeSet::new();
    let mut chain_idx = 0usize;

    for chip in &sr_in_chips {
        let Some((qh_net, _)) = find_pin_net(hardware, &chip.id, &["QH", "Q7", "9"]) else {
            continue;
        };
        let Some((mcu_id, mcu_ref, data_spec)) = mcu_net_map.get(&qh_net.name) else {
            continue;
        };

        // Resolve CLK (pin 2) and SH/LD (pin 1)
        let clk_spec = find_pin_net(hardware, &chip.id, &["CLK", "CP", "2"])
            .and_then(|(n, _)| mcu_net_map.get(&n.name));
        let latch_spec = find_pin_net(hardware, &chip.id, &["SH/LD", "SH_LD", "~{PL}", "PL", "1"])
            .and_then(|(n, _)| mcu_net_map.get(&n.name));

        let (Some((_, _, clk_pin)), Some((_, _, latch_pin))) = (clk_spec, latch_spec) else {
            topo.issues.push(CircuitIssue {
                code: "HW010".to_owned(),
                severity: CircuitIssueSeverity::Ambiguous,
                message: format!(
                    "74HC165 '{}' has QH on {}.{} but missing MCU CLK or SH/LD connection",
                    chip.reference, mcu_ref, data_spec.gpio_name
                ),
                hint: Some("Connect CLK (pin 2) and SH/LD (pin 1) to MCU GPIOs.".to_owned()),
                component_ids: vec![chip.id.clone()],
                net_name: Some(qh_net.name.clone()),
            });
            continue;
        };

        // Walk upstream SER (pin 10) <- upstream chip QH (pin 9)
        let mut chain_chips: Vec<&ImportedComponent> = vec![*chip];
        visited.insert(chip.id.clone());
        let mut current: &ImportedComponent = chip;
        while let Some((ser_net, _)) = find_pin_net(hardware, &current.id, &["SER", "DS", "10"]) {
            if ser_net.is_ground || ser_net.is_power {
                break;
            }
            let next_chip = sr_in_chips.iter().copied().find(|cand| {
                !visited.contains(&cand.id)
                    && find_pin_net(hardware, &cand.id, &["QH", "Q7", "9"])
                        .is_some_and(|(n, _)| n.name == ser_net.name)
            });
            if let Some(nc) = next_chip {
                visited.insert(nc.id.clone());
                chain_chips.push(nc);
                current = nc;
            } else {
                break;
            }
        }

        chain_idx += 1;
        let chain_id = format!("sr165_chain_{chain_idx}");

        // Mark MCU pins
        for (spec, role) in [
            (data_spec, format!("{chain_id} DATA (QH)")),
            (clk_pin, format!("{chain_id} CLK")),
            (latch_pin, format!("{chain_id} SH/LD")),
        ] {
            if let Some(entry) = mcu_pin_roles.get_mut(&(mcu_id.clone(), spec.physical_pin.clone()))
            {
                entry.3 = role;
            }
        }

        let mut bits = Vec::new();
        let data_pin_defs: [(&str, &str, usize); 8] = [
            ("A", "11", 0),
            ("B", "12", 1),
            ("C", "13", 2),
            ("D", "14", 3),
            ("E", "3", 4),
            ("F", "4", 5),
            ("G", "5", 6),
            ("H", "6", 7),
        ];

        for (chip_pos, sr_chip) in chain_chips.iter().enumerate() {
            for &(pname, pnum, local_bit) in &data_pin_defs {
                let d_names = [pname, pnum, &format!("D{local_bit}")];
                if let Some((net, _)) = find_pin_net(hardware, &sr_chip.id, &d_names)
                    && !net.is_ground
                    && !net.is_power
                {
                    let bit_index = chip_pos * 8 + local_bit;
                    let sig_src = DerivedSignalSource::ShiftRegisterBit {
                        chain_id: chain_id.clone(),
                        chip_ref: sr_chip.reference.clone(),
                        bit_index,
                    };
                    sr_net_to_signal.insert(net.name.clone(), sig_src);

                    // Record any connected control on this bit net
                    for node in &net.nodes {
                        if node.component_id == sr_chip.id {
                            continue;
                        }
                        if defs
                            .get(&node.component_id)
                            .is_some_and(|d| d.class == ComponentClass::ControlInput)
                        {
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
            chip_ids: chain_chips.iter().map(|c| c.id.clone()).collect(),
            chip_refs: chain_chips.iter().map(|c| c.reference.clone()).collect(),
            bits,
        });
    }

    // Report any unchained / disconnected 74HC165 chips
    for chip in &sr_in_chips {
        if !visited.contains(&chip.id) {
            topo.issues.push(CircuitIssue {
                code: "HW011".to_owned(),
                severity: CircuitIssueSeverity::Ambiguous,
                message: format!(
                    "Shift register '{}' is not connected to an MCU QH/SER chain",
                    chip.reference
                ),
                hint: Some(
                    "Wire QH (pin 9) to an MCU GPIO or to the downstream 74HC165 SER (pin 10)."
                        .to_owned(),
                ),
                component_ids: vec![chip.id.clone()],
                net_name: None,
            });
        }
    }
}

fn derive_multiplexers(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    mcu_net_map: &BTreeMap<String, (ComponentId, String, McuPinSpec)>,
    mcu_pin_roles: &mut McuPinRoles,
    mux_net_to_channel: &mut BTreeMap<
        String,
        (ComponentId, String, u8, ComponentId, String, McuPinSpec),
    >,
    topo: &mut DerivedTopology,
) {
    for comp in &hardware.components {
        if !defs
            .get(&comp.id)
            .is_some_and(|d| d.id.as_str() == "somatic.expander.cd74hc4067")
        {
            continue;
        }
        let sig = find_pin_net(hardware, &comp.id, &["SIG", "COM", "Z", "1"])
            .and_then(|(n, _)| mcu_net_map.get(&n.name));
        let Some((mcu_id, mcu_ref, sig_pin)) = sig else {
            topo.issues.push(CircuitIssue {
                code: "HW012".to_owned(),
                severity: CircuitIssueSeverity::Ambiguous,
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

        if let Some(entry) = mcu_pin_roles.get_mut(&(mcu_id.clone(), sig_pin.physical_pin.clone()))
        {
            entry.3 = format!("{} SIG", comp.reference);
        }

        for ch in 0..16u8 {
            let names = [format!("C{ch}"), format!("I{ch}"), format!("Y{ch}")];
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some((net, _)) = find_pin_net(hardware, &comp.id, &refs)
                && !net.is_ground
                && !net.is_power
            {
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
    }
}

fn derive_addressable_led_chains(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<(ComponentId, String, McuPinSpec, Option<String>)>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let leds: Vec<&ImportedComponent> = hardware
        .components
        .iter()
        .filter(|c| {
            defs.get(&c.id)
                .is_some_and(|d| d.id.as_str() == "somatic.output.ws2812b")
        })
        .collect();

    if leds.is_empty() {
        return;
    }

    let mut visited = BTreeSet::new();
    let mut chain_num = 0usize;

    for led in &leds {
        let Some((din_net, _)) = find_pin_net(hardware, &led.id, &["DIN", "DI", "DATA_IN", "4"])
        else {
            continue;
        };
        let Some((mcu_id, mcu_ref, mcu_pin, series_r)) = trace_to_mcu(din_net) else {
            continue;
        };

        // Found head of a WS2812B chain! Follow DOUT -> DIN sequentially.
        chain_num += 1;
        let chain_id = format!("ws2812_chain_{chain_num}");
        if let Some(entry) = mcu_pin_roles.get_mut(&(mcu_id.clone(), mcu_pin.physical_pin.clone()))
        {
            entry.3 = format!("{chain_id} DATA");
        }

        let mut pixels = Vec::new();
        let mut current: &ImportedComponent = led;
        visited.insert(current.id.clone());
        pixels.push(DerivedLedPixel {
            pixel_index: 0,
            component_id: current.id.clone(),
            reference: current.reference.clone(),
        });

        while let Some((dout_net, _)) =
            find_pin_net(hardware, &current.id, &["DOUT", "DO", "DATA_OUT", "2"])
        {
            if dout_net.is_ground || dout_net.is_power {
                break;
            }
            let next_leds: Vec<&ImportedComponent> = leds
                .iter()
                .copied()
                .filter(|cand| {
                    cand.id != current.id
                        && find_pin_net(hardware, &cand.id, &["DIN", "DI", "DATA_IN", "4"])
                            .is_some_and(|(n, _)| n.name == dout_net.name)
                })
                .collect();

            if next_leds.len() > 1 {
                topo.issues.push(CircuitIssue {
                    code: "HW020".to_owned(),
                    severity: CircuitIssueSeverity::Ambiguous,
                    message: format!(
                        "Addressable LED '{}' DOUT fans out to {} LEDs ({}) on net '{}'",
                        current.reference,
                        next_leds.len(),
                        next_leds
                            .iter()
                            .map(|l| l.reference.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        dout_net.name
                    ),
                    hint: Some(
                        "WS2812B chains must be daisy-chained 1-to-1 (DOUT -> single DIN) for deterministic spatial pixel indexing."
                            .to_owned(),
                    ),
                    component_ids: next_leds.iter().map(|l| l.id.clone()).collect(),
                    net_name: Some(dout_net.name.clone()),
                });
                break;
            }

            if let Some(next) = next_leds.first().copied() {
                if !visited.insert(next.id.clone()) {
                    topo.issues.push(CircuitIssue {
                        code: "HW021".to_owned(),
                        severity: CircuitIssueSeverity::Error,
                        message: format!(
                            "Cycle detected in addressable LED chain at '{}'",
                            next.reference
                        ),
                        hint: None,
                        component_ids: vec![next.id.clone()],
                        net_name: Some(dout_net.name.clone()),
                    });
                    break;
                }
                pixels.push(DerivedLedPixel {
                    pixel_index: pixels.len(),
                    component_id: next.id.clone(),
                    reference: next.reference.clone(),
                });
                current = next;
            } else {
                break;
            }
        }

        topo.led_chains.push(DerivedLedChain {
            id: chain_id,
            protocol: "WS2812B".to_owned(),
            mcu_id,
            mcu_ref,
            data_pin: mcu_pin.gpio_name,
            series_resistor_ref: series_r,
            pixels,
        });
    }

    for led in &leds {
        if !visited.contains(&led.id) {
            topo.issues.push(CircuitIssue {
                code: "HW022".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Addressable LED '{}' DIN is not reachable from any MCU GPIO pin",
                    led.reference
                ),
                hint: Some(
                    "Connect DIN to an MCU GPIO (optionally via a 330Ω resistor) or to the previous LED's DOUT."
                        .to_owned(),
                ),
                component_ids: vec![led.id.clone()],
                net_name: None,
            });
        }
    }
}

fn derive_i2c_buses(
    hardware: &ImportedHardware,
    defs: &BTreeMap<ComponentId, &ComponentDefinition>,
    mcu_net_map: &BTreeMap<String, (ComponentId, String, McuPinSpec)>,
    detect_pull_resistor: &impl Fn(&ImportedNet) -> (DerivedPullMode, Option<String>),
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let mut bus_groups: BTreeMap<(String, String), BusGroupEntry> = BTreeMap::new();

    for comp in &hardware.components {
        let Some(&def) = defs.get(&comp.id) else {
            continue;
        };
        if !matches!(
            def.id.as_str(),
            "somatic.output.oled_ssd1306" | "somatic.driver.is31fl3731"
        ) {
            continue;
        }
        let sda = find_pin_net(hardware, &comp.id, &["SDA", "DATA"]);
        let scl = find_pin_net(hardware, &comp.id, &["SCL", "CLK", "SCK"]);

        let (Some((sda_net, _)), Some((scl_net, _))) = (sda, scl) else {
            topo.issues.push(CircuitIssue {
                code: "HW030".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "I2C device '{}' is missing SDA or SCL connection",
                    comp.reference
                ),
                hint: Some("Wire SDA and SCL to I2C-capable MCU pins.".to_owned()),
                component_ids: vec![comp.id.clone()],
                net_name: None,
            });
            continue;
        };

        let (Some((mcu_id, mcu_ref, sda_pin)), Some((_, _, scl_pin))) = (
            mcu_net_map.get(&sda_net.name),
            mcu_net_map.get(&scl_net.name),
        ) else {
            topo.issues.push(CircuitIssue {
                code: "HW031".to_owned(),
                severity: CircuitIssueSeverity::Ambiguous,
                message: format!(
                    "I2C device '{}' nets ('{}', '{}') do not connect directly to an MCU",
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
        if !has_pullups {
            topo.issues.push(CircuitIssue {
                code: "HW032".to_owned(),
                severity: CircuitIssueSeverity::Warning,
                message: format!(
                    "I2C bus for '{}' ({} / {}) has no detected external pull-up resistors to 3V3",
                    comp.reference, sda_net.name, scl_net.name
                ),
                hint: Some("Add 4.7kΩ pull-ups unless the module board includes them.".to_owned()),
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

fn derive_button(
    comp: &ImportedComponent,
    hardware: &ImportedHardware,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<(ComponentId, String, McuPinSpec, Option<String>)>,
    detect_pull_resistor: &impl Fn(&ImportedNet) -> (DerivedPullMode, Option<String>),
    sr_net_to_signal: &BTreeMap<String, DerivedSignalSource>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let nets = hardware.nets_for_component(&comp.id);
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
                "Wire one terminal to GND/3V3 and the other to an MCU GPIO or 74HC165 input."
                    .to_owned(),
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
                "Switch '{}' is not referenced to GND or Power (floating or unsupported un-dioded matrix)",
                comp.reference
            ),
            hint: Some("Connect one terminal to GND for active-low input.".to_owned()),
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
        return;
    }

    let (pull_mode, pull_r) = detect_pull_resistor(sig_net);
    let active_low = has_gnd;

    if let Some((mcu_id, mcu_ref, mcu_pin, _)) = trace_to_mcu(sig_net) {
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
    } else if let Some(sr_src) = sr_net_to_signal.get(&sig_net.name) {
        topo.direct_inputs.push(DerivedDirectInput {
            component_id: comp.id.clone(),
            reference: comp.reference.clone(),
            slot_id: "switch".to_owned(),
            source: sr_src.clone(),
            active_low,
            pull_mode,
            pull_resistor_ref: pull_r,
            net_name: sig_net.name.clone(),
        });
    } else {
        topo.issues.push(CircuitIssue {
            code: "HW042".to_owned(),
            severity: CircuitIssueSeverity::Unsupported,
            message: format!(
                "Switch '{}' signal net '{}' does not trace to a supported MCU GPIO or 74HC165 shift register",
                comp.reference, sig_net.name
            ),
            hint: Some("Connect the signal net to an MCU GPIO pin or a 74HC165 D0..D7 input.".to_owned()),
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
    }
}

fn derive_encoder(
    comp: &ImportedComponent,
    hardware: &ImportedHardware,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<(ComponentId, String, McuPinSpec, Option<String>)>,
    sr_net_to_signal: &BTreeMap<String, DerivedSignalSource>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let mut resolve_pin = |names: &[&str], role_suffix: &str| -> Option<DerivedSignalSource> {
        let (net, _) = find_pin_net(hardware, &comp.id, names)?;
        if net.is_ground || net.is_power {
            return None;
        }
        if let Some((mcu_id, mcu_ref, pin, _)) = trace_to_mcu(net) {
            if let Some(e) = mcu_pin_roles.get_mut(&(mcu_id.clone(), pin.physical_pin.clone())) {
                e.3 = format!("ENC {}.{}", comp.reference, role_suffix);
            }
            return Some(DerivedSignalSource::McuGpio {
                mcu_id,
                mcu_ref,
                pin_number: pin.physical_pin,
                gpio_name: pin.gpio_name,
            });
        }
        sr_net_to_signal.get(&net.name).cloned()
    };

    let ch_a = resolve_pin(&["A", "CLK", "1"], "A");
    let ch_b = resolve_pin(&["B", "DT", "3"], "B");
    let sw = resolve_pin(&["S1", "SW", "SW1", "4"], "SW");

    match (ch_a, ch_b) {
        (Some(a), Some(b)) => {
            topo.encoders.push(DerivedEncoder {
                component_id: comp.id.clone(),
                reference: comp.reference.clone(),
                channel_a: a,
                channel_b: b,
                push_switch: sw,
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
                hint: Some("Wire both A and B terminals to MCU GPIOs or 74HC165 inputs (and C to GND).".to_owned()),
                component_ids: vec![comp.id.clone()],
                net_name: None,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn derive_analog_control(
    comp: &ImportedComponent,
    def: &ComponentDefinition,
    hardware: &ImportedHardware,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<(ComponentId, String, McuPinSpec, Option<String>)>,
    detect_pull_resistor: &impl Fn(&ImportedNet) -> (DerivedPullMode, Option<String>),
    mux_net_to_channel: &BTreeMap<
        String,
        (ComponentId, String, u8, ComponentId, String, McuPinSpec),
    >,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let slot_id = if def.id.as_str() == "somatic.input.fsr_pad" {
        "fsr"
    } else {
        "wiper"
    };

    let sig_net = find_pin_net(hardware, &comp.id, &["2", "WIPER", "SIG", "OUT", "SENSE"])
        .map(|(n, _)| n)
        .or_else(|| {
            hardware
                .nets_for_component(&comp.id)
                .into_iter()
                .find(|(n, _)| !n.is_ground && !n.is_power)
                .map(|(n, _)| n)
        });

    let Some(sig_net) = sig_net else {
        topo.issues.push(CircuitIssue {
            code: "HW060".to_owned(),
            severity: CircuitIssueSeverity::Error,
            message: format!(
                "Analog control '{}' has no wiper/sense signal net",
                comp.reference
            ),
            hint: Some(
                "Connect the wiper/sense pin to an ADC-capable MCU pin or analog mux.".to_owned(),
            ),
            component_ids: vec![comp.id.clone()],
            net_name: None,
        });
        return;
    };

    let (pull_mode, divider_r) = detect_pull_resistor(sig_net);
    if def.id.as_str() == "somatic.input.fsr_pad"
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
                "Add a 10kΩ pull-down resistor to GND to form a readable voltage divider."
                    .to_owned(),
            ),
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
    }

    if let Some((mcu_id, mcu_ref, mcu_pin, _)) = trace_to_mcu(sig_net) {
        let Some(adc_ch) = mcu_pin.adc_channel else {
            topo.issues.push(CircuitIssue {
                code: "HW061".to_owned(),
                severity: CircuitIssueSeverity::Error,
                message: format!(
                    "Analog control '{}' (net '{}') is wired to non-ADC pin {}.{}",
                    comp.reference, sig_net.name, mcu_ref, mcu_pin.gpio_name
                ),
                hint: Some(
                    "Rewire to an ADC-capable pin (e.g., GP26/ADC0, GP27/ADC1, GP28/ADC2 on RP2040) or via an analog multiplexer."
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

fn derive_direct_led(
    comp: &ImportedComponent,
    hardware: &ImportedHardware,
    trace_to_mcu: &impl Fn(&ImportedNet) -> Option<(ComponentId, String, McuPinSpec, Option<String>)>,
    mcu_pin_roles: &mut McuPinRoles,
    topo: &mut DerivedTopology,
) {
    let sig_net = hardware
        .nets_for_component(&comp.id)
        .into_iter()
        .find(|(n, _)| !n.is_ground && !n.is_power)
        .map(|(n, _)| n);

    let Some(sig_net) = sig_net else {
        topo.issues.push(CircuitIssue {
            code: "HW070".to_owned(),
            severity: CircuitIssueSeverity::Warning,
            message: format!(
                "Indicator LED '{}' has no driven signal net",
                comp.reference
            ),
            hint: None,
            component_ids: vec![comp.id.clone()],
            net_name: None,
        });
        return;
    };

    if let Some((mcu_id, mcu_ref, mcu_pin, series_r)) = trace_to_mcu(sig_net) {
        if series_r.is_none() {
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
                "Indicator LED '{}' net '{}' does not trace to an MCU pin",
                comp.reference, sig_net.name
            ),
            hint: None,
            component_ids: vec![comp.id.clone()],
            net_name: Some(sig_net.name.clone()),
        });
    }
}
