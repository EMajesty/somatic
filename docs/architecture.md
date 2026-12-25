# Somatic Architecture (`somati.cc`)

> **Core Principle: KiCad defines the hardware; Somatic defines its behaviour.**

Somatic is not an electronics design tool. KiCad schematics—processed through `kicad-cli` as the single authoritative electrical connectivity and ERC backend—define the controller hardware. Optional KiCad PCB files provide physical footprint placement and board outlines. Somatic derives hardware topology from a data-driven component registry, surfaces electrical ambiguities and ERC findings explicitly, and lets designers author surface layout, layered MIDI behaviour, bidirectional feedback, spatial LED effects, and interactive simulation.

---

## 1. Workspace Structure

```text
somatic/
├── Cargo.toml                         # 5-crate Rust workspace
├── flake.nix                          # Reproducible Nix devShell (Rust + kicad-small) & package
├── .github/workflows/ci.yml           # CI: KiCad 8 + fmt, clippy -D warnings, tests, release build
├── kicad/                             # Installable Somatic KiCad symbol library
│   ├── Somatic.kicad_sym              # 12 controller symbols with Somatic_* metadata & std footprints
│   ├── sym-lib-table
│   └── README.md
├── examples/
│   ├── somatic-m1.somatic.json        # Reference v2.0.0 project imported from KiCad
│   └── kicad/
│       ├── somatic-m1/                # Hierarchical RP2040 controller (repeated channel_strip + 2 PCBs)
│       └── somatic-mini-pad/          # Compact single-PCB RP2040 pad + encoder controller
├── docs/
│   ├── architecture.md                # Architecture & domain boundaries
│   └── kicad-convention.md            # Somatic KiCad library, metadata & validation reference
└── crates/
    ├── somatic-core/                  # Domain model, data-driven registry, derivation, hardened reimport, engine, LEDs, validation
    ├── somatic-kicad/                 # Authoritative kicad-cli runner, .net/.erc.json & native .kicad_pcb parsers
    ├── somatic-integrations/          # Neutral Controller IR & future firmware/live-device traits
    ├── somatic-midi/                  # MIDI message codec, midir live backend + virtual loopback monitor
    └── somatic-app/                   # Desktop egui/eframe + egui_dock studio
```

### Dependency Graph

```text
somatic-app ──▶ somatic-core
     │      ──▶ somatic-kicad ────────▶ somatic-core
     │      ──▶ somatic-integrations ─▶ somatic-core
     └─────▶ somatic-midi ────────────▶ somatic-core
```

`somatic-core` and `somatic-kicad` have **zero GUI dependencies**, enabling headless CI testing, `kicad-cli` schematic validation, and reuse by future CLI or firmware generation tools.

---

## 2. Authoritative Hardware, Data-Driven Registry & Derived Topology

