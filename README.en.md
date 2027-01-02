[Português (BR)](README.md) | English

# ai35g: AsteroidOS 2.2 and Linux 7.4 on Microwear ULTRA Ai 3 5G

This repository hosts the mainline Linux 7.4.0 and AsteroidOS 2.2-nightly (`wrynose`) port for the Microwear ULTRA Ai 3 5G smartwatch (`UNISOC SL8541E / SC9832E`, codename *sharkle*). There is no Android userspace, `libhybris`, proprietary `mali.ko`, or `bluebinder`. Everything runs on mainline or purpose-written drivers plus small Rust helper daemons.

Maintainer: [@vituxdxd](https://github.com/vituxdxd)

If TWRP is already installed and you want to flash right away, head to [docs/en/INSTALL-TWRP.md](docs/en/INSTALL-TWRP.md) (or [docs/en/INSTALL-WINDOWS.md](docs/en/INSTALL-WINDOWS.md) on Windows PowerShell). For a full reference of every change made on top of mainline Linux 7.4.0, see [docs/en/KERNEL-CHANGES.md](docs/en/KERNEL-CHANGES.md).

## Current status

The watch currently runs kernel `v138 #15`, built from the 30 patches in this repository on top of base commit `c912c0c963de`. The live `asteroidos.ext4` rootfs carries `ffmpeg`, `v4l-utils`, `mpv`, `MainVolume2`, `primaryuse.conf` (250 ms), `ai35g-tuning.service`, `ai35g-pmsys-load.{py,service}` (sending `AT+ARMLOG=0`/`AT+LOGLEVEL=0` to Marlin2), event-driven `ai35g-powerd` (zero idle wakeups), configurable automatic screen-off, screen timeout (`15 s` to `5 min`), and double-tap on the clock area to sleep in Settings > Display (PT-BR and EN), plus `journald` with `SyncIntervalSec=5m`.

| Area | Status |
|---|---|
| Boot and kernel | Linux 7.4.0 (`c912c0c963de` + 30 patches), packed with the SPRD DTB shim and AVB signature. The 120 s `/wd` watchdog is opt-in via `/sdcard/.ai35g-test-boot` and stays off during normal boots |
| Display and AOD | Chipone CO5300 AMOLED (412x502 @ 60 Hz, command mode) on DPU lite-r1p0, idle-mode AOD (`DCS 0x39/0x38`), dynamic TE gating, Settings > Display controls with PT-BR and EN labels (`Auto screen off`, `Screen timeout`: `15 s` / `30 s` / `1 min` / `2 min` / `5 min`, `Double-tap clock off` on the watchface clock area, and `AOD Schedule`). Patch `0028` adds `sprd_drm` suspend/resume, `AP_AHB_RST` resets (`BIT(1)` DPU / `BIT(0)` DSI, matching DW99), DSI transfer mutex, and `sleep_on_zero=false` default. Patch `0029` changes `wake_up_interruptible_all()` to `wake_up_all()` in the DPU ISR, fixing the 6.3 FPS regression back to `60.2 FPS` (`avg=16.60 ms` post-`mem=deep`) |
| GPU | Mali-T820 via Panfrost (`HW_ISSUE_10649` / `JS_CONFIG_START_MMU`). Uses `PAN_MESA_DEBUG=noafbc` to avoid `DATA_INVALID_FAULT` on multi-tile jobs. Patch `0030` adds `sprd_gpu_comp_ops` (`256/307.2/384/512/600 MHz` via `gpll`) and restores `sprd_sc9832e_gpu_clk_cfg` on `pd_gpu` |
| Input | Hynitron CST3xx/CST9217 touch (5-point, malformed frame filter), upstream MCE double-tap wake, Power key via PMIC EIC, and rotary crown (`ai35g-crownd`) |
| Power and CPU | SC2721 FGU battery with IR-drop OCV compensation and charger status. `sprd-sc9832e` cpufreq DVFS (`transition_latency=500 us`, Energy Model with `dynamic-power-coefficient = <135>`) powers MPLL down at 768 MHz. Read-only `sprd-efuse` confirmed silicon `BIN 4, low_volt=1` (`4-1-65` OPPs validated). `core-pd` at `100/700/2500 us`, `HZ_100`, `power_allocator` (`70/85/110 C` trips), gating of 8 idle clocks, `pd_gpu`, and `PD_MM_TOP` off at boot until `/dev/video0` opens |
| Deep sleep (`mem=deep`) | `ai35g-pmsys-load.service` loads Cortex-M4 `pm_sys` from `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`), sets `AON_EB1 BIT(22)` and `AON_EB2 BIT(14)`, and switches `mem_sleep` to `deep`. On every boot and WCN restart, `ai35g-pmsys-load.py` sends `AT+ARMLOG=0` and `AT+LOGLEVEL=0` over SIPC `CH_PIPE` (`bufid=5`), disabling Marlin2's default ARM logging that previously woke the AP every 2-3 s via mailbox IRQ 101. With WCN and Bluetooth active (`cp2_sleep_status=0x5a5b5c5d`), `CH_LOG` traffic and mailbox IRQs drop to zero and `mem=deep` sleeps the full RTC alarm (`d_rtc=9 s` for an 8 s alarm, `ap_deep=+1`, `pub_deep=+1`, `sts=0x00600006`, RTC-only wake `aon_msk=0x00040000`). `ai35g-powerd` runs event-driven with `inotify` and `Condvar` (zero idle wakeups) |
| Wi-Fi and Bluetooth | Native Marlin2 WCN bootstrap, SIPC, `wlan0`, and `hci0` validated concurrently (0% packet loss on local tests). Patch `0027` fixes a NULL Oops in `cfg80211_rx_mgmt_ext+0x44` by initializing `wiphy->mgmt_stypes` |
| Audio and mic | Native SC9832E VBC + SC2721 ALSA (mono speaker and mic with +18 dB digital boost on ADC0). PulseAudio logs a harmless `ALSA woke us up` warning when opening capture |
| GNSS (GPS/GLONASS/BeiDou) | Integrated SharkLE GE2 driver at `/dev/sttygnss0`. Initial RF calibration runs before bringing up `btwf`, avoiding Wi-Fi drops; indoor testing delivered 25 KB of telemetry and PVT packets in 8 s |
| Storage and RAM | Samsung `QE13MB` eMMC in HS400 Enhanced Strobe (`265 MB/s` sequential read), 512 MiB LZ4 `ZRAM`, `PSI`, and `MGLRU`. `THP`, `KSM`, `NUMA`, `SCHED_SMT`, `SVE`, `KEXEC`, `MEMTEST`, and `RCU_TRACE` are disabled |
| Sensors | SC7A22 accelerometer (hardware step counter, 6-byte / 35 ms cache), AF6837 magnetometer (6-byte / 15 ms cache), and OCH1970 3D Hall sensor via IIO/I2C. With `default_interval = 250` ms in `primaryuse.conf`, `i2c-2` dropped from `486` to `8 IRQs/s` |
| Hardware video (VSP) | Clean-room stateful V4L2 H.264 decoder (`ai35g_vsp`, patch `0024`): `48/48` `v4l2-compliance`, `14/14` exact MD5 matches vs software in `ffmpeg -c:v h264_v4l2m2m` (1080p High with ~8x lower total CPU), GStreamer `v4l2h264dec`, and drop-free `mpv --profile=fast --vo=gpu --gpu-context=wayland --hwdec=v4l2m2m-copy` up to 720p |
| Runtime tuning | `ai35g-tuning.service` sets `schedutil/rate_limit_us=20000` (cut `768 <-> 1300 MHz` swings from `105/s` to `13-19/s`), keeps `power_allocator` bound on thermal zones, and enables 512 MiB LZ4 `zram0` |
| Time and network | `systemd-timesyncd` and ConnMan point to `pool.ntp.org`; `tmpfiles.d/ai35g-timed.conf` ensures `/var/lib/timed/shared_events`. No network credentials ship in the image |
| USB ADB | FunctionFS managed by `ai35g-usb-adb.service`, with synchronous DMA channel stop in `sprd_musbhsdma` (fixes the Oops that used to crash `adbd`) |

