# uteis

Local research artifacts from the S20+ work. Everything here except this file is
**gitignored** — it's large, binary, or pulled off the device, and doesn't belong
in the repo. Kept locally for reference.

- `logs/` — UART captures from hunting the debug console (SoC and MCU, various bauds).
- `robot_bins/` — binaries pulled off the robot: the stock `miio_client`,
  `wifi_app_server`, `demo_rplidar`, `libsweep_iot.so`, and our own daemon builds.
  Vendor code — don't redistribute.
- `robot_data/` — map blobs pulled from the robot (`MAP_*`, map-list config). Personal.