Somatic v2 (`format_version: "2.0.0"`) separates every project into four clean sections linked strictly by stable `ComponentId`s (anchored to `Somatic_Id` or KiCad's hierarchical sheet/symbol UUID path):

1. **`ComponentRegistry` (`somatic_core::library`)** *(Single source of truth)*:
   - Declaratively defines every recognised hardware part via `ComponentDefinition`: KiCad symbol/footprint/value matchers, `PinRoleSpec` pin tables (required vs. optional roles), `CapabilitySpec` slots, `DriverPattern`, and `CircuitRequirements` (`requires_adc`, `requires_series_resistor`, `requires_divider_resistor`, `requires_i2c_pullups`, `requires_power_rails`, `supply_voltage_range_v`, `max_signal_voltage_v`).
   - All topology derivation and electrical validation rules read directly from `ComponentRegistry` rather than hardcoding symbol names.
2. **`hardware: ImportedHardware`** *(Authoritative, read-only)*:
   - Imported KiCad schematic sources (`path`, `importer`, `title`, `revision`, `tool_version`, `sheet_count`, `sheet_paths`), electrical components (`reference`, `value`, `lib_id`, `footprint`, `kicad_uuid`, `kicad_path`, `unit_uuids`, `sheet_path`, `properties`, `pins`), electrical nets (including nominal rail `voltage_v`), and the latest KiCad `ErcReport`.
   - Somatic never lets the user invent electrical components or manually edit MCU pin assignments or wiring nets.
3. **`DerivedTopology`** *(Computed on demand, never manually edited)*:
   - Deterministically derived by `somatic_core::derive_topology(&project.hardware, &registry)`:
     - Validates required pins (floating required pins -> `HW090`), supply rails (`HW082`/`HW083`), and voltage domains (`HW080`/`HW081`).
     - Identifies MCUs (e.g., RP2040 / Raspberry Pi Pico physical pin -> GPIO/ADC/I2C/SPI tables).
     - Derives direct GPIO switches, bipartite diode-isolated switch matrices (`HW045`/`HW046`), direct & `CD74HC4067`-multiplexed ADC controls (pots, faders, FSR voltage dividers), quadrature encoders (direct or via `74HC165`), `74HC165` input & `74HC595` output shift-register chains, `TLC5947` SPI PWM LED drivers, `SK6812`/`WS2812B` addressable LED chains (tracing through optional series resistors), discrete indicator LEDs, and I2C buses (`SSD1306`, `IS31FL3731`).
     - Reports unsupported, ambiguous, or electrically invalid circuits explicitly (`CircuitIssue`: `Error`, `Unsupported`, `Ambiguous`, `Warning`) instead of guessing.
4. **`layout: PhysicalLayout`**, **`behaviour: BehaviourConfig`**, **`runtime: RuntimeConfig`**:
   - Enclosure geometry, zero/one/multiple optional `PcbAssembly` boards, `SurfacePlacement`s (`PcbImported` or `Manual`), software-only `VirtualControl`s, `CompositeControl`s strictly linking existing electrical components (auto-scoped per hierarchical sheet!), visual groups, MIDI layers/modifiers/bindings, bidirectional feedback, and spatial LED effects.

---

## 3. Authoritative `kicad-cli` Pipeline & Hardened Reimports

### Schematic, Netlist, ERC & PCB Importers (`somatic-kicad`)

- **Schematic Import (`.kicad_sch`)**:
  - Invokes `kicad-cli sch export netlist --format kicadsexpr` and `kicad-cli sch erc --format json --severity-all` directly (configuring isolated temp XDG dirs so it works cleanly in headless CI and sandboxes).
  - There is no redundant native `.kicad_sch` connectivity solver; KiCad itself resolves all hierarchical sheets, repeated sheet instances, global/local/hierarchical labels, power ports, buses, and multi-unit symbols.
  - Pre-exported KiCad S-expression `.net` files (and sidecar `.erc.json` files) are directly importable when `kicad-cli` is not installed.
  - `netlist.rs` extracts `(libparts ...)` pin definitions and default library properties, normalises KiCad 10 `pinfunction` names, preserves multi-unit space-separated UUIDs (`unit_uuids`), constructs full hierarchical `kicad_path`s, and classifies nominal DC power rail voltages (`+3V3` = 3.3V, `+5V`/`VBUS` = 5.0V, `GND` = 0.0V).
- **Optional PCB Import (`.kicad_pcb`)**:
  - Natively parses `.kicad_pcb` S-expressions for `Edge.Cuts` (`gr_rect`, `gr_line`, `gr_poly`), mounting holes, and footprints (`(at x y rot)`, full hierarchical `(path "/<sheet_uuid>/<sym_uuid>")`, `Reference`) into a `PcbAssembly`.
- **Hardened Reviewable Reimports (`somatic_core::reimport`)**:
  - `plan_schematic_reimport` detects blocking **Conflicts** (duplicate `Somatic_Id`, duplicate reference designators), flags **Replaced** components (when the same stable identity changes `ComponentDefinition`, preserving explicit review instead of silently keeping mismatched bindings), and previews Added, Updated (preserving placements, groups, composites, and MIDI bindings across renames), and Removed items.
  - `plan_pcb_import` resolves footprints strictly by: (1) exact hierarchical `kicad_path`, (2) unambiguous leaf UUID (explicitly rejected as `ambiguous_matches` if shared across repeated sheets!), (3) unambiguous unique Reference; duplicate footprints targeting the same component are explicitly flagged in `duplicate_footprints`.

---

## 4. Headless Event-Processing Engine (`ControllerEngine`)

All controller runtime simulation lives in `somatic_core::engine::ControllerEngine` with zero GUI dependencies:

- **Inputs (`HardwareEvent`)**: `DigitalChange`, `AnalogChange`, `EncoderDelta`, `PressureChange`, `IncomingMidi`, and `Tick`.
- **Outputs (`ControllerOutput`)**: `Midi(EngineMidiEvent)`, `LayerChanged`, `ModifierChanged`, and `SpatialTrigger`.
- Handles press/release with active-note tracking (zero stuck notes across layer switches), momentary/toggle switches, momentary/toggle/set layers, modifiers, analog curves/deadzones/deduplication, encoder relative/absolute modes, and FSR strike/aftertouch/release hysteresis.

---

## 5. Future Firmware & Live Device Boundaries (`somatic-integrations`)

Somatic does not commit to a single firmware framework yet:

- **`ControllerIr` & `FirmwareBackend`**: Compiles `DerivedTopology` + physical LED `(x_mm, y_mm)` maps + `BehaviourConfig` + `RuntimeConfig` into neutral JSON IR (`NeutralIrExportBackend`).
- **`LiveDeviceProtocol` & `HardwareLearnSession`**: Trait boundaries for future live device sync, LED frame streaming, telemetry, and hardware-assisted learning.
