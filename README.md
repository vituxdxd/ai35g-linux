Português (BR) | [English](README.en.md)

# ai35g: AsteroidOS 2.2 e Linux 7.4 no Microwear ULTRA Ai 3 5G

Este repositório reúne o port do Linux 7.4.0 mainline e do AsteroidOS 2.2-nightly (`wrynose`) para o smartwatch Microwear ULTRA Ai 3 5G (`UNISOC SL8541E / SC9832E`, codinome *sharkle*). Não entra Android em userspace, `libhybris`, `mali.ko` nem `bluebinder`. A pilha roda com drivers mainline ou escritos para o aparelho, mais daemons auxiliares em Rust.

Mantenedor: [@vituxdxd](https://github.com/vituxdxd)

Se você já tem o TWRP no relógio e quer ir direto para a instalação, abra [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md) (ou [docs/INSTALL-WINDOWS.md](docs/INSTALL-WINDOWS.md) no Windows com PowerShell). Para ver cada mudança feita sobre o Linux 7.4.0 oficial, veja [docs/KERNEL-CHANGES.md](docs/KERNEL-CHANGES.md).

## Estado atual

O kernel rodando hoje no relógio é o `v138 #15`, construído com os 30 patches deste repositório sobre a base `c912c0c963de`. A imagem `asteroidos.ext4` atual traz `ffmpeg`, `v4l-utils`, `mpv`, `MainVolume2`, `primaryuse.conf` (250 ms), `ai35g-tuning.service`, `ai35g-pmsys-load.{py,service}` (com `AT+ARMLOG=0`/`AT+LOGLEVEL=0` para o Marlin2), `ai35g-powerd` orientado a eventos (zero wakeups parado), desligamento automático, tempo de tela (`15 s` a `5 min`) e toque duplo na área da hora para apagar a tela configuráveis em Configurações > Tela (em PT-BR e EN), além do `journald` com `SyncIntervalSec=5m`.

| Área | Situação |
|---|---|
| Boot e kernel | Linux 7.4.0 (`c912c0c963de` + 30 patches), empacotado no formato SPRD DTB com assinatura AVB. O watchdog `/wd` de 120 s é opcional via `/sdcard/.ai35g-test-boot`; em boots normais fica desligado |
| Display e AOD | AMOLED Chipone CO5300 (412x502 @ 60 Hz, modo comando) com DPU lite-r1p0, idle-mode AOD (`DCS 0x39/0x38`), gating dinâmico de TE, controles em Configurações > Tela com tradução PT-BR/EN (`Apagar tela auto` / `Auto screen off`, `Tempo de tela` / `Screen timeout` em `15 s`, `30 s`, `1 min`, `2 min`, `5 min`, `2 toques na hora apaga` / `Double-tap clock off` para apagar e bloquear na watchface, e `Agenda AOD` / `AOD Schedule`). O patch `0028` adiciona `sprd_drm` suspend/resume, resets `AP_AHB_RST` (`BIT(1)` DPU / `BIT(0)` DSI, iguais ao DW99), `mutex` nas transferências DSI e `sleep_on_zero=false` por padrão. O patch `0029` troca `wake_up_interruptible_all()` por `wake_up_all()` no ISR do DPU, corrigindo a regressão de 6,3 FPS para `60,2 FPS` (`avg=16,60 ms` pós-`mem=deep`) |
| GPU | Mali-T820 com Panfrost (`HW_ISSUE_10649` / `JS_CONFIG_START_MMU`). Usa `PAN_MESA_DEBUG=noafbc` para contornar `DATA_INVALID_FAULT` em jobs multi-tile. O patch `0030` adiciona `sprd_gpu_comp_ops` (`256/307,2/384/512/600 MHz` via `gpll`) e restaura `sprd_sc9832e_gpu_clk_cfg` no `pd_gpu` |
| Entrada | Touch Hynitron CST3xx/CST9217 (5 pontos, filtro de frame malformado), double-tap wake upstream no MCE, botão Power via PMIC EIC e coroa rotativa (`ai35g-crownd`) |
| Energia e CPU | Bateria SC2721 FGU com OCV compensado por queda IR e status de carga. DVFS `cpufreq` (`sprd-sc9832e`, `transition_latency=500 us`, Energy Model com `dynamic-power-coefficient = <135>`) desliga o MPLL em 768 MHz. O `sprd-efuse` somente leitura confirmou silício `BIN 4, low_volt=1` (OPPs `4-1-65` validadas). `core-pd` em `100/700/2500 us`, `HZ_100`, `power_allocator` (trips `70/85/110 C`), gating de 8 clocks ociosos, `pd_gpu` e `PD_MM_TOP` desligado no boot até abrir `/dev/video0` |
| Deep sleep (`mem=deep`) | `ai35g-pmsys-load.service` carrega o firmware Cortex-M4 `pm_sys` direto de `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`), liga `AON_EB1 BIT(22)` e `AON_EB2 BIT(14)` e troca `mem_sleep` para `deep`. Em todo boot e reinício do WCN, `ai35g-pmsys-load.py` envia `AT+ARMLOG=0` e `AT+LOGLEVEL=0` via SIPC `CH_PIPE` (`bufid=5`), desligando o log ARM padrão do Marlin2 que acordava o relógio a cada 2-3 s pela mailbox IRQ 101. Com WCN e Bluetooth ligados (`cp2_sleep_status=0x5a5b5c5d`), o `CH_LOG` e as IRQs da mailbox zeram e o `mem=deep` dorme o alarme RTC completo (`d_rtc=9 s` para 8 s pedidos, `ap_deep=+1`, `pub_deep=+1`, `sts=0x00600006`, wake exclusivo do RTC `aon_msk=0x00040000`). O `ai35g-powerd` usa `inotify` e `Condvar` (zero wakeups em repouso) |
| Wi-Fi e Bluetooth | WCN Marlin2 nativo com bootstrap, SIPC, `wlan0` e `hci0` validados ao mesmo tempo (perda zero no teste local). O patch `0027` corrige um Oops em `cfg80211_rx_mgmt_ext+0x44` ao inicializar `wiphy->mgmt_stypes` |
| Áudio e microfone | ALSA nativo SC9832E VBC + SC2721 (alto-falante mono e microfone com ganho digital de +18 dB no ADC0). O PulseAudio registra um aviso inofensivo `ALSA woke us up` ao abrir captura |
| GNSS (GPS/GLONASS/BeiDou) | Driver integrado SharkLE GE2 em `/dev/sttygnss0`. A calibração inicial de RF roda antes de subir o `btwf`, sem derrubar o Wi-Fi; dentro de casa entregou 25 KB de telemetria e pacotes PVT em 8 s |
| Armazenamento e RAM | eMMC Samsung `QE13MB` em HS400 Enhanced Strobe (`265 MB/s` em leitura sequencial), `ZRAM` de 512 MiB LZ4, `PSI` e `MGLRU`. Recursos de servidor como `THP`, `KSM`, `NUMA`, `SCHED_SMT`, `SVE`, `KEXEC`, `MEMTEST` e `RCU_TRACE` ficam desligados |
| Sensores | Acelerômetro SC7A22 (contador de passos por hardware e cache de 6 bytes / 35 ms), magnetômetro AF6837 (cache de 6 bytes / 15 ms) e sensor Hall 3D OCH1970 em IIO/I2C. Com `default_interval = 250` ms no `primaryuse.conf`, as interrupções do `i2c-2` caíram de `486` para `8 IRQs/s` |
| Vídeo por hardware (VSP) | Decoder H.264 stateful V4L2 escrito do zero (`ai35g_vsp`, patch `0024`): `48/48` no `v4l2-compliance`, `14/14` hashes MD5 idênticos ao software no `ffmpeg -c:v h264_v4l2m2m` (1080p High com cerca de 8x menos CPU), GStreamer `v4l2h264dec` e `mpv --profile=fast --vo=gpu --gpu-context=wayland --hwdec=v4l2m2m-copy` rodando liso até 720p |
| Ajuste de runtime | `ai35g-tuning.service` define `schedutil/rate_limit_us=20000` (trocas `768 <-> 1300 MHz` caíram de `105/s` para `13-19/s`), mantém `power_allocator` nas zonas térmicas e ativa `zram0` (512 MiB LZ4) |
| Hora e rede | `systemd-timesyncd` e ConnMan usam `pool.ntp.org`; `tmpfiles.d/ai35g-timed.conf` garante `/var/lib/timed/shared_events`. Nenhuma credencial de rede vai na imagem |
| USB ADB | FunctionFS sob `ai35g-usb-adb.service`, com parada síncrona do canal DMA no `sprd_musbhsdma` (corrige o Oops que derrubava o `adbd`) |

