Português (BR) | [English](en/KERNEL-CHANGES.md)

# Modificações no Linux 7.4.0 mainline

Este documento detalha tudo o que muda em relação ao kernel Linux 7.4.0 oficial (commit base `c912c0c963de`) para rodar no Microwear ULTRA Ai 3 5G (`UNISOC SL8541E / SC9832E`, *sharkle*). A série completa fica em `patches/` com 30 patches e um fragmento de configuração (`patches/ai35g-dw99-opt.fragment`).

Para os bugs do código oficial candidatos a envio às listas do kernel, veja também [upstream-bugs.md](upstream-bugs.md).

## Como aplicar os patches

Os patches `0001` a `0026` estão em formato `git format-patch` (os cabeçalhos antigos mantêm `[PATCH XX/23]` apenas por ordem histórica de geração). Os patches `0027` a `0030` foram gerados com `diff -uN`, então aplicam melhor com `patch -p1`:

```sh
git checkout c912c0c963de
git am patches/000*.patch patches/001*.patch patches/002[0-6]*.patch
patch -p1 < patches/0027-ai35g-deep-sleep-pmsys-and-wifi-mgmt-fix.patch
patch -p1 < patches/0028-ai35g-fix-dpu-dsi-hang-and-apahb-reset.patch
patch -p1 < patches/0029-ai35g-fix-dpu-wake-up-all-60fps.patch
patch -p1 < patches/0030-ai35g-gpu-clk-mux-pd-shadow-and-dsi-log.patch
```

O fragmento [patches/ai35g-dw99-opt.fragment](../patches/ai35g-dw99-opt.fragment) documenta as opções de `Kconfig` derivadas da comparação com o kernel 4.14.133 do relógio DW99.

## Visão geral dos 30 patches