## Fixes and apps in this round

- The language selected in Settings now survives a reboot: `pt_BR` is installed in the image and `ai35g-localed` writes the choice to `/etc/locale.conf` and the user environment.
- App shortcuts and the Quick Panel Settings button now raise an already-open window instead of doing nothing. The `single-instance` helper is rewritten in Rust and the QML applauncher activates the existing window.
- MPV Media Player is now the Rust app `ai35g-media`, which lists music and videos from storage and plays them through `mpv` fullscreen or audio-only.
- HTOP is now the Rust app `ai35g-top` (Monitor), with processes, CPU, memory, temperature, battery, and the option to stop user processes.
- The compass displays the heading normally with `needs_calibration = 1` in sensorfw `primaryuse.conf`.
- The Ed25519-signed update channel is implemented in Rust (`ai35g-updaterd`, `ai35g-updates`, and `ai35g-updater`), now with automatic first-boot user data migration (`ai35g-migrate-user-data.service`) and post-boot confirmation before clearing rollback state. Details are in [docs/en/UPDATE-CHANNEL.md](docs/en/UPDATE-CHANNEL.md).
- New Settings > SSH page showing the watch's local IP, service toggle, port selector (`22`, `2222`, `8022`, `22222`), password toggle, and key-only root access, blocking empty passwords when applied.
- Native AsteroidOS-styled Recent apps switcher with the active card centered, fixed header title without overlap, working "Clear all", and flicker-free swipe-back return transitions.
- Fixed shutdown ordering (`ai35g-shutdown-guard.service` and `user@1000.service.d`) so Power > Reboot completes cleanly without stalling on Bluetooth or MCE.
- ZapFast (`v0.23.0-ai35g.1`) and Muse Watch (with mascot launcher icon) are now bundled in the clean release image with no personal data or credentials.
 - The animated `FlatMesh` background redrew the screen around 11 times per second in the launcher and every Qt app, causing continuous GPU load and visual jank. It now starts static and can be enabled in Settings > Battery. With the background static, idle launcher and app GPU IRQs dropped to zero.
 - New Settings > Battery page, titled "Battery saver": collects the biggest power drains and gives each option a one-line explanation. It controls Wi-Fi, Bluetooth, always-on display (AOD), auto screen off with a 15 s to 5 min timeout, brightness, tap and tilt to wake (when available), animated background, haptics, close apps on screen off, and power profile (Normal, Turbo, Eco, applied by `ai35g-powerd`). Defaults stay at normal system use; turning off unused features saves more battery. The cellular modem stays off by default. The PT-BR menu also replaces the clipped "Modo criado-mudo" label with "Modo noturno" and translates "Quick Panel" to "Painel rápido".
 - `ai35g-top`, `ai35g-updates`, and `muse-watch-ui` stop polling and repainting when their window leaves the foreground. They ask the compositor over D-Bus which process is on top and resume as soon as the app is reopened.
