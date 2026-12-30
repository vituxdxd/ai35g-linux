[Português (BR)](../upstream-bugs.md) | English

# Bugs and fixes found in mainline Linux 7.4.0

While porting the Microwear ULTRA Ai 3 5G (`UNISOC SL8541E/SC9832E`, *sharkle*) to mainline Linux 7.4.0, we hit several genuine kernel bugs and silicon quirks that have not yet been sent upstream. All 30 patches live in `patches/` (base commit `c912c0c963de`, GPL-2.0). See [KERNEL-CHANGES.md](KERNEL-CHANGES.md) for the full patch table.

## Linux 7.4.0 bugs fixed during bring-up

These eight items live in `patches/0001-ai35g-mainline-Linux-7.4.0-bring-up-for-Microwear-UL.patch`:

1. `drivers/mfd/sprd-sc27xx-spi.c`: `spi_read(..., 1)` read 1 byte instead of `sizeof(u32)`, breaking 32-bit SC2721/SC2731 ADI reads.
2. `drivers/pinctrl/sprd/pinctrl-sprd.c/.h`: *sharkle* requires `misc_pin_offset = 0x0420`; without it, MISC pin configuration wrote to the wrong block.
3. `drivers/gpio/gpio-sprd.c`: `module_platform_driver_probe()` prevented deferred probing of `40280000.gpio` while `CLK_GPIO_EB` was unavailable. Switched to `module_platform_driver()`.
4. `drivers/gpu/drm/sprd/sprd_drm.c`: the default component matcher did not match `dpu_port` to `dpu@20800000`. Added `sprd_component_compare_of()`.
5. `drivers/gpu/drm/sprd/sprd_dpu.c`: setting `.destroy` alongside `drmm_universal_plane_alloc()` and `drmm_crtc_alloc_with_planes()` returned `-EINVAL` on 7.4.
6. `drivers/gpu/drm/sprd/sprd_drm.c`: missing `.fbdev_probe = drm_fbdev_dma_driver_fbdev_probe` and `if (!drm || !drm->registered)` guard in `sprd_drm_shutdown()`.
7. `drivers/gpu/drm/sprd/sprd_dpu.{h,c}`: `dpu-lite-r1p0` uses different format IDs and bitfields than `r2p0` (`ARGB8888 = 0x02 << 4`, `RGB565 = 0x03 << 4`, `bit_update = BIT(5)`, `bit_if_edpi = BIT(2)`, `bit_rb_switch = BIT(15)`) and needs `ctx->regs->dpu_ctrl` in `run`/`stop`.
8. `drivers/gpu/drm/sprd/sprd_dsi.c`: `CMD_MODE_CFG` (`0x68`) was left unconfigured for `MIPI_DSI_MSG_USE_LPM`, and `RF_PHY_CLK_EN` was written to `PHY_CLK_LANE_LP_CTRL` (`0x74`) instead of `PHY_INTERFACE_CTRL` (`0x78`).

## Mali-T820 GPU (Panfrost and Mesa)

On SC9832E, Mali-T820 required `HW_ISSUE_10649` in `hw_issues_t820` to turn on `JS_CONFIG_START_MMU` (patch `0003`). AFBC fails with `DATA_INVALID_FAULT` on multi-tile jobs; userspace works around it via `PAN_MESA_DEBUG=noafbc`.

## USB MUSB (`sprd_musbhsdma`)

Under ADB over FunctionFS, an active MUSB DMA channel could write a header into freed memory, triggering an Oops in `adbd` inside `memcg_charge_kernel_stack`. Patch `0010` stops the DMA channel synchronously before completing and freeing the request. Patch `0017` adds PM callbacks to `musb_sprd`, and `0018` configures wakeup.

## Board drivers added in the series

- Chipone CO5300 command-mode AMOLED panel with idle-mode AOD (`DCS 0x39/0x38`) and dynamic TE gating (`0002`, `0011`, `0018`).
- Hynitron CST3xx/CST9217 touch with malformed I2C frame filtering, PMIC EIC Power key, and rotary crown (`0004`, `0005`, `0008`).
- SC2721 FGU battery driver with IR-drop compensated `VOLTAGE_OCV` and charger status (`0007`, `0009`, `0012`).
- `sprd-sc9832e` cpufreq DVFS with dynamic MPLL power-down at 768 MHz (`0013`) and `sprd_r2p0_thermal` (`0015`).
- SC7A22 accelerometer with hardware step counter and AF6837 magnetometer over IIO (`0014`).
- Gating of 8 unused peripheral clocks and `pd_gpu` (`0017`, `0018`).
- Native Marlin2 WCN bootstrap, SIPC, Bluetooth HCI (`hci0`), and Wi-Fi (`wlan0`), including `dscr_rsvd` (32 B), connect IE order, and `add_key` layout fixes (`0019`, `0020`).
- Native SC9832E VBC + SC2721 ALSA speaker and microphone driver with +18 dB ADC0 digital boost (`0021`, `0022`).
- Integrated SharkLE GE2 GNSS driver (`/dev/sttygnss0`) over `sprd-mailbox` channel 6 and `sipc-gnss` (`0023`). Initial RF calibration runs before starting `btwf` (matching stock 4.14) and powers down right after to prevent Wi-Fi drops (`reason=3`).
- Clean-room SharkLE VSP stateful V4L2 H.264 decoder (`0024`), passing `48/48` `v4l2-compliance`, `14/14` exact MD5 matches vs software in `ffmpeg -c:v h264_v4l2m2m`, GStreamer `v4l2h264dec`, and `mpv --profile=fast`.

## Thermal core (`power_allocator` unbound governor Oops)

