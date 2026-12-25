# Somatic (`somati.cc`)

**Open-source visual development environment for DIY MIDI controllers**, built in Rust and `egui`.

> **KiCad defines the hardware; Somatic defines its behaviour.**

Somatic imports authoritative electrical connectivity from KiCad schematics (via `kicad-cli` netlist/ERC export or native S-expression parsing) and optional physical placement from one or more KiCad PCBs, derives hardware topology automatically, and provides a compact CAD-inspired desktop studio for surface arrangement, layered MIDI behaviour, real-time spatial LED effects, and headless-engine controller simulation.

---

## Workflow & Key Features

1. **Authoritative KiCad Schematic, Netlist & ERC Import (`somatic-kicad`)**
   - Imports `.kicad_sch` (invoking `kicad-cli sch export netlist --format kicadsexpr` and `kicad-cli sch erc --format json` when installed, with automatic native Rust `.kicad_sch` S-expression fallback) and `.net` netlists.
   - Recognises standard KiCad symbols (`RaspberryPi_Pico`, `SW_Push`, `RotaryEncoder_Switch`, `R_Potentiometer`, `WS2812B`, `74HC165`, `74HC595`, `CD74HC4067`, `SSD1306`, passives) and Somatic symbol metadata (`Somatic_Role`, `Somatic_Label`, `Somatic_Composite`, etc.).
   - Integrates KiCad ERC violations alongside component-aware derived circuit validation.
2. **Read-Only Derived Hardware Topology**
   - Deterministically derives MCU pin maps, direct GPIO switches, direct/multiplexed ADC controls, quadrature encoders, daisy-chained `74HC165` shift registers, `WS2812B` LED chains (tracing through series resistors), direct LEDs, and I2C buses.
   - Explicitly flags unsupported, ambiguous, or invalid circuitry (e.g., analog wiper on non-ADC GPIO, branching WS2812B `DOUT`, incomplete encoder, missing series/divider/pull-up resistors, unclassified symbols) rather than guessing.
3. **Optional Multi-PCB Import & Surface Layout Canvas**
   - Imports one or multiple `.kicad_pcb` assemblies (`Edge.Cuts` outlines, mounting holes, footprint coordinates/rotations) alongside manual drag-and-drop placement of unplaced schematic parts, alignment/distribution tools, smart snap guides, visual grouping, and virtual-only controls.
   - **Composite Controls** strictly link existing imported electrical components (e.g., encoder + surrounding RGB LEDs, or FSR pad + underglow LED).
4. **Reviewable Reimports**
   - Reimporting an updated schematic or PCB previews Added, Updated, Removed, and manual-position deltas before applying, preserving placements, groups, composites, and MIDI mappings through stable KiCad UUID identities.
5. **Headless Event-Processing Engine & Live Simulation**
   - `ControllerEngine` (in `somatic-core`) processes press/release, momentary/toggle, continuous analog curves/deadzones, relative/absolute encoders, FSR strike/aftertouch/release hysteresis, momentary/toggle/set layers, and modifiers with zero stuck notes.
   - Simulate mode on the canvas drives `ControllerEngine` live, emitting MIDI over OS ports (`midir`) or the built-in virtual loopback router and triggering real-time spatial LED effects.
6. **Spatial LED Effects & Neutral Controller IR**
   - Real-time physical-coordinate LED effects (**Directional Waves**, **Radial Ripples**, **Spatial Gradients**, **Reactive Pulses**) rendered directly over physical WS2812B coordinates.
   - Framework-agnostic `ControllerIr` JSON export ready for future firmware backends.

---

## Bundled KiCad Example Project

Somatic ships with real KiCad 8 files under [examples/kicad/somatic-m1/](file:///home/emaj/git/somatic/examples/kicad/somatic-m1/) and a saved v2 project at [examples/somatic-m1.somatic.json](file:///home/emaj/git/somatic/examples/somatic-m1.somatic.json):

- **`somatic-m1.kicad_sch`**: RP2040 / Raspberry Pi Pico with direct GPIO buttons (`SW1`, `SW2`), direct ADC pot/fader/FSR pad (`RV1`, `RV2`, `FSR1` + pull-down `R1`), direct encoder (`ENC1`), 2× chained `74HC165` shift registers (`U2`, `U3`) reading 4 buttons + `ENC2`, 6-pixel `WS2812B` chain (`D1..D6` via 330Ω `R2`), and I2C `SSD1306` OLED (`DISP1` + 4.7k pull-ups `R3`/`R4`).
- **`somatic-m1.kicad_pcb`** + **`somatic-m1-fader-wing.kicad_pcb`**: Two separate PCB assemblies placed side by side on the 248 × 130 mm aluminum enclosure.
- **`somatic-m1.erc.json`**: KiCad ERC JSON report.

---

## Getting Started

### Using Nix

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

---

## Documentation

- [docs/architecture.md](file:///home/emaj/git/somatic/docs/architecture.md) — Workspace architecture, derived topology, reimport engine, and `ControllerEngine`.
- [docs/kicad-convention.md](file:///home/emaj/git/somatic/docs/kicad-convention.md) — KiCad symbol recognition and `Somatic_*` property metadata convention.

## License

Dual-licensed under MIT or Apache-2.0.