| # | Patch | Área / arquivos principais | Resumo técnico |
|---|---|---|---|
| 0001 | [0001-ai35g-mainline-Linux-7.4.0-bring-up-for-Microwear-UL.patch](../patches/0001-ai35g-mainline-Linux-7.4.0-bring-up-for-Microwear-UL.patch) | 49 arquivos (`arch/arm64/boot/dts/sprd/*`, `clk/sprd`, `pinctrl/sprd`, `gpio-sprd`, `mfd/sprd-sc27xx-spi`, `regulator/sc2721`, `rtc`, `usb/musb`, `drm/sprd`, `panel-chipone-co5300`, `panfrost`) | Bring-up inicial do SC9832E/sharkle, DTS da placa, defconfigs enxutas, 8 correções mainline (detalhadas abaixo), DPU `lite-r1p0`, DSI `r1p0`, DPHY megacores e painel CO5300 em modo comando |
| 0002 | [0002-drm-sprd-fix-CO5300-panel-init-HS-init-data-sleep-in.patch](../patches/0002-drm-sprd-fix-CO5300-panel-init-HS-init-data-sleep-in.patch) | `panel-chipone-co5300.c`, `megacores_pll.c`, `sprd_dsi.c` | Ajuste de init HS e sequência de sleep-in do painel CO5300 |
| 0003 | [0003-drm-panfrost-enable-JS_CONFIG_START_MMU-on-Mali-T820.patch](../patches/0003-drm-panfrost-enable-JS_CONFIG_START_MMU-on-Mali-T820.patch) | `panfrost_issues.h` | Inclui `HW_ISSUE_10649` em `hw_issues_t820` para habilitar `JS_CONFIG_START_MMU` na Mali-T820 |
| 0004 | [0004-ai35g-enable-Hynitron-CST3xx-touchscreen-and-PMIC-EI.patch](../patches/0004-ai35g-enable-Hynitron-CST3xx-touchscreen-and-PMIC-EI.patch) | `ai35g_hyn_ts.c`, `gpio-pmic-eic-sprd.c`, DTS | Touch capacitivo Hynitron CST3xx/CST9217 (5 pontos, `i2c-3`, `0x5a`) e botão Power via EIC do PMIC |
| 0005 | [0005-ai35g-add-rotary-encoder-crown-input.patch](../patches/0005-ai35g-add-rotary-encoder-crown-input.patch) | `sc9832e-ai35g.dts` | Nó `rotary-encoder` para a coroa giratória lateral |
| 0006 | [0006-usb-musb-sprd-drop-IRQ-debug-counters.patch](../patches/0006-usb-musb-sprd-drop-IRQ-debug-counters.patch) | `musb_sprd.c` | Remove contadores temporários de depuração de IRQ |
| 0007 | [0007-power-supply-add-minimal-SC2721-FGU-battery-driver-f.patch](../patches/0007-power-supply-add-minimal-SC2721-FGU-battery-driver-f.patch) | `sc2721_battery.c`, `sprd-sc27xx-spi.c`, DTS | Driver inicial de bateria SC2721 FGU em `power_supply` |
| 0008 | [0008-input-touchscreen-ai35g_hyn_ts-ignore-malformed-fram.patch](../patches/0008-input-touchscreen-ai35g_hyn_ts-ignore-malformed-fram.patch) | `ai35g_hyn_ts.c` | Descarta frames I2C malformados em vez de injetar toques fantasma |
| 0009 | [0009-power-supply-sc2721_battery-report-charger-status.patch](../patches/0009-power-supply-sc2721_battery-report-charger-status.patch) | `sc2721_battery.c` | Expõe estado de carregamento e presença do carregador |
| 0010 | [0010-usb-musb-sprd-synchronously-stop-DMA-channel-before-.patch](../patches/0010-usb-musb-sprd-synchronously-stop-DMA-channel-before-.patch) | `sprd_musbhsdma.c` | Para o canal DMA de forma síncrona antes de completar/liberar o request (corrige Oops no `adbd`) |
| 0011 | [0011-drm-sprd-co5300-idle-mode-AOD-DCS-0x39-0x38-and-dyna.patch](../patches/0011-drm-sprd-co5300-idle-mode-AOD-DCS-0x39-0x38-and-dyna.patch) | `panel-chipone-co5300.c`, `sprd_dpu.c` | Idle-mode AOD com comandos `DCS 0x39/0x38` e gating dinâmico do sinal TE |
| 0012 | [0012-power-supply-sc2721_battery-IR-drop-OCV-compensation.patch](../patches/0012-power-supply-sc2721_battery-IR-drop-OCV-compensation.patch) | `sc2721_battery.c` | Compensação de queda IR no cálculo de `VOLTAGE_OCV` |
| 0013 | [0013-cpufreq-sprd-sc9832e-enable-DVFS-and-dynamic-MPLL-po.patch](../patches/0013-cpufreq-sprd-sc9832e-enable-DVFS-and-dynamic-MPLL-po.patch) | `sprd-sc9832e-cpufreq.c`, `pll.c`, `sc9832e-clk.c`, `cpufreq-dt-platdev.c` | DVFS para os 4 Cortex-A53 e desligamento dinâmico do MPLL em 768 MHz |
| 0014 | [0014-iio-ai35g-add-SC7A22-hardware-step-counter-and-AF683.patch](../patches/0014-iio-ai35g-add-SC7A22-hardware-step-counter-and-AF683.patch) | `drivers/iio/accel/ai35g_sc7a22.c`, `drivers/iio/magnetometer/ai35g_af6837.c` | Drivers IIO do acelerômetro SC7A22 (com contador de passos por hardware) e magnetômetro AF6837 |
| 0015 | [0015-thermal-sprd_r2p0_thermal-add-SC9832E-r2p0-thermal-s.patch](../patches/0015-thermal-sprd_r2p0_thermal-add-SC9832E-r2p0-thermal-s.patch) | `drivers/thermal/sprd_r2p0_thermal.c` | Driver do sensor térmico `r2p0` do SC9832E |
| 0016 | [0016-ai35g-dts-sensors-thermal-cpufreq-drop-ignore_unused.patch](../patches/0016-ai35g-dts-sensors-thermal-cpufreq-drop-ignore_unused.patch) | DTS (`sc9832e.dtsi`, `sc9832e-ai35g.dts`), `ai35g_hyn_ts.c`, `musb_*` | Liga nós de sensores, thermal e cpufreq no DTS e remove `clk_ignore_unused` |
| 0017 | [0017-ai35g-gate-8-unused-peripheral-clocks-and-add-musb_s.patch](../patches/0017-ai35g-gate-8-unused-peripheral-clocks-and-add-musb_s.patch) | `sc9832e-clk.c`, `musb_sprd.c` | Desliga 8 clocks de periféricos não usados e adiciona callbacks de PM no `musb_sprd` |
| 0018 | [0018-ai35g-power-savings-pd_gpu-gating-MUSB-wakeup-touch-.patch](../patches/0018-ai35g-power-savings-pd_gpu-gating-MUSB-wakeup-touch-.patch) | `sc9832e-pd.c`, `panfrost_drv.c`, `panel-chipone-co5300.c`, `ai35g_hyn_ts.c`, `musb_*` | Power-gating de `pd_gpu`, wakeup do MUSB e redução de consumo em touch/display |
| 0019 | [0019-ai35g-native-Marlin2-WCN-bootstrap-SIPC-Bluetooth-HC.patch](../patches/0019-ai35g-native-Marlin2-WCN-bootstrap-SIPC-Bluetooth-HC.patch) | `ai35g_wcn_boot.c`, `ai35g_wcn_sipc.c`, `ai35g_bt_hci.c`, `ai35g_wifi.c`, DTS | Subsistema WCN Marlin2 nativo com bootstrap, transporte SIPC, HCI (`hci0`) e interface Wi-Fi (`wlan0`) |
| 0020 | [0020-ai35g-fix-Marlin2-Wi-Fi-TX-dscr_rsvd-32-B-connect-IE.patch](../patches/0020-ai35g-fix-Marlin2-Wi-Fi-TX-dscr_rsvd-32-B-connect-IE.patch) | `ai35g_wifi.c` | Reserva de 32 B (`dscr_rsvd`) no TX (42 B antes do cabeçalho Ethernet), ordem de IEs no connect e layout de `add_key` obtidos de `sprdwl_ng.ko` |
| 0021 | [0021-ai35g-add-native-SC9832E-VBC-SC2721-ALSA-speaker-and.patch](../patches/0021-ai35g-add-native-SC9832E-VBC-SC2721-ALSA-speaker-and.patch) | `sound/drivers/ai35g-audio.c`, `sprd-sc27xx-spi.c`, DTS | Áudio ALSA nativo SC9832E VBC + SC2721 (alto-falante mono e captura de microfone) |
| 0022 | [0022-ai35g-add-VBC-ADC0-digital-mic-boost-18-dB-and-widen.patch](../patches/0022-ai35g-add-VBC-ADC0-digital-mic-boost-18-dB-and-widen.patch) | `sound/drivers/ai35g-audio.c` | Ganho digital de +18 dB no ADC0 do microfone e folga na guarda de ponteiro DMA |
| 0023 | [0023-ai35g-add-SharkLE-GE2-GNSS-driver-dev-sttygnss0-and-.patch](../patches/0023-ai35g-add-SharkLE-GE2-GNSS-driver-dev-sttygnss0-and-.patch) | `ai35g_gnss.c`, `ai35g_wcn_boot.c`, `ai35g_wcn.h`, DTS | Driver GNSS SharkLE GE2 em `/dev/sttygnss0` (mailbox canal 6 / `sipc-gnss`), calibração RF antes do `btwf` e controle de `vddsim2` |
| 0024 | [0024-ai35g-add-clean-room-SharkLE-VSP-V4L2-stateful-H.264.patch](../patches/0024-ai35g-add-clean-room-SharkLE-VSP-V4L2-stateful-H.264.patch) | `drivers/media/platform/sprd/ai35g_vsp*.{c,h}`, DTS, `ai35g.config` | Decoder H.264 stateful V4L2 clean-room para o bloco VSP SharkLE (3.964 linhas em 11 arquivos) |
| 0025 | [0025-ai35g-dw99-optimizations.patch](../patches/0025-ai35g-dw99-optimizations.patch) | `sc9832e.dtsi`, `sc9832e-ai35g.dts`, `sprd-efuse.c`, `sprd-sc9832e-cpufreq.c`, IIO | Latências de `core-pd` (`100/700/2500 us`), eMMC HS400 Enhanced Strobe, `sprd-efuse` somente leitura, `transition_latency=500 us`, cache IIO e trips térmicos `70/85/110 C` |
| 0026 | [0026-ai35g-thermal-em-and-null-gov-guards.patch](../patches/0026-ai35g-thermal-em-and-null-gov-guards.patch) | `sc9832e-ai35g.dts`, `sprd-sc9832e-cpufreq.c`, `thermal_core.c`, `thermal_sysfs.c` | Energy Model de CPU (`dynamic-power-coefficient = <135>`) e guardas contra `tz->governor == NULL` |
| 0027 | [0027-ai35g-deep-sleep-pmsys-and-wifi-mgmt-fix.patch](../patches/0027-ai35g-deep-sleep-pmsys-and-wifi-mgmt-fix.patch) | `ai35g-sharkle-pm.c`, `ai35g_vsp_drv.c`, `ai35g_wifi.c`, DTS, `Makefile` | Save/restore `syscore` para deep sleep SharkLE, `arm,no-tick-in-suspend` no `/timer`, desligamento de `PD_MM_TOP` no probe do VSP e correção de `wiphy->mgmt_stypes` |
| 0028 | [0028-ai35g-fix-dpu-dsi-hang-and-apahb-reset.patch](../patches/0028-ai35g-fix-dpu-dsi-hang-and-apahb-reset.patch) | `sprd_drm.c`, `sprd_dpu.{c,h}`, `sprd_dsi.{c,h}`, `panel-chipone-co5300.c`, `ai35g-sharkle-pm.c`, DTS | Suspend/resume DRM (`drm_mode_config_helper_suspend`/`resume`), save/restore de `AP_AHB+0x38/+0x40/+0x50` (enable DPHY `0x3`), resets `AP_AHB_RST` (`BIT(1)` DPU / `BIT(0)` DSI iguais ao DW99), `mutex` no DSI, rejeição `-ENODEV` com DSI desligado e `sleep_on_zero=false` |
| 0029 | [0029-ai35g-fix-dpu-wake-up-all-60fps.patch](../patches/0029-ai35g-fix-dpu-wake-up-all-60fps.patch) | `drivers/gpu/drm/sprd/sprd_dpu.c` | Troca `wake_up_interruptible_all()` por `wake_up_all()` no ISR do DPU para acordar `wait_event_timeout()` (`TASK_UNINTERRUPTIBLE`) do `0028`; corrige a regressão de 6,3 FPS para 60,2 FPS |
| 0030 | [0030-ai35g-gpu-clk-mux-pd-shadow-and-dsi-log.patch](../patches/0030-ai35g-gpu-clk-mux-pd-shadow-and-dsi-log.patch) | `sc9832e-clk.c`, `sc9832e-pd.c`, `sprd_dsi.c` | Adiciona `sprd_gpu_comp_ops` com mux entre os 5 parents da GPU (`256/307,2/384/512/600 MHz` via `gpll`), restaura `sprd_sc9832e_gpu_clk_cfg` no `pd_gpu` em vez de `saved_val` velho e reduz o `pr_info` inicial de `sprd_dsi_dump_regs()` para `pr_debug` |

