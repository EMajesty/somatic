# Somatic KiCad Symbol Library, Metadata & Validation Reference

Somatic ships an installable KiCad symbol library in [`kicad/Somatic.kicad_sym`](../kicad/Somatic.kicad_sym) (with [`kicad/sym-lib-table`](../kicad/sym-lib-table) and setup instructions in [`kicad/README.md`](../kicad/README.md)) and also recognises standard KiCad library symbols out of the box.

---

## 1. Installable Somatic KiCad Library (`kicad/Somatic.kicad_sym`)

Every symbol in `Somatic.kicad_sym` embeds `Somatic_Definition` and `Somatic_Role` metadata and references standard KiCad footprints:

| Symbol (`Somatic:...`) | Definition ID | Default Standard KiCad Footprint |
| --- | --- | --- |
| `RaspberryPi_Pico` | `somatic.mcu.rp2040_pico` | `Module:RPi_Pico_SMD_TH` |
| `Button_Tactile` | `somatic.input.button` | `Button_Switch_THT:SW_PUSH_12mm` |
| `Encoder_EC11_Switch` | `somatic.input.encoder` | `Rotary_Encoder:RotaryEncoder_Alps_EC11E-Switch_Vertical_H20mm` |
| `Potentiometer_Rotary` | `somatic.input.potentiometer` | `Potentiometer_THT:Potentiometer_Alps_RK09K_Single_Vertical` |
| `Fader_Linear_60mm` | `somatic.input.fader` | `Potentiometer_THT:Potentiometer_Bourns_PTA4543_Single_Slide` |
| `FSR_Pad` | `somatic.input.fsr_pad` | `Connector_PinHeader_2.54mm:PinHeader_1x02_P2.54mm_Vertical` |
| `LED_SK6812_MINI` | `somatic.output.sk6812` | `LED_SMD:LED_SK6812MINI_PLCC4_3.5x3.5mm_P1.75mm` |
| `OLED_SSD1306_I2C` | `somatic.output.oled_ssd1306` | `Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical` |
| `ShiftReg_74HC165` | `somatic.expander.74hc165` | `Package_SO:SOIC-16_3.9x9.9mm_P1.27mm` |
| `ShiftReg_74HC595` | `somatic.expander.74hc595` | `Package_SO:SOIC-16_3.9x9.9mm_P1.27mm` |
| `Mux_CD74HC4067` | `somatic.expander.cd74hc4067` | `Package_SO:SSOP-24_5.3x8.2mm_P0.65mm` |
| `Driver_TLC5947` | `somatic.driver.tlc5947` | `Package_SO:HTSSOP-32-1EP_6.1x11mm_P0.65mm_EP4.1x6.5mm` |

---

## 2. Standard Symbol Properties

Add any of the following properties to symbols in KiCad (`Symbol Properties -> Fields`):

| Property Name | Purpose | Example Values |
| --- | --- | --- |
| `Somatic_Definition` | Exact `DefinitionId` in `ComponentRegistry` (highest precedence). | `somatic.input.fader`, `somatic.output.sk6812` |
| `Somatic_Role` | Concise role alias mapped to a built-in Somatic definition. | `button`, `encoder`, `pot`, `fader`, `fsr_pad`, `led`, `sk6812`, `ws2812b`, `oled`, `rp2040`, `74hc165`, `74hc595`, `cd74hc4067`, `tlc5947`, `is31fl3731`, `ignore` |
| `Somatic_Id` | Explicit stable logical `ComponentId` override (root sheet; avoid duplicating across repeated sheets). | `pad_kick`, `enc_filter` |
| `Somatic_Label` | Display label on canvas & inspector (automatically prefixed with sheet name inside repeated hierarchical sub-sheets). | `Macro Enc`, `Kick Pad` |
| `Somatic_Composite` | Shared group key linking multiple existing electrical symbols into one `CompositeControl` (automatically scoped per hierarchical sheet path). | `strip_enc`, `pad_kick` |
| `Somatic_Composite_Kind` | Optional composite type hint paired with `Somatic_Composite`. | `illuminated_encoder`, `rgb_velocity_pad`, `illuminated_button` |
| `Somatic_Params` | Optional default parameter overrides (`key=value` or JSON). | `curve=logarithmic;deadzone_pct=2.0` |
| `Somatic_PinMap` | Optional explicit pin-role map for non-standard symbol pin numbers. | `A=1,B=2,SW=4` |

