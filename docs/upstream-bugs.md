Português (BR) | [English](en/UPSTREAM-BUGS.md)

# Bugs e ajustes encontrados no Linux 7.4.0

Durante o port do Microwear ULTRA Ai 3 5G (`UNISOC SL8541E/SC9832E`, *sharkle*) para o Linux 7.4.0 mainline, apareceram bugs reais do kernel e peculiaridades de silício que ainda não foram enviados às listas upstream. Os patches completos estão em `patches/` (30 arquivos sobre a base `c912c0c963de`, licença GPL-2.0). Para a tabela patch a patch, veja [KERNEL-CHANGES.md](KERNEL-CHANGES.md).

## Bugs do Linux 7.4.0 corrigidos no bring-up

Esses oito itens estão em `patches/0001-ai35g-mainline-Linux-7.4.0-bring-up-for-Microwear-UL.patch`:

1. `drivers/mfd/sprd-sc27xx-spi.c`: `spi_read(..., 1)` lia apenas 1 byte em vez de `sizeof(u32)`, quebrando leituras de 32 bits do PMIC SC2721/SC2731 via ADI.
2. `drivers/pinctrl/sprd/pinctrl-sprd.c/.h`: o SoC *sharkle* exige `misc_pin_offset = 0x0420`. Sem isso, a configuração dos pinos MISC acessava o bloco errado.
3. `drivers/gpio/gpio-sprd.c`: `module_platform_driver_probe()` impedia o deferred probe do `40280000.gpio` enquanto `CLK_GPIO_EB` não estava pronto. Trocado por `module_platform_driver()`.
4. `drivers/gpu/drm/sprd/sprd_drm.c`: o compare padrão de componentes não casava `dpu_port` com `dpu@20800000`. Adicionado `sprd_component_compare_of()`.
5. `drivers/gpu/drm/sprd/sprd_dpu.c`: callbacks `.destroy` definidos junto com `drmm_universal_plane_alloc()` e `drmm_crtc_alloc_with_planes()` davam `-EINVAL` no 7.4.
6. `drivers/gpu/drm/sprd/sprd_drm.c`: faltava `.fbdev_probe = drm_fbdev_dma_driver_fbdev_probe` e a guarda `if (!drm || !drm->registered)` em `sprd_drm_shutdown()`.
7. `drivers/gpu/drm/sprd/sprd_dpu.{h,c}`: o `dpu-lite-r1p0` usa IDs de formato e bitfields diferentes da `r2p0` (`ARGB8888 = 0x02 << 4`, `RGB565 = 0x03 << 4`, `bit_update = BIT(5)`, `bit_if_edpi = BIT(2)`, `bit_rb_switch = BIT(15)`) e precisa de `ctx->regs->dpu_ctrl` em `run`/`stop`.
8. `drivers/gpu/drm/sprd/sprd_dsi.c`: `CMD_MODE_CFG` (`0x68`) não era configurado para `MIPI_DSI_MSG_USE_LPM`, e `RF_PHY_CLK_EN` era gravado em `PHY_CLK_LANE_LP_CTRL` (`0x74`) em vez de `PHY_INTERFACE_CTRL` (`0x78`).

## GPU Mali-T820 (Panfrost e Mesa)

No SC9832E, a Mali-T820 precisou de `HW_ISSUE_10649` em `hw_issues_t820` para ligar `JS_CONFIG_START_MMU` (patch `0003`). O AFBC em jobs multi-tile falha com `DATA_INVALID_FAULT`; em userspace o contorno é `PAN_MESA_DEBUG=noafbc`.

## USB MUSB (`sprd_musbhsdma`)

Durante o uso do ADB sobre FunctionFS, um canal DMA do MUSB podia escrever um cabeçalho em memória já liberada, gerando Oops no `adbd` dentro de `memcg_charge_kernel_stack`. O patch `0010` para o canal DMA de forma síncrona antes de completar e liberar o request. O patch `0017` adiciona callbacks de PM ao `musb_sprd`, e o `0018` ajusta o wakeup.

## Drivers adicionados para o aparelho

Fora as correções acima, a série em `patches/` traz o que faltava para rodar sem `libhybris` nem módulos vendor:

- Painel Chipone CO5300 em modo comando, com idle-mode AOD (`DCS 0x39/0x38`) e gating dinâmico de TE (`0002`, `0011`, `0018`).
- Touch Hynitron CST3xx/CST9217 com filtro para frames I2C malformados, botão Power por PMIC EIC e coroa rotativa (`0004`, `0005`, `0008`).
- Bateria SC2721 FGU com OCV compensado por queda IR (`VOLTAGE_OCV`) e status de carregador (`0007`, `0009`, `0012`).
- DVFS em `cpufreq` (`sprd-sc9832e`) com desligamento dinâmico do MPLL em 768 MHz (`0013`) e sensor térmico `sprd_r2p0_thermal` (`0015`).
- Acelerômetro SC7A22 com contador de passos por hardware e magnetômetro AF6837 via IIO (`0014`).
- Gating de 8 clocks periféricos ociosos e `pd_gpu` (`0017`, `0018`).
- Subsistema WCN Marlin2 nativo com bootstrap, SIPC, Bluetooth HCI (`hci0`) e Wi-Fi (`wlan0`), incluindo correção de `dscr_rsvd` (32 bytes), ordem de IEs de conexão e layout de `add_key` (`0019`, `0020`).
- Áudio ALSA nativo SC9832E VBC + SC2721 para alto-falante e microfone, com ganho digital de +18 dB no ADC0 (`0021`, `0022`).
- Driver GNSS integrado SharkLE GE2 (`/dev/sttygnss0`) usando `sprd-mailbox` canal 6 e `sipc-gnss` (`0023`). A calibração inicial de RF do GNSS roda antes de subir o `btwf` (mesma ordem do kernel stock 4.14) e o bloco é desligado logo em seguida, evitando queda do Wi-Fi (`reason=3`) por coexistência.
- Decoder de vídeo H.264 stateful V4L2 clean-room para o bloco VSP SharkLE (`0024`), validado com `v4l2-compliance` (`48/48`), `ffmpeg -c:v h264_v4l2m2m` (`14/14` hashes MD5 exatos contra software), GStreamer `v4l2h264dec` e `mpv --profile=fast`.

## Thermal core (`power_allocator` sem governor vinculado)

No `v125`, regravar `power_allocator` em `/sys/class/thermal/thermal_zone1/policy` falhou porque `cpufreq-cpu0` não tinha Energy Model registrado. Depois que os dois binds falharam, `bind_previous_governor()` zerou `tz->governor`, mas `__thermal_zone_device_update()` caiu em `def_governor` via `thermal_get_tz_governor()` e chamou `power_allocator_manage()` com `tz->governor_data == NULL` (Oops em `power_allocator_manage+0x30`), travando a leitura de `temp` em estado D; ler `policy` em seguida disparou um segundo Oops em `policy_show+0x24`. O patch `0026` registra o Energy Model em `sprd-sc9832e-cpufreq` (`dynamic-power-coefficient = <135>` em `cpu0..cpu3`) e checa `tz->governor` em `thermal_core.c` e `thermal_sysfs.c`.

## Deep sleep SharkLE e Oops em `ai35g_wifi` (`0027`)

- `drivers/misc/ai35g_wifi.c`: ao receber frames de gerenciamento (`meta->type == 1`) durante suspend/s2idle, `cfg80211_rx_mgmt_ext+0x44` deu Oops por ponteiro nulo porque `wiphy->mgmt_stypes` não era inicializado. O patch `0027` aponta `wiphy->mgmt_stypes` para uma tabela estática zerada e protege a chamada de `cfg80211_rx_mgmt()`.
- `drivers/media/platform/sprd/ai35g_vsp_drv.c`: `PD_MM_TOP` ficava ligado desde o boot mesmo sem uso do `/dev/video0`. Agora `ai35g_vsp_probe()` força `MASK_PD_MM_TOP_FORCE_SHUTDOWN` (`BIT(25)` em `0x402b001c`).
- `drivers/pmdomain/sprd/ai35g-sharkle-pm.c` e `arch/arm64/boot/dts/sprd/sc9832e-ai35g.dts`: adiciona save/restore via `syscore` para `AP_AHB` (incluindo `MERGE_S0_LPC` `0x00ac` e `M*/S*_LPC`), `AP_APB`, `AP_CLK`, `AON_APB` e `INTC` (`W1S/W1C` em `AON_INTC_EN`), gating de `DSI`/`DISPC`/`VSP`/`GSP`/`OTG`/`DMA_PUB`/`UART1`/`MM`/`GPU` e `arm,no-tick-in-suspend` no `/timer` para o `rtc_resume()` manter o relógio alinhado ao `sc2721-rtc`.
- Em userspace, `ai35g-pmsys-load.py` carrega `pm_sys` da partição local (`mmcblk0p31`) após `ai35g-wcn-init.service`, garantindo `AON_EB1 BIT(22)` e `AON_EB2 BIT(14)` para boot a frio (confirmado após reboot pelo botão Power: `sts=0x2`, `sp_dslp_ena=0x1`, `mem_sleep=deep`).