## Correções no código mainline do Linux 7.4.0

Separadas dos drivers específicos da placa, estas correções mexem em código existente do kernel:

- `drivers/mfd/sprd-sc27xx-spi.c` (`0001`): `spi_read(..., 1)` lia 1 byte em vez de `sizeof(u32)`, quebrando registradores de 32 bits do SC2721/SC2731 via ADI.
- `drivers/pinctrl/sprd/pinctrl-sprd.{c,h}` (`0001`): adiciona `misc_pin_offset = 0x0420` exigido pelo *sharkle*.
- `drivers/gpio/gpio-sprd.c` (`0001`): troca `module_platform_driver_probe()` por `module_platform_driver()` para liberar deferred probe enquanto `CLK_GPIO_EB` não sobe.
- `drivers/gpu/drm/sprd/sprd_drm.c` (`0001`): adiciona `sprd_component_compare_of()`, `.fbdev_probe = drm_fbdev_dma_driver_fbdev_probe` e guarda `if (!drm || !drm->registered)` em `sprd_drm_shutdown()`.
- `drivers/gpu/drm/sprd/sprd_dpu.{c,h}` (`0001`): suporte real a `dpu-lite-r1p0` (IDs de formato `ARGB8888`/`RGB565`, `bit_update`, `bit_if_edpi`, `bit_rb_switch`, alpha por layer sem combo alpha) e remoção dos callbacks `.destroy` conflitantes com `drmm_*`.
- `drivers/gpu/drm/sprd/sprd_dsi.c` (`0001`): ativa `CMD_MODE_CFG` (`0x68`) para `MIPI_DSI_MSG_USE_LPM` e corrige `RF_PHY_CLK_EN` para `PHY_INTERFACE_CTRL` (`0x78`).
- `drivers/gpu/drm/panfrost/panfrost_issues.h` (`0003`): ativa `HW_ISSUE_10649` (`JS_CONFIG_START_MMU`) na Mali-T820.
- `drivers/usb/musb/sprd_musbhsdma.c` (`0010`): para o canal DMA antes de completar o request, evitando escrita em memória já liberada.
- `drivers/thermal/thermal_core.c` e `drivers/thermal/thermal_sysfs.c` (`0026`): evita Oops quando `tz->governor` fica nulo após falha de bind do `power_allocator`.