- `systemd-networkd-wait-online.service` is masked on the watch and in the `ai35g-daemons` recipe, since ConnMan handles networking and the service only delayed boot. Systemd unit files copied onto the watch now also use 0644 permissions.
 - Our own apps Monitor (`ai35g-top`), MPV Player (`ai35g-media`), Updates (`ai35g-updates`), and Muse were redesigned to match AsteroidOS: native FlatMesh background with each app's palette, `PageHeader` header, white Noto Sans/SemiCondensed text, translucent circular discs, thin separators, and buttons without navy/indigo cards. Launcher shortcut colors were aligned as well. Each app keeps its original features, and touch drag scrolling was fixed in Muse and in the scrollable Update texts.

## What still needs testing or fixing

- Long unplugged standby drain: the 2 s early wake caused by Marlin2 `+ARMLOG: 1` is fixed and `mem=deep` now sleeps full cycles with `ap_deep=+1` and `pub_deep=+1`, though multi-hour off-charger discharge measurements still remain.
- `print_hex_dump` inside `sprd_dsi_dump_regs()` still uses `KERN_INFO` (16 hex lines per dump despite `pr_debug` on the header in `0030`); changing it to `KERN_DEBUG` is queued for a follow-up.
- Outdoor GPS satellite fix (`$GPGGA`/`$GNRMC`): RF telemetry works indoors, but open-sky testing has not been run yet.
- Walking step counts (`SC7A22`) and compass calibration while moving: the heading is already shown, but motion calibration still needs validation.
- Heart-rate/PPG and ambient light sensors: neither responded on I2C even with `vddsim2` enabled, and the stock Android image sets `jx.heartrate=false`. The heart-rate app is no longer shown in the launcher; the light sensor remains unavailable.
- Raw host USB reset (`USBDEVFS_RESET`) can still leave ADB offline until reboot.
- `mpv` drops frames at 1080p (`21/60` in testing) due to CPU-to-GPU upload overhead on Mali-T820; up to 720p plays smoothly.

## Rust projects for the watch

The goal is to keep native apps lean enough for 1.78 GiB RAM and a 412x502 display:

1. ZapFast (`vituxdxd/zapfast`, `v0.23.0-ai35g.1`): ready and bundled in the release image, adapted for the rectangular display with its own keyboard and bottom bar.
2. Muse Watch: daemon and Rust UI (`eframe 0.38`) bundled in the release image with 17 local commands and the mascot launcher icon.
3. Native Rust browser (planned): an earlier Servo experiment was removed after poor results, and Chromium Ozone Wayland was dropped as too heavy for a wristwatch screen. A lightweight Rust browser remains planned.

## Documentation

English:
- [docs/en/INSTALL-TWRP.md](docs/en/INSTALL-TWRP.md): step-by-step TWRP installation (Linux/macOS), backup, and rollback to Android.
- [docs/en/INSTALL-WINDOWS.md](docs/en/INSTALL-WINDOWS.md): Windows PowerShell guide (`winget`, `Get-FileHash`, safe `adb pull`, and PowerShell `pm_sys` trim).
- [docs/en/KERNEL-CHANGES.md](docs/en/KERNEL-CHANGES.md): complete breakdown of all 30 patches on top of mainline Linux 7.4.0, new drivers, DW99 tuning, deep sleep, and DPU/GPU fixes.
- [docs/en/UPSTREAM-BUGS.md](docs/en/UPSTREAM-BUGS.md): mainline Linux 7.4.0 bugs discovered during bring-up and notes for upstream submission.
- [docs/en/UPDATE-CHANNEL.md](docs/en/UPDATE-CHANNEL.md): GitHub Releases update channel with Ed25519 signatures, daemon, CLI, watch app, and recovery.

Português (BR):
- [README.md](README.md)
- [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md)
- [docs/KERNEL-CHANGES.md](docs/KERNEL-CHANGES.md)
- [docs/upstream-bugs.md](docs/upstream-bugs.md)
- [docs/UPDATE-CHANNEL.md](docs/UPDATE-CHANNEL.md)
- [docs/clean-image-2026-12-23.md](docs/clean-image-2026-12-23.md) (historical log of the first clean Yocto image)

## Proprietary firmwares

`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin`, and `pm_sys` are not stored in this repository or in release assets for two reasons: copyright restrictions on UNISOC binaries and hardware compatibility across production batches.

On first boot, `ai35g-extract-fw.service` runs `scripts/ai35g-extract-fw.sh`, reads the watch's own eMMC partitions (`mmcblk0p25`, `mmcblk0p23`, `mmcblk0p24`) read-only, and writes the three files into `/lib/firmware/`. Cortex-M4 `pm_sys` follows the same rule: `ai35g-pmsys-load.py` reads the firmware bytes before the `AVB0` footer straight from `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`) into CM4 IRAM at `0x50800000`.

The only small radio file tracked in the repo is `ai35g_wcn_cali.bin` (3,920 bytes), a generic RF calibration table containing no MAC address or serial number.

## Release images (`v2027.01.02-k7.4-v138`)

