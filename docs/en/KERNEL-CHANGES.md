[Português (BR)](../KERNEL-CHANGES.md) | English

# Modifications to mainline Linux 7.4.0

This document catalogs every change made on top of upstream Linux 7.4.0 (base commit `c912c0c963de`) to run on the Microwear ULTRA Ai 3 5G (`UNISOC SL8541E / SC9832E`, *sharkle*). All 30 patches and the configuration fragment (`patches/ai35g-dw99-opt.fragment`) live under `patches/`.

For mainline bugs suitable for upstream submission, see [UPSTREAM-BUGS.md](UPSTREAM-BUGS.md).

## Applying the patch series

Patches `0001` through `0026` are standard `git format-patch` files (older subjects still say `[PATCH XX/23]` from the original series count). Patches `0027` through `0030` were exported with `diff -uN`, so apply them with `patch -p1`:

```sh
git checkout c912c0c963de
git am patches/000*.patch patches/001*.patch patches/002[0-6]*.patch
patch -p1 < patches/0027-ai35g-deep-sleep-pmsys-and-wifi-mgmt-fix.patch
patch -p1 < patches/0028-ai35g-fix-dpu-dsi-hang-and-apahb-reset.patch
patch -p1 < patches/0029-ai35g-fix-dpu-wake-up-all-60fps.patch
patch -p1 < patches/0030-ai35g-gpu-clk-mux-pd-shadow-and-dsi-log.patch
```

The fragment [patches/ai35g-dw99-opt.fragment](../../patches/ai35g-dw99-opt.fragment) records the `Kconfig` choices derived from comparing against the DW99 reference Linux 4.14.133 kernel.

## Overview of all 30 patches