## Drivers criados para o hardware

Nenhum depende de `libhybris` nem de módulos proprietários compilados contra kernel 4.x:

- Painel e GPU (`0001`, `0002`, `0011`, `0018`): Chipone CO5300 em modo comando (412x502 @ 60 Hz) com `DCS 0x39/0x38` para AOD em idle-mode e gating de TE. Na inicialização, lê `DCS 0x0a` (`0x9c`) para validar o link DSI.
- Touch, botões e bateria (`0004`, `0005`, `0007`, `0008`, `0009`, `0012`): Hynitron CST3xx/CST9217 com filtro de frames ruins, Power key via EIC, coroa rotativa e SC2721 FGU com compensação de queda IR no `VOLTAGE_OCV`.
- CPU, sensores e térmico (`0013`, `0014`, `0015`, `0025`, `0026`): `sprd-sc9832e-cpufreq` desliga o MPLL em 768 MHz e registra o Energy Model; `ai35g_sc7a22` (acelerômetro com passo em hardware e cache de 35 ms), `ai35g_af6837` (magnetômetro com cache de 15 ms) e `sprd_r2p0_thermal`.
- Conectividade Marlin2 e GNSS (`0019`, `0020`, `0023`, `0027`): `ai35g_wcn_boot`, `ai35g_wcn_sipc`, `ai35g_bt_hci`, `ai35g_wifi` e `ai35g_gnss`. No `0020`, os offsets de TX (`dscr_rsvd` de 32 B + 2 B após `wcn_data_hdr`), a ordem de IEs de associação e o layout de `add_key` vieram de inspeção direta do `sprdwl_ng.ko` original. No `0023`, a calibração de RF do GNSS roda antes de subir o `btwf` para evitar queda de Wi-Fi (`reason=3`). No `0027`, `wiphy->mgmt_stypes` aponta para uma tabela estática zerada, corrigindo o Oops em `cfg80211_rx_mgmt_ext+0x44`.
- Áudio (`0021`, `0022`): `sound/drivers/ai35g-audio.c` controla VBC + SC2721 em ALSA puro, com boost digital de +18 dB no ADC0.
- Vídeo VSP (`0024`): decoder H.264 stateful V4L2 (`ai35g_vsp.h`, `ai35g_vsp_drv.c`, `ai35g_vsp_hw.c`, `ai35g_vsp_h264.c`, `ai35g_vsp_cabac.c`). Validado com `48/48` no `v4l2-compliance`, `14/14` hashes MD5 iguais ao software no `ffmpeg -c:v h264_v4l2m2m`, GStreamer `v4l2h264dec` e `mpv` até 720p sem drops.

