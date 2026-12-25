# Somatic KiCad Symbol Library

This directory provides the installable **Somatic (`Somatic.kicad_sym`)** KiCad symbol library pre-configured with audited official KiCad footprints, verified datasheet pinouts, and the Somatic metadata convention (`Somatic_Definition`, `Somatic_Role`, `Somatic_Label`, `Somatic_Composite`).

## Included Symbols (13 Audited Symbols)

| Symbol (`Somatic:*`) | Default Official KiCad Footprint | Somatic Definition |
| --- | --- | --- |
| `Somatic:RaspberryPi_Pico` | `Module:RaspberryPi_Pico_Common_THT` | `somatic.mcu.rp2040_pico` |
| `Somatic:Button_Tactile` | `Button_Switch_THT:SW_PUSH-12mm` | `somatic.input.button` |
| `Somatic:Encoder_EC11_Switch` | `Rotary_Encoder:RotaryEncoder_Alps_EC11E-Switch_Vertical_H20mm` | `somatic.input.encoder` |
| `Somatic:Potentiometer_Rotary` | `Potentiometer_THT:Potentiometer_Alps_RK09K_Single_Vertical` | `somatic.input.potentiometer` |
| `Somatic:Fader_Linear_60mm` | `Potentiometer_THT:Potentiometer_Bourns_PTA4543_Single_Slide` | `somatic.input.fader` |
| `Somatic:FSR_Pad` | `Connector_PinHeader_2.54mm:PinHeader_1x02_P2.54mm_Vertical` | `somatic.input.fsr_pad` |
| `Somatic:LED_SK6812_MINI` | `LED_SMD:LED_SK6812MINI_PLCC4_3.5x3.5mm_P1.75mm` | `somatic.output.sk6812` |
| `Somatic:OLED_SSD1306_I2C` | `Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical` | `somatic.output.oled_ssd1306` |
| `Somatic:ShiftReg_74HC165` | `Package_SO:SOIC-16_3.9x9.9mm_P1.27mm` | `somatic.expander.74hc165` |
| `Somatic:ShiftReg_74HC595` | `Package_SO:SOIC-16_3.9x9.9mm_P1.27mm` | `somatic.expander.74hc595` |
| `Somatic:Mux_CD74HC4067` | `Package_SO:SSOP-24_5.3x8.2mm_P0.65mm` | `somatic.expander.cd74hc4067` |
| `Somatic:Driver_TLC5947` | `Package_SO:HTSSOP-32-1EP_6.1x11mm_P0.65mm_EP5.2x11mm_Mask4.11x4.36mm_ThermalVias` | `somatic.driver.tlc5947` |
| `Somatic:Buffer_74AHCT125` | `Package_SO:SOIC-14_3.9x8.7mm_P1.27mm` | `somatic.buffer.74ahct125` |

## Installation in KiCad (8 / 9 / 10)

### Option A: Global Library (recommended)
1. Open KiCad -> **Preferences -> Manage Symbol Libraries...**
2. Select the **Global Libraries** tab and click **Add Existing Library**.
3. Browse to `kicad/Somatic.kicad_sym` and set Nickname to `Somatic`.

### Option B: Per-Project Library
Copy `kicad/sym-lib-table` into your KiCad project folder and adjust the `uri` path to point to `Somatic.kicad_sym` (see `examples/kicad/somatic-m1/sym-lib-table` or `examples/kicad/somatic-modular/brain/sym-lib-table` for working relative-path examples).