| # | Patch | Area / main files | Summary |
|---|---|---|---|
| 0001 | [0001-ai35g-mainline-Linux-7.4.0-bring-up-for-Microwear-UL.patch](../../patches/0001-ai35g-mainline-Linux-7.4.0-bring-up-for-Microwear-UL.patch) | 49 files (`arch/arm64/boot/dts/sprd/*`, `clk/sprd`, `pinctrl/sprd`, `gpio-sprd`, `mfd/sprd-sc27xx-spi`, `regulator/sc2721`, `rtc`, `usb/musb`, `drm/sprd`, `panel-chipone-co5300`, `panfrost`) | Initial SC9832E/sharkle bring-up, board DTS, lean defconfigs, 8 mainline fixes (listed below), DPU `lite-r1p0`, DSI `r1p0`, megacores DPHY, and CO5300 command-mode panel |
| 0002 | [0002-drm-sprd-fix-CO5300-panel-init-HS-init-data-sleep-in.patch](../../patches/0002-drm-sprd-fix-CO5300-panel-init-HS-init-data-sleep-in.patch) | `panel-chipone-co5300.c`, `megacores_pll.c`, `sprd_dsi.c` | Fix CO5300 HS init-data and sleep-in sequence |
| 0003 | [0003-drm-panfrost-enable-JS_CONFIG_START_MMU-on-Mali-T820.patch](../../patches/0003-drm-panfrost-enable-JS_CONFIG_START_MMU-on-Mali-T820.patch) | `panfrost_issues.h` | Add `HW_ISSUE_10649` to `hw_issues_t820` to enable `JS_CONFIG_START_MMU` on Mali-T820 |
| 0004 | [0004-ai35g-enable-Hynitron-CST3xx-touchscreen-and-PMIC-EI.patch](../../patches/0004-ai35g-enable-Hynitron-CST3xx-touchscreen-and-PMIC-EI.patch) | `ai35g_hyn_ts.c`, `gpio-pmic-eic-sprd.c`, DTS | Hynitron CST3xx/CST9217 capacitive touch (5-point, `i2c-3`, `0x5a`) and PMIC EIC Power key |
| 0005 | [0005-ai35g-add-rotary-encoder-crown-input.patch](../../patches/0005-ai35g-add-rotary-encoder-crown-input.patch) | `sc9832e-ai35g.dts` | `rotary-encoder` DTS node for the side crown |
| 0006 | [0006-usb-musb-sprd-drop-IRQ-debug-counters.patch](../../patches/0006-usb-musb-sprd-drop-IRQ-debug-counters.patch) | `musb_sprd.c` | Remove temporary IRQ debug counters |
| 0007 | [0007-power-supply-add-minimal-SC2721-FGU-battery-driver-f.patch](../../patches/0007-power-supply-add-minimal-SC2721-FGU-battery-driver-f.patch) | `sc2721_battery.c`, `sprd-sc27xx-spi.c`, DTS | Minimal SC2721 FGU battery `power_supply` driver |
| 0008 | [0008-input-touchscreen-ai35g_hyn_ts-ignore-malformed-fram.patch](../../patches/0008-input-touchscreen-ai35g_hyn_ts-ignore-malformed-fram.patch) | `ai35g_hyn_ts.c` | Drop malformed I2C touch frames instead of emitting ghost events |
| 0009 | [0009-power-supply-sc2721_battery-report-charger-status.patch](../../patches/0009-power-supply-sc2721_battery-report-charger-status.patch) | `sc2721_battery.c` | Report charging state and charger presence |
| 0010 | [0010-usb-musb-sprd-synchronously-stop-DMA-channel-before-.patch](../../patches/0010-usb-musb-sprd-synchronously-stop-DMA-channel-before-.patch) | `sprd_musbhsdma.c` | Synchronously stop DMA channel before completing/freeing requests (fixes `adbd` Oops) |
| 0011 | [0011-drm-sprd-co5300-idle-mode-AOD-DCS-0x39-0x38-and-dyna.patch](../../patches/0011-drm-sprd-co5300-idle-mode-AOD-DCS-0x39-0x38-and-dyna.patch) | `panel-chipone-co5300.c`, `sprd_dpu.c` | Idle-mode AOD (`DCS 0x39/0x38`) and dynamic TE gating |
| 0012 | [0012-power-supply-sc2721_battery-IR-drop-OCV-compensation.patch](../../patches/0012-power-supply-sc2721_battery-IR-drop-OCV-compensation.patch) | `sc2721_battery.c` | IR-drop compensation for `VOLTAGE_OCV` |
| 0013 | [0013-cpufreq-sprd-sc9832e-enable-DVFS-and-dynamic-MPLL-po.patch](../../patches/0013-cpufreq-sprd-sc9832e-enable-DVFS-and-dynamic-MPLL-po.patch) | `sprd-sc9832e-cpufreq.c`, `pll.c`, `sc9832e-clk.c`, `cpufreq-dt-platdev.c` | DVFS for the quad Cortex-A53 cluster and dynamic MPLL power-down at 768 MHz |
| 0014 | [0014-iio-ai35g-add-SC7A22-hardware-step-counter-and-AF683.patch](../../patches/0014-iio-ai35g-add-SC7A22-hardware-step-counter-and-AF683.patch) | `drivers/iio/accel/ai35g_sc7a22.c`, `drivers/iio/magnetometer/ai35g_af6837.c` | IIO drivers for SC7A22 accelerometer (with hardware step counter) and AF6837 magnetometer |
| 0015 | [0015-thermal-sprd_r2p0_thermal-add-SC9832E-r2p0-thermal-s.patch](../../patches/0015-thermal-sprd_r2p0_thermal-add-SC9832E-r2p0-thermal-s.patch) | `drivers/thermal/sprd_r2p0_thermal.c` | SC9832E `r2p0` thermal sensor driver |
| 0016 | [0016-ai35g-dts-sensors-thermal-cpufreq-drop-ignore_unused.patch](../../patches/0016-ai35g-dts-sensors-thermal-cpufreq-drop-ignore_unused.patch) | DTS (`sc9832e.dtsi`, `sc9832e-ai35g.dts`), `ai35g_hyn_ts.c`, `musb_*` | Wire sensors, thermal, and cpufreq in DTS and drop `clk_ignore_unused` |
| 0017 | [0017-ai35g-gate-8-unused-peripheral-clocks-and-add-musb_s.patch](../../patches/0017-ai35g-gate-8-unused-peripheral-clocks-and-add-musb_s.patch) | `sc9832e-clk.c`, `musb_sprd.c` | Gate 8 unused peripheral clocks and add `musb_sprd` PM callbacks |
| 0018 | [0018-ai35g-power-savings-pd_gpu-gating-MUSB-wakeup-touch-.patch](../../patches/0018-ai35g-power-savings-pd_gpu-gating-MUSB-wakeup-touch-.patch) | `sc9832e-pd.c`, `panfrost_drv.c`, `panel-chipone-co5300.c`, `ai35g_hyn_ts.c`, `musb_*` | `pd_gpu` power-gating, MUSB wakeup, and touch/display power savings |
| 0019 | [0019-ai35g-native-Marlin2-WCN-bootstrap-SIPC-Bluetooth-HC.patch](../../patches/0019-ai35g-native-Marlin2-WCN-bootstrap-SIPC-Bluetooth-HC.patch) | `ai35g_wcn_boot.c`, `ai35g_wcn_sipc.c`, `ai35g_bt_hci.c`, `ai35g_wifi.c`, DTS | Native Marlin2 WCN bootstrap, SIPC transport, HCI (`hci0`), and Wi-Fi (`wlan0`) |
| 0020 | [0020-ai35g-fix-Marlin2-Wi-Fi-TX-dscr_rsvd-32-B-connect-IE.patch](../../patches/0020-ai35g-fix-Marlin2-Wi-Fi-TX-dscr_rsvd-32-B-connect-IE.patch) | `ai35g_wifi.c` | 32 B TX `dscr_rsvd` reservation (42 B ahead of Ethernet header), connect IE ordering, and `add_key` layout matched to `sprdwl_ng.ko` |
| 0021 | [0021-ai35g-add-native-SC9832E-VBC-SC2721-ALSA-speaker-and.patch](../../patches/0021-ai35g-add-native-SC9832E-VBC-SC2721-ALSA-speaker-and.patch) | `sound/drivers/ai35g-audio.c`, `sprd-sc27xx-spi.c`, DTS | Native SC9832E VBC + SC2721 ALSA speaker and microphone driver |
| 0022 | [0022-ai35g-add-VBC-ADC0-digital-mic-boost-18-dB-and-widen.patch](../../patches/0022-ai35g-add-VBC-ADC0-digital-mic-boost-18-dB-and-widen.patch) | `sound/drivers/ai35g-audio.c` | +18 dB digital mic boost on VBC ADC0 and widened DMA pointer guard |
| 0023 | [0023-ai35g-add-SharkLE-GE2-GNSS-driver-dev-sttygnss0-and-.patch](../../patches/0023-ai35g-add-SharkLE-GE2-GNSS-driver-dev-sttygnss0-and-.patch) | `ai35g_gnss.c`, `ai35g_wcn_boot.c`, `ai35g_wcn.h`, DTS | SharkLE GE2 GNSS driver (`/dev/sttygnss0`, mailbox channel 6 / `sipc-gnss`), pre-`btwf` RF cal order, and `vddsim2` probe control |
| 0024 | [0024-ai35g-add-clean-room-SharkLE-VSP-V4L2-stateful-H.264.patch](../../patches/0024-ai35g-add-clean-room-SharkLE-VSP-V4L2-stateful-H.264.patch) | `drivers/media/platform/sprd/ai35g_vsp*.{c,h}`, DTS, `ai35g.config` | Clean-room stateful V4L2 H.264 decoder for SharkLE VSP (3,964 lines across 11 files) |
| 0025 | [0025-ai35g-dw99-optimizations.patch](../../patches/0025-ai35g-dw99-optimizations.patch) | `sc9832e.dtsi`, `sc9832e-ai35g.dts`, `sprd-efuse.c`, `sprd-sc9832e-cpufreq.c`, IIO | `core-pd` latencies (`100/700/2500 us`), eMMC HS400 Enhanced Strobe, read-only `sprd-efuse`, `transition_latency=500 us`, IIO caching, and `70/85/110 C` thermal trips |
| 0026 | [0026-ai35g-thermal-em-and-null-gov-guards.patch](../../patches/0026-ai35g-thermal-em-and-null-gov-guards.patch) | `sc9832e-ai35g.dts`, `sprd-sc9832e-cpufreq.c`, `thermal_core.c`, `thermal_sysfs.c` | CPU Energy Model (`dynamic-power-coefficient = <135>`) and `tz->governor == NULL` guards |
| 0027 | [0027-ai35g-deep-sleep-pmsys-and-wifi-mgmt-fix.patch](../../patches/0027-ai35g-deep-sleep-pmsys-and-wifi-mgmt-fix.patch) | `ai35g-sharkle-pm.c`, `ai35g_vsp_drv.c`, `ai35g_wifi.c`, DTS, `Makefile` | SharkLE `syscore` deep-sleep save/restore, `arm,no-tick-in-suspend` on `/timer`, `PD_MM_TOP` gating at VSP probe, and `wiphy->mgmt_stypes` fix |
| 0028 | [0028-ai35g-fix-dpu-dsi-hang-and-apahb-reset.patch](../../patches/0028-ai35g-fix-dpu-dsi-hang-and-apahb-reset.patch) | `sprd_drm.c`, `sprd_dpu.{c,h}`, `sprd_dsi.{c,h}`, `panel-chipone-co5300.c`, `ai35g-sharkle-pm.c`, DTS | DRM suspend/resume (`drm_mode_config_helper_suspend`/`resume`), save/restore `AP_AHB+0x38/+0x40/+0x50` (DPHY enable `0x3`), `AP_AHB_RST` resets (`BIT(1)` DPU / `BIT(0)` DSI matching DW99), DSI mutex, `-ENODEV` guard while off, and `sleep_on_zero=false` |
| 0029 | [0029-ai35g-fix-dpu-wake-up-all-60fps.patch](../../patches/0029-ai35g-fix-dpu-wake-up-all-60fps.patch) | `drivers/gpu/drm/sprd/sprd_dpu.c` | Replace `wake_up_interruptible_all()` with `wake_up_all()` in the DPU ISR so `wait_event_timeout()` (`TASK_UNINTERRUPTIBLE`) wakes immediately; fixes the 6.3 FPS regression back to 60.2 FPS |
| 0030 | [0030-ai35g-gpu-clk-mux-pd-shadow-and-dsi-log.patch](../../patches/0030-ai35g-gpu-clk-mux-pd-shadow-and-dsi-log.patch) | `sc9832e-clk.c`, `sc9832e-pd.c`, `sprd_dsi.c` | Add `sprd_gpu_comp_ops` muxing across all 5 GPU parents (`256/307.2/384/512/600 MHz` via `gpll`), restore `sprd_sc9832e_gpu_clk_cfg` in `pd_gpu` instead of stale `saved_val`, and demote the `sprd_dsi_dump_regs()` header from `pr_info` to `pr_debug` |