## Correções e apps desta rodada

- O idioma escolhido em Configurações agora persiste depois de reiniciar: o `pt_BR` entrou na imagem e o `ai35g-localed` grava a escolha em `/etc/locale.conf` e no ambiente do usuário.
- Atalhos de apps e o botão de Configurações do painel rápido reabrem a janela que já está aberta em vez de não fazer nada. O `single-instance` foi reescrito em Rust e o applauncher QML ativa a janela existente.
- O MPV Media Player virou o app Rust `ai35g-media`, com lista de músicas e vídeos do armazenamento e reprodução pelo `mpv` em tela cheia ou só áudio.
- O HTOP virou o app Rust `ai35g-top` (Monitor), com processos, CPU, memória, temperatura e bateria, e opção de encerrar processos do usuário.
- A bússola mostra a direção normalmente com `needs_calibration = 1` no `primaryuse.conf` do sensorfw.
- O canal de atualizações assinado por Ed25519 está implementado em Rust (`ai35g-updaterd`, `ai35g-updates` e `ai35g-updater`), agora com migração automática de dados do usuário no primeiro boot (`ai35g-migrate-user-data.service`) e confirmação pós-boot antes de liberar o rollback. O passo a passo está em [docs/UPDATE-CHANNEL.md](docs/UPDATE-CHANNEL.md).
- Nova página Configurações > SSH mostrando o IP local do relógio, controle para ligar/desligar o serviço, escolha de porta (`22`, `2222`, `8022`, `22222`), autenticação por senha e acesso root somente por chave, bloqueando senhas vazias ao aplicar.
- Tela Apps abertos (Recentes) redesenhada no estilo do AsteroidOS, com card ativo centralizado, título fixo sem sobreposição, "Fechar tudo" encerrando todos os apps e transição de retorno sem piscada preta.
- Ordem de desligamento ajustada (`ai35g-shutdown-guard.service` e `user@1000.service.d`) para que Energia > Reiniciar conclua sem travar no Bluetooth ou no MCE.
- ZapFast (`v0.23.0-ai35g.1`) e Muse Watch (com ícone do mascote no lançador) agora já vêm incluídos na imagem de release pronta para uso, sem dados pessoais nem credenciais.
 - O fundo animado `FlatMesh` redesenhava a tela umas 11 vezes por segundo no launcher e em todo app Qt, o que gerava uso contínuo de GPU e travamentos visuais. Agora ele inicia parado e pode ser ligado em Configurações > Bateria. Com o fundo parado, launcher e apps deixaram de gerar IRQs de GPU em repouso.
 - Nova página Configurações > Bateria, com o título "Economia de bateria": reúne as opções que mais consomem e explica em uma linha o que cada uma faz. Dá para controlar Wi-Fi, Bluetooth, tela sempre ativa (AOD), apagar tela automático com tempo de 15 s a 5 min, brilho, toque e inclinação para acordar (quando disponível), fundo animado, vibração ao tocar, fechar apps ao apagar e perfil de energia (Padrão, Turbo e Eco, aplicado pelo `ai35g-powerd`). Os valores padrão continuam sendo os do uso normal do sistema; quem quiser mais autonomia desliga o que não usa. O modem celular já fica desligado por padrão. O menu em PT-BR também trocou o rótulo cortado "Modo criado-mudo" por "Modo noturno" e traduziu "Quick Panel" para "Painel rápido".
 - `ai35g-top`, `ai35g-updates` e `muse-watch-ui` param de consultar dados e redesenhar quando a janela sai do primeiro plano. Eles perguntam ao compositor por D-Bus qual processo está na frente e retomam a atualização assim que o app é reaberto.
