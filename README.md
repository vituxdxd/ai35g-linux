Português (BR) | [English](README.en.md)

# ai35g: AsteroidOS 2.2 e Linux 7.4 no Microwear ULTRA Ai 3 5G

Este repositório reúne o port do Linux 7.4.0 mainline e do AsteroidOS 2.2-nightly (`wrynose`) para o smartwatch Microwear ULTRA Ai 3 5G (`UNISOC SL8541E / SC9832E`, codinome *sharkle*). Não entra Android em userspace, `libhybris`, `mali.ko` nem `bluebinder`. A pilha roda com drivers mainline ou escritos para o aparelho, mais daemons auxiliares em Rust.

Mantenedor: [@vituxdxd](https://github.com/vituxdxd)

Se você já tem o TWRP no relógio e quer ir direto para a instalação, abra [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md). Para ver cada mudança feita sobre o Linux 7.4.0 oficial, veja [docs/KERNEL-CHANGES.md](docs/KERNEL-CHANGES.md).

## Estado atual

O kernel rodando hoje no relógio é o `v133 #10`, construído com os 27 patches deste repositório sobre a base `c912c0c963de`. A última imagem rootfs limpa empacotada pelo Yocto é a `v113 #108` (`v2026.12.26-k7.4-b108`); as mudanças do `v114` ao `v133` (decoder VSP V4L2, ajustes do DW99, Energy Model, deep sleep e loader `pm_sys`) já estão nos patches e na camada `yocto/meta-ai35g/`.

| Área | Situação |
|---|---|
| Boot e kernel | Linux 7.4.0 (`c912c0c963de` + 27 patches), empacotado no formato SPRD DTB com assinatura AVB. O watchdog `/wd` de 120 s é opcional via `/sdcard/.ai35g-test-boot`; em boots normais fica desligado |
| Display e AOD | AMOLED Chipone CO5300 (412x502 @ 60 Hz, modo comando) com DPU lite-r1p0, idle-mode AOD (`DCS 0x39/0x38`), gating dinâmico de TE e agenda de horário no Settings |
| GPU | Mali-T820 com Panfrost (`HW_ISSUE_10649` / `JS_CONFIG_START_MMU`). Usa `PAN_MESA_DEBUG=noafbc` para contornar `DATA_INVALID_FAULT` em jobs multi-tile |
| Entrada | Touch Hynitron CST3xx/CST9217 (5 pontos, filtro de frame malformado), double-tap wake upstream no MCE, botão Power via PMIC EIC e coroa rotativa (`ai35g-crownd`) |
| Energia e CPU | Bateria SC2721 FGU com OCV compensado por queda IR e status de carga. DVFS `cpufreq` (`sprd-sc9832e`, `transition_latency=500 us`, Energy Model com `dynamic-power-coefficient = <135>`) desliga o MPLL em 768 MHz. O `sprd-efuse` somente leitura confirmou silício `BIN 4, low_volt=1` (OPPs `4-1-65` validadas). `core-pd` em `100/700/2500 us`, `HZ_100`, `power_allocator` (trips `70/85/110 C`), gating de 8 clocks ociosos, `pd_gpu` e `PD_MM_TOP` desligado no boot até abrir `/dev/video0` |
| Deep sleep (`mem=deep`) | `ai35g-pmsys-load.service` carrega o firmware Cortex-M4 `pm_sys` direto da partição local `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`) depois de `ai35g-wcn-init.service`, liga `AON_EB1 BIT(22)` e `AON_EB2 BIT(14)` para boot a frio, solta `CM4_SYS_SOFT_RST` e `CM4_CORE_SOFT_RST`, e muda `mem_sleep` para `deep` quando `cm4_sts & 2` e `sp_dslp_ena & 1`. O patch `0027` (`ai35g-sharkle-pm.c` + `arm,no-tick-in-suspend`) salva/restaura `AP_AHB`, `AP_APB`, `AP_CLK`, `AON_APB` e `INTC` e mantém o relógio sincronizado com o `sc2721-rtc`. No primeiro ciclo após o boot, o sistema desligou `AP_SYS` e `PUB_SYS` (`ap_deep=+1`, `pub_deep=+1`, `ap_lslp=+1`, 15 registradores `AP_AHB` e 6 `AP_CLK` restaurados) e acordou no segundo exato pelo alarme do `sc2721-rtc` (`d_wall == d_rtc`) |
| Wi-Fi e Bluetooth | WCN Marlin2 nativo com bootstrap, SIPC, `wlan0` e `hci0` validados ao mesmo tempo (perda zero no teste local). O patch `0027` corrige um Oops em `cfg80211_rx_mgmt_ext+0x44` ao inicializar `wiphy->mgmt_stypes` |
| Áudio e microfone | ALSA nativo SC9832E VBC + SC2721 (alto-falante mono e microfone com ganho digital de +18 dB no ADC0). O PulseAudio registra um aviso inofensivo `ALSA woke us up` ao abrir captura |
| GNSS (GPS/GLONASS/BeiDou) | Driver integrado SharkLE GE2 em `/dev/sttygnss0`. A calibração inicial de RF roda antes de subir o `btwf`, sem derrubar o Wi-Fi; dentro de casa entregou 25 KB de telemetria e pacotes PVT em 8 s |
| Armazenamento e RAM | eMMC Samsung `QE13MB` em HS400 Enhanced Strobe (`265 MB/s` em leitura sequencial), `ZRAM` de 512 MiB LZ4, `PSI` e `MGLRU`. Recursos de servidor como `THP`, `KSM`, `NUMA`, `SCHED_SMT`, `SVE`, `KEXEC`, `MEMTEST` e `RCU_TRACE` ficam desligados |
| Sensores | Acelerômetro SC7A22 (contador de passos por hardware e cache de 6 bytes / 35 ms), magnetômetro AF6837 (cache de 6 bytes / 15 ms) e sensor Hall 3D OCH1970 em IIO/I2C. Com `default_interval = 250` ms no `primaryuse.conf`, as interrupções do `i2c-2` caíram de `486` para `8 IRQs/s` |
| Vídeo por hardware (VSP) | Decoder H.264 stateful V4L2 escrito do zero (`ai35g_vsp`, patch `0024`): `48/48` no `v4l2-compliance`, `14/14` hashes MD5 idênticos ao software no `ffmpeg -c:v h264_v4l2m2m` (1080p High com cerca de 8x menos CPU), GStreamer `v4l2h264dec` e `mpv --profile=fast --vo=gpu --gpu-context=wayland --hwdec=v4l2m2m-copy` rodando liso até 720p |
| Ajuste de runtime | `ai35g-tuning.service` define `schedutil/rate_limit_us=20000` (trocas `768 <-> 1300 MHz` caíram de `105/s` para `13-19/s`), mantém `power_allocator` nas zonas térmicas e ativa `zram0` (512 MiB LZ4) |
| Hora e rede | `systemd-timesyncd` e ConnMan usam `pool.ntp.org`; `tmpfiles.d/ai35g-timed.conf` garante `/var/lib/timed/shared_events`. Nenhuma credencial de rede vai na imagem |
| USB ADB | FunctionFS sob `ai35g-usb-adb.service`, com parada síncrona do canal DMA no `sprd_musbhsdma` (corrige o Oops que derrubava o `adbd`) |

