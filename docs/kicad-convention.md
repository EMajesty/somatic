# Somatic KiCad Symbol Library, Metadata & Validation Reference

Somatic ships an audited, installable KiCad symbol library in [`kicad/Somatic.kicad_sym`](../kicad/Somatic.kicad_sym) (with [`kicad/sym-lib-table`](../kicad/sym-lib-table) and setup instructions in [`kicad/README.md`](../kicad/README.md)) and also recognises standard KiCad library symbols out of the box.

---

## 1. Installable Somatic KiCad Library (`kicad/Somatic.kicad_sym`)

Every symbol in `Somatic.kicad_sym` embeds `Somatic_Definition` and `Somatic_Role` metadata, has been audited for exact pin-number parity against its assigned official KiCad footprint and manufacturer datasheet, and passes `kicad-cli` SVG export and ERC cleanly:

| Symbol (`Somatic:...`) | Definition ID | Default Official KiCad Footprint | Key Pinout Notes |
| --- | --- | --- | --- |
| `RaspberryPi_Pico` | `somatic.mcu.rp2040_pico` | `Module:RaspberryPi_Pico_Common_THT` | Full 40-pin Pico pinout (`1..40`) |
| `Button_Tactile` | `somatic.input.button` | `Button_Switch_THT:SW_PUSH-12mm` | 2-pin momentary tactile switch (`1, 2`) |
| `Encoder_EC11_Switch` | `somatic.input.encoder` | `Rotary_Encoder:RotaryEncoder_Alps_EC11E-Switch_Vertical_H20mm` | Quadrature `A/B/C` + push switch `S1/S2` |
| `Potentiometer_Rotary` | `somatic.input.potentiometer` | `Potentiometer_THT:Potentiometer_Alps_RK09K_Single_Vertical` | 3-pin pot (`1=CCW, 2=Wiper, 3=CW`) |
| `Fader_Linear_60mm` | `somatic.input.fader` | `Potentiometer_THT:Potentiometer_Bourns_PTA4543_Single_Slide` | 3-pin slide pot (`1, 2=Wiper, 3`) |
| `FSR_Pad` | `somatic.input.fsr_pad` | `Connector_PinHeader_2.54mm:PinHeader_1x02_P2.54mm_Vertical` | 2-pin FSR (`1, 2`) |
| `LED_SK6812_MINI` | `somatic.output.sk6812` | `LED_SMD:LED_SK6812MINI_PLCC4_3.5x3.5mm_P1.75mm` | Physical PLCC-4 3535: `1=DOUT, 2=VSS, 3=DIN, 4=VDD` |
| `OLED_SSD1306_I2C` | `somatic.output.oled_ssd1306` | `Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical` | 4-pin I2C header (`1=GND, 2=VCC, 3=SCL, 4=SDA`) |
| `ShiftReg_74HC165` | `somatic.expander.74hc165` | `Package_SO:SOIC-16_3.9x9.9mm_P1.27mm` | Full 16-pin SOIC-16 incl. `~{CE}` (15), `~{Q7}` (7) |
| `ShiftReg_74HC595` | `somatic.expander.74hc595` | `Package_SO:SOIC-16_3.9x9.9mm_P1.27mm` | Full 16-pin SOIC-16 incl. `~{SRCLR}` (10), `~{OE}` (13) |
| `Mux_CD74HC4067` | `somatic.expander.cd74hc4067` | `Package_SO:SSOP-24_5.3x8.2mm_P0.65mm` | Full 24-pin SSOP-24 (`C0..C15`, `S0..S3`, `~{EN}`, `SIG`) |
| `Driver_TLC5947` | `somatic.driver.tlc5947` | `Package_SO:HTSSOP-32-1EP_6.1x11mm_P0.65mm_EP5.2x11mm_Mask4.11x4.36mm_ThermalVias` | Full 33-pin HTSSOP-32-1EP (`OUT0..23`, `BLANK`, `IREF`, `EP`) |
| `Buffer_74AHCT125` | `somatic.buffer.74ahct125` | `Package_SO:SOIC-14_3.9x8.7mm_P1.27mm` | 14-pin SOIC-14 quad 3.3V→5V level translator (`1~{OE}/1A/1Y`..`4~{OE}/4A/4Y`) |