## Ajustes inspirados no DW99 (`0025` e `ai35g-dw99-opt.fragment`)

A partir do `boot.img` de referência do DW99 (mesmo SoC SL8541E, Linux 4.14.133), entraram as otimizações que fazem sentido num smartwatch com 1,78 GiB de RAM:

- eMMC: `mmc-hs400-1_8v` e `mmc-hs400-enhanced-strobe` levaram a leitura sequencial do Samsung `QE13MB` para `265 MB/s`.
- Efuse somente leitura: `sprd,sc9832e-efuse` em `0x40240000` (`blk_offset=36`, `blk_nums=10`, `blk_double=true`), limpando `ERR_FLAG` antes da leitura como exige o SharkLE `r6p0`. No hardware de teste o bloco `0x27` retornou `0x20000400` (`BIN 4, low_volt=1`), confirmando que as OPPs `4-1-65` estão dentro da faixa segura do silício.
- Latência de idle: `core-pd` caiu de `1000/500 us` para `100/700 us` (`min-residency-us = 2500`). O fragmento liga `CONFIG_CPU_IDLE_GOV_TEO=y`, mas nos testes em hardware o governor `menu` manteve cerca de 85 a 88% de residência ociosa contra ~27% no `teo`, então o runtime permanece com `menu`.
- `Kconfig`: `CONFIG_HZ_100=y`, `ZRAM` LZ4, `PSI`, `LRU_GEN`, `ARM64_ERRATUM_843419`, `CRYPTO_CRC32`/`CRC32C` e remoção de `THP`, `KSM`, `NUMA`, `SCHED_SMT`, `SVE`, `KEXEC`, `DEBUG_MEMORY_INIT`, `MEMTEST`, `RCU_TRACE` e `CORESIGHT_CPU_DEBUG`.
- Thermal: `sustainable-power = <1000>` e trips em `70/85/110 C`. No `0026`, `dynamic-power-coefficient = <135>` em `cpu0..cpu3` permitiu registrar o Energy Model e evitar a falha de re-bind do `power_allocator`.

