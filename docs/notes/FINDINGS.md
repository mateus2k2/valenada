# Xiaomi Robot Vacuum S20+ (B108GL) — Root

Hi everyone — I managed to disassemble my Xiaomi S20+ (B108GL) to look into rooting it / getting Valetudo running, and here's what I found. As far as I can tell nobody has documented this model's internals yet, so I'm sharing the hardware details, the debug-header pinout, and where I got stuck.

---

**Board:** `B108EU_MB`, dated 2024/2/2
**MiIO model:** `xiaomi.vacuum.b108gl`
**Goal:** shell access / firmware extraction toward (eventual) Valetudo support

---

## Main chips (identified)

| Role | Part | Notes |
|------|------|-------|
| **SoC** | **Amicro AM890** (Zhuhai AMICRO / 一微半导体) | Dedicated robot SLAM + motion-control + Linux SoC, integrated DRAM. Marking: `AM890 GCEC7AA 4ETW`, stylized "AM" logo. No public datasheet, no documented USB recovery mode, no Valetudo support. |
| **Storage** | **GigaDevice GD5F2GM7UEYIG** | 256 MB (2 Gbit) **SPI NAND**, 3.3V. Marking: `GigaDevice / AJ3402 / 5F2GM7UEYIG / UMG468`. Rootfs almost certainly **UBI/UBIFS**. |
| **Wi-Fi/BT** | Xiaomi module `MHCWBT1UP1B` | P/N TS00DYT0206G15, CMIIT 2021DP6873. |
| **Motor MCU** | small QFN (always-on) | RTOS controller: motors, BMS, gyro; talks to SoC over RPC. |

> **Reading the chip markings:** they were very hard to see — the laser etching was faded and the board has conformal coating over it. I only managed to read them by taking the PCB out into direct sunlight and shooting macro photos (the raking sunlight makes the faint engraving legible).

---

## Debug header — 8x2 (16-pin) shrouded connector

Found next to a `GND` silkscreen test point. Grid = **L/R columns, rows 1-8 top→bottom**, robot front as reference. See image for reference on the pinout.

```
L1: VBUS 4.8V           R1: untested
L2: untested            R2: silent @ boot
L3: untested            R3: 3.3V (multimeter), UART silent
L4: untested            R4: untested
L5: GND                 R5: silent @ boot
L6: MCU TX @115200  <-- R6: GND
L7: 0xFF flood (float)  R7: silent @ boot
L8: 3.3V, UART silent   R8: untested
```

### What each result means
- **L1 = VBUS (4.8-5V)** — USB power rail, do NOT feed into the serial adapter.
- **L5, R6 = GND** — confirmed by continuity to battery negative.
- **L6 = the ONLY live UART** — clean text @ **115200 8N1**, but it's the **motor-control MCU console** (`[BMS]`, `lwheel/rwheel/fan`, `rpc hb`), NOT the Linux SoC.
- **L7 = 0xFF firehose** — floating input; same ~constant byte rate at every baud = not a clean driven UART.
- **L8, R3 = steady 3.3V on the multimeter but silent on UART** — idle-high TX or (more likely) RX inputs; nothing transmitted even during a confirmed boot.
- **R2, R5, R7 = silent during a full power-on boot** — no electrical activity; not the SoC TX.

### Key conclusion
Robot **boots and speaks** (SoC runs Linux) yet **no pin emits a boot log** → the **SoC serial console is disabled in firmware** (U-Boot silenced / `console=null`). UART gives us only the motor MCU. **No shell via UART.** Note: even though I measured 3.3V on L8/R3, I get nothing on the UART there — I don't yet understand why.

---

## Next step
UART is a dead end for a shell. The path forward is **dump the GD5F2GM7 SPI NAND** (tool: **SNANDer** + CH341 @ 3.3V; likely must desolder the WSON-8), then `binwalk` + `ubireader` to analyze and check for signing/encryption. The dump is also the only brick-recovery insurance (no known recovery mode).

### About the disassembly
The 16-pin header is very easy to access — just pry the plastic cover off (there are no screws). Getting to the SoC is harder but doable. I can record a video if anyone is interested.