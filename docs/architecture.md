# Somatic Architecture (`somati.cc`)

> **Core Principle: KiCad defines the hardware; Somatic defines its behaviour.**

Somatic is not an electronics design tool. KiCad schematics are the authoritative electrical source of truth for DIY MIDI controllers; optional KiCad PCB files provide physical footprint placement and board outlines. Somatic derives hardware topology from KiCad connectivity, surfaces electrical ambiguities and ERC findings explicitly, and lets designers author surface layout, layered MIDI behaviour, bidirectional feedback, spatial LED effects, and interactive simulation.

---

## 1. Workspace Structure

```text
somatic/
├── Cargo.toml                         # 5-crate Rust workspace
├── flake.nix                          # Reproducible Nix devShell & package
├── .github/workflows/ci.yml           # CI: fmt, clippy -D warnings, test, release build
├── examples/
│   ├── somatic-m1.somatic.json        # Reference v2.0.0 project imported from KiCad
│   └── kicad/somatic-m1/              # Real KiCad 8 schematic, 2 PCBs & ERC report
│       ├── somatic-m1.kicad_sch
│       ├── somatic-m1.kicad_pcb
│       ├── somatic-m1-fader-wing.kicad_pcb
│       └── somatic-m1.erc.json
├── docs/
│   ├── architecture.md                # Architecture & domain boundaries
│   └── kicad-convention.md            # Somatic KiCad symbol metadata convention
└── crates/
    ├── somatic-core/                  # Domain model, registry, derivation, reimport, headless engine, spatial LEDs, validation
    ├── somatic-kicad/                 # Real KiCad S-expr parser, kicad-cli runner, .kicad_sch/.net/.kicad_pcb/.erc.json importers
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

`somatic-core` and `somatic-kicad` have **zero GUI dependencies**, enabling headless CI testing, schematic validation, and reuse by future CLI or firmware generation tools.

---

## 2. Authoritative Hardware vs. Derived Topology

Somatic v2 (`format_version: "2.0.0"`) partitions every project into four clean sections linked strictly by stable `ComponentId`s (anchored to KiCad schematic UUIDs or `Somatic_Id`):

1. **`hardware: ImportedHardware`** *(Authoritative, read-only)*:
   - Imported KiCad schematic sources, electrical components (`reference`, `value`, `lib_id`, `footprint`, `kicad_uuid`, `properties`, `pins`), electrical nets, and the latest KiCad `ErcReport`.
   - Somatic never lets the user invent electrical components or manually edit MCU pin assignments or wiring nets.
2. **`DerivedTopology`** *(Computed on demand, never manually edited)*:
   - Deterministically derived by `somatic_core::derive_topology(&project.hardware, &registry)`:
     - Identifies MCUs (with physical pin -> GPIO/ADC/I2C/SPI capability tables, e.g., RP2040 / Raspberry Pi Pico).
     - Traces through 2-pin series resistors (e.g., 330Ω WS2812B data resistor, LED current-limiting resistors) and detects pull-up/pull-down and FSR voltage-divider resistors.
     - Derives direct GPIO switches, direct/multiplexed ADC analog controls (`CD74HC4067`), quadrature rotary encoders (direct or shift-registered), daisy-chained `74HC165` shift registers in bit order, daisy-chained `WS2812B`/`SK6812` LED chains in pixel order, direct indicator LEDs, and I2C buses (`SSD1306`, `IS31FL3731`).
     - Reports unsupported, ambiguous, or electrically invalid circuits explicitly (`CircuitIssue`: `Error`, `Unsupported`, `Ambiguous`, `Warning`) instead of guessing.
3. **`layout: PhysicalLayout`**:
   - Enclosure outline & mounting holes (mm).
   - Zero, one, or multiple optional **`PcbAssembly`** boards imported from `.kicad_pcb` (`Edge.Cuts` outline segments, mounting holes, origin & rotation on the enclosure surface).
   - **`SurfacePlacement`**s for imported KiCad parts (either `PcbImported` or `Manual`) and **`VirtualControl`**s (explicitly software/simulation-only with zero electrical circuitry).
   - **`CompositeControl`**s that strictly reference existing imported electrical `ComponentId`s (e.g., an encoder + its surrounding WS2812B LEDs, or an FSR pad + its underglow LED) — never inventing circuitry.
   - Visual **`ComponentGroup`**s.
4. **`behaviour: BehaviourConfig` & `runtime: RuntimeConfig`**:
   - Named MIDI layers, modifiers, capability-slot MIDI action bindings, bidirectional feedback rules, component parameter overrides, and layered physical-coordinate spatial LED effects.

---

## 3. KiCad Import Pipeline & Reviewable Reimports

### Schematic, Netlist, PCB & ERC Importers (`somatic-kicad`)

- **Schematic Import (`.kicad_sch` / `.net`)**:
  - When `kicad-cli` is present in `PATH` (or `KICAD_CLI`), Somatic invokes `kicad-cli sch export netlist --format kicadsexpr` and `kicad-cli sch erc --format json` automatically.
  - When `kicad-cli` is unavailable (e.g. headless CI or offline machines), Somatic transparently falls back to its native Rust S-expression `.kicad_sch` parser (resolving `lib_symbols` pin geometry, transforms, wires, junctions, labels, global labels, and power nets via a Union-Find connectivity solver) and loads sidecar `.erc.json` reports when present.
  - Pre-exported `.net` (`kicadsexpr`) files are also directly importable.
- **Optional PCB Import (`.kicad_pcb`)**:
  - Extracts `Edge.Cuts` geometry (`gr_rect`, `gr_line`, `gr_poly`), mounting holes, and footprints (`(at x y rot)`, `(path "/<uuid>")`, `Reference`) into a `PcbAssembly`.
  - Multiple PCB assemblies (e.g. main control board + analog fader wing) can be positioned independently on the surface canvas.
- **Reviewable Reimports (`somatic_core::reimport`)**:
  - Reimporting a schematic computes a `SchematicReimportPlan` showing Added, Updated (preserving placements, groups, composites, parameter overrides, and MIDI bindings via stable UUID identities even across reference renames!), Removed (flagging affected bindings/composites), and Derived Circuit Issues before committing as a single undoable transaction.
  - Reimporting a PCB computes a `PcbImportPlan` highlighting manually overridden surface positions so the designer can choose whether to preserve manual arrangements or apply updated PCB coordinates.

---

## 4. Headless Event-Processing Engine (`ControllerEngine`)

All controller runtime simulation lives in `somatic_core::engine::ControllerEngine` with zero GUI dependencies, designed to mirror future embedded firmware execution:

- **Inputs (`HardwareEvent`)**: `DigitalChange { pressed }`, `AnalogChange { raw_value }`, `EncoderDelta { steps }`, `PressureChange { force }`, `IncomingMidi`, and `Tick { dt_sec }`.
- **Outputs (`ControllerOutput`)**: `Midi(EngineMidiEvent)`, `LayerChanged(LayerId)`, `ModifierChanged`, and `SpatialTrigger`.
- **Correct Semantics**:
  - True press and release (`NoteOn` on press, `NoteOff` on release; active-note tracking prevents stuck notes across layer switches).
  - Momentary vs. Toggle switches and CC triggers.
  - Momentary layer hold/return stack, Toggle layers, and Set layers.
  - Momentary and Toggle modifiers selecting modifier-scoped MIDI bindings.
  - Continuous analog shaping (deadzone, inversion, linear/log/exp/s-curve, CC deduplication), quadrature encoder relative/absolute modes, and FSR strike threshold + velocity curve + polyphonic aftertouch + release hysteresis.

---

## 5. Future Firmware & Live Device Boundaries (`somatic-integrations`)

Somatic deliberately does not commit to a single firmware framework yet:

- **`ControllerIr` & `FirmwareBackend`**: Compiles `DerivedTopology` + physical LED pixel `(x_mm, y_mm)` maps + `BehaviourConfig` + `RuntimeConfig` into a self-contained neutral JSON IR (`NeutralIrExportBackend`). Future Rust/Embassy, Pico SDK, Arduino, or QMK backends implement `FirmwareBackend` against `ControllerIr`.
- **`LiveDeviceProtocol` & `HardwareLearnSession`**: Trait boundaries for future live device sync, LED frame streaming, telemetry, and hardware-assisted learning.
