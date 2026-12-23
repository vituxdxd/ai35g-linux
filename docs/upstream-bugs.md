# Bugs/limitações upstream encontrados no Linux 7.4.0 (ai35g)

Todos os itens abaixo foram encontrados durante o bring-up do
Microwear ULTRA Ai 3 5G (UNISOC SL8541E/SC9832E, sharkle) em Linux 7.4.0
mainline. Os patches correspondentes estão em `patches/` e são derivados do
Linux (GPL-2.0). O objetivo é documentar o suficiente para relatos/envio
upstream; ainda não foram submetidos ao mailing list.

## Corrigidos no bring-up (`patches/0001-ai35g-mainline-Linux-7.4.0-bring-up...patch`)

1. **`drivers/mfd/sprd-sc27xx-spi.c` — leitura SPI de u32 com 1 byte**
   `spi_read(..., 1)` lia apenas 1 byte em vez de `sizeof(u32)`, quebrando
   leituras de registradores 32-bit do PMIC SC2721/SC2731 via ADI.
   Correção: passar `sizeof(u32)` ao ler registradores.

2. **`drivers/pinctrl/sprd/pinctrl-sprd.c/.h` — offsets de pino Sharkle**
   O SoC sharkle (sc9832e) usa `misc_pin_offset = 0x0420`; sem isso a
   configuração de pinos MISC (ou pinos de painel/DSI) acessava o bloco
   errado. Adicionada variante por SoC para o offset.

3. **`drivers/gpio/gpio-sprd.c` — deferred probe do controller GPIO**
   O driver usava `module_platform_driver_probe()`, incompatível com o
   deferred probe do `40280000.gpio` enquanto o clock `CLK_GPIO_EB` não
   aparecia (fw_devlink). Trocado por `module_platform_driver()`, como os
   demais drivers de plataforma.

4. **`drivers/gpu/drm/sprd/sprd_drm.c` — probe de componentes**
   `drm_of_component_probe()` passava o nó `dpu_port` ao
   `component_compare_of`, que não casava com `dpu@20800000` e impedia o
   bind do DRM. Adicionado `sprd_component_compare_of()`.

5. **`drivers/gpu/drm/sprd/sprd_dpu.c` — callbacks `.destroy` inválidos**
   `sprd_plane_funcs.destroy` e `sprd_crtc_funcs.destroy` estavam definidos
   apesar de `drmm_universal_plane_alloc()`/`drmm_crtc_alloc_with_planes()`
   já gerenciarem a liberação. No 7.4 isso falha em
   `WARN_ON(!funcs || funcs->destroy)` retornando `-EINVAL`. Callbacks
   removidos.

6. **`drivers/gpu/drm/sprd/sprd_drm.c` — fbdev e shutdown**
   Faltava `.fbdev_probe = drm_fbdev_dma_driver_fbdev_probe` e a guarda
   `if (!drm || !drm->registered)` em `sprd_drm_shutdown()`, o que causava
   Oops no shutdown após falha parcial de bind.

7. **`drivers/gpu/drm/sprd/sprd_dpu.{h,c}` — `dpu-lite-r1p0`**
   A variante tem IDs de formato e bitfields diferentes da `r2p0`:
   `ARGB8888 = 0x02 << 4`, `RGB565 = 0x03 << 4` (não 3/4),
   `bit_update = BIT(5)`, `bit_if_edpi = BIT(2)`,
   `bit_rb_switch = BIT(15)`, e deve usar `ctx->regs->dpu_ctrl` em
   `sprd_dpu_run/stop`. Corrigido na estrutura de variante do DPU.

8. **`drivers/gpu/drm/sprd/sprd_dsi.c` — CMD mode e PHY clock**
   `CMD_MODE_CFG` (`0x68`) nunca era carregado para habilitar
   `CMD_MODE_LP_CMD_MASK = GENMASK(14,8)|GENMASK(19,16)|BIT(24)` quando a
   mensagem pede `MIPI_DSI_MSG_USE_LPM`. Além disso, havia um typo em que
   `RF_PHY_CLK_EN` era escrito em `PHY_CLK_LANE_LP_CTRL` (`0x74`) em vez
   de `PHY_INTERFACE_CTRL` (`0x78`). Corrigidos os dois.

## Panfrost/Mali-T820 (T820) neste SoC

- **`HW_ISSUE_10649` / `JS_CONFIG_START_MMU`:** o T820 deste SoC precisa
  do workaround/habilitação no `hw_issues_t820` para o bit
  `JS_CONFIG_START_MMU` (patch `0003-drm-panfrost-enable-JS_CONFIG_START_MMU-on-Mali-T820...`).
- **AFBC do T820:** jobs multi-tile com AFBC falham com
  `DATA_INVALID_FAULT` neste controlador; o workaround de userspace é
  `PAN_MESA_DEBUG=noafbc` (Mesa). O compositor e apps renderizam sem AFBC.

## Correções específicas do port (não upstream)

- Painel Chipone CO5300: ordem de init-data em HS, sleep-in, reset e
  start do DPU/DSI (`0002-drm-sprd-fix-CO5300-panel-init...patch`).
- Touch Hynitron CST3xx/CST9217: driver `ai35g_hyn_ts`, incluindo descarte
  de frames I2C malformados sem liberar slots; botão Power via PMIC EIC;
  coroa rotativa (`rotary-encoder` em uinput); MUSB SPRD sem prints de
  debug; FGU SC2721 mínimo (OCV) e leitura de status do charger.

## Observações para relato upstream

- Os patches 1–8 são correções pequenas e independentes; podem ser
  separados em séries por subsistema (`mfd`, `pinctrl`, `gpio`, `drm/sprd`).
- O commit de bring-up (`0001`) também adiciona DTS/driver de painel e
  configuração boards; para upstream, o ideal é separar suporte de SoC,
  board e painel.
- Qualquer envio deve remover dados específicos de aparelho (seriais/MAC)
  e seguir a licença GPL-2.0 do kernel.