- `systemd-networkd-wait-online.service` ficou mascarado no relógio e na receita `ai35g-daemons`, porque a rede é gerenciada pelo ConnMan e o serviço só atrasava o boot. Arquivos systemd gravados fora do pacote também voltaram para permissão 644.
 - Os apps próprios Monitor (`ai35g-top`), MPV Player (`ai35g-media`), Atualizações (`ai35g-updates`) e Muse foram redesenhados no visual do AsteroidOS: fundo FlatMesh nativo com a paleta de cada app, cabeçalho `PageHeader`, texto branco em Noto Sans/SemiCondensed, discos circulares translúcidos, separadores finos e botões sem cartões navy/índigo. As cores dos atalhos no lançador também foram alinhadas. As funções de cada app foram mantidas, e a rolagem por arrasto foi corrigida no Muse e nos textos roláveis do Atualizações.

## O que ainda falta testar ou corrigir

Nem tudo está fechado. Se você for instalar agora, conte com os pontos abaixo:

- Autonomia real em standby prolongado fora do cabo USB: o wake precoce de 2 s causado pelo `+ARMLOG: 1` do Marlin2 foi corrigido e o `mem=deep` já dorme o ciclo inteiro com `ap_deep=+1` e `pub_deep=+1`, mas ainda falta medir a taxa de descarga em horas de uso fora do carregador.
- `print_hex_dump` no `sprd_dsi_dump_regs()` ainda usa `KERN_INFO` (imprime 16 linhas hex por dump mesmo após o `pr_debug` no cabeçalho do `0030`); fica pendente trocar para `KERN_DEBUG`.
- Fix de satélite GPS ao ar livre (`$GPGGA`/`$GNRMC`): dentro de casa já chegam dados RF, mas não testei a céu aberto.
- Contagem de passos ao caminhar (`SC7A22`) e calibração da bússola em movimento: a direção já aparece, mas ainda falta validar a calibração fora do repouso.
- Sensor cardíaco/PPG e sensor de brilho automático: não responderam no I2C mesmo com `vddsim2` ligado, e a imagem de fábrica marca `jx.heartrate=false`. O app de batimentos saiu do menu; o sensor de luz continua indisponível.
- Reset USB bruto pelo host (`USBDEVFS_RESET`) pode deixar o ADB offline até reiniciar o relógio.
- O `mpv` em 1080p perde frames (`21/60` no teste) por causa da cópia CPU para GPU no Mali-T820. Até 720p roda sem drops.

