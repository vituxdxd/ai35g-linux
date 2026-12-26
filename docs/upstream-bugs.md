# Bugs e ajustes encontrados no Linux 7.4.0

Durante o port do Microwear ULTRA Ai 3 5G (UNISOC SL8541E/SC9832E, *sharkle*) para o Linux 7.4.0 mainline, apareceram alguns bugs reais do kernel e particularidades do hardware que ainda não foram enviados às listas upstream. Os patches completos estão em `patches/` (23 commits sobre a base `c912c0c963de`, licença GPL-2.0).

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

No SC9832E, o Mali-T820 precisou de `HW_ISSUE_10649` em `hw_issues_t820` para ligar `JS_CONFIG_START_MMU` (patch `0003`). O AFBC em jobs multi-tile falha com `DATA_INVALID_FAULT`; em userspace o workaround é `PAN_MESA_DEBUG=noafbc`.

Ao rodar o Servo 0.9.0 em cima do Panfrost no T820, um shader do WebRender também falha com `ERROR: Failed to choose spill node` mesmo com `PAN_MESA_DEBUG=noafbc`, `nofp16`, `gl3` e `nocrc`. A página continua renderizando rápido (cerca de 0,5 a 1,1 s por frame), mas o `ai35g-browser` oferece um botão para alternar para renderização por software (`llvmpipe`), que fica visualmente exata em cerca de 4 a 5 s por frame.

## USB MUSB (`sprd_musbhsdma`)

Durante o uso do ADB sobre FunctionFS, um canal DMA do MUSB podia escrever um cabeçalho em memória já liberada, gerando Oops no `adbd` dentro de `memcg_charge_kernel_stack`. O patch `0010` para o canal DMA de forma síncrona antes de completar e liberar o request. O patch `0017` também adiciona callbacks de PM ao `musb_sprd`, e o `0018` ajusta o wakeup.

## Drivers adicionados para o aparelho

Fora as correções acima, a série em `patches/` traz o que faltava para o aparelho funcionar sem `libhybris` nem módulos vendor:

- Painel Chipone CO5300 em modo comando, com idle-mode AOD (`DCS 0x39/0x38`) e gating dinâmico de TE (`0002`, `0011`, `0018`).
- Touch Hynitron CST3xx/CST9217 com filtro para frames I2C malformados, botão Power por PMIC EIC e coroa rotativa (`0004`, `0005`, `0008`).
- Bateria SC2721 FGU com OCV compensado por queda IR (`VOLTAGE_OCV`) e status de carregador (`0007`, `0009`, `0012`).
- DVFS em `cpufreq` (`sprd-sc9832e`) com desligamento dinâmico do MPLL em 768 MHz (`0013`) e sensor térmico `sprd_r2p0_thermal` (`0015`).
- Acelerômetro SC7A22 com contador de passos por hardware e magnetômetro AF6837 via IIO (`0014`).
- Gating de 8 clocks periféricos ociosos e `pd_gpu` (`0017`, `0018`).
- Subsistema WCN Marlin2 nativo com bootstrap, SIPC, Bluetooth HCI (`hci0`) e Wi-Fi (`wlan0`), incluindo correção de `dscr_rsvd` (32 bytes), ordem de IEs de conexão e layout de `add_key` (`0019`, `0020`).
- Áudio ALSA nativo SC9832E VBC + SC2721 para alto-falante e microfone, com ganho digital de +18 dB no ADC0 (`0021`, `0022`).
- Driver GNSS integrado SharkLE GE2 (`/dev/sttygnss0`) usando `sprd-mailbox` canal 6 e `sipc-gnss` (`0023`). A calibração inicial de RF do GNSS roda antes de subir o `btwf` (mesma ordem do kernel stock 4.14) e o bloco é desligado logo em seguida, evitando queda do Wi-Fi (`reason=3`) por coexistência.

## Para envio upstream

Os itens 1 a 8 são pequenos e podem virar séries separadas por subsistema (`mfd`, `pinctrl`, `gpio`, `drm/sprd`). O patch `0001` mistura correções e bring-up de placa/DTS/painel, então para enviar ao kernel oficial vale fatiar em commits menores.
