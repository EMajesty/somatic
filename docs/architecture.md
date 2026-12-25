# Somatic Architecture (`somati.cc`)

Somatic is an open-source visual development environment for DIY MIDI controllers built with Rust and `egui`. This document describes the workspace layout, domain separation, extensibility model, project format, and integration boundaries.

---

## 1. Workspace Structure

```text
somatic/
├── Cargo.toml                     # Cargo workspace manifest & shared lints
├── flake.nix                      # Reproducible Nix devShell & package definition
├── .github/workflows/ci.yml       # CI: rustfmt, clippy, tests, release build
├── examples/
│   └── somatic-m1-controller.somatic.json  # Reference 250x165mm controller project
├── docs/
│   └── architecture.md            # This document
└── crates/
    ├── somatic-core/              # Pure domain model, library, validation, spatial LEDs, history
    ├── somatic-integrations/      # Neutral Controller IR + KiCad / Firmware / Live / Learn traits
    ├── somatic-midi/              # MIDI encoding/decoding, midir live backend + virtual loopback
    └── somatic-app/               # Desktop egui/eframe + egui_dock application
```

### Dependency Direction

```text
somatic-app ──▶ somatic-core
     │      ──▶ somatic-integrations ──▶ somatic-core
     └─────▶ somatic-midi ──────────────▶ somatic-core
```

`somatic-core` has **zero GUI or OS hardware dependencies**. All geometry, layout operations, topology validation, spatial LED math, undo/redo, and serialization are deterministic and headless-testable.

---

## 2. Four Decoupled Domains Linked by Stable Identifiers

Rather than storing monolithic component objects that tangle physical geometry with MCU pins and MIDI channels, Somatic partitions every controller project into four independent domains linked exclusively by strongly-typed stable identifiers (`ComponentId`, `GroupId`, `HardwareNodeId`, `LayerId`, `ModifierId`, `EffectId`):

| Domain | Struct | Responsibility |
| --- | --- | --- |
| **1. Physical Layout** | `PhysicalLayout` | Enclosure outline & mounting holes (mm), component placements (`position_mm`, `rotation_deg`), locking, and groups. |
| **2. Hardware Topology** | `HardwareTopology` | MCU & expander/driver IC nodes (`HardwareNode`), direct pin assignments, I2C/SPI/UART/1-Wire buses, switch/LED scan matrices, and shift-register/WS2812B daisy chains. |
| **3. Behaviour Config** | `BehaviourConfig` | Named MIDI layers, modifiers, per-capability-slot MIDI action mappings, bidirectional feedback rules, and component parameter overrides. |
| **4. Runtime Config** | `RuntimeConfig` | Layered spatial LED effects evaluated in physical millimetre coordinates, global brightness, BPM, and live device preferences. |

### Why Separate Domains?

- **Mechanical iteration without rewiring:** Moving, rotating, or grouping components on the millimetre canvas automatically updates spatial LED coordinates without disturbing pin assignments or MIDI tables.
- **Electrical iteration without remapping MIDI:** Migrating buttons from direct GPIO to a `74HC165` shift-register chain or switch matrix changes only `HardwareTopology`; `BehaviourConfig` remains untouched because both reference the same stable `ComponentId`.
- **Cascading referential cleanup:** Deleting a component calls `SomaticProject::delete_components`, cleanly scrubbing references across topology, behaviour, and runtime.

---

## 3. Data-Driven Extensibility & Composite Components

Somatic avoids hardcoded per-part UI switches. Every part in the library is described by a serializable `ComponentDefinition` in `ComponentRegistry`:

- **`Footprint`**: Physical width/height in mm, outline shape (rect/circle), declarative vector `FootprintPrimitive`s, and exact local-space `LedEmitterSpec` coordinates.
- **`CapabilitySlot` list**: Declares what the component can *do* (`DigitalInput`, `AnalogInput`, `RotaryEncoder`, `PressureSensor`, `LedOutput`, `DisplayOutput`, `McuHost`, `Multiplexer`, `ShiftRegister`, `LedDriver`).
- **`TerminalSpec` list**: Declares electrical pins and signal types (`AnalogIn`, `DigitalIn`, `I2cSda`, `LedDataIn`, etc.) used by the topology editor and validation engine.
- **`ParamSchema` list**: Typed parameter descriptors (`Float`, `Int`, `Bool`, `Enum`, `Text`, `ColorRgb`) with bounds, units, and defaults. The Contextual Inspector generates widgets directly from this schema.
- **`CompositeMemberSpec` list**: Allows reusable composite components—such as **Illuminated Rotary Encoders** (EC11 + push switch + 4-LED RGB halo ring) and **RGB Velocity FSR Pads** (FSR sensor + addressable RGB LED)—to combine multiple capabilities, terminals, and local LED emitters into a single placeable unit.