### Hierarchical Sheets & Multi-Unit Symbols

- Repeated hierarchical sheets (e.g. `/Channel_1/` and `/Channel_2/` referencing `channel_strip.kicad_sch`) automatically receive unique stable IDs anchored to KiCad's full hierarchical `(sheetpath (tstamps ...))` + symbol UUID path (`kicad:<sheet_uuid>/<sym_uuid>`).
- `Somatic_Composite` keys inside sub-sheets are automatically scoped to their sheet path (e.g. `Channel_1/strip_enc` and `Channel_2/strip_enc`).
- Multi-unit symbols preserve all unit UUIDs (`unit_uuids`) from KiCad's netlist export.

---

## 3. Classification Precedence

`ComponentRegistry::classify_kicad_symbol` resolves each symbol in strict order:

1. `Somatic_Definition` (exact definition ID, inherited from `libpart` defaults or overridden on instance)
2. `Somatic_Role` (role alias)
3. Standard KiCad `lib_id` (plus value/footprint refinement, e.g. `Device:R_Potentiometer` + slide footprint -> `somatic.input.fader`)
4. Value / Footprint pattern match (`EC11`, `SK6812`, `WS2812B`, `FSR402`, `SSD1306`, `74HC165`, `74HC595`, `CD74HC4067`, `TLC5947`)
5. Support passive reference prefix (`R`, `C`, `D`, `J`, `H`, `#PWR`)
6. **`somatic.unclassified`** — Somatic never guesses silently on unrecognized active parts; it flags `HW001`.

---

## 4. Supported Circuit Patterns & Electrical Validation Codes

| Code | Severity | Condition Checked |
| --- | --- | --- |
| `HW001` | Unsupported | Unclassified active KiCad component |
| `HW012` / `HW013` / `HW014` | Error / Warning | `CD74HC4067` missing `SIG`, missing `S0..S3` select lines, or floating `EN` pin |
| `HW020` / `HW022` | Ambiguous / Error | `SK6812`/`WS2812B` branching `DOUT` fan-out (>1 downstream LED) or unreachable `DIN` |
| `HW032` | Warning | I2C bus (`SSD1306`, `IS31FL3731`) missing external pull-up resistors to `+3V3` |
| `HW043` | Warning | `74HC165` switch input missing external pull-up resistor (74HC165 lacks internal pull-ups) |
| `HW045` / `HW046` | Warning / Ambiguous | Switch matrix cells missing anti-ghosting diodes or non-bipartite matrix wiring |
| `HW050` | Error | Quadrature encoder missing channel `A` or `B` connection |
| `HW061` | Error | Analog control (pot, fader, FSR) wired to non-ADC MCU GPIO |
| `HW062` | Warning | FSR pad missing voltage-divider pull-down resistor |
| `HW071` / `HW072` | Warning / Unsupported | Discrete indicator LED missing series current-limiting resistor or untraceable drive net |
| `HW080` | Error | Voltage-domain violation (e.g. 5V pot/FSR feeding 3.3V-max RP2040 ADC input) |
| `HW081` | Warning | 5V addressable LED chain (`SK6812`/`WS2812B`) driven directly by 3.3V MCU GPIO without level shifter |
| `HW082` / `HW083` | Error / Warning | Active IC/device missing `VDD`/`GND` power rail or powered outside its rated voltage range |
| `HW090` | Error | Required pin left floating/unconnected |