## Fixes to existing mainline Linux 7.4.0 code

Separate from board-specific drivers, these changes fix issues in upstream kernel code:

- `drivers/mfd/sprd-sc27xx-spi.c` (`0001`): `spi_read(..., 1)` read only 1 byte instead of `sizeof(u32)`, breaking 32-bit SC2721/SC2731 ADI reads.
- `drivers/pinctrl/sprd/pinctrl-sprd.{c,h}` (`0001`): add `misc_pin_offset = 0x0420` required by *sharkle*.
- `drivers/gpio/gpio-sprd.c` (`0001`): switch from `module_platform_driver_probe()` to `module_platform_driver()` so deferred probe works while `CLK_GPIO_EB` is pending.
- `drivers/gpu/drm/sprd/sprd_drm.c` (`0001`): add `sprd_component_compare_of()`, `.fbdev_probe = drm_fbdev_dma_driver_fbdev_probe`, and `if (!drm || !drm->registered)` in `sprd_drm_shutdown()`.
- `drivers/gpu/drm/sprd/sprd_dpu.{c,h}` (`0001`): proper `dpu-lite-r1p0` support (`ARGB8888`/`RGB565` format IDs, `bit_update`, `bit_if_edpi`, `bit_rb_switch`, per-layer alpha without combo alpha) and drop `.destroy` callbacks that conflict with `drmm_*`.
- `drivers/gpu/drm/sprd/sprd_dsi.c` (`0001`): configure `CMD_MODE_CFG` (`0x68`) for `MIPI_DSI_MSG_USE_LPM` and write `RF_PHY_CLK_EN` to `PHY_INTERFACE_CTRL` (`0x78`).
- `drivers/gpu/drm/panfrost/panfrost_issues.h` (`0003`): enable `HW_ISSUE_10649` (`JS_CONFIG_START_MMU`) on Mali-T820.
- `drivers/usb/musb/sprd_musbhsdma.c` (`0010`): stop the DMA channel synchronously before completing the request, preventing writes into freed memory.
- `drivers/thermal/thermal_core.c` and `drivers/thermal/thermal_sysfs.c` (`0026`): guard against `tz->governor == NULL` after failed `power_allocator` bind attempts.

