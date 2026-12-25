# Somatic KiCad Library & Symbol Metadata Convention

Somatic recognises standard KiCad library symbols out of the box (such as `MCU_Module:RaspberryPi_Pico`, `Switch:SW_Push`, `Device:RotaryEncoder_Switch`, `Device:R_Potentiometer`, `LED:WS2812B`, `74xx:74HC165`, `Analog_Switch:CD74HC4067`, and `Display_Graphic:SSD1306`) and defines a lightweight, opt-in symbol property convention for custom parts and a future dedicated `Somatic` KiCad symbol library.

---

## Standard Symbol Properties

Add any of the following properties directly to symbols in KiCad Schematic Editor (`Symbol Properties -> Fields`):

| Property Name | Purpose | Example Values |
| --- | --- | --- |
| `Somatic_Definition` | Exact `DefinitionId` in Somatic's `ComponentRegistry` (highest precedence). | `somatic.input.fader`, `somatic.input.fsr_pad`, `somatic.output.ws2812b` |
| `Somatic_Role` | Concise role alias mapped to a built-in Somatic definition. | `button`, `encoder`, `pot`, `fader`, `fsr_pad`, `led`, `rgb_led`, `oled`, `rp2040`, `74hc165`, `74hc595`, `cd74hc4067`, `is31fl3731`, `ignore` |
| `Somatic_Id` | Explicit stable logical `ComponentId` override (otherwise anchored to KiCad's schematic UUID). | `pad_kick`, `enc_filter` |
| `Somatic_Label` | Human-friendly control label displayed on the surface canvas & inspector (defaults to KiCad `Reference`). | `BTN_PLAY`, `POT_CUTOFF`, `PAD_KICK` |
| `Somatic_Composite` | Shared group key linking multiple existing electrical symbols into one `CompositeControl`. | `enc_filter`, `pad_kick`, `btn_play` |
| `Somatic_Composite_Kind` | Optional composite type hint paired with `Somatic_Composite`. | `illuminated_encoder`, `rgb_pad`, `illuminated_button` |
| `Somatic_Params` | Optional default parameter overrides (`key=value` or JSON). | `curve=logarithmic;deadzone_pct=2.0` |
| `Somatic_PinMap` | Optional explicit pin-role map for non-standard symbol pin numbers. | `A=1,B=2,SW=4` |

---

## Classification Precedence

When importing a KiCad schematic or netlist, `ComponentRegistry::classify_kicad_symbol` resolves each symbol in strict order:

1. `Somatic_Definition` (exact definition ID)
2. `Somatic_Role` (role alias)
3. Standard KiCad `lib_id` (plus value/footprint refinement, e.g. `Device:R_Potentiometer` + `SlidePot` -> `somatic.input.fader`)
4. Value / Footprint pattern match (`EC11`, `WS2812B`, `FSR402`, `SSD1306`, `74HC165`, `CD74HC4067`)
5. Support passive reference prefix (`R`, `C`, `D`, `J`, `H`, `#PWR`)
6. **`somatic.unclassified`** — Somatic never guesses silently on unrecognized active parts; it flags `HW001` and allows assigning a definition override in the Inspector or adding `Somatic_Role` in KiCad.

---

## Supported RP2040 Circuit Patterns (Derived Automatically)

- **Direct GPIO Switches**: One pin to MCU GPIO, other pin to `GND` (active-low) or `+3V3` (active-high); external pull-up/pull-down resistors are automatically detected.
- **Direct Analog Controls (Pots, Faders, FSR Pads)**: Wiper/sense pin to RP2040 ADC pins (`GP26/ADC0`, `GP27/ADC1`, `GP28/ADC2`). Wiring an analog control to a non-ADC GPIO pin raises error `HW061`. FSR voltage-divider pull-down resistors are detected (`HW062` warning if omitted).
- **Analog Multiplexers (`CD74HC4067`)**: `SIG` traced to an MCU ADC pin; controls on `C0..C15` inherit the mux channel & ADC channel automatically.
- **Quadrature Rotary Encoders (`EC11`)**: `A` and `B` traced to MCU GPIOs or `74HC165` shift-register inputs, plus optional `S1`/`SW` push switch. Missing `A` or `B` raises `HW050`.
- **Daisy-Chained Input Shift Registers (`74HC165`)**: `QH` -> MCU GPIO, `CLK`/`SH_LD` -> MCU GPIOs, cascading `SER` <- upstream `QH` across multiple chips in deterministic bit order (`0..8N-1`).
- **Addressable RGB LED Chains (`WS2812B` / `SK6812`)**: MCU GPIO -> (optional series protection resistor, e.g. 330Ω) -> `D1.DIN`, `D1.DOUT -> D2.DIN`, etc. Branching `DOUT` fan-out (>1 downstream LED) raises `HW020`; unreachable `DIN` raises `HW022`.
- **Direct Indicator LEDs**: Traced through optional series current-limiting resistor to MCU GPIO (`HW071` warns if no resistor is detected).
- **I2C Buses (`SSD1306`, `IS31FL3731`)**: `SDA`/`SCL` traced to MCU pins; external pull-up resistors to `+3V3` are verified (`HW032` warning if absent).
