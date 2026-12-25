# Somatic (`somati.cc`)

**Open-source visual development environment for DIY MIDI controllers**, built in Rust and `egui`.

> **KiCad defines the hardware; Somatic defines its behaviour.**

Somatic uses `kicad-cli` as its authoritative electrical schematic connectivity and ERC backend, natively parses optional KiCad PCB geometry for physical placement, supports **modular multi-board hardware systems** with repeated physical board instances and explicit connector-to-connector harness assignments, derives cross-board controller topology deterministically from a data-driven component registry, and provides a compact CAD-inspired desktop studio for surface arrangement, layered MIDI behaviour, real-time spatial LED effects, and headless controller simulation.

---

## Workflow & Key Features

1. **Modular Multi-Board Hardware Systems (`somatic-core`, v3.0.0)**
   - Import multiple independent KiCad schematic/PCB designs (`BoardDesign`) into a single project and instantiate any board design once or multiple times (`BoardInstance`) with independent world position, rotation, and mounting orientation (`TopUp`, `BottomUpFlipX`, `BottomUpFlipY`).
   - Board-qualified stable component identities (`<instance_id>::<local_id>`) preserve surface layouts, groups, composites, and MIDI mappings across repeated instances and schematic/PCB reimports.
   - Define explicit **connector-to-connector harness links** (`HarnessLink`: 1:1, Reversed, or Custom pin map) between board instances to resolve cross-board electrical connectivity without reintroducing a general pin-by-pin wiring editor.
   - Strictly separates **authoritative KiCad schematic connectivity** from **unverified physical harness assignments**: provisional harnesses surface explicit `HRN001` warnings and provenance flags until verified, while detecting pin-count mismatches (`HRN004`), power-to-ground shorts from reversed cables (`HRN005`), rail voltage mismatches (`HRN006`), and double-plugged connectors (`HRN007`).
2. **Authoritative `kicad-cli` Schematic & ERC Backend (`somatic-kicad`)**
   - Imports `.kicad_sch` directly via `kicad-cli sch export netlist --format kicadsexpr` and `kicad-cli sch erc --format json --severity-all` (as well as pre-exported KiCad `.net` S-expression netlists and `.erc.json` reports).
   - Handles hierarchical sheets, repeated sheet instances, multi-unit symbols, schematic revisions, and custom library/instance properties.
3. **Audited Installable Somatic KiCad Symbol Library ([kicad/](kicad/))**
   - Ships [`kicad/Somatic.kicad_sym`](kicad/Somatic.kicad_sym) and [`kicad/sym-lib-table`](kicad/sym-lib-table) with 13 datasheet- and footprint-audited symbols: `RaspberryPi_Pico`, `Button_Tactile`, `Encoder_EC11_Switch`, `Potentiometer_Rotary`, `Fader_Linear_60mm`, `FSR_Pad`, `LED_SK6812_MINI`, `OLED_SSD1306_I2C`, `ShiftReg_74HC165`, `ShiftReg_74HC595`, `Mux_CD74HC4067`, `Driver_TLC5947`, and `Buffer_74AHCT125`.
   - Also recognises standard KiCad symbols (`MCU_Module:RaspberryPi_Pico`, `Switch:SW_Push`, `Device:RotaryEncoder_Switch`, illuminated RGB encoders such as Bourns `PEL12T`, `Device:R_Potentiometer`, `LED:WS2812B`, `LED:SK6812`, `74xx:74HC165`, `74xx:74HC595`, `74xx:74AHCT125`, `Analog_Switch:CD74HC4067`, `Driver_LED:TLC5947`, `Display_Graphic:SSD1306`, regulators, connectors, and passives) automatically.
4. **Cross-Board Derived Topology & Electrical Validation**
   - Deterministically derives MCU pin maps (filtering KiCad synthetic `unconnected-(...)` nets), direct GPIO switches, diode-isolated switch matrices, direct & `CD74HC4067`-multiplexed ADC controls (pots, faders, FSR voltage dividers), quadrature encoders (including active-high/active-low push switches across resistive voltage dividers and `Sw1`/`Sw2` pin configurations), shared-bus / independent-return `74HC165` input & `74HC595` output shift-register chains (in true serial transfer bit order with series damping resistor traversal), `TLC5947` SPI PWM LED drivers (including `BLANK`, `IREF`, and per-channel `R`/`G`/`B` labels), cascaded `SK6812`/`WS2812B` addressable LED chains across boards and `74AHCT125` 3.3V→5V level translators, discrete indicator LEDs, and I2C buses (`SSD1306`, `IS31FL3731`).
   - Explicitly flags electrical issues rather than guessing: floating required pins (`HW090`), missing or out-of-range power rails (`HW082`/`HW083`), voltage-domain violations (`HW080`/`HW081`), disabled level-shifter `/OE` (`HW084`), missing `74HC165` pull-ups (`HW043`) or floating `~CE` (`HW044`), missing `TLC5947` `IREF` resistor (`HW073`), missing I2C pull-ups (`HW032`), missing FSR divider resistors (`HW062`), missing matrix diodes (`HW045`), branching LED `DOUT` (`HW020`), analog on non-ADC pins (`HW061`), and unclassified components (`HW001`).
