# Somatic (`somati.cc`)

**Open-source visual development environment for DIY MIDI controllers**, built in Rust and `egui`.

> **KiCad defines the hardware; Somatic defines its behaviour.**

Somatic uses `kicad-cli` as its authoritative electrical schematic connectivity and ERC backend, natively parses optional KiCad PCB geometry for physical placement, derives hardware topology deterministically from a data-driven component registry, and provides a compact CAD-inspired desktop studio for surface arrangement, layered MIDI behaviour, real-time spatial LED effects, and headless controller simulation.

---

## Workflow & Key Features

1. **Authoritative `kicad-cli` Schematic & ERC Backend (`somatic-kicad`)**
   - Imports `.kicad_sch` directly via `kicad-cli sch export netlist --format kicadsexpr` and `kicad-cli sch erc --format json --severity-all` (as well as pre-exported KiCad `.net` S-expression netlists and `.erc.json` reports).
   - Handles hierarchical sheets, repeated sheet instances (preserving distinct per-instance UUID paths and sheet-scoped composites), multi-unit symbols, schematic revisions, and custom library/instance properties.
2. **Installable Somatic KiCad Symbol Library ([kicad/](kicad/))**
   - Ships [`kicad/Somatic.kicad_sym`](kicad/Somatic.kicad_sym) and [`kicad/sym-lib-table`](kicad/sym-lib-table) with ready-to-use symbols for `RaspberryPi_Pico`, `Button_Tactile`, `Encoder_EC11_Switch`, `Potentiometer_Rotary`, `Fader_Linear_60mm`, `FSR_Pad`, `LED_SK6812_MINI`, `OLED_SSD1306_I2C`, `ShiftReg_74HC165`, `ShiftReg_74HC595`, `Mux_CD74HC4067`, and `Driver_TLC5947`, reusing standard KiCad footprints.
   - Standard KiCad symbols (`MCU_Module:RaspberryPi_Pico`, `Switch:SW_Push`, `Device:RotaryEncoder_Switch`, `Device:R_Potentiometer`, `LED:WS2812B`, `LED:SK6812`, `74xx:74HC165`, `74xx:74HC595`, `Analog_Switch:CD74HC4067`, `Driver_LED:TLC5947`, `Display_Graphic:SSD1306`, passives) are also recognised automatically.
3. **Data-Driven Derived Hardware Topology & Electrical Validation**
   - Deterministically derives MCU pin maps, direct GPIO switches, diode-isolated switch matrices, direct & `CD74HC4067`-multiplexed ADC controls (pots, faders, FSR voltage dividers), quadrature encoders, `74HC165` input & `74HC595` output shift-register chains, `TLC5947` SPI PWM LED drivers, `SK6812`/`WS2812B` addressable LED chains, discrete indicator LEDs, and I2C buses (`SSD1306`, `IS31FL3731`).
   - Explicitly flags electrical issues rather than guessing: floating required pins (`HW090`), missing power rails (`HW082`), out-of-range supply rails (`HW083`), voltage-domain violations like 5V analog on 3.3V RP2040 ADC (`HW080`) or 5V SK6812 driven by 3.3V GPIO (`HW081`), missing pull-ups on `74HC165` (`HW043`) or I2C (`HW032`), missing FSR voltage-divider resistors (`HW062`), missing matrix anti-ghosting diodes (`HW045`), branching LED `DOUT` (`HW020`), analog on non-ADC pins (`HW061`), and unclassified components (`HW001`).
4. **Hardened Multi-PCB Import & Reviewable Reimports**
   - Natively parses one or multiple `.kicad_pcb` files (`Edge.Cuts` outlines, mounting holes, footprint coordinates/rotations/hierarchical `(path ...)` UUIDs) while rejecting ambiguous leaf-UUID or duplicate footprint matches instead of silently guessing.
   - Schematic reimports preview Added, Updated, **Replaced** (definition/class changed), Removed, and blocking **Conflicts** (duplicate `Somatic_Id` or duplicate reference designators) before applying, preserving surface layout, groups, composites, and MIDI bindings across reference renames.
5. **Headless Event-Processing Engine, Spatial LEDs & Neutral IR**
   - `ControllerEngine` (`somatic-core`) processes press/release, momentary/toggle, continuous analog curves/deadzones, relative/absolute encoders, FSR strike/aftertouch/release hysteresis, momentary/toggle/set layers, and modifiers with zero stuck notes.
   - Real-time physical-coordinate spatial LED effects (**Directional Waves**, **Radial Ripples**, **Spatial Gradients**, **Reactive Pulses**) render over physical PCB coordinates and compile cleanly into framework-agnostic `ControllerIr` JSON for future firmware backends.

---

## Bundled KiCad Example Projects

- **[`examples/kicad/somatic-m1/`](examples/kicad/somatic-m1/)** + **[`examples/somatic-m1.somatic.json`](examples/somatic-m1.somatic.json)**:
  - Full hierarchical KiCad project (`somatic-m1.kicad_sch` + repeated `channel_strip.kicad_sch` instantiated twice as `/Channel_1/` and `/Channel_2/`, `somatic-m1.kicad_pro`, `sym-lib-table`, 2 PCB assemblies `somatic-m1.kicad_pcb` & `somatic-m1-fader-wing.kicad_pcb`).
  - Demonstrates Raspberry Pi Pico, repeated hierarchical channel strips, 2×2 diode switch matrix, `74HC165` input SR (with external pull-ups), `74HC595` output SR + LED, `CD74HC4067` analog mux, `TLC5947` PWM LED driver, direct & muxed FSR velocity pads, `SK6812` RGB LED chain, and I2C `SSD1306` OLED — passing `kicad-cli` ERC with 0 errors and 0 warnings.
- **[`examples/kicad/somatic-mini-pad/`](examples/kicad/somatic-mini-pad/)**:
  - Compact single-board RP2040 controller with a 2×2 diode switch matrix, direct FSR velocity pad, EC11 encoder, rotary pot, and 4-pixel `SK6812` chain.

---

## Getting Started

### Using Nix (includes Rust toolchain + `kicad-cli`)

```bash
nix develop
cargo run --bin somatic
```

### Running Checks & Tests

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

*(Integration tests invoke `kicad-cli` from `PATH` or `KICAD_CLI`.)*

---

## Documentation

- [docs/architecture.md](docs/architecture.md) — Workspace architecture, authoritative `kicad-cli` pipeline, data-driven derivation, hardened reimports, and `ControllerEngine`.
- [docs/kicad-convention.md](docs/kicad-convention.md) — Installable Somatic KiCad symbol library, `Somatic_*` property convention, supported circuit patterns, and electrical validation codes.
- [kicad/README.md](kicad/README.md) — Installing and using `Somatic.kicad_sym` in KiCad 8/9/10.

## License

Dual-licensed under MIT or Apache-2.0.