---

## 2. Standard Symbol Properties

Add any of the following properties to symbols in KiCad (`Symbol Properties -> Fields`):

| Property Name | Purpose | Example Values |
| --- | --- | --- |
| `Somatic_Definition` | Exact `DefinitionId` in `ComponentRegistry` (highest precedence). | `somatic.input.fader`, `somatic.output.sk6812`, `somatic.buffer.74ahct125` |
| `Somatic_Role` | Concise role alias mapped to a built-in Somatic definition. | `button`, `encoder`, `rgb_encoder`, `pot`, `fader`, `fsr_pad`, `led`, `sk6812`, `ws2812b`, `oled`, `rp2040`, `74hc165`, `74hc595`, `cd74hc4067`, `tlc5947`, `is31fl3731`, `74ahct125`, `regulator`, `ignore` |
| `Somatic_Id` | Explicit stable logical `ComponentId` override (root sheet; avoid duplicating across repeated sheets). | `pad_kick`, `enc_filter` |
| `Somatic_Label` | Display label on canvas & inspector (automatically prefixed with sheet name inside repeated hierarchical sub-sheets). | `Macro Enc`, `Kick Pad` |
| `Somatic_Composite` | Shared group key linking multiple existing electrical symbols into one `CompositeControl` (automatically scoped per hierarchical sheet path and board instance). | `strip_enc`, `pad_kick` |
| `Somatic_Composite_Kind` | Optional composite type hint paired with `Somatic_Composite`. | `illuminated_encoder`, `rgb_velocity_pad`, `illuminated_button` |
| `Somatic_Params` | Optional default parameter overrides (`key=value` or JSON). | `curve=logarithmic;deadzone_pct=2.0` |
| `Somatic_PinMap` | Optional explicit pin-role map for non-standard symbol pin numbers. | `A=1,B=2,SW=4` |

### Hierarchical Sheets, Multi-Unit Symbols & Multi-Board Instances

- Repeated hierarchical sheets (e.g. `/Channel_1/` and `/Channel_2/`) receive unique local IDs anchored to KiCad's full hierarchical `(sheetpath (tstamps ...))` + symbol UUID path (`kicad:<sheet_uuid>/<sym_uuid>`).
- In modular multi-board projects, every physical `BoardInstance` qualifies its local IDs as `<instance_id>::<local_id>` (for example, `strip_left::kicad:...` and `strip_right::kicad:...`), keeping placements, composites, and MIDI mappings cleanly separated across repeated instances of the same KiCad board.
- Multi-unit symbols (including quad gates like `74xx:74AHCT125` with separate power unit 5) preserve all unit UUIDs (`unit_uuids`) from KiCad's netlist export.

---

## 3. Classification Precedence & Pin Matching

`ComponentRegistry::classify_kicad_symbol` resolves each symbol in strict order:

1. `Somatic_Definition` (exact definition ID, inherited from `libpart` defaults or overridden on instance)
2. `Somatic_Role` (role alias)
3. Standard KiCad `lib_id` (plus value/footprint refinement, e.g. `Device:R_Potentiometer` + slide footprint -> `somatic.input.fader`, Bourns `PEL12T` -> `somatic.input.rgb_encoder`, `74xx:74AHCT125` -> `somatic.buffer.74ahct125`, `Regulator_*` -> `somatic.power.regulator`)
4. Value / Footprint pattern match (`EC11`, `PEL12T`, `SK6812`, `WS2812B`, `FSR402`, `SSD1306`, `74HC165`, `74HC595`, `74AHCT125`, `CD74HC4067`, `TLC5947`)
5. Support passive reference prefix (`R`, `C`, `D`, `J`, `H`, `#PWR`)
6. **`somatic.unclassified`** — Somatic never guesses silently on unrecognized active parts; it flags `HW001`.