The release published under [Releases](https://github.com/vituxdxd/ai35g-linux/releases/tag/v2027.01.02-k7.4-v138) matches the full stack running on the watch (`v138 #15` + 1.5 GiB ready-to-flash AsteroidOS rootfs, without proprietary firmwares `wcnmodem.bin`/`gpsgl.bin`/`gpsbd.bin`/`pm_sys`). It includes automatic user data migration across OTA updates, Settings > Battery and SSH, native-styled Recent apps, clean reboot ordering, static-by-default `FlatMesh` backgrounds, and Monitor, MPV, Updates, ZapFast, and Muse Watch preinstalled.

| File | Size | SHA-256 |
|---|---|---|
| `asteroid-boot.img.zst` | 12,251,181 bytes | `c20519f235e44e03bf2352491d5842915e109833d8baddd7d524a4a2ea0f93f6` |
| `asteroidos.ext4.zst` | 267,158,725 bytes | `8c029d92ce414f2510bff4f50f1f695ca6d082504b85824478b1405da4ff0936` |

Uncompressed image hashes:
- `asteroid-boot.img` (`v138 #15`, 36,700,160 bytes): `0d539aa6f56c1275928a20504c2381c62987f11e9b3d01bf41ddde03cbc93385`
- `asteroidos.ext4` (1,610,612,736 bytes): `2fab9b3f70203156a8da443d6c9b2dc682d4a4daa557d9cc97fce113c1d72432`

## Repository layout

- `patches/`: 30 patches for Linux 7.4.0 plus `patches/ai35g-dw99-opt.fragment`.
- `scripts/`: `force-twrp.sh` (writes `boot-recovery` to `misc`/`mmcblk0p4` via `adb` or generates `misc-recovery.bin` for `spd_dump`), `ai35g-extract-fw.sh`, `make-release-manifest.py`, `sign-release-manifest.py`, `pack_k74.py`, `shim.S`, `rootfs-init.sh`, `wd.c`, `ai35g-usb-adb.sh`, and `ai35g-sprddtb.rs`.
- `rust/daemons/`: `ai35g-propd`, `ai35g-powerd`, `ai35g-crownd`, `ai35g-sensord`, `ai35g-localed`, `ai35g-bootimg`, and `ai35g-sprddtb`.
- `rust/updater/`: `ai35g-updaterd` (root daemon), `ai35g-updater` (CLI), and the signature/hash/decompression library.
- `rust/apps/`: `ai35g-top` (Monitor), `ai35g-media` (MPV Player), and `ai35g-updates` (Updates), all on `eframe` 0.38.
- `rust/plugins/single-instance/`: Rust replacement for the mapplauncherd `single-instance` helper.
- `rust/tools/`: input test helpers (`vtouch`, `evread`, `touchdump`).
- `yocto/meta-ai35g/`: standalone BSP layer (no AsteroidOS fork). Build notes in [yocto/README.md](yocto/README.md).
- `rootfs/`: reference configuration files and watchface.
- `docs/`: Portuguese docs, `docs/en/` English counterparts, and screenshots under `docs/screenshots/`.

## Building the kernel

Requires `aarch64-linux-gnu-gcc`, `make`, `dtc`, Rust toolchain (for `ai35g-sprddtb`), and `avbtool`:

```sh
# Base: Linux 7.4.0 (commit c912c0c963de)
git am patches/000*.patch patches/001*.patch patches/002[0-6]*.patch
patch -p1 < patches/0027-ai35g-deep-sleep-pmsys-and-wifi-mgmt-fix.patch
patch -p1 < patches/0028-ai35g-fix-dpu-dsi-hang-and-apahb-reset.patch
patch -p1 < patches/0029-ai35g-fix-dpu-wake-up-all-60fps.patch
patch -p1 < patches/0030-ai35g-gpu-clk-mux-pd-shadow-and-dsi-log.patch
make ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- ai35g_defconfig
make -j$(nproc) ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- Image
make -j$(nproc) ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- sprd/sc9832e-ai35g.dtb
```

Patch `0027` was exported with `diff -uN`, so `patch -p1` avoids header issues with `git am`. `scripts/pack_k74.py` packs the kernel, initramfs, and DTB in SPRD format and signs with AVB (`--kernel`, `--ramdisk`, `--dtb`, `--out`, `--shim`, `--template`, `--avbtool`, `--key`). Adjust default paths for your environment; the private AVB signing key is not in this repository.

## Hardware

| Component | Detail |
|---|---|
| SoC | UNISOC SL8541E / SC9832E (*sharkle*), 4x ARM Cortex-A53 |
| GPU | ARM Mali-T820 (Panfrost) |
| RAM | 1,785 MiB usable |
| Display | Chipone CO5300, 412x502 @ 60 Hz AMOLED, command mode |
| PMIC | Spreadtrum SC2721 |
| Touch | Hynitron CST3xx/CST9217 (`i2c-3`, `0x5a`), 5-point |
| Physical input | Power key (PMIC EIC) and rotary crown |
| Storage | Samsung `QE13MB` eMMC (HS400 Enhanced Strobe) |
| Connectivity | Marlin2 WCN (Wi-Fi/BT) and integrated SharkLE GE2 GNSS |
| USB | MUSB gadget (ADB over FunctionFS) |
| Key partitions | `recovery` p3, `misc` p4, `gpsgl` p23, `gpsbd` p24, `wcnmodem` p25, `pm_sys` p31, `boot` p32, `userdata` p38 |

## Credits and license

Maintained by [@vituxdxd](https://github.com/vituxdxd). Built on Linux, Mesa/Panfrost, AsteroidOS, `qml-asteroid`, FFmpeg, GStreamer, and `mpv`. Kernel patches are licensed under GPL-2.0. Rust daemons and `meta-ai35g` recipes are MIT-licensed (see recipe `LICENSE` fields).