Users can also package any multi-component selection on the canvas into a new reusable composite (`PhysicalLayout::create_composite_from_selection`), which is stored in `SomaticProject::custom_definitions` and travels inside the project file.

---

## 4. Spatial LED Simulation Engine

`SpatialLedEngine` computes the exact world-space `(x_mm, y_mm)` coordinates of every LED emitter (including composite sub-emitters rotated with their parent component) and evaluates the ordered `RuntimeConfig::effects` stack:

- **Directional Waves** (`angle_deg`, `wavelength_mm`, `speed_mm_per_sec`, `Sine`/`Triangle`/`Sawtooth`/`Pulse`)
- **Radial Ripples** (expanding Gaussian rings in mm/s with decay, either continuous or triggered at the actuated component's physical coordinates)
- **Spatial Gradients** (`Linear`, `Radial`, `Conical` across enclosure mm coordinates with multi-stop color palettes and drift)
- **Reactive Pulses** (localized glow bursts on control/MIDI hits)
- **Bidirectional Feedback Overlays** (local control values, incoming MIDI CC/Notes, active layer indicators, and encoder ring meters)

Layers composite via `Additive`, `Alpha Over`, `Screen`, or `Multiply` blend modes and render in real time over the physical CAD canvas.

---

## 5. Project Format, Versioning & Validation

- **Format**: Pretty-printed, deterministic UTF-8 JSON (`.somatic.json`) with an explicit semver `format_version` (`"1.0.0"`).
- **Migrations**: `SomaticProject::from_json_str` validates the major version and routes through `migrate_project_value` before deserialization, enabling clean forward schema evolution.
- **Validation**: `validate_project` checks all four domains and produces structured `Diagnostic` items with `DiagnosticTarget` links so clicking any diagnostic in the UI focuses the offending component, pin, bus, matrix, chain, or LED effect.
  - Layout: unknown definitions (`LAY001`), out-of-enclosure bounds (`LAY002`), front-panel overlaps (`LAY003`).
  - Topology: missing MCU (`TOP001`), invalid nodes/pins (`TOP002`–`TOP003`), analog-to-non-ADC mismatch (`TOP004`), I2C address collisions (`TOP005`), matrix bounds/duplicates (`TOP006`–`TOP007`), daisy-chain bounds/duplicates (`TOP008`–`TOP009`), pin conflicts across assignments/buses/matrices/chains (`TOP010`), unwired front-panel controls (`TOP011`).
  - Behaviour & Runtime: layer integrity, MIDI range validation, duplicate MIDI mappings, empty LED palettes.

---

## 6. Future Extension Boundaries (`somatic-integrations`)

Somatic intentionally keeps its core model independent of external EDA tools and firmware SDKs:

1. **Framework-Agnostic Controller IR (`ControllerIr` & `FirmwareBackend`)**:
   - Compiles the project into a flat, self-contained `ControllerIr` containing resolved physical LED coordinates (`pixel_index -> (x_mm, y_mm)`), merged component parameters, hardware topology, MIDI behaviour, and spatial LED effects.
   - Future code generators (Embassy/Rust, Pico SDK/C++, Teensy/Arduino, QMK/ZMK, Zephyr) implement `FirmwareBackend` against `ControllerIr`.
   - `NeutralIrExportBackend` is provided out of the box to export `controller_ir.json` and `hardware_summary.txt`.
2. **KiCad Schematic/PCB Import (`CadImporter` & `KiCadImporter`)**:
   - Defines `CadImportPreview` (`ImportedFootprint` + `ImportedNet`) for extracting component positions and netlists from `.kicad_pcb`, `.kicad_sch`, and `.net` files.
3. **Live Device Configuration (`LiveDeviceProtocol`)**:
   - Trait boundary for device probing, pushing runtime configuration, streaming live LED frames, and polling scan-rate telemetry over MIDI SysEx, USB HID, or CDC Serial.
4. **Hardware Learning (`HardwareLearnSession`)**:
   - Stateful capture workflow (`Idle -> Listening -> Captured`) accepting GPIO pin, matrix cell, or live MIDI events to bind physical hardware directly to selected layout components.