## New drivers added for the watch

None of these rely on `libhybris` or vendor kernel modules compiled against Linux 4.x:

- Display and GPU (`0001`, `0002`, `0011`, `0018`): Chipone CO5300 command-mode AMOLED (412x502 @ 60 Hz) with `DCS 0x39/0x38` idle-mode AOD and dynamic TE gating. Reads back `DCS 0x0a` (`0x9c`) during init to confirm the DSI link.
- Touch, buttons, and battery (`0004`, `0005`, `0007`, `0008`, `0009`, `0012`): Hynitron CST3xx/CST9217 with malformed-frame filtering, PMIC EIC Power key, rotary crown, and SC2721 FGU with IR-drop `VOLTAGE_OCV` compensation.
- CPU, sensors, and thermal (`0013`, `0014`, `0015`, `0025`, `0026`): `sprd-sc9832e-cpufreq` powers MPLL down at 768 MHz and registers the Energy Model; `ai35g_sc7a22` (accelerometer + hardware step counter, 35 ms cache), `ai35g_af6837` (magnetometer, 15 ms cache), and `sprd_r2p0_thermal`.
- Marlin2 connectivity and GNSS (`0019`, `0020`, `0023`, `0027`): `ai35g_wcn_boot`, `ai35g_wcn_sipc`, `ai35g_bt_hci`, `ai35g_wifi`, and `ai35g_gnss`. Patch `0020` aligns TX `dscr_rsvd` (32 B + 2 B after `wcn_data_hdr`), connect IE order, and `add_key` layout with stock `sprdwl_ng.ko`. Patch `0023` runs GNSS RF calibration before starting `btwf` to avoid Wi-Fi drops (`reason=3`). Patch `0027` points `wiphy->mgmt_stypes` at a static zeroed table, fixing the `cfg80211_rx_mgmt_ext+0x44` Oops.
- Audio (`0021`, `0022`): `sound/drivers/ai35g-audio.c` exposes pure ALSA over VBC + SC2721 with +18 dB digital boost on ADC0.
- VSP video (`0024`): clean-room stateful V4L2 H.264 decoder (`ai35g_vsp.h`, `ai35g_vsp_drv.c`, `ai35g_vsp_hw.c`, `ai35g_vsp_h264.c`, `ai35g_vsp_cabac.c`). Passes `48/48` `v4l2-compliance`, `14/14` exact MD5 hashes vs software in `ffmpeg -c:v h264_v4l2m2m`, GStreamer `v4l2h264dec`, and drop-free `mpv` up to 720p.