5. **Compact Desktop Studio, Bulk MIDI Authoring, Playable Simulation & Spatial LEDs**
   - Guided new-project workflow with per-board schematic reimport, optional `.kicad_pcb` attachment (skipping unannotated silkscreen/fiducial footprints), direct canvas board dragging (`Move Boards` / `Alt+Drag`), auto-fit enclosure sizing, and smart pin-count-aware connector selection dropdowns.
   - Multi-selection **bulk & sequential MIDI assignment** (sorted left→right, top→bottom, reference, or selection order with optional matching incoming MIDI LED feedback), inline composite creation, editable incoming MIDI feedback rules, and compact 7-tab dock layout (with `File -> Export Controller IR (JSON)...`).
   - **Playable Simulation Mode**: computer keyboard triggers (`Z.. / A.. / Q..`, `Tab` layer cycle, `Esc` / Panic all-notes-off with automatic focus-loss and mode-exit note release), encoder short-click push switch + drag/wheel control, and **OS Virtual MIDI Out / In ports** (ALSA / CoreMIDI on Unix) alongside internal Virtual Loopback to drive external DAWs and synths directly.
   - **Audited Spatial LED Engine**: resolves exact hardware addresses (`SK6812` pixels, `TLC5947` 12-bit PWM RGB & monochrome channels, `74HC595` bits, MCU GPIOs), Rec. 601 monochrome luminance, composite group inheritance, and flipped-board (`BottomUpFlipX`/`BottomUpFlipY`) physical coordinate transforms with live hardware output readout.

---

## Bundled KiCad Example Projects

- **[`examples/kicad/somatic-modular/`](examples/kicad/somatic-modular/)** + **[`examples/somatic-modular.somatic.json`](examples/somatic-modular.somatic.json)**:
  - **Modular multi-board controller** composed of 3 independent KiCad designs (`brain`, `button-strip`, `encoder-wing`) instantiated as 4 physical boards (`brain`, `row-a` and `row-b` repeated from `button-strip`, and `enc-wing`) connected via 3 explicit 10-pin connector-to-connector ribbon harnesses (`brain.J1 <-> row-a.J1`, `brain.J2 <-> row-b.J1`, `brain.J3 <-> enc-wing.J1`).
  - Demonstrates shared `SCAN_CLK`/`SCAN_LOAD` buses through 33Ω series damping resistors, 3 independent `74HC165` shift-register returns, a `74AHCT125` 3.3V→5V level translator driving an 8-pixel cross-board `SK6812` chain (`brain -> row-a -> brain -> row-b`), and a `TLC5947` PWM driver on `encoder-wing` — all passing `kicad-cli` ERC with 0 errors and 0 warnings.
- **[`examples/kicad/somatic-m1/`](examples/kicad/somatic-m1/)** + **[`examples/somatic-m1.somatic.json`](examples/somatic-m1.somatic.json)**:
  - Single-design hierarchical KiCad project (`somatic-m1.kicad_sch` + repeated `channel_strip.kicad_sch` instantiated twice as `/Channel_1/` and `/Channel_2/`, `somatic-m1.kicad_pro`, `sym-lib-table`, PCB layout) demonstrating RP2040, 2×2 diode switch matrix, `74HC165`/`74HC595`, `CD74HC4067` mux, `TLC5947`, FSR velocity pads, `SK6812` chain, and I2C `SSD1306` OLED (0 ERC errors, 0 warnings).
- **[`examples/kicad/somatic-mini-pad/`](examples/kicad/somatic-mini-pad/)**:
  - Compact single-board RP2040 controller with a 2×2 diode switch matrix, direct FSR velocity pad, EC11 encoder, rotary pot, and 4-pixel `SK6812` chain.

---

## Getting Started

### Using Nix (reproducible Rust toolchain + `kicad-cli`, identical to CI)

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

- [docs/architecture.md](docs/architecture.md) — Workspace architecture, v3.0.0 multi-board hardware system, connector-to-connector harnesses, cross-board derivation, hardened reimports, and `ControllerEngine`.
- [docs/kicad-convention.md](docs/kicad-convention.md) — Audited 13-symbol Somatic KiCad library, `Somatic_*` metadata convention, supported circuit patterns, and `HW*`/`HRN*` validation codes.
- [kicad/README.md](kicad/README.md) — Installing and using `Somatic.kicad_sym` in KiCad 8/9/10.

## License

Dual-licensed under MIT or Apache-2.0.
