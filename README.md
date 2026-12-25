# Somatic (`somati.cc`)

**Open-source visual development environment for DIY MIDI controllers**, built in Rust and `egui`.

Somatic unifies physical millimetre-scale panel layout, hardware wiring topology, layered MIDI behaviour, real-time spatial LED animation, and MIDI monitoring into a compact, CAD-inspired desktop studio.

---

## Key Features

- **Millimetre-Based Physical Layout Canvas**
  - Zoomable, pannable CAD canvas with dynamic mm rulers, configurable grid (`1`, `2.54`, `5`, `10` mm), enclosure dimensions, and M3 mounting holes.
  - Drag-and-drop placement from the component library, marquee selection, smart alignment guides, snap-to-grid, rotation, duplication, copy/paste, grouping/ungrouping, align (L/CX/R/T/CY/B), and horizontal/vertical distribution.
  - Interactive **Simulate** mode: press pads/buttons and drag faders/pots/encoders directly on the canvas to emit live MIDI and trigger reactive LED animations.
- **Data-Driven Extensible Component Library & Composites**
  - Built-in library covering buttons, arcade switches, EC11 encoders, potentiometers, 60mm linear faders, FSR pressure pads, single/WS2812B LEDs, SSD1306 OLED displays, RP2040/Teensy 4.1 MCUs, CD74HC4067 multiplexers, 74HC165/74HC595 shift registers, and IS31FL3731/TLC5947 LED drivers.
  - Built-in reusable composites (**Illuminated Rotary Encoder**, **RGB Velocity FSR Pad**, **Illuminated Tactile Button**) plus **Save Selection as Composite** to create custom composites from any canvas selection.
- **Hardware Topology Editor**
  - Interactive block-schematic graph plus structured editors for IC pin banks (with ADC indicators & conflict highlighting), direct pin assignments, I2C/SPI/UART buses, switch/LED scan matrices, and 74HC165/WS2812B daisy chains.
- **Capability-Driven Contextual Inspector**
  - Dynamically renders component parameter editors from each definition's `ParamSchema`, hardware wiring summaries, and per-Layer / per-Modifier MIDI action & bidirectional feedback bindings.
- **Spatial LED Effects Editor with Real-Time Preview**
  - Layered physical-coordinate LED effects (**Directional Waves**, **Radial Ripples**, **Spatial Gradients**, **Reactive Pulses**, **Solid Color**) with blend modes, multi-stop color palettes, group masks, BPM sync, and live glow preview directly on the layout canvas.
- **Versioned Project Format, Undo/Redo & Validation**
  - Human-readable `.somatic.json` format (`format_version: "1.0.0"`) with save/load, transaction-coalesced undo/redo, and cross-domain validation diagnostics with click-to-locate navigation.
- **MIDI Monitor & Device Management**
  - Live OS MIDI port discovery & I/O via `midir` alongside a built-in **Somatic Virtual Loopback** port, raw hex + decoded message log, filtering, and quick test Note/CC sender.
- **Clean Integration Boundaries (`somatic-integrations`)**
  - Framework-agnostic `ControllerIr` compilation & JSON export, plus documented traits for future KiCad schematic/PCB import, firmware generators, live device configuration, and hardware learning.

---

## Reference Example Project

Somatic ships with **Somatic M1 — Hybrid Performance Controller** (`examples/somatic-m1-controller.somatic.json`), loaded automatically on launch:

- 250 × 165 mm anodized aluminum enclosure with 4× M3 mounting holes
- 8× composite RGB velocity-sensitive FSR pads (CD74HC4067 analog mux + WS2812B chain)
- 4× composite Illuminated Rotary Encoders (74HC165 shift-register chain + 16 halo RGB LEDs)
- 4× channel strips (rotary pots + 60mm linear faders)
- 1× SSD1306 128×64 OLED display (I2C0 `0x3C`) + 4× illuminated transport/layer buttons (2×2 matrix)
- 3 MIDI layers (`Main Mix`, `Perform / Clips`, `FX Send`), `Shift` modifier, bidirectional feedback, and 3 layered spatial LED effects

---

## Getting Started

### Using Nix (Recommended)

```bash
nix develop
cargo run --bin somatic
```

To build the release package directly with Nix:

```bash
nix build
./result/bin/somatic
```

### Using Cargo Directly

On Linux, ensure ALSA, Wayland/X11, OpenGL, and `pkg-config` development headers are installed (see `.github/workflows/ci.yml` for the Ubuntu package list):

```bash
cargo run --bin somatic
```

### Running Checks & Tests

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Scroll` | Zoom canvas around cursor |
| `Middle / Right Drag` or `Space + Drag` | Pan canvas |
| `F` | Zoom to fit enclosure |
| `1` / `2` / `3` | Switch to Design / Simulate / Hardware Topology |
| `G` | Toggle grid snapping |
| `R` | Rotate selection 90° |
| `Arrow Keys` (`Shift + Arrow`) | Nudge selection by grid pitch (`0.5 mm` fine) |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+D` | Duplicate selection |
| `Ctrl+C` / `Ctrl+V` | Copy / Paste |
| `Ctrl+G` / `Ctrl+Shift+G` | Group / Ungroup |
| `Ctrl+A` | Select all components |
| `Delete` / `Backspace` | Delete selected components |
| `Ctrl+N` / `Ctrl+O` / `Ctrl+S` | New / Open / Save project |

---

## Documentation

See [docs/architecture.md](docs/architecture.md) for the workspace architecture, domain separation model, and integration contracts.

## License

Dual-licensed under MIT or Apache-2.0.