## Deep sleep SharkLE, DPU/DSI, GPU e loader `pm_sys` (`0027` a `0030`)

Os patches `0027` e `0028` fecham o suspend em `mem=deep` usando a sequência de registradores observada no `sml.img` (BL31 `plat/sprd/sharkle/pm.c`), no `pm-sharkle.c` do kernel stock 4.4.83 e no `boot.img` do DW99:

- `drivers/pmdomain/sprd/ai35g-sharkle-pm.c`: registra `syscore_ops` para salvar e restaurar `AP_AHB` (incluindo `0x0038`, `0x0040` do enable da DPHY `0x3`, `0x0050`, `MERGE_S0_LPC` `0x00ac` e `M*/S*_LPC`), `AP_APB`, `AP_CLK`, `AON_APB` e `INTC` (usando aliases `W1S`/`W1C` em `AON_INTC_EN`). Fecha clocks de `DSI`, `DISPC`, `VSP`, `GSP`, `OTG`, `DMA_PUB`, `UART1`, `MM` e `GPU` antes do `wfi`. O parâmetro `debug_log` vem desligado por padrão.
- `drivers/gpu/drm/sprd/sprd_drm.c`, `sprd_dpu.{c,h}`, `sprd_dsi.{c,h}` e `panel-chipone-co5300.c` (`0028`): adiciona `SYSTEM_SLEEP_PM_OPS` (`drm_mode_config_helper_suspend`/`resume`) para colocar o painel em `0x28`/`0x10` antes do corte de energia do `AP_SYS` e restaurar DPU, DSI, DPHY PLL e CO5300 na volta; liga `AP_AHB_RST` (`0x04 BIT(1)` DPU e `BIT(0)` DSI, igual ao DTS do DW99); serializa `sprd_dsi_host_transfer()` com `ctx->lock` (devolvendo `-ENODEV` quando o DSI está desligado); limpa `evt_stop` antes de `BIT_DPU_RUN`; troca a espera de parada para não-interruptível (150 ms) com reset; e define `sleep_on_zero=false` porque o `mce` mantém `dpms=On` ao escrever `brightness=0` (mandar `0x28`/`0x10` fora do suspend matava o sinal TE).
- `drivers/media/platform/sprd/ai35g_vsp_drv.c`: aplica `MASK_PD_MM_TOP_FORCE_SHUTDOWN` (`BIT(25)` em `0x402b001c`) logo após o probe, deixando `PD_MM_TOP` desligado até alguém abrir `/dev/video0`.
- `arch/arm64/boot/dts/sprd/sc9832e-ai35g.dts`: adiciona `arm,no-tick-in-suspend` ao nó `/timer`. Como o contador de 26 MHz para em `deep`, essa propriedade instrui o `rtc_resume()` a somar o tempo decorrido lido do `sc2721-rtc`.
- `drivers/gpu/drm/sprd/sprd_dpu.c` (`0029`): o patch `0028` mudou `dpu_wait_stop_done()` para `wait_event_timeout()` (`TASK_UNINTERRUPTIBLE`, 150 ms), mas o ISR continuou chamando `wake_up_interruptible_all(&ctx->wait_queue)`. Cada frame EDPI ficava preso no timer inteiro (~159 ms em `HZ=100`, 6,3 FPS). Trocar as duas chamadas no ISR (`BIT_DPU_INT_UPDATE_DONE` e `BIT_DPU_INT_DONE`) por `wake_up_all()` trouxe o display de volta para 60,2 FPS.
- `drivers/clk/sprd/sc9832e-clk.c`, `drivers/pmdomain/sprd/sc9832e-pd.c` e `drivers/gpu/drm/sprd/sprd_dsi.c` (`0030`): `sprd_comp_determine_rate()` só chama `divider_determine_rate()`, então `gpu-clk` ficava preso em `twpll-384m` (`192/384 MHz`). O `sprd_gpu_comp_ops` passa a selecionar os 5 parents (`twpll-256m`, `twpll-307m2`, `twpll-384m`, `twpll-512m` e `gpll` em 600 MHz; `opp-680000000` limita em 600 MHz sem relock de PLL) e grava o último valor em `sprd_sc9832e_gpu_clk_cfg`. No `sc9832e-pd.c`, o `power_on` restaura esse valor atualizado no lugar do `saved_val` obsoleto em `0x60100004`. O `sprd_dsi_dump_regs()` trocou o cabeçalho `pr_info` por `pr_debug` (o `print_hex_dump` interno ainda usa `KERN_INFO` e será ajustado para `KERN_DEBUG` numa próxima revisão).
- `ai35g-powerd`: removida a escrita de `s2idle` em `/sys/power/mem_sleep` durante o boot (havia corrida com o `ai35g-pmsys-load.service`; o `mem_sleep_default=s2idle` na linha de comando do kernel já cobre o período antes do `pm_sys`) e reescrito para modo orientado a eventos (`inotify` + `poll` no `dconf` e `Condvar` ligada ao `display_status_ind` do MCE, zerando os wakeups ociosos). Aplica também `auto-screen-off` e `screen-timeout` configurados em Settings -> Display direto no MCE.
- Userspace (`yocto/meta-ai35g/recipes-core/ai35g-daemons/files/ai35g-pmsys-load.py` e `ai35g-wcn-init.service`): além de carregar o Cortex-M4 `pm_sys` de `/dev/disk/by-partlabel/pm_sys` (antes do rodapé `AVB0`, habilitando `AON_EB1 BIT(22)` e `AON_EB2 BIT(14)` e trocando `/sys/power/mem_sleep` para `deep` quando `cm4_sts & 2` e `sp_dslp_ena & 1`), envia `AT+ARMLOG=0` e `AT+LOGLEVEL=0` via SIPC `CH_PIPE` (`bufid=5`) em todo boot ou reinício do WCN. Sem isso, o `wcnmodem.bin` sobe com `+ARMLOG: 1` e despeja 2 KiB a cada ~2,5 s via mailbox IRQ 101, acordando o AP continuamente e travando `pub_deep`.

