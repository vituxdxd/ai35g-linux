# ai35g: AsteroidOS 2.2 e Linux 7.4 no Microwear ULTRA Ai 3 5G

Port do Linux 7.4.0 mainline e do AsteroidOS 2.2-nightly para o smartwatch Microwear ULTRA Ai 3 5G (`UNISOC SL8541E / SC9832E`, codinome *sharkle*). Não usa Android em userspace, `libhybris`, driver proprietário `mali.ko` nem `bluebinder`. A pilha inteira roda com drivers mainline ou escritos para o aparelho, além de daemons auxiliares em Rust.

Mantenedor: [@vituxdxd](https://github.com/vituxdxd)

Se você já tem o TWRP instalado e quer instalar direto, vá para [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md).

## Estado atual (kernel v133 #10, última imagem empacotada v113 #108)

| Área | Estado |
|---|---|
| Boot e kernel | Linux 7.4.0 (base `c912c0c963de` + 27 patches), boot via shim SPRD DTB e AVB. Watchdog `/wd` de 120 s é opt-in via `/sdcard/.ai35g-test-boot` (em boots normais fica desligado) |
| Display e AOD | AMOLED Chipone CO5300 (412x502 @ 60 Hz, modo comando) com DPU lite-r1p0, idle-mode AOD (`DCS 0x39/0x38`), gating dinâmico de TE e agenda de horário para o AOD no Settings |
| GPU | Mali-T820 com Panfrost (`HW_ISSUE_10649` / `JS_CONFIG_START_MMU`). Workaround `PAN_MESA_DEBUG=noafbc` para evitar `DATA_INVALID_FAULT` em jobs multi-tile |
| Entrada | Touch Hynitron CST3xx/CST9217 (5 pontos, filtro de frame malformado), double-tap wake upstream no MCE, botão Power (PMIC EIC) e coroa rotativa (`ai35g-crownd`) |
| Energia e CPU | Bateria SC2721 FGU com OCV compensado por IR e status de carga, DVFS `cpufreq` (`sprd-sc9832e`, `transition_latency=500 us`, Energy Model registrado via `dynamic-power-coefficient = <135>`) com MPLL desligado em 768 MHz, `sprd-efuse` somente leitura confirmando silício `BIN 4, low_volt=1` (OPPs `4-1-65` validadas), `core-pd` em `100/700/2500 us` (`menu` mantém ~85–88% de residência ociosa vs ~27% no `teo`), `HZ_100`, `power_allocator` em CPU/GPU (`sustainable-power=1000`, trips `70/85/110 C`, re-bind validado sem Oops) e gating de 8 clocks ociosos, `pd_gpu` e `PD_MM_TOP` (desligado no boot até abrir `/dev/video0`) |
| Deep sleep (`mem=deep`) | `ai35g-pmsys-load.service` lê o firmware Cortex-M4 `pm_sys` direto da partição local `/dev/disk/by-partlabel/pm_sys` após `ai35g-wcn-init.service`, habilita `AON_EB1 BIT(22)` / `AON_EB2 BIT(14)` para boot a frio, solta `CM4_SYS_SOFT_RST`/`CM4_CORE_SOFT_RST` e troca `mem_sleep` para `deep` quando `cm4_sts=0x2` e `sp_dslp_ena=0x1`. O patch `0027` (`ai35g-sharkle-pm.c` + `arm,no-tick-in-suspend`) faz save/restore de `AP_AHB`/`AP_APB`/`AP_CLK`/`AON_APB`/`INTC` e mantém o relógio sincronizado com o `sc2721-rtc`. Em testes controlados (`d_wall == d_rtc`), o primeiro ciclo após o boot desliga `AP_SYS` + `PUB_SYS` (`ap_deep=+1`, `pub_deep=+1`, `ap_lslp=+1`, 15 registradores `AP_AHB` e 6 `AP_CLK` restaurados) e acorda pelo alarme do `sc2721-rtc` |
| Wi-Fi e Bluetooth | WCN Marlin2 nativo com bootstrap, SIPC, `wlan0` e `hci0` validados simultaneamente (perda de pacotes zero no teste local). Patch `0027` corrige o Oops em `cfg80211_rx_mgmt_ext+0x44` inicializando `wiphy->mgmt_stypes` |
| Áudio e microfone | ALSA nativo SC9832E VBC + SC2721 (alto-falante mono e microfone com +18 dB no ADC0). PulseAudio registra um aviso inofensivo `ALSA woke us up` ao abrir captura |
| GNSS (GPS/GLONASS/BeiDou) | Driver integrado SharkLE GE2 em `/dev/sttygnss0`. Calibração inicial roda antes de subir o `btwf`, sem derrubar Wi-Fi; em ambiente interno entregou 25 KB de telemetria e pacotes PVT em 8 s |
| Armazenamento e RAM | eMMC Samsung `QE13MB` em **HS400 Enhanced Strobe** (`265 MB/s` medidos em leitura sequencial), `ZRAM` 512 MiB LZ4, `PSI` e `MGLRU`; `THP`, `KSM`, `NUMA`, `SCHED_SMT`, `SVE`, `KEXEC`, `MEMTEST` e `RCU_TRACE` desabilitados |
| Sensores | Acelerômetro SC7A22 (com contador de passos por hardware e cache de 6 bytes / 35 ms), magnetômetro AF6837 (cache de 6 bytes / 15 ms) e sensor Hall 3D OCH1970 vivos em IIO/I2C. Com `default_interval = 250` ms no `primaryuse.conf`, o `i2c-2` caiu de `486` para `8 IRQs/s` (`61x` menos) |
| Vídeo por hardware (VSP) | Decoder H.264 stateful V4L2 escrito do zero (`ai35g_vsp`, patch `0024`): `48/48` no `v4l2-compliance`, `14/14` hashes MD5 exatos contra software no `ffmpeg -c:v h264_v4l2m2m` (1080p High com ~8x menos CPU total), GStreamer `v4l2h264dec` e `mpv --profile=fast --vo=gpu --gpu-context=wayland --hwdec=v4l2m2m-copy` até 720p sem drops |
| Ajuste de runtime | `ai35g-tuning.service` aplica `schedutil/rate_limit_us=20000` (reduziu saltos `768 <-> 1300 MHz` de `105/s` para `13–19/s`), só grava `power_allocator` em `policy` se ainda não estiver ativo e liga `zram0` (512 MiB LZ4) |
| Hora e rede | `systemd-timesyncd` e ConnMan configurados para `pool.ntp.org`; `tmpfiles.d/ai35g-timed.conf` garante `/var/lib/timed/shared_events` com permissão correta. Sem credenciais de rede na imagem |
| USB ADB | FunctionFS gerenciado por `ai35g-usb-adb.service`, com parada síncrona do canal DMA no `sprd_musbhsdma` (evita corrupção de memória que derrubava o `adbd`) |

## O que ainda não foi validado ou está ausente

- Deep sleep repetido entre ciclos seguidos: após o primeiro ciclo `ap_deep=+1` / `pub_deep=+1` acordar pelo `sc2721-rtc`, os ciclos seguintes dormem pelo tempo exato do RTC (`d_wall == d_rtc`), mas `ap_deep`/`pub_deep` ficaram em `+0` nos testes de 7 a 20 s (`AP_AHB` não resetou). O consumo fora do cabo USB em `deep` também ainda precisa ser medido; além disso, o fix de boot a frio em `ai35g-pmsys-load.py` (`AON_EB1 BIT(22)` e `AON_EB2 BIT(14)`) ainda precisa ser confirmado após um reboot completo pelo botão Power.
- Fix de satélite GPS ao ar livre (`$GPGGA`/`$GNRMC`): o driver e a recepção RF funcionam dentro de casa, mas falta teste a céu aberto.
- Contagem de passos em caminhada (`SC7A22`) e calibração hard-iron da bússola (`AF6837`).
- Sensor cardíaco/PPG e brilho automático: não responderam no barramento I2C mesmo com `vddsim2` ligado (a imagem de fábrica também marca `jx.heartrate=false`).
- Reset USB bruto pelo host (`USBDEVFS_RESET`) ainda pode deixar o ADB offline até reiniciar o aparelho.
- `mpv` em 1080p perde frames (`21/60` no teste) por causa do upload CPU->GPU no Mali-T820; até 720p roda liso sem drops.
- O navegador antigo em Servo foi removido após os testes e o build do Chromium Ozone Wayland foi descartado (não compensa em tela `412x502`); o foco ficou no pipeline V4L2 (`ffmpeg`, GStreamer e `mpv`).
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

`wcnmodem.bin`, `gpsgl.bin` e `gpsbd.bin` não estão no repositório nem na release por motivo de direito autoral e compatibilidade entre lotes de hardware. No primeiro boot, o serviço `ai35g-extract-fw.service` roda `scripts/ai35g-extract-fw.sh`, lê as partições `mmcblk0p25`, `mmcblk0p23` e `mmcblk0p24` em modo somente leitura e grava os três arquivos em `/lib/firmware/`. O `pm_sys` do Cortex-M4 segue a mesma regra: `ai35g-pmsys-load.py` lê os primeiros bytes da partição `pm_sys` (`mmcblk0p31`) antes do rodapé `AVB0` direto para a IRAM em `0x50800000`. Detalhes em [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md).

## Estrutura do repositório

- `patches/`: 27 commits `git format-patch` aplicáveis sobre Linux 7.4.0 (inclui o decoder H.264 V4L2 `ai35g_vsp` no `0024`, otimizações do DW99 no `0025`, Energy Model/guardas de thermal no `0026` e deep sleep/gating de `PD_MM_TOP`/correção Wi-Fi no `0027`).
- `scripts/`: `force-twrp.sh` (grava `boot-recovery` em `misc`/`mmcblk0p4` via `adb` ou gera `misc-recovery.bin` para `spd_dump`), `ai35g-extract-fw.sh`, `make-release-manifest.py`, `pack_k74.py`, `shim.S`, `rootfs-init.sh`, `wd.c`, `ai35g-usb-adb.sh` e `ai35g-sprddtb.rs`.
- `rust/daemons/`: `ai35g-propd`, `ai35g-powerd`, `ai35g-crownd`, `ai35g-sensord`, `ai35g-bootimg` e `ai35g-sprddtb`.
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

Mantido por [@vituxdxd](https://github.com/vituxdxd). Baseado em Linux, Mesa/Panfrost, AsteroidOS, qml-asteroid, FFmpeg, GStreamer e mpv. Os patches do kernel seguem a licença GPL-2.0.