## Projetos em Rust para o relógio

A ideia é manter os apps nativos leves para 1,78 GiB de RAM e tela de 412x502:

1. ZapFast (`vituxdxd/zapfast`, `v0.23.0-ai35g.1`): já pronto e incluído na imagem de release, adaptado para a tela retangular, com teclado próprio e barra inferior.
2. Muse Watch: daemon + UI em Rust (`eframe 0.38`) integrados à imagem de release com 17 comandos locais e ícone do mascote no lançador.
3. Navegador nativo em Rust (pendente): cheguei a testar um build antigo com Servo (ficou ruim e apaguei) e descartei compilar o Chromium com Ozone Wayland porque o peso não compensa numa tela de pulso. A ideia segue sendo um navegador enxuto integrado ao menu do AsteroidOS.

## Documentação

Português (BR):
- [docs/INSTALL-TWRP.md](docs/INSTALL-TWRP.md): passo a passo de instalação pelo TWRP (Linux/macOS), backup e volta para o Android.
- [docs/INSTALL-WINDOWS.md](docs/INSTALL-WINDOWS.md): mesmo passo a passo adaptado para Windows com PowerShell (`winget`, `Get-FileHash`, `adb pull` seguro e corte do `pm_sys` em PowerShell).
- [docs/KERNEL-CHANGES.md](docs/KERNEL-CHANGES.md): referência completa dos 30 patches sobre o Linux 7.4.0 mainline, drivers criados, tuning do DW99, deep sleep e correções de DPU/GPU.
- [docs/upstream-bugs.md](docs/upstream-bugs.md): bugs reais do Linux 7.4.0 encontrados no bring-up e notas para envio upstream.
- [docs/UPDATE-CHANNEL.md](docs/UPDATE-CHANNEL.md): canal de atualizações via GitHub Releases com assinatura Ed25519, daemon, CLI, app no relógio e recuperação.
- [docs/clean-image-2026-12-23.md](docs/clean-image-2026-12-23.md): registro histórico da primeira imagem rootfs limpa.

English:
- [README.en.md](README.en.md)
- [docs/en/INSTALL-TWRP.md](docs/en/INSTALL-TWRP.md)
- [docs/en/INSTALL-WINDOWS.md](docs/en/INSTALL-WINDOWS.md)
- [docs/en/KERNEL-CHANGES.md](docs/en/KERNEL-CHANGES.md)
- [docs/en/UPSTREAM-BUGS.md](docs/en/UPSTREAM-BUGS.md)
- [docs/en/UPDATE-CHANNEL.md](docs/en/UPDATE-CHANNEL.md)