Resultado real medido no `v138 #15` (release `v2026.12.30-k7.4-v138`): boot a frio manteve `mem_sleep=s2idle [deep]`, zero unidades em falha e `Marlin2 ARMLOG=0, LOGLEVEL=0 verified`. O `gpu-clk` alternou entre `256 MHz` (`twpll-256m`, `reg0x4=0x0`), `384 MHz` (`twpll-384m`, `reg0x4=0x2`), `512 MHz` (`twpll-512m`, `reg0x4=0x3`) e `600 MHz` (`gpll`, `gpll_gate=0x1`) antes e depois do suspend. 10 ciclos rápidos (0,25 s) de apagar/acender a tela em `600 MHz` passaram sem erros (`103,8 DPU IRQ/s`, `89,1 GPU IRQ/s`), e o `drmModePageFlip` pós-sleep cravou `avg=16,60 ms` (`60,2 FPS`, min `16,45 ms`, max `16,76 ms`). Com `AT+ARMLOG=0` ativo, o `CH_LOG` e as IRQs da mailbox (`24`/`25`) caíram para zero em 5 s, o Marlin2 ficou em `cp2_sleep_status=0x5a5b5c5d` e o `mem=deep` com alarme RTC de 8 s dormiu o ciclo completo (`d_rtc=9 s`, `ap_deep=+1`, `pub_deep=+1`, `sts=0x00600006`, wake exclusivo do RTC `aon_msk=0x00040000`) com WCN e Bluetooth ligados. Falta ainda medir o consumo de bateria fora do cabo USB em longos períodos de standby.

## Referências

- Linux kernel 7.4.0 mainline, commit base `c912c0c963de`
- [AsteroidOS](https://asteroidos.org/) (`wrynose`, Qt `6.11.3`) e Mesa `26.0.5` (Panfrost)
- API Linux V4L2 Memory-to-Memory stateful decoder (`Documentation/userspace-api/media/v4l/dev-decoder.rst`)
- Camada BSP local: [yocto/README.md](../yocto/README.md) e `yocto/meta-ai35g/`
- Scripts de empacotamento e extração: `scripts/pack_k74.py`, `scripts/ai35g-extract-fw.sh`, `scripts/force-twrp.sh`
