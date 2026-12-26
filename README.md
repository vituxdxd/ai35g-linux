# ai35g: AsteroidOS 2.2 e Linux 7.4 no Microwear ULTRA Ai 3 5G

Port do Linux 7.4.0 mainline e do AsteroidOS 2.2-nightly para o smartwatch Microwear ULTRA Ai 3 5G (`UNISOC SL8541E / SC9832E`, codinome *sharkle*). Não usa Android em userspace, `libhybris`, driver proprietário `mali.ko` nem `bluebinder`. A pilha inteira roda com drivers mainline ou escritos para o aparelho, além de daemons auxiliares em Rust.

Mantenedor: [@vituxdxd](https://github.com/vituxdxd)

Se você já tem o TWRP instalado e quer instalar direto, vá para [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md).

## Estado atual (kernel v113 #108, imagem de 26/12/2026)

| Área | Estado |
|---|---|
| Boot e kernel | Linux 7.4.0 (base `c912c0c963de` + 23 patches, commit `2777b98ef`), boot via shim SPRD DTB e AVB; watchdog `/wd` de 120 s cai no TWRP se `adb_ok` não for criado |
| Display e AOD | AMOLED Chipone CO5300 (412x502 @ 60 Hz, modo comando) com DPU lite-r1p0, idle-mode AOD (`DCS 0x39/0x38`), gating dinâmico de TE e agenda de horário para o AOD no Settings |
| GPU | Mali-T820 com Panfrost (`HW_ISSUE_10649` / `JS_CONFIG_START_MMU`). Workaround `PAN_MESA_DEBUG=noafbc` para evitar `DATA_INVALID_FAULT` em jobs multi-tile |
| Entrada | Touch Hynitron CST3xx/CST9217 (5 pontos, filtro de frame malformado), double-tap wake upstream no MCE, botão Power (PMIC EIC) e coroa rotativa (`ai35g-crownd`) |
| Energia e CPU | Bateria SC2721 FGU com OCV compensado por IR e status de carga, DVFS `cpufreq` (`sprd-sc9832e`) com MPLL desligado em 768 MHz, sensor térmico `sprd_r2p0_thermal` e gating de 8 clocks ociosos + `pd_gpu` |
| Wi-Fi e Bluetooth | WCN Marlin2 nativo com bootstrap, SIPC, `wlan0` e `hci0` validados simultaneamente (perda de pacotes zero no teste local) |
| Áudio e microfone | ALSA nativo SC9832E VBC + SC2721 (alto-falante mono e microfone com +18 dB no ADC0). PulseAudio registra um aviso inofensivo `ALSA woke us up` ao abrir captura |
| GNSS (GPS/GLONASS/BeiDou) | Driver integrado SharkLE GE2 em `/dev/sttygnss0`. Calibração inicial roda antes de subir o `btwf`, sem derrubar Wi-Fi; em ambiente interno entregou 25 KB de telemetria e pacotes PVT em 8 s |
| Sensores | Acelerômetro SC7A22 (com contador de passos por hardware), magnetômetro AF6837 e sensor Hall 3D OCH1970 vivos em IIO/I2C |
| Navegador | App nativo no menu (`ai35g-browser`, wrapper em Rust) com Servo 0.9.0, JavaScript, toolbar flutuante, alternância GPU/Software e busca/player YouTube em 360p/480p via `yt-dlp` e GStreamer (`gstreamer1.0-libav`) |
| Hora e rede | `systemd-timesyncd` e ConnMan configurados para `pool.ntp.org`. Sem credenciais de rede dentro da imagem |
| USB ADB | FunctionFS gerenciado por `ai35g-usb-adb.service`, com parada síncrona do canal DMA no `sprd_musbhsdma` (evita corrupção de memória que derrubava o `adbd`) |

## O que ainda não foi validado ou está ausente

- Fix de satélite GPS ao ar livre (`$GPGGA`/`$GNRMC`): o driver e a recepção RF funcionam dentro de casa, mas falta teste a céu aberto.
- Contagem de passos em caminhada (`SC7A22`) e calibração hard-iron da bússola (`AF6837`).
- Sensor cardíaco/PPG e brilho automático: não responderam no barramento I2C mesmo com `vddsim2` ligado (a imagem de fábrica também marca `jx.heartrate=false`).
- Renderização de alguns shaders do WebRender no Mali-T820 (Servo): o Panfrost acusa `Failed to choose spill node` em um shader, embora continue rápido (0,5 a 1,1 s por frame). Se uma página ficar ruim, o botão na tela inicial do navegador troca para software (`llvmpipe`, cerca de 4 a 5 s por frame).
- Reset USB bruto pelo host (`USBDEVFS_RESET`) ainda pode deixar o ADB offline até reiniciar o aparelho.
- `ai35g-browser` foi validado em smoke test ao vivo como usuário `ceres` (Wayland, página inicial, `/exit` limpo) e o `yt-dlp` resolveu `itag=18` em IP residencial. Ainda vale testar o player `waylandsink` em tela cheia e a imagem recém-empacotada no relógio após o flash.
- O `ai35g-updater` (atualização automática assinada por Ed25519) ainda está apenas documentado em [docs/UPDATE-CHANNEL.md](docs/UPDATE-CHANNEL.md).

## Imagens de release (`v2026.12.26-k7.4-b108`)

Geradas em build limpo do Yocto (783 pacotes), redimensionadas para 1280 MiB no ext4 (726 MiB usados, 439 MiB livres para cache do navegador, logs e apps). Os arquivos compactados ficam em GitHub Releases; não há binários de imagem versionados no git.

| Arquivo | Tamanho | SHA-256 |
|---|---|---|
| `asteroid-boot.img.zst` | 12.215.274 bytes | `591321332c3a7ada83e174e373c76d99692691e9c4c58255066d819f4ded54c2` |
| `asteroidos.ext4.zst` | 251.712.420 bytes | `a349a86029c82ad72286e9ec681a0d6205555e369e7607e76fd30f1774e74341` |

Hashes das imagens descompactadas:
- `asteroid-boot.img` (`v113 #108`, 36.700.160 bytes): `4b6b54d554a803a2b7a068471724bcdaccccdfa96adbcde722dda144356e0ea0`
- `asteroidos.ext4` (1.342.177.280 bytes): `2147e512e2c320a2ff0da9658499f297ec91f1e018ea0629ac83b651196766e4`

## Firmwares proprietários

`wcnmodem.bin`, `gpsgl.bin` e `gpsbd.bin` não estão no repositório nem na release por motivo de direito autoral e compatibilidade entre lotes de hardware. No primeiro boot, o serviço `ai35g-extract-fw.service` roda `scripts/ai35g-extract-fw.sh`, lê as partições `mmcblk0p25`, `mmcblk0p23` e `mmcblk0p24` em modo somente leitura e grava os três arquivos em `/lib/firmware/`. Detalhes em [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md).

## Estrutura do repositório

- `patches/`: 23 commits `git format-patch` aplicáveis sobre Linux 7.4.0 (`c912c0c963de..2777b98ef`).
- `scripts/`: `force-twrp.sh` (grava `boot-recovery` em `misc`/`mmcblk0p4` via `adb` ou gera `misc-recovery.bin` para `spd_dump`), `ai35g-extract-fw.sh`, `make-release-manifest.py`, `pack_k74.py`, `shim.S`, `rootfs-init.sh`, `wd.c`, `ai35g-usb-adb.sh` e `ai35g-sprddtb.rs`.
- `rust/daemons/`: `ai35g-propd`, `ai35g-powerd`, `ai35g-crownd`, `ai35g-sensord`, `ai35g-browser`, `ai35g-bootimg` e `ai35g-sprddtb`.
- `rust/tools/`: utilitários de teste (`vtouch`, `evread`, `touchdump`).
- `yocto/meta-ai35g/`: camada BSP standalone (sem fork do AsteroidOS). Notas de build em [yocto/README.md](yocto/README.md).
- `rootfs/`: arquivos de referência de configuração e watchface.
- `docs/`: [INSTALL-TWRP.md](docs/INSTALL-TWRP.md), [UPDATE-CHANNEL.md](docs/UPDATE-CHANNEL.md), [upstream-bugs.md](docs/upstream-bugs.md), arquivo histórico da primeira imagem limpa ([clean-image-2026-12-23.md](docs/clean-image-2026-12-23.md)) e capturas de tela.

## Como compilar o kernel

Precisa de `aarch64-linux-gnu-gcc`, `make`, `dtc`, Rust (para `ai35g-sprddtb`) e `avbtool`:

```sh
git am patches/00*.patch
make ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- ai35g_defconfig
make -j$(nproc) ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- Image
make -j$(nproc) ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- sprd/sc9832e-ai35g.dtb
```

O `pack_k74.py` empacota kernel, initramfs e DTB no formato SPRD e assina com AVB (`--kernel`, `--ramdisk`, `--dtb`, `--out`, `--shim`, `--template`, `--avbtool`, `--key`). Ajuste os caminhos padrão para o seu ambiente. A chave AVB de assinatura não faz parte deste repositório.

## Hardware

| Componente | Detalhe |
|---|---|
| SoC | UNISOC SL8541E / SC9832E (*sharkle*), 4x ARM Cortex-A53 |
| GPU | ARM Mali-T820 (Panfrost) |
| Display | Chipone CO5300, AMOLED 412x502 @ 60 Hz, modo comando |
| PMIC | Spreadtrum SC2721 |
| Touch | Hynitron CST3xx/CST9217 (i2c-3, 0x5a), 5 pontos |
| Entrada física | Botão Power (PMIC EIC) e coroa rotativa |
| Conectividade | WCN Marlin2 (Wi-Fi/BT) e GNSS integrado SharkLE GE2 |
| USB | MUSB gadget (ADB via FunctionFS) |
| Partições principais | `recovery` p3, `misc` p4, `gpsgl` p23, `gpsbd` p24, `wcnmodem` p25, `boot` p32, `userdata` p38 |

## Créditos e licença

Mantido por [@vituxdxd](https://github.com/vituxdxd). Baseado em Linux, Mesa/Panfrost, AsteroidOS, qml-asteroid, Servo e yt-dlp. Os patches do kernel seguem a licença GPL-2.0.