## DW99-inspired tuning (`0025` and `ai35g-dw99-opt.fragment`)

Comparing against a reference DW99 `boot.img` (same SL8541E SoC, Linux 4.14.133) guided the optimizations suited to 1.78 GiB RAM:

- eMMC: `mmc-hs400-1_8v` and `mmc-hs400-enhanced-strobe` raised sequential read speed on the Samsung `QE13MB` to `265 MB/s`.
- Read-only efuse: `sprd,sc9832e-efuse` at `0x40240000` (`blk_offset=36`, `blk_nums=10`, `blk_double=true`), clearing sticky `ERR_FLAG` before reads as required on SharkLE `r6p0`. Block `0x27` read `0x20000400` (`BIN 4, low_volt=1`), confirming the `4-1-65` OPPs are safe for the silicon.
- Idle latency: `core-pd` dropped from `1000/500 us` to `100/700 us` (`min-residency-us = 2500`). The fragment enables `CONFIG_CPU_IDLE_GOV_TEO=y`, though on real hardware `menu` kept ~85-88% idle residency vs ~27% with `teo`, so runtime stays on `menu`.
- `Kconfig`: `CONFIG_HZ_100=y`, LZ4 `ZRAM`, `PSI`, `LRU_GEN`, `ARM64_ERRATUM_843419`, `CRYPTO_CRC32`/`CRC32C`, while disabling `THP`, `KSM`, `NUMA`, `SCHED_SMT`, `SVE`, `KEXEC`, `DEBUG_MEMORY_INIT`, `MEMTEST`, `RCU_TRACE`, and `CORESIGHT_CPU_DEBUG`.
- Thermal: `sustainable-power = <1000>` and `70/85/110 C` trips. Patch `0026` adds `dynamic-power-coefficient = <135>` on `cpu0..cpu3` so the Energy Model registers cleanly and `power_allocator` can bind.

