# ai35g — AsteroidOS 2.2 + Linux 7.4 mainline no Microwear ULTRA Ai 3 5G

Port do **Linux 7.4.0 mainline** e do **AsteroidOS 2.2-nightly** para o smartwatch
**Microwear ULTRA Ai 3 5G** (`UNISOC SL8541E / SC9832E`, codinome *sharkle*),
substituindo o stack Android/`libhybris`/`mali.ko`/`bluebinder` por drivers
mainline: DRM/DPU/DSI + painel Chipone CO5300, GPU Panfrost (Mali-T820),
PMIC SC2721, touch Hynitron CST3xx, botão power e coroa rotativa.

Mantenedor: **[@vituxdxd](https://github.com/vituxdxd)**

## Estado atual

- **Boot:** Linux 7.4.0 (base `c912c0c963de`) via shim SPRD DTB + AVB assinado;
  rootfs AsteroidOS 2.2-nightly em `asteroidos.ext4` na partição `p38` (F2FS →
  loop ext4 → `switch_root`).
- **Display:** painel AMOLED 412×502 @ 60 Hz (Chipone CO5300, modo comando),
  DPU lite-r1p0 + DSI mainline, init-data em HS (sequência de sleep-in/out).
- **GPU:** Mali-T820 (Panfrost) com `HW_ISSUE_10649`/`JS_CONFIG_START_MMU`
  habilitado no T820; GLES2, compositor e apps renderizando. O AFBC do T820
  quebra jobs multi-tile neste SoC — workaround `PAN_MESA_DEBUG=noafbc`.
- **UI:** AsteroidOS (compositor Qt6 EGLFS/KMS + `linux-dmabuf-unstable-v1`),
  Calculator, Settings, QuickPanel, brilho e battery meter.
- **Entrada:** touch Hynitron CST3xx/CST9217 (5 pontos, 412×502), botão power
  (PMIC EIC), coroa rotativa (`rotary-encoder` + uinput/`ai35g-crownd`).
- **Energia:** driver mínimo de bateria FGU SC2721 (capacidade por OCV) e
  leitura de status do charger (habilitado pelo bootloader).
- **MCE:** `proximity/ps_enabled=false` (sem sensor de proximidade),
  brilho/DIM, wake por power e **double-tap real**: o patch de emulação por
  longpress do AsteroidOS foi removido da camada e o estado de double-tap
  upstream foi restaurado (patch `0009` exporta o helper de atividade usado
  pelo patch de tilt-to-wake). Verificado com `vtouch`: toque único com tela
  apagada não acende; dois toques geram `gesture(260)` e religam a tela.
- **Rootfs:** 3 plugins `qml-asteroid` atualizados (corrige o swipe-back da
  borda), journald limitado, `/etc/os-release` e `/etc/machine-info` com
  hardware e `@vituxdxd`. Página About do Settings mostra **Maintainer
  `@vituxdxd`**, SoC, **Processor 4x ARM Cortex-A53**, **GPU Mali-T820
  (Panfrost)** e Kernel (patches em `yocto/`).
- **Imagem rootfs limpa:** gerada com Yocto (`bitbake asteroid-image`,
  2026-12-23): ext4 de 798 MB, 733 pacotes, sem libhybris/bluebinder/
  android-system, com todo o overlay ai35g (compositor, MCE, About, journald,
  cenário) na camada. **Bootada e validada no relógio** em 2026-12-23 (About
  com metadata, swipe-back, brilho 60, bateria 82%/Charging, data/hora
  ajustadas); o rootfs antigo ficou preservado em `media/0/asteroidos-work.ext4`.
  Detalhes e hash em `docs/clean-image-2026-12-23.md`.
- **USB ADB:** o driver `sprd_musbhsdma` ganhou parada síncrona do canal DMA
  antes de completar/liberar requests (corrige escrita DMA após free que
  corrompia memória do kernel e derrubava o `adbd`); o serviço
  `ai35g-usb-adb` tem `Restart=always` e `OOMScoreAdjust=-1000`.

## Hardware

| Componente | Detalhe |
|---|---|
| SoC | UNISOC SL8541E / SC9832E (*sharkle*), 4× ARM Cortex-A53 |
| GPU | ARM Mali-T820 (Panfrost no mainline; AFBC desabilitado) |
| Display | Chipone CO5300, AMOLED 412×502 @ 60 Hz, EDPI/command-mode |
| PMIC | Spreadtrum SC2721 (reguladores, RTC, ADC, vibrator, EIC, FGU, charger) |
| Touch | Hynitron CST3xx/CST9217 em i2c-3 (0x5a), 5 toques |
| Entrada | 1 botão físico (Power, PMIC EIC) + coroa rotativa |
| USB | MUSB gadget (periférico) — USB ADB via FunctionFS |
| Storage | eMMC: `boot` p32, `misc` p4, `userdata` p38 (F2FS) |

## Conteúdo do repositório

- `patches/`: 10 commits do kernel (`git format-patch c912c0c96..HEAD`)
  aplicáveis sobre Linux 7.4.0 mainline.
- `scripts/`: `pack_k74.py` (empacota kernel + initramfs + DTB SPRD + AVB),
  `shim.S` (shim de boot), `ai35g-sprddtb.rs` (converte DTB cru para o formato
  SPRD), `rootfs-init.sh` (init do initramfs), `wd.c` (watchdog de recuperação).
- `rust/daemons/`: `ai35g-crownd`, `ai35g-powerd`, `ai35g-propd`,
  `ai35g-bootimg` (daemons originais em Rust).
- `rust/tools/`: `vtouch` (touch virtual via uinput), `evread`, `touchdump`.
- `yocto/`: patches da camada `meta-ai35g`/`meta-smartwatch` e do
  `meta-asteroid` usados no build AsteroidOS (Mesa Panfrost, qtwayland
  dmabuf, About/metadata, qml-asteroid).
- `rootfs/`: arquivos pequenos de configuração do rootfs (environment do
  compositor, MCE gconf, journald, os-release/machine-info, watchface).
- `docs/upstream-bugs.md`: detalhamento dos bugs encontrados no Linux 7.4.0
  e observações para envio upstream.
- `docs/clean-image-2026-12-23.md`: build, hashes e validação da imagem rootfs
  limpa gerada pelo Yocto.
- `docs/screenshots/`: capturas da página About (metadata) e do retorno por
  swipe-back no rootfs limpo.

## Commits do kernel

1. `ai35g: mainline Linux 7.4.0 bring-up for Microwear ULTRA Ai 3 5G (SC9832E/sharkle)`
2. `drm/sprd: fix CO5300 panel init: HS init-data, sleep-in, start order`
3. `drm/panfrost: enable JS_CONFIG_START_MMU on Mali-T820 (HW_ISSUE_10649)`
4. `ai35g: enable Hynitron CST3xx touchscreen and PMIC EIC power key`
5. `ai35g: add rotary encoder crown input`
6. `usb: musb: sprd: drop IRQ debug counters`
7. `power: supply: add minimal SC2721 FGU battery driver for ai35g`
8. `input: touchscreen: ai35g_hyn_ts: ignore malformed frames without releasing slots`
9. `power: supply: sc2721_battery: report charger status`
10. `usb: musb: sprd: synchronously stop DMA channel before request completion`

Para aplicar sobre um Linux 7.4.0 limpo:

```sh
git am patches/000*.patch
```

## Compilação (kernel)

Requer `aarch64-linux-gnu-gcc`, `make`, `dtc`, Rust (para `ai35g-sprddtb`) e
`avbtool`. Exemplo:

```sh
make ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- ai35g_defconfig
make -j$(nproc) ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- Image
make -j$(nproc) ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- sprd/sc9832e-ai35g.dtb
```

O boot usa um initramfs que monta a p38 e o `asteroidos.ext4`, além do shim
de boot e do DTB no formato SPRD. O `pack_k74.py` recebe `--kernel`,
`--ramdisk`, `--dtb`, `--out`, `--shim`, `--template`, `--avbtool` e `--key`;
os caminhos default apontam para o ambiente de build original e devem ser
ajustados. A chave AVB de assinatura **não** é distribuída neste repositório.

## Rootfs / Yocto

O build AsteroidOS usa as camadas em `src/` com a máquina `ai35g`
(`meta-smartwatch/meta-ai35g`). Os patches em `yocto/` cobrem:

- `mesa`: `PACKAGECONFIG` com `panfrost libclc` e
  `-Dlegacy-wayland=bind-wayland-display` (Mesa 26 exporta
  `eglBindWaylandDisplayWL`).
- `qtwayland`: `DEPENDS += " libdrm virtual/egl"` para compilar o plugin
  `linux-dmabuf-unstable-v1` e o cliente EGL Wayland funcionar.
- `qml-asteroid`/`asteroid-settings`: campos Maintainer/SoC/Processor/GPU na
  página About, lidos de `/etc/os-release`, `/proc/cpuinfo` e DRM/uevent.
- Configuração de máquina principal (sem hybris) para Mesa/Panfrost.

Pacotes alterados costumam ser instalados manualmente no rootfs em
desenvolvimento (`libEGL`, plugins QtWayland, `libQt6EglFsKmsSupport`, plugins
`qml-asteroid`, `asteroid-settings.so`); um build de imagem limpo está no
roadmap.

## Bugs upstream encontrados no Linux 7.4.0

1. `drivers/mfd/sprd-sc27xx-spi.c`: `spi_read(..., 1)` lia 1 byte em vez de
   `sizeof(u32)`.
2. `drivers/pinctrl/sprd/pinctrl-sprd.c/.h`: Sharkle exige
   `misc_pin_offset = 0x0420`.
3. `drivers/gpio/gpio-sprd.c`: `module_platform_driver_probe()` impedia o
   deferred probe do GPIO; trocado por `module_platform_driver()`.
4. `drivers/gpu/drm/sprd/sprd_drm.c`: o compare de componentes não casava
   `dpu_port` com `dpu@20800000`; adicionado `sprd_component_compare_of()`.
5. `drivers/gpu/drm/sprd/sprd_dpu.c`: `.destroy` definido com
   `drmm_universal_plane_alloc()`/`drmm_crtc_alloc_with_planes()` gera
   `-EINVAL` no 7.4.
6. `drivers/gpu/drm/sprd/sprd_drm.c`: faltavam `.fbdev_probe` e guarda em
   `sprd_drm_shutdown()`.
7. `drivers/gpu/drm/sprd/sprd_dpu.c/.h`: IDs de formato/bitfields do
   `dpu-lite-r1p0` (ARGB8888/RGB565, `bit_update`, `bit_if_edpi`,
   `bit_rb_switch`, `ctx->regs->dpu_ctrl`).
8. `drivers/gpu/drm/sprd/sprd_dsi.c`: `CMD_MODE_CFG` nunca era carregado e
   `PHY_CLK_LANE_LP_CTRL`/`PHY_INTERFACE_CTRL` trocados.

Além desses: o T820 (SC9832E) precisa de `HW_ISSUE_10649` no `hw_issues_t820`
para o `JS_CONFIG_START_MMU`; e o AFBC do T820 quebra jobs multi-tile (Mesa)
com `DATA_INVALID_FAULT` — workaround `PAN_MESA_DEBUG=noafbc`.

## Limitações / roadmap

- Áudio (ALSA `sc2721` / codec), Wi-Fi e Bluetooth (WCN Marlin2), sensores
  (acelerômetro, magnetômetro, PPG), suspend/deep-sleep (Cortex-M4/PM).
- Charger/FGU completos (coulomb counter/calibração de fábrica, tensões de
  charge por perfil de bateria); hoje há OCV mínimo + status de charger.
- Double-tap wake verdadeiro (hoje o wake é por power ou longpress/swipe).
- USB ADB: a corrupção de memória causada por DMA após liberação do request
  foi corrigida em `sprd_musbhsdma` (commit 10). Um reset USB bruto disparado
  pelo host (`USBDEVFS_RESET`) ainda deixa o transporte ADB offline até
  reiniciar o aparelho; reiniciar o serviço `ai35g-usb-adb` e a operação
  normal funcionaram nos testes. Vale acompanhar a estabilidade em uso longo
  e, se necessário, tratar o reset de barramento no UDC/MUSB.
- Double-tap wake real habilitado e verificado via `vtouch` (toque único não
  acorda, dois toques acordam); ainda vale o usuário confirmar com o dedo no
  touch Hynitron.
- Teclas volume/function: o aparelho tem apenas Power + coroa; o DT stock
  lista GPIOs do AP EIC (F9/F11), mas não foram confirmados fisicamente.
- Data/hora: RTC do SC2721 ajustado em UTC (`hwclock -u -w`) com
  `/var/cache/swclock-offset/offset-storage=0`; após reboot validado que
  sistema, RTC e `swclock-offset-boot` permanecem corretos. No primeiro boot
  do rootfs limpo o serviço de boot falha por ausência do offset (esperado,
  antes do primeiro shutdown).
- `wpa_supplicant.service` falha (Wi-Fi/BT WCN Marlin2 ainda sem driver).
- Publicação de imagens prontas (boot/rootfs) em Releases ainda não feita.

## Créditos

Desenvolvido por [@vituxdxd](https://github.com/vituxdxd) com apoio de agentes
de IA. Agradecimentos aos projetos Linux, Mesa/Panfrost, AsteroidOS,
qml-asteroid e às comunidades que documentaram os SoCs Spreadtrum/Unisoc.
Os patches do kernel derivam do Linux e seguem a licença GPL-2.0.