## O que ainda falta testar ou corrigir

Nem tudo está fechado. Se você for instalar agora, conte com os pontos abaixo:

- Deep sleep nos ciclos 2, 3 e seguintes: depois que o primeiro ciclo entra em `ap_deep=+1` e `pub_deep=+1` e acorda pelo `sc2721-rtc`, os ciclos seguintes dormem pelo tempo exato do RTC (`d_wall == d_rtc`), mas os contadores `ap_deep` e `pub_deep` ficaram em `+0` nos testes de 7 a 20 s (`AP_AHB` não resetou). Ainda não descobri o motivo.
- Reteste do `pm_sys` em boot a frio: a correção em `ai35g-pmsys-load.py` (`AON_EB1 BIT(22)` e `AON_EB2 BIT(14)`, reset de `CM4_SYS`/`CM4_CORE`, cópia de 32 bits) foi gravada e instalada, mas falta validar após um reboot completo segurando o botão Power.
- Medição de corrente fora do cabo USB em `deep` para saber a autonomia real com tela apagada.
- Fix de satélite GPS ao ar livre (`$GPGGA`/`$GNRMC`): dentro de casa já chegam dados RF, mas não testei a céu aberto.
- Contagem de passos caminhando (`SC7A22`) e calibração hard-iron da bússola (`AF6837`).
- Sensor cardíaco/PPG e sensor de brilho automático: não responderam no I2C mesmo com `vddsim2` ligado. A imagem de fábrica também marca `jx.heartrate=false`.
- Reset USB bruto pelo host (`USBDEVFS_RESET`) pode deixar o ADB offline até reiniciar o relógio.
- O `mpv` em 1080p perde frames (`21/60` no teste) por causa da cópia CPU para GPU no Mali-T820. Até 720p roda sem drops.
- Ainda não há artefatos publicados na aba Releases do GitHub (`ai35g-updater` com assinatura Ed25519 existe apenas como desenho em [docs/UPDATE-CHANNEL.md](docs/UPDATE-CHANNEL.md)).

