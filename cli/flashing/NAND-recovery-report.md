# SPI NAND recovery — findings and restore tool

**Date:** 2026-12-02
**Target:** GigaDevice GD5F2GM7UE SPI NAND (256 MB) on a CH341A programmer
**Goal:** recover a device after a failed firmware write — get a known-good image back onto the chip, then (optionally) the modified image.

---

## TL;DR

- **The flash chip is healthy and not worn out.** During the session it was successfully erased, written and read back **verified OK** on real hardware. A dead chip cannot do that.
- **The original write failed because `SNANDer -w` does not erase first.** Writing a new image on top of old data mixes the two and the chip reports uncorrectable ECC. This is a procedure problem, not damage.
- **The practical blocker is an unstable USB/SPI link.** Reads run slowly (~11 s/MiB) and one large read near the 9 MiB mark hangs the CH341A completely (62 s timeout, every retry). The symptom pattern — **writes succeed, reads hang** — most likely points to a 5 V-vs-3.3 V signal-integrity problem.
- **A purpose-built restore tool, `restore-nand.ps1`, was written and tested.** It writes the image in small verified pieces, skips pieces that already match, recovers from dropped links (including resetting the CH341A by itself when run as Administrator), and only reports success after reading the whole chip back byte-for-byte.
- **As of the end of the session the CH341A is "wedged"** (it enumerates on USB but its SPI interface won't open). It needs a power-cycle to clear — see [Recovering a wedged CH341A](#recovering-a-wedged-ch341a). This is not permanent damage.
- **Both firmware images are structurally intact.** The modified image can be flashed, with two caveats noted in [Risks and caveats](#risks-and-caveats).

---

## 1. Hardware and tools

| Item | Detail |
|---|---|
| Flash chip | GigaDevice **GD5F2GM7UE** SPI NAND, 256 MB (2 Gbit) |
| Geometry | 2048-byte pages, 64 pages/block = **128 KiB blocks**, 2048 blocks total, 128-byte OOB, **on-die ECC** |
| JEDEC id | mfr `0xC8`, dev `0x92 0xC8` |
| Programmer | WCH **CH341A** (USB `VID_1A86 PID_5512`), firmware revision 3.0.4 |
| Driver | **WinUSB** via Zadig (`oem55.inf`), bound to one USB port/instance |
| Software | **SNANDer v1.7.9** (McMCC) |
| Images | `dump1.bin` (known-good original) and `dump_modified.bin`, 256 MiB each, main-area only (read **with** ECC, no OOB in the file) |

The device the NAND came from appears to be an "arobot"-family appliance: the boot area contains a secure-boot loader with RSA-2048 signature checking and a **dual root-filesystem (A/B slot)** layout (`rootfs1`/`rootfs2`, `try_sys1`/`try_sys2`, OTA strings).

---

## 2. The original failure and its cause

The write produced long runs of:

```
[spinand_ecc_fail_check] : ECC cannot recover detected !, page = 0x3a17
spi_nand_read_page: Bad Block, ECC cannot recovery detected, page = 0x3a17
...
```

**Cause:** `SNANDer -w` writes without erasing. NAND must be erased (set to `0xFF`) before new data can be written; writing over existing data only clears bits, producing a mix of old and new that fails the chip's ECC.

**Confirmation.** Comparing the two images across the logged error range (pages `0x3a17`–`0x3aa5`): 141 of 143 pages differ between `dump1.bin` and `dump_modified.bin`. The **only two pages that did *not* error** in the log — `0x3a41` and `0x3a81` — are the **only two that are byte-identical** between the images. Where the new data equalled the old, there was no error; everywhere else, ECC failed. That is the signature of "written without erase," not of a damaged chip.

The later `LIBUSB_TRANSFER_TIMED_OUT` / "Programmer device not found" messages are a separate issue: the CH341A locking up after a transfer was interrupted (see §4 and §7).

---

## 3. Is the chip dead? No — evidence

From the real run (programmer log, 256 MB device confirmed in every block):

| Operation | Result |
|---|---|
| Erase piece at 0 MiB | OK (0.2 s) |
| Write piece at 0 MiB | **OK** (6.9 s) |
| Read-back of 0 MiB | **OK, verified** (11.7 s) |
| Read 1 MiB … 8 MiB | all OK, ~11.1 s each |
| Read at **9 MiB** | **62 s TIMED OUT**, ×5 |

The chip erases, writes and reads back correctly. The status register returned to normal (`0x00`/`0x11`) and ECC is enabled. The chip is fine.

---

## 4. The real blocker — an unstable link

Two measurable problems, both pointing at the physical connection rather than the flash:

1. **Reads are slow:** ~11 s per MiB. A healthy CH341A link is several times faster.
2. **One large read wedges the programmer:** the 1 MiB read at offset `0x900000` (9 MiB) never completes — 62 s timeout on every attempt, while small `-i` identify commands still work in between.

**Writes succeed but reads hang.** That asymmetry is the strongest clue. The GD5F2GM7UE is a **3.3 V** part; a stock black CH341A drives the SPI lines at **5 V**. Writes (chip receiving) tolerate this; reads (chip driving data back) are where marginal signal integrity bites hardest. 

**Most likely fix, in order:**

1. **Voltage** — use a 3.3 V-modified CH341A, or a 3.3 V level-shifter / SOIC adapter.
2. **Wiring** — short jumpers, short USB cable, straight into a **rear USB-2.0 port**, no hub.
3. **Contact** — clamp the SOIC clip / socket so it cannot move.
4. Try a different USB port or another PC.

---

## 5. Image analysis / findings

Both images verified intact.

| | `dump1.bin` (original) | `dump_modified.bin` |
|---|---|---|
| SHA-256 | `9F8AA8B2E5A42562D6774BA71153A42EB9865E973522B32FB89FF44489D9C3C3` | `FEE1E24F79A3B2ABE18EC3CF8FBA33D92A303E08F5A0FE9B1F0638CA18E49221` |
| Size | 268 435 456 | 268 435 456 |
| All-`0xFF` blocks | 242 (~30 MiB) | — |
| UBI erase-count headers | 1737 CRC OK, 0 bad | 1737 CRC OK, 0 bad |
| UBI volume-id headers | 1247 OK, 490 free | 1247 OK, 490 free |

**What differs between the two images:** 347 of 2048 blocks, in exactly two regions —
`0x01200000`–`0x0277FFFF` (blocks 144–315) and `0x03200000`–`0x047DFFFF` (blocks 400–574).

These are the device's **two root-filesystem partitions** (an A/B pair). Each is a UBI volume named `rootfs` containing a **SquashFS 4.0 (gzip)** image:

| Partition | Blocks | Original rootfs | Modified rootfs |
|---|---|---|---|
| A | 144–399 | squashfs 21 455 009 B, 1910 inodes, built 2024-06-06 | squashfs 21 455 050 B, 1910 inodes, built **2026-12-02** |
| B | 400–655 | squashfs 21 774 063 B, 1953 inodes, built 2025-04-15 | squashfs 21 774 102 B, 1953 inodes, built **2026-12-02** |

The remaining UBI volumes (a ~64 MiB volume at block 656 and an ~110 MiB volume at block 1168) are **identical** in both images.

**Two differences introduced by the repack** (neither can harm the chip, but both are worth knowing):

1. **Dropped trailing records.** The original has a 320-byte record (magic `05 B0 80 A7`) in the first block after each rootfs filesystem (blocks 315 and 574). The modified image does **not** reproduce them. The same magic appears in the boot area (blocks 0, 1, 2, 48, 96), and each record holds ~256 bytes of high-entropy data — consistent with a **per-partition signature/metadata footer** (an RSA-2048 signature is 256 bytes). The boot code contains explicit "verify rootfs signature" logic.
2. **Smaller UBI reservation.** The rootfs layout volume's `reserved_pebs` dropped from 240 (factory) to ~170 (actual size used) — a sign the modified image was built by a different tool than the factory one.

**Implication:** if this unit enforces rootfs signature verification, it may reject the modified firmware and refuse to boot. That cannot damage anything — the fallback is to reflash `dump1.bin`. See [Risks and caveats](#risks-and-caveats).

---

## 6. The restore tool — `restore-nand.ps1`

A PowerShell script that drives SNANDer + CH341A to write a full-chip image back **reliably over a flaky link**.

### Why it exists
A single 256 MB write takes 30+ minutes, and one contact glitch ruins the whole thing with no easy way to tell what actually landed. This tool makes a glitch cost only the current piece.

### How it works
- Processes the image in small pieces (default **256 KiB**, must be a multiple of the 128 KiB block).
- For each piece: **read and compare** with the image.
  - If it already matches → **skip** (so an interrupted run resumes cheaply, and re-running is safe).
  - Otherwise → **erase → write → read back**, and the read-back must match the image exactly.
- If a dropped link or a hang occurs, it recovers (see below) and redoes only that piece.
- After anything was rewritten, it makes another pass that **reads the whole chip** (writing nothing unless something is wrong) and only prints `DONE` when every byte matches.
- Every SNANDer invocation is logged to `restore-nand.log`.

### Link-failure handling
- A hung SNANDer is detected by timeout and force-stopped; the CH341A is then recovered before retrying.
- **Automatic USB reset:** run in an **Administrator** PowerShell and the script power-cycles the CH341A itself (disable/enable the USB device) after a freeze — no manual unplugging. Without admin it prints what to do and waits.
- Each piece has a bounded **recovery budget** (default 8 cycles). If a spot never responds, the script **stops with a clear message and the exact resume command** instead of looping forever.

### Safety guards (the script refuses to continue if…)
- SNANDer reports a **full-chip erase** when a single piece was requested.
- SNANDer used a **different address/length** than asked.
- The chip reports **ECC disabled** (the dumps were taken with ECC on).
- A **different chip ID** than expected appears (partial contact).
- The image size does not match the detected chip size.
- Another SNANDer is already running (two programs cannot share the CH341A).

### Usage
```powershell
# from the folder containing SNANDer.exe and the images:

.\restore-nand.ps1 -Image dump_modified.bin -VerifyOnly   # READ ONLY: test the link / compare, never writes
.\restore-nand.ps1 -Image dump_modified.bin               # restore the modified image
.\restore-nand.ps1                                         # restore dump1.bin (default image)
.\restore-nand.ps1 -StartMiB 9                             # resume from 9 MiB after a stop
.\restore-nand.ps1 -ChunkKiB 128                           # smallest pieces, for a very flaky link
.\restore-nand.ps1 -NoUsbReset                             # never cycle the USB device itself
```
Run the tool as **Administrator** to enable the automatic USB reset. Use `-VerifyOnly` as a safe link-stability test after each hardware change — it only reads.

### Key parameters
| Parameter | Default | Meaning |
|---|---|---|
| `-Image` | `dump1.bin` | full-chip image to write |
| `-ChunkKiB` | `256` | piece size (multiple of 128) |
| `-StartMiB` | `0` | resume offset |
| `-VerifyOnly` | off | read and compare only, never erase/write |
| `-MaxTries` | `6` | erase/write/read-back attempts per piece |
| `-MaxRecov` | `8` | link-recovery cycles per piece before giving up |
| `-NoUsbReset` | off | disable automatic USB device reset |

### Testing
The tool was tested against a **simulated programmer** (a mock `SNANDer.exe` that models erase-before-write, on-die ECC, bad blocks, dropped USB, wedged programmer, misdetection and wire glitches) with a harness covering:

| Scenario | Result |
|---|---|
| baseline (no faults) | `DONE`, chip == image |
| chaos (35 % random faults) | chip == image (conservatively asks to re-run) |
| freeze (SNANDer hangs, killed) | recovers, `DONE` |
| refreeze (one spot hangs **every** time) | **escapes cleanly** with resume instructions — no infinite loop |
| badblock (block won't erase) | stops after retries with accurate message |
| verifyonly | reports differences, writes nothing |
| resume (`-StartMiB`) | `DONE` |
| starthung (programmer wedged at start) | recovers, `DONE` |

### Bugs found and fixed during the session
1. **Infinite retry loop** on a persistently-failing operation (the original "stuck") → replaced with a bounded per-piece recovery budget that always escapes.
2. **Output-capture race:** fast SNANDer calls could be read as empty and misclassified as a USB fault (`Start-Process` file-redirect not flushed in time) → switched to reading the process's output streams directly.
3. Default piece size reduced 1024 → 256 KiB (faster hang detection, less lost work).
4. Added automatic USB reset (admin) and connection-vs-flash-aware failure messages.

---

## 7. Recovering a wedged CH341A

**Symptom:** the programmer enumerates on USB (Windows shows it, driver OK) but SNANDer says `Couldn't open device 1a86:5512` or `config_stream: Failed to write` → `Programmer device not found!`. Its SPI controller is locked up. This happens after a transfer is force-killed. **It is not permanent damage.**

**Option A — reset in software (Administrator PowerShell):**
```powershell
$id = 'USB\VID_1A86&PID_5512\5&1C2D0330&0&1'   # instance confirmed bound to WinUSB
Disable-PnpDevice -InstanceId $id -Confirm:$false
Start-Sleep 2
Enable-PnpDevice  -InstanceId $id -Confirm:$false
```

**Option B — power-cycle with the chip removed (most thorough):**
1. Close every window that might touch the programmer.
2. Unplug the CH341A from USB.
3. **Open the clip / remove the flash chip** so nothing is on the SPI pins.
4. Wait ~10 s.
5. Plug back into the **same USB port** (the WinUSB driver is bound to that port; a different port would need Zadig re-run).
6. With the chip still off, run `.\SNANDer.exe -i`:
   - "Found programmer device … SPI NAND Flash Not Detected" → programmer is healthy; reconnect the chip and continue.
   - still failing with the chip off → reboot the PC (clears the USB stack); if it still fails, the board may be failing.

Removing the chip separates "programmer wedged" from "chip/clip dragging the lines down."

---

## 8. Recovery procedure (recommended order)

1. **Un-wedge the CH341A** (§7). Confirm `-i` detects the chip twice in a row.
2. **Back up `dump1.bin` off this machine** — it is the only copy of the known-good original.
3. **Improve the physical link** (§4) — especially the 3.3 V issue.
4. **Test reads safely:** `.\restore-nand.ps1 -Image dump_modified.bin -VerifyOnly` (Administrator). Watch whether it gets past 9 MiB. Repeat after each hardware tweak. This never writes.
5. **When Verify-Only gets through cleanly, write:** `.\restore-nand.ps1 -Image dump_modified.bin`. If it stops, use the printed `-StartMiB N` to resume. For a very flaky link add `-ChunkKiB 128`.
6. **If the device won't boot on the modified image,** reflash the original: `.\restore-nand.ps1` (defaults to `dump1.bin`).

Note from the real run: 1–8 MiB already matched `dump_modified.bin`, so the earlier write had already placed much of the modified image before it errored. Once the link is stable the restore should be mostly verify-and-skip.

---

## Risks and caveats

- **Signature footers / dual-slot:** the modified image dropped the per-partition trailing records the original had (§5). If the bootloader enforces rootfs signature verification, the modified firmware may be rejected. No harm results — reflash `dump1.bin`. Keep the original safe before experimenting.
- **5 V vs 3.3 V:** continuing to read a 3.3 V part with a 5 V programmer is the likely root cause of the instability and risks more lock-ups; the voltage fix is strongly recommended.
- **Verification is mandatory:** a flash write cannot be trusted without reading it back. If reads cannot be made reliable, the chip cannot be safely restored — fixing the link is not optional.

---

## Appendix — file inventory

Folder: `C:\Users\mateu\Downloads\chip`

| File | Size (bytes) | Notes |
|---|---|---|
| `dump1.bin` | 268 435 456 | known-good original — **back this up** |
| `dump_modified.bin` | 268 435 456 | modified firmware to flash |
| `restore-nand.ps1` | 24 023 | the restore tool (SHA-256 `751C6BEA7EE96AB95865FF3602AB1D8C16AC6F3DFAA75F553301F6342904D8D7`) |
| `restore-nand.log` | ~370 KB | SNANDer run log (appended each run) |
| `SNANDer.exe` | 279 552 | programmer tool v1.7.9 |
| `zadig.exe` | 5 334 088 | WinUSB driver installer |
| `detect-loop.ps1` | 1 479 | polls `-i` once a second to watch for detection |

**Image SHA-256**
- `dump1.bin`         `9F8AA8B2E5A42562D6774BA71153A42EB9865E973522B32FB89FF44489D9C3C3`
- `dump_modified.bin` `FEE1E24F79A3B2ABE18EC3CF8FBA33D92A303E08F5A0FE9B1F0638CA18E49221`