**Name-first pin matching**: When a KiCad symbol carries meaningful pin names (such as `SK6812MINI` vs `SK6812MINI-E` vs `WS2812B`, which have different pin numbering for `DIN`/`DOUT`/`VDD`/`VSS`), `PinRoleSpec` prioritises explicit pin names over raw pin numbers, falling back to pin numbers only when pin names are empty or generic (such as unnamed `74xx:74AHCT125` gate pins `1..3`).

---

## 4. Supported Circuit Patterns & Validation Codes

### Hardware Circuit Validation (`HW*`)

| Code | Severity | Condition Checked |
| --- | --- | --- |
| `HW001` | Unsupported | Unclassified active KiCad component |
| `HW012` / `HW013` / `HW014` | Error / Warning | `CD74HC4067` missing `SIG`, missing `S0..S3` select lines, or floating `EN` pin |
| `HW020` / `HW022` | Ambiguous / Error | `SK6812`/`WS2812B` branching `DOUT` fan-out (>1 downstream LED) or unreachable `DIN` |
| `HW032` | Warning | I2C bus (`SSD1306`, `IS31FL3731`) missing external pull-up resistors to `+3V3` |
| `HW043` / `HW044` | Warning / Error | `74HC165` switch input missing external pull-up resistor (`HW043`) or `~{CE}` pin tied high/floating instead of GND/MCU (`HW044`) |
| `HW045` / `HW046` | Warning / Ambiguous | Switch matrix cells missing anti-ghosting diodes or non-bipartite matrix wiring |
| `HW050` | Error | Quadrature encoder missing channel `A` or `B` connection |
| `HW061` | Error | Analog control (pot, fader, FSR) wired to non-ADC MCU GPIO |
| `HW062` | Warning | FSR pad missing voltage-divider pull-down resistor |
| `HW071` / `HW072` | Warning / Unsupported | Discrete indicator LED missing series current-limiting resistor or untraceable drive net |
| `HW073` | Warning | `TLC5947` `IREF` pin missing constant-current reference resistor to `GND` |
| `HW080` | Error | Voltage-domain violation (e.g. 5V pot/FSR feeding 3.3V-max RP2040 ADC input) |
| `HW081` | Warning | 5V addressable LED chain (`SK6812`/`WS2812B`) driven directly by 3.3V MCU GPIO without a 5V level translator (suppressed automatically when driven via an enabled `74AHCT125` channel) |
| `HW082` / `HW083` | Error / Warning | Active IC/device missing `VDD`/`GND` power rail or powered outside its rated voltage range |
| `HW084` | Error | Level-shifter / buffer (`74AHCT125`) channel `/OE` pin disabled (tied high) or floating |
| `HW090` | Error | Required pin left floating/unconnected |

### Inter-Board Harness Validation (`HRN*`)

| Code | Severity | Condition Checked |
| --- | --- | --- |
| `HRN001` | Warning | Provisional (unverified) physical harness assignment — cross-board connectivity is not yet confirmed against physical cabling |
| `HRN002` | Error | Harness references a missing or disabled `BoardInstance` |
| `HRN003` | Error | Harness references a missing connector designator on a board instance |
| `HRN004` | Error | Connected headers have mismatched pin counts under 1:1 or Reversed mapping |
| `HRN005` | Error | Harness connects a positive power rail directly to `GND` (e.g. reversed ribbon cable) |
| `HRN006` | Error | Harness shorts two incompatible positive supply voltages together (e.g. `+3V3` to `+5V`) |
| `HRN007` | Error | The same board connector is plugged into multiple active harness links simultaneously |