## Próximos projetos em Rust

A ideia é manter os apps nativos leves para 1,78 GiB de RAM e tela de 412x502. Três frentes estão planejadas em Rust:

1. Navegador nativo em Rust: cheguei a testar um build antigo com Servo (ficou ruim e apaguei) e descartei compilar o Chromium com Ozone Wayland porque o peso não compensa numa tela de pulso. O plano agora é escrever ou adaptar um navegador enxuto em Rust integrado ao menu do AsteroidOS, usando o pipeline V4L2/Wayland quando houver vídeo.
2. Fork do ZapFast em Rust: adaptar o ZapFast para a tela retangular do relógio, com navegação por toque e coroa rotativa, consumo baixo em segundo plano e empacotamento direto na camada `meta-ai35g`.
3. Muse AI gadget em Rust: um cliente/gadget nativo em Rust voltado ao uso no pulso, aproveitando o microfone VBC/SC2721 e o alto-falante já funcionais no ALSA.

Nenhum desses três está pronto neste repositório ainda. Conforme saírem protótipos testados no hardware, vão entrar aqui ou em repositórios ligados a este.

## Documentação

Português (BR):
- [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md): passo a passo de instalação pelo TWRP, backup e volta para o Android.
- [docs/KERNEL-CHANGES.md](docs/KERNEL-CHANGES.md): referência completa dos 27 patches sobre o Linux 7.4.0 mainline, drivers criados, tuning do DW99 e deep sleep.
- [docs/upstream-bugs.md](docs/upstream-bugs.md): bugs reais do Linux 7.4.0 encontrados no bring-up e notas para envio upstream.
- [docs/UPDATE-CHANNEL.md](docs/UPDATE-CHANNEL.md): desenho do canal de atualizações via GitHub Releases e assinatura Ed25519.
- [docs/clean-image-2026-12-23.md](docs/clean-image-2026-12-23.md): registro histórico da primeira imagem rootfs limpa.

English:
- [README.en.md](README.en.md)
- [docs/en/INSTALL-TWRP.md](docs/en/INSTALL-TWRP.md)
- [docs/en/KERNEL-CHANGES.md](docs/en/KERNEL-CHANGES.md)
- [docs/en/UPSTREAM-BUGS.md](docs/en/UPSTREAM-BUGS.md)
- [docs/en/UPDATE-CHANNEL.md](docs/en/UPDATE-CHANNEL.md)

## Firmwares proprietários

Os arquivos `wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin` e `pm_sys` não estão neste repositório e não vão para as Releases. Dois motivos: direito autoral dos binários da UNISOC e compatibilidade entre lotes diferentes do relógio.

No primeiro boot, o serviço `ai35g-extract-fw.service` executa `scripts/ai35g-extract-fw.sh`, lê em modo somente leitura as partições do próprio eMMC do aparelho (`mmcblk0p25`, `mmcblk0p23` e `mmcblk0p24`) e grava os três arquivos em `/lib/firmware/`. O `pm_sys` do Cortex-M4 funciona no mesmo princípio: `ai35g-pmsys-load.py` lê os bytes anteriores ao rodapé `AVB0` direto de `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`) e copia para a IRAM em `0x50800000`.

O único binário pequeno de rádio no repositório é `ai35g_wcn_cali.bin` (3.920 bytes), uma tabela genérica de calibração de RF sem endereço MAC nem número de série.

## Imagens de release (`v2026.12.26-k7.4-b108`)

A última imagem empacotada do Yocto (783 pacotes, ext4 de 1280 MiB com 726 MiB usados e 439 MiB livres) tem os hashes abaixo registrados para conferência. Ainda não subi os arquivos `.zst` para a aba Releases deste repositório; enquanto isso não acontece, você pode compilar pela camada `yocto/meta-ai35g/`.

| Arquivo | Tamanho | SHA-256 |
|---|---|---|
| `asteroid-boot.img.zst` | 12.215.274 bytes | `591321332c3a7ada83e174e373c76d99692691e9c4c58255066d819f4ded54c2` |
| `asteroidos.ext4.zst` | 251.712.420 bytes | `a349a86029c82ad72286e9ec681a0d6205555e369e7607e76fd30f1774e74341` |