## DRM/DPU/DSI em blank rápido e volta de `ap_deep=+1` (`0028`)

- `drivers/gpu/drm/sprd/sprd_drm.c`: não tinha `.pm` (`SYSTEM_SLEEP_PM_OPS`). Quando `AP_SYS` desligava em `ap_deep=+1`, `DPU`, `DSI` e `DPHY` zeravam (`DPU_SZ=0`, `DSI_RST=0`), gerando loop de `dpu wait for stop done`. Adicionado `drm_mode_config_helper_suspend`/`resume`.
- `drivers/pmdomain/sprd/ai35g-sharkle-pm.c`: passou a salvar/restaurar `AP_AHB+0x38`, `+0x40` (enable da DPHY `0x3`, igual ao DTS do DW99) e `+0x50`. Sem `+0x40`, o PLL da DPHY falhava em travar na volta (`PHY_STATUS=0x1f00` vs `0x1f12`).
- `drivers/gpu/drm/sprd/sprd_dpu.{c,h}`, `sprd_dsi.{c,h}` e `panel-chipone-co5300.c`: liga `AP_AHB_RST` (`BIT(1)` DPU / `BIT(0)` DSI, igual ao DW99), serializa transferências DSI com `ctx->lock` (retornando `-ENODEV` se desligado/em reset), limpa `evt_stop` antes de `BIT_DPU_RUN`, usa espera não-interruptível de 150 ms e muda o padrão de `sleep_on_zero` para `false` (`mce` mantém `dpms=On` ao escrever `brightness=0`; `0x28`/`0x10` agora rodam limpos no suspend real).

## Regressão de 6,3 FPS no DPU e mux/shadow da GPU (`0029` e `0030`)

- `drivers/gpu/drm/sprd/sprd_dpu.c` (`0029`): com `dpu_wait_stop_done()` em `wait_event_timeout()` (`TASK_UNINTERRUPTIBLE`, 150 ms) e o ISR ainda chamando `wake_up_interruptible_all()`, todo frame EDPI expirava o timer inteiro (~159 ms, 6,3 FPS). Trocar para `wake_up_all()` resolveu na hora (60,2 FPS pós-`mem=deep`).
- `drivers/clk/sprd/sc9832e-clk.c` e `drivers/pmdomain/sprd/sc9832e-pd.c` (`0030`): `sprd_comp_determine_rate()` só ajusta o divisor e deixa `gpu-clk` travado em `twpll-384m` (`192/384 MHz`), enquanto `sc9832e-pd.c` regravava um `saved_val` velho (`0x12`) no `0x60100004` ao ligar `pd_gpu`. O `0030` adiciona `sprd_gpu_comp_ops` (256 a 600 MHz via `gpll`) e restaura o último valor programado.

## Para envio upstream

Os itens 1 a 8 e as guardas de `tz->governor` em `thermal_core.c`/`thermal_sysfs.c` (`0026`) são pequenos e podem virar séries separadas por subsistema (`mfd`, `pinctrl`, `gpio`, `drm/sprd`, `thermal`). O patch `0001` mistura correções e bring-up de placa/DTS/painel, então antes de enviar às listas oficiais vale fatiá-lo em commits menores.