## SharkLE deep sleep, DPU/DSI, GPU, and `pm_sys` loader (`0027` to `0030`)

Patches `0027` and `0028` complete `mem=deep` suspend/resume using the register sequence derived from shipped `sml.img` (BL31 `plat/sprd/sharkle/pm.c`), stock Linux 4.4.83 `pm-sharkle.c`, and the DW99 reference `boot.img`:

- `drivers/pmdomain/sprd/ai35g-sharkle-pm.c`: registers `syscore_ops` to save/restore `AP_AHB` (including `0x0038`, `0x0040` DPHY enable `0x3`, `0x0050`, `MERGE_S0_LPC` `0x00ac`, and `M*/S*_LPC`), `AP_APB`, `AP_CLK`, `AON_APB`, and `INTC` (`W1S`/`W1C` aliases for `AON_INTC_EN`). Gates `DSI`, `DISPC`, `VSP`, `GSP`, `OTG`, `DMA_PUB`, `UART1`, `MM`, and `GPU` clocks prior to `wfi`. `debug_log` defaults to `false`.
- `drivers/gpu/drm/sprd/sprd_drm.c`, `sprd_dpu.{c,h}`, `sprd_dsi.{c,h}`, and `panel-chipone-co5300.c` (`0028`): add `SYSTEM_SLEEP_PM_OPS` (`drm_mode_config_helper_suspend`/`resume`) so the panel receives `0x28`/`0x10` before `AP_SYS` power-off and DPU/DSI/DPHY PLL/CO5300 reinitialize cleanly on wake; wire `AP_AHB_RST` (`0x04 BIT(1)` DPU and `BIT(0)` DSI, matching DW99 DTS); serialize `sprd_dsi_host_transfer()` with `ctx->lock` (returning `-ENODEV` when DSI is off); clear `evt_stop` before `BIT_DPU_RUN`; switch stop wait to uninterruptible 150 ms with reset recovery; and default `sleep_on_zero=false` because MCE keeps `dpms=On` when setting `brightness=0` (sending `0x28`/`0x10` outside suspend killed TE).
- `drivers/media/platform/sprd/ai35g_vsp_drv.c`: asserts `MASK_PD_MM_TOP_FORCE_SHUTDOWN` (`BIT(25)` at `0x402b001c`) after probe so `PD_MM_TOP` stays off until `/dev/video0` is opened.
- `arch/arm64/boot/dts/sprd/sc9832e-ai35g.dts`: sets `arm,no-tick-in-suspend` on `/timer`. Because the 26 MHz counter halts in `deep`, this tells `rtc_resume()` to inject elapsed sleep time from `sc2721-rtc`.
- `drivers/gpu/drm/sprd/sprd_dpu.c` (`0029`): patch `0028` changed `dpu_wait_stop_done()` to `wait_event_timeout()` (`TASK_UNINTERRUPTIBLE`, 150 ms), while the ISR kept calling `wake_up_interruptible_all(&ctx->wait_queue)`. Every EDPI frame slept the full timer (~159 ms at `HZ=100`, 6.3 FPS). Changing both ISR calls (`BIT_DPU_INT_UPDATE_DONE` and `BIT_DPU_INT_DONE`) to `wake_up_all()` restored 60.2 FPS.
- `drivers/clk/sprd/sc9832e-clk.c`, `drivers/pmdomain/sprd/sc9832e-pd.c`, and `drivers/gpu/drm/sprd/sprd_dsi.c` (`0030`): `sprd_comp_determine_rate()` only calls `divider_determine_rate()`, trapping `gpu-clk` on `twpll-384m` (`192/384 MHz`). `sprd_gpu_comp_ops` selects across all 5 GPU parents (`twpll-256m`, `twpll-307m2`, `twpll-384m`, `twpll-512m`, and `gpll` at 600 MHz; `opp-680000000` clamps to 600 MHz without PLL relock) and records the latest value in `sprd_sc9832e_gpu_clk_cfg`. `sc9832e-pd.c` restores that value on `power_on` instead of a stale `saved_val` at `0x60100004`. `sprd_dsi_dump_regs()` demoted its `pr_info` header to `pr_debug` (its inner `print_hex_dump` still uses `KERN_INFO` and will move to `KERN_DEBUG` in a follow-up).
- `ai35g-powerd`: removed the boot-time write of `s2idle` to `/sys/power/mem_sleep` (it raced against `ai35g-pmsys-load.service`; `mem_sleep_default=s2idle` on the kernel command line already covers the window before `pm_sys` loads) and converted both the display settings watcher and display monitor to event-driven waits (`inotify` + `poll` on `dconf` and a `Condvar` driven by MCE `display_status_ind`, yielding zero idle wakeups). Also applies `auto-screen-off` and `screen-timeout` configured in Settings -> Display directly to MCE.
- Userspace (`yocto/meta-ai35g/recipes-core/ai35g-daemons/files/ai35g-pmsys-load.py` and `ai35g-wcn-init.service`): in addition to loading Cortex-M4 `pm_sys` from `/dev/disk/by-partlabel/pm_sys` (trimmed before `AVB0`, setting `AON_EB1 BIT(22)` and `AON_EB2 BIT(14)`, and switching `/sys/power/mem_sleep` to `deep` when `cm4_sts & 2` and `sp_dslp_ena & 1`), sends `AT+ARMLOG=0` and `AT+LOGLEVEL=0` over SIPC `CH_PIPE` (`bufid=5`) on every boot and WCN restart. Without this, `wcnmodem.bin` boots with `+ARMLOG: 1` and streams 2 KiB every ~2.5 s over mailbox IRQ 101, constantly waking the AP and blocking `pub_deep`.