## Firmwares proprietários

Os arquivos `wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin` e `pm_sys` não estão neste repositório e não vão para as Releases. Dois motivos: direito autoral dos binários da UNISOC e compatibilidade entre lotes diferentes do relógio.

No primeiro boot, o serviço `ai35g-extract-fw.service` executa `scripts/ai35g-extract-fw.sh`, lê em modo somente leitura as partições do próprio eMMC do aparelho (`mmcblk0p25`, `mmcblk0p23` e `mmcblk0p24`) e grava os três arquivos em `/lib/firmware/`. O `pm_sys` do Cortex-M4 funciona no mesmo princípio: `ai35g-pmsys-load.py` lê os bytes anteriores ao rodapé `AVB0` direto de `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`) e copia para a IRAM em `0x50800000`.

O único binário pequeno de rádio no repositório é `ai35g_wcn_cali.bin` (3.920 bytes), uma tabela genérica de calibração de RF sem endereço MAC nem número de série.

## Imagens de release (`v2027.01.02-k7.4-v138`)

A release publicada na aba [Releases](https://github.com/vituxdxd/ai35g-linux/releases/tag/v2027.01.02-k7.4-v138) traz o sistema completo rodando no relógio (`v138 #15` + rootfs AsteroidOS de 1,5 GiB pronto para instalar, sem os firmwares proprietários `wcnmodem.bin`/`gpsgl.bin`/`gpsbd.bin`/`pm_sys`). Inclui preservação automática de dados do usuário em atualizações OTA, Configurações > Bateria e SSH, Apps abertos no visual do AsteroidOS, correção de reinício, fundo `FlatMesh` estático por padrão e os apps Monitor, MPV, Atualizações, ZapFast e Muse Watch já instalados.

| Arquivo | Tamanho | SHA-256 |
|---|---|---|
| `asteroid-boot.img.zst` | 12.251.181 bytes | `c20519f235e44e03bf2352491d5842915e109833d8baddd7d524a4a2ea0f93f6` |
| `asteroidos.ext4.zst` | 267.158.725 bytes | `8c029d92ce414f2510bff4f50f1f695ca6d082504b85824478b1405da4ff0936` |

Hashes das imagens descompactadas:
- `asteroid-boot.img` (`v138 #15`, 36.700.160 bytes): `0d539aa6f56c1275928a20504c2381c62987f11e9b3d01bf41ddde03cbc93385`
- `asteroidos.ext4` (1.610.612.736 bytes): `2fab9b3f70203156a8da443d6c9b2dc682d4a4daa557d9cc97fce113c1d72432`

## Estrutura do repositório

- `patches/`: 30 patches em formato `git format-patch` / diff unificado para Linux 7.4.0, mais o fragmento `patches/ai35g-dw99-opt.fragment`.
- `scripts/`: `force-twrp.sh` (grava `boot-recovery` em `misc`/`mmcblk0p4` via `adb` ou gera `misc-recovery.bin` para `spd_dump`), `ai35g-extract-fw.sh`, `make-release-manifest.py`, `sign-release-manifest.py`, `pack_k74.py`, `shim.S`, `rootfs-init.sh`, `wd.c`, `ai35g-usb-adb.sh` e `ai35g-sprddtb.rs`.
- `rust/daemons/`: `ai35g-propd`, `ai35g-powerd`, `ai35g-crownd`, `ai35g-sensord`, `ai35g-localed`, `ai35g-bootimg` e `ai35g-sprddtb`.
- `rust/updater/`: `ai35g-updaterd` (daemon root), `ai35g-updater` (CLI) e a biblioteca de assinatura/hashes/descompressão.
- `rust/apps/`: `ai35g-top` (Monitor), `ai35g-media` (MPV Player) e `ai35g-updates` (Atualizações), todos em `eframe` 0.38.
- `rust/plugins/single-instance/`: substituto em Rust do helper `single-instance` do mapplauncherd.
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
patch -p1 < patches/0028-ai35g-fix-dpu-dsi-hang-and-apahb-reset.patch
patch -p1 < patches/0029-ai35g-fix-dpu-wake-up-all-60fps.patch
patch -p1 < patches/0030-ai35g-gpu-clk-mux-pd-shadow-and-dsi-log.patch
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