On `v125`, rewriting `power_allocator` to `/sys/class/thermal/thermal_zone1/policy` failed because `cpufreq-cpu0` had no Energy Model registered. After both bind attempts failed, `bind_previous_governor()` cleared `tz->governor`, yet `__thermal_zone_device_update()` fell back to `def_governor` through `thermal_get_tz_governor()` and invoked `power_allocator_manage()` with `tz->governor_data == NULL` (Oops at `power_allocator_manage+0x30`), wedging `temp` reads in D state; reading `policy` triggered a second Oops at `policy_show+0x24`. Patch `0026` registers the Energy Model in `sprd-sc9832e-cpufreq` (`dynamic-power-coefficient = <135>` on `cpu0..cpu3`) and checks `tz->governor` in `thermal_core.c` and `thermal_sysfs.c`.

## SharkLE deep sleep and `ai35g_wifi` Oops (`0027`)

- `drivers/misc/ai35g_wifi.c`: receiving management frames (`meta->type == 1`) during suspend/s2idle triggered a NULL Oops at `cfg80211_rx_mgmt_ext+0x44` because `wiphy->mgmt_stypes` was left NULL. Patch `0027` points `wiphy->mgmt_stypes` at a static zeroed table and guards `cfg80211_rx_mgmt()`.
- `drivers/media/platform/sprd/ai35g_vsp_drv.c`: `PD_MM_TOP` stayed powered on from boot even when `/dev/video0` was idle. `ai35g_vsp_probe()` now asserts `MASK_PD_MM_TOP_FORCE_SHUTDOWN` (`BIT(25)` at `0x402b001c`).
- `drivers/pmdomain/sprd/ai35g-sharkle-pm.c` and `arch/arm64/boot/dts/sprd/sc9832e-ai35g.dts`: adds `syscore` save/restore for `AP_AHB` (including `MERGE_S0_LPC` `0x00ac` and `M*/S*_LPC`), `AP_APB`, `AP_CLK`, `AON_APB`, and `INTC` (`W1S/W1C` for `AON_INTC_EN`), clock gating for `DSI`/`DISPC`/`VSP`/`GSP`/`OTG`/`DMA_PUB`/`UART1`/`MM`/`GPU`, and `arm,no-tick-in-suspend` on `/timer` so `rtc_resume()` keeps wall time synced to `sc2721-rtc`.
- In userspace, `ai35g-pmsys-load.py` loads `pm_sys` from `mmcblk0p31` after `ai35g-wcn-init.service`, enabling `AON_EB1 BIT(22)` and `AON_EB2 BIT(14)` for cold boots (confirmed after a Power-hold reboot: `sts=0x2`, `sp_dslp_ena=0x1`, `mem_sleep=deep`).

## DRM/DPU/DSI hang on rapid blank and `ap_deep=+1` resume (`0028`)

- `drivers/gpu/drm/sprd/sprd_drm.c`: lacked `.pm` (`SYSTEM_SLEEP_PM_OPS`). When `AP_SYS` powered off in `ap_deep=+1`, `DPU`/`DSI`/`DPHY` registers reset to zero (`DPU_SZ=0`, `DSI_RST=0`), triggering an endless `dpu wait for stop done` loop. Added `drm_mode_config_helper_suspend`/`resume`.
- `drivers/pmdomain/sprd/ai35g-sharkle-pm.c`: now saves/restores `AP_AHB+0x38`, `+0x40` (DPHY enable `0x3`, matching DW99 DTS), and `+0x50`. Without `+0x40`, the DPHY PLL failed to lock on resume (`PHY_STATUS=0x1f00` vs `0x1f12`).
- `drivers/gpu/drm/sprd/sprd_dpu.{c,h}`, `sprd_dsi.{c,h}`, and `panel-chipone-co5300.c`: wire `AP_AHB_RST` (`BIT(1)` DPU / `BIT(0)` DSI, matching DW99), serialize DSI transfers with `ctx->lock` (returning `-ENODEV` when off/in reset), clear `evt_stop` before `BIT_DPU_RUN`, use an uninterruptible 150 ms stop wait, and default `sleep_on_zero=false` (MCE keeps `dpms=On` when setting `brightness=0`; `0x28`/`0x10` now run cleanly in actual suspend).

## 6.3 FPS DPU regression and GPU mux/shadow bugs (`0029` and `0030`)

- `drivers/gpu/drm/sprd/sprd_dpu.c` (`0029`): with `dpu_wait_stop_done()` calling `wait_event_timeout()` (`TASK_UNINTERRUPTIBLE`, 150 ms) while the ISR kept calling `wake_up_interruptible_all()`, every EDPI frame timed out (~159 ms, 6.3 FPS). Switching both ISR wake calls to `wake_up_all()` restored 60.2 FPS post-`mem=deep`.
- `drivers/clk/sprd/sc9832e-clk.c` and `drivers/pmdomain/sprd/sc9832e-pd.c` (`0030`): `sprd_comp_determine_rate()` only scales the divider, keeping `gpu-clk` stuck on `twpll-384m` (`192/384 MHz`), while `sc9832e-pd.c` restored a stale `saved_val` (`0x12`) into `0x60100004` on `pd_gpu` power-on. Patch `0030` adds `sprd_gpu_comp_ops` (256 to 600 MHz via `gpll`) and restores the latest programmed register value.

## Upstream submission notes

Items 1-8 and the `tz->governor` guards in `thermal_core.c`/`thermal_sysfs.c` (`0026`) are small, self-contained fixes suitable for separate subsystem series (`mfd`, `pinctrl`, `gpio`, `drm/sprd`, `thermal`). Patch `0001` mixes fixes with board DTS and panel bring-up and should be split before posting to LKML.
