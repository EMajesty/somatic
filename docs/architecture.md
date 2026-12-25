# Somatic Architecture (`somati.cc`)

> **Core Principle: KiCad defines the hardware; Somatic defines its behaviour.**

Somatic is not an electronics design tool. Independent KiCad schematics—processed through `kicad-cli` as the single authoritative electrical connectivity and ERC backend—define each board's hardware. Optional KiCad PCB files provide physical footprint placement and board outlines. For modular physical controllers built from multiple boards, Somatic instantiates board designs into physical placements and connects their board-to-board headers through explicit connector-to-connector harness assignments—resolving complete cross-board topology without introducing a manual pin-by-pin wiring editor.

---

## 1. Workspace Structure

```text
somatic/
├── Cargo.toml                         # 5-crate Rust workspace
├── flake.nix                          # Reproducible Nix devShell (Rust + kicad-small) & package
├── .github/workflows/ci.yml           # Reproducible Nix CI: fmt, clippy -D warnings, tests + kicad-cli, release build
├── kicad/                             # Installable Somatic KiCad symbol library
│   ├── Somatic.kicad_sym              # 13 audited controller symbols with Somatic_* metadata & official KiCad footprints
│   ├── sym-lib-table
│   └── README.md
├── examples/
│   ├── somatic-modular.somatic.json   # Reference v3.0.0 modular multi-board project (3 designs, 4 instances, 3 harnesses)
│   ├── somatic-m1.somatic.json        # Reference v3.0.0 hierarchical single-board project
│   └── kicad/
│       ├── somatic-modular/           # 3 independent KiCad boards: brain, button-strip (x2), encoder-wing
│       ├── somatic-m1/                # Hierarchical RP2040 controller (repeated channel_strip)
│       └── somatic-mini-pad/          # Compact single-PCB RP2040 pad + encoder controller
├── docs/
│   ├── architecture.md                # Architecture & domain boundaries
│   └── kicad-convention.md            # Somatic KiCad library, metadata & validation reference
└── crates/
    ├── somatic-core/                  # Multi-board domain model, registry, derivation, reimport, engine, LEDs, validation
    ├── somatic-kicad/                 # Authoritative kicad-cli runner, .net/.erc.json & native .kicad_pcb parsers
    ├── somatic-integrations/          # Neutral Controller IR (v0.3.0) & future firmware/live-device traits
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

## 2. Multi-Board Hardware System & Board-Qualified Identities (v3.0.0)

Somatic v3 (`format_version: "3.0.0"`) separates every project into four clean sections linked strictly by stable **board-qualified `ComponentId`s**:

1. **`ComponentRegistry` (`somatic_core::library`)** *(Single source of truth)*:
   - Declaratively defines every recognised hardware part via `ComponentDefinition`: KiCad symbol/footprint/value matchers, `PinRoleSpec` pin tables (prioritising explicit KiCad pin names over raw pin numbers when names carry meaning), `CapabilitySpec` slots, `DriverPattern` (including `LevelShifterBuffer` for `74AHCT125`), and `CircuitRequirements`.
2. **`system: HardwareSystem` (`somatic_core::multiboard`)** *(Authoritative board schematics + explicit physical harnesses)*:
   - **`designs: Vec<BoardDesign>`**: Each `BoardDesign` holds an independent KiCad schematic (`ImportedHardware`: components, nets, ERC report) plus an optional `PcbBoardTemplate` (board outline with `gr_arc` tessellation, mounting holes, and per-footprint local coordinates/rotations/layers).
   - **`instances: Vec<BoardInstance>`**: Zero, one, or multiple physical instances of any `BoardDesign`. Each instance carries its own stable `BoardInstanceId`, `origin_mm`, `rotation_deg`, `orientation` (`TopUp`, `BottomUpFlipX`, `BottomUpFlipY`), and `enabled` flag.
   - **Board-Qualified Identities**: When instantiated into the system electrical model, every component receives a deterministic identity:
     - Single-instance projects with the default `"main"` instance preserve plain `<local_id>` (e.g. `kicad:10000001`) for ergonomic single-board workflows.
     - Multi-board or named instances use `<instance_id>::<local_id>` (e.g. `strip_left::kicad:...` vs `strip_right::kicad:...`), guaranteeing collision-free layout, composite, and MIDI bindings across repeated copies of the same board design.
   - **`harness_links: Vec<HarnessLink>`**: Explicit connector-to-connector cable assignments pairing connector `ref` on instance `A` with connector `ref` on instance `B` via `HarnessPinMapping` (`Direct1To1`, `Reversed`, or `Custom`), tagged with `HarnessVerificationStatus` (`Provisional` vs `Verified`).
3. **`ResolvedSystemHardware` & `DerivedTopology`** *(Computed on demand, never manually edited)*:
   - `project.resolve_hardware()` instantiates all enabled `BoardInstance`s and runs a Union-Find net merger across enabled `HarnessLink` endpoints.
   - Power/ground rails on different boards **never merge implicitly by net name** — they merge only through explicit harness connector pins so reversed ribbon cables are caught deterministically as `HRN005` power-to-ground shorts!
   - Every merged net records its `NetProvenance` (`SchematicAuthoritative`, `VerifiedHarness`, or `UnverifiedHarness`), and `DerivedTopology` propagates `via_unverified_harness` to affected chains, drivers, encoders, buses, and inputs while surfacing `HRN001` diagnostics for any provisional harness.
   - `derive_topology` traces MCU GPIOs across **series damping/protection resistors** (e.g. 33Ω shared clock/load lines, 220Ω LED data lines) and **enabled level-shifter channels** (`74AHCT125`, checking `/OE` -> `HW084` and suppressing false `HW081` 3.3V→5V warnings), traces shift-register switch inputs across **resistive voltage dividers** (e.g. 5V→3.3V encoder push switches), orders `74HC165` chains in true serial transfer order (`D7..D0`) with `~CE` checking (`HW044`) and external header bit reporting, validates `TLC5947` `BLANK` & `IREF` (`HW073`), and preserves external tail connectors on cascaded addressable LED chains.
4. **`layout: PhysicalLayout`**, **`behaviour: BehaviourConfig`**, **`runtime: RuntimeConfig`**:
   - Enclosure geometry, `SurfacePlacement`s (`PcbImported { instance_id, .. }` transformed through each instance's position/rotation/flip or `Manual` overrides), software-only `VirtualControl`s, `CompositeControl`s strictly linking existing electrical components, visual groups, MIDI layers/modifiers/bindings, bidirectional feedback, and spatial LED effects.

---

## 3. Authoritative `kicad-cli` Pipeline & Hardened Reimports

- **Schematic Import (`.kicad_sch`)**:
  - Invokes `kicad-cli sch export netlist --format kicadsexpr` and `kicad-cli sch erc --format json --severity-all` directly with isolated temporary XDG directories so it runs reproducibly in headless CI and sandboxes.
  - Pre-exported KiCad S-expression `.net` files (and sidecar `.erc.json` reports) remain directly importable without `kicad-cli`.
- **Optional PCB Import (`.kicad_pcb`)**:
  - Natively parses `.kicad_pcb` S-expressions into a `PcbBoardTemplate` (`Edge.Cuts` including `gr_rect`, `gr_line`, `gr_poly`, and 3-point `gr_arc` rounded corners; mounting holes; `F.Cu`/`B.Cu` footprint coordinates, rotations, and hierarchical `(path ...)` UUIDs).
  - Applies cleanly across all physical `BoardInstance`s of the target `BoardDesign`, rejecting ambiguous leaf UUIDs and duplicate footprint matches explicitly.
- **Hardened Reviewable Reimports (`somatic_core::reimport`)**:
  - `plan_schematic_reimport` and `apply_schematic_reimport` operate per `BoardDesignId`, previewing Added, Updated, **Replaced**, Removed, and blocking **Conflicts**, then updating every physical `BoardInstance` of that design while preserving manual surface overrides, composites, groups, and MIDI bindings across reference renames.

---

## 4. Headless Event-Processing Engine, Spatial LEDs & Live Virtual MIDI

All controller runtime simulation lives in `somatic_core::engine::ControllerEngine` and `somatic_core::spatial_led::SpatialLedEngine` with zero GUI dependencies:

- **Inputs (`HardwareEvent`)**: `DigitalChange`, `AnalogChange`, `EncoderDelta`, `PressureChange`, `IncomingMidi`, and `Tick`.
- **Outputs (`ControllerOutput`)**: `Midi(EngineMidiEvent)`, `LayerChanged`, `ModifierChanged`, and `SpatialTrigger`.
- Handles press/release with active-note tracking (`release_all_inputs()` guarantees zero stuck notes on layer switches, mode changes, focus loss, or MIDI Panic), momentary/toggle switches, momentary/toggle/set layers, modifiers, analog curves/deadzones/deduplication, encoder relative/absolute modes, and FSR strike/aftertouch/release hysteresis.
- **`SpatialLedEngine::evaluate_with_topology`**: Evaluates physical-coordinate spatial effects and incoming MIDI feedback across `SK6812`/`WS2812B` chains, `TLC5947` 12-bit PWM RGB & monochrome channels (with arbitrary channel orderings), `74HC595` outputs, and direct GPIO LEDs while respecting `BottomUpFlipX`/`BottomUpFlipY` mounting flips and `CompositeControl` group inheritance.
- **OS Virtual MIDI (`somatic-midi`)**: Exposes real Unix ALSA/CoreMIDI virtual ports (`Somatic Virtual MIDI Out` / `Somatic Virtual MIDI In`) for live external DAW/synth playback and feedback, plus built-in `Somatic Virtual Loopback`.
- **Desktop Studio (`somatic-app`)**: Consolidated 7-tab `egui_dock` workspace (`Boards & Parts`, `Surface Layout`, `Derived Hardware`, `Inspector`, `Spatial LED FX`, `Diagnostics & ERC`, `MIDI Monitor`) testable headlessly via `SomaticApp::render_frame`.

---

## 5. Future Firmware & Live Device Boundaries (`somatic-integrations`)

Somatic does not commit to a single firmware framework yet:

- **`ControllerIr` (v0.3.0) & `FirmwareBackend`**: Compiles `DerivedTopology`, board/instance/harness provenance counts, physical LED `(x_mm, y_mm)` maps, `BehaviourConfig`, and `RuntimeConfig` into neutral JSON IR (`NeutralIrExportBackend`).
- **`LiveDeviceProtocol` & `HardwareLearnSession`**: Trait boundaries for future live device sync, LED frame streaming, telemetry, and hardware-assisted learning.