Hashes das imagens descompactadas:
- `asteroid-boot.img` (`v113 #108`, 36.700.160 bytes): `4b6b54d554a803a2b7a068471724bcdaccccdfa96adbcde722dda144356e0ea0`
- `asteroidos.ext4` (1.342.177.280 bytes): `2147e512e2c320a2ff0da9658499f297ec91f1e018ea0629ac83b651196766e4`

## Estrutura do repositório

- `patches/`: 27 patches em formato `git format-patch` / diff unificado para Linux 7.4.0, mais o fragmento `patches/ai35g-dw99-opt.fragment`.
- `scripts/`: `force-twrp.sh` (grava `boot-recovery` em `misc`/`mmcblk0p4` via `adb` ou gera `misc-recovery.bin` para `spd_dump`), `ai35g-extract-fw.sh`, `make-release-manifest.py`, `pack_k74.py`, `shim.S`, `rootfs-init.sh`, `wd.c`, `ai35g-usb-adb.sh` e `ai35g-sprddtb.rs`.
- `rust/daemons/`: `ai35g-propd`, `ai35g-powerd`, `ai35g-crownd`, `ai35g-sensord`, `ai35g-bootimg` e `ai35g-sprddtb`.
- `rust/tools/`: utilitários de teste (`vtouch`, `evread`, `touchdump`).
- `yocto/meta-ai35g/`: camada BSP avulsa, sem fork do AsteroidOS. Instruções em [yocto/README.md](yocto/README.md).
- `rootfs/`: arquivos de referência de configuração e watchface.
- `docs/`: documentação em PT-BR, subpasta `docs/en/` em inglês e capturas de tela em `docs/screenshots/`.

## Como compilar o kernel

Você precisa de `aarch64-linux-gnu-gcc`, `make`, `dtc`, toolchain Rust (para `ai35g-sprddtb`) e `avbtool`:

```sh
# Base: Linux 7.4.0 (commit c912c0c963de)
git am patches/000*.patch patches/001*.patch patches/002[0-6]*.patch
patch -p1 < patches/0027-ai35g-deep-sleep-pmsys-and-wifi-mgmt-fix.patch
make ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- ai35g_defconfig
make -j$(nproc) ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- Image
make -j$(nproc) ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- sprd/sc9832e-ai35g.dtb
```

O `0027` foi exportado com `diff -uN`, por isso o `patch -p1` acima evita erro de cabeçalho no `git am`. O `scripts/pack_k74.py` empacota kernel, initramfs e DTB no formato SPRD e assina com AVB (`--kernel`, `--ramdisk`, `--dtb`, `--out`, `--shim`, `--template`, `--avbtool`, `--key`). Ajuste os caminhos para o seu ambiente. A chave privada AVB não faz parte deste repositório.

## Hardware

| Componente | Detalhe |
|---|---|
| SoC | UNISOC SL8541E / SC9832E (*sharkle*), 4x ARM Cortex-A53 |
| GPU | ARM Mali-T820 (Panfrost) |
| RAM | 1.785 MiB visíveis |
| Display | Chipone CO5300, AMOLED 412x502 @ 60 Hz, modo comando |
| PMIC | Spreadtrum SC2721 |
| Touch | Hynitron CST3xx/CST9217 (`i2c-3`, `0x5a`), 5 pontos |
| Entrada física | Botão Power (PMIC EIC) e coroa rotativa |
| Armazenamento | eMMC Samsung `QE13MB` (HS400 Enhanced Strobe) |
| Conectividade | WCN Marlin2 (Wi-Fi/BT) e GNSS integrado SharkLE GE2 |
| USB | MUSB gadget (ADB via FunctionFS) |
| Partições principais | `recovery` p3, `misc` p4, `gpsgl` p23, `gpsbd` p24, `wcnmodem` p25, `pm_sys` p31, `boot` p32, `userdata` p38 |

## Créditos e licença

Mantido por [@vituxdxd](https://github.com/vituxdxd). Feito em cima de Linux, Mesa/Panfrost, AsteroidOS, `qml-asteroid`, FFmpeg, GStreamer e `mpv`. Os patches do kernel seguem a licença GPL-2.0. Os daemons em Rust e a camada `meta-ai35g` seguem MIT (veja o campo `LICENSE` nas receitas).