Measured on `v138 #15` (release `v2026.12.30-k7.4-v138`): cold boot kept `mem_sleep=s2idle [deep]`, zero failed units, and `Marlin2 ARMLOG=0, LOGLEVEL=0 verified`. `gpu-clk` switched cleanly across `256 MHz` (`twpll-256m`, `reg0x4=0x0`), `384 MHz` (`twpll-384m`, `reg0x4=0x2`), `512 MHz` (`twpll-512m`, `reg0x4=0x3`), and `600 MHz` (`gpll`, `gpll_gate=0x1`) both before and after suspend. 10 rapid (0.25 s) blank/unblank cycles at `600 MHz` passed with zero errors (`103.8 DPU IRQ/s`, `89.1 GPU IRQ/s`), and post-sleep `drmModePageFlip` held `avg=16.60 ms` (`60.2 FPS`, min `16.45 ms`, max `16.76 ms`). With `AT+ARMLOG=0`, `CH_LOG` traffic and mailbox IRQs (`24`/`25`) dropped to zero over 5 s, Marlin2 settled into `cp2_sleep_status=0x5a5b5c5d`, and `mem=deep` slept the full 8 s RTC alarm (`d_rtc=9 s`, `ap_deep=+1`, `pub_deep=+1`, `sts=0x00600006`, RTC-only wake `aon_msk=0x00040000`) with WCN and Bluetooth enabled. Long unplugged standby current measurements remain open.

## References

- Mainline Linux 7.4.0, base commit `c912c0c963de`
- [AsteroidOS](https://asteroidos.org/) (`wrynose`, Qt `6.11.3`) and Mesa `26.0.5` (Panfrost)
- Linux V4L2 Memory-to-Memory stateful decoder API (`Documentation/userspace-api/media/v4l/dev-decoder.rst`)
- Local BSP layer: [yocto/README.md](../../yocto/README.md) and `yocto/meta-ai35g/`
- Packing and extraction tools: `scripts/pack_k74.py`, `scripts/ai35g-extract-fw.sh`, `scripts/force-twrp.sh`
