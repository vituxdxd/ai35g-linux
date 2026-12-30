# Camada Yocto `meta-ai35g`

Não há fork do AsteroidOS neste repositório. O build usa os repositórios oficiais do AsteroidOS (`meta-asteroid`, `meta-asteroid-community`, `meta-qt6`, `oe-core`) e adiciona apenas a camada `yocto/meta-ai35g` como BSP para a máquina `ai35g`.

A cópia em `yocto/meta-ai35g/` acompanha a configuração atual da imagem (kernel 7.4, WCN Marlin2, áudio VBC/SC2721, GNSS GE2, decoder VSP V4L2 H.264, `ffmpeg`/`v4l-utils`/`mpv`, extração automática de firmware no primeiro boot, NTP em `pool.ntp.org`, agendamento de AOD e ajuste de runtime `ai35g-tuning.service`).

## O que a camada instala e altera

- Máquina `conf/machine/ai35g.conf` sem `libhybris`, `bluebinder`, `android-system` nem módulos de kernel vendor, mantendo `android-tools-adbd` via FunctionFS, `ffmpeg`, `v4l-utils`, `mpv` e 512 MiB extras na imagem ext4 (`IMAGE_ROOTFS_EXTRA_SPACE = "524288"`).
- `recipes-core/ai35g-daemons/`: binários Rust (`ai35g-propd`, `ai35g-powerd` orientado a eventos com `inotify` e `Condvar`, `ai35g-crownd`, `ai35g-sensord`), `ai35g-usb-adb.service`, `ai35g-wcn-init.service`, `ai35g-extract-fw.{sh,service}`, `ai35g-pmsys-load.{py,service}` (carrega `pm_sys` de `/dev/disk/by-partlabel/pm_sys` para habilitar `mem=deep` e envia `AT+ARMLOG=0`/`AT+LOGLEVEL=0` ao Marlin2), `ai35g-tuning.service` (`rate_limit_us=20000`, `power_allocator`, `zram0` 512 MiB LZ4), `99-ai35g-persistent.conf` (`SyncIntervalSec=5m`), `ai35g-timed.conf` (`tmpfiles.d`), `ai35g-ntp.conf` (`pool.ntp.org`), `connman-main.conf`, regras `wpa_supplicant` sem P2P e tabela de calibração `ai35g_wcn_cali.bin` (sem MAC nem serial).
- `recipes-asteroid/`: ajustes do compositor (`eglfs_kms`, `PAN_MESA_DEBUG=noafbc`, `linux-dmabuf-unstable-v1`), modo ambiente DRM para AOD, toque duplo na área da hora na watchface para apagar e bloquear a tela (`0003-launcher-double-tap-clock-sleep.patch`), página About (`@vituxdxd`, SoC, CPU, GPU), agenda de horário do AOD e controles de desligamento automático, tempo de tela (`15 s` / `30 s` / `1 min` / `2 min` / `5 min`) e toque duplo na hora em Settings -> Display com tradução PT-BR e EN (`0003-display-add-auto-screen-off.patch`).
- `recipes-graphics/mesa/`: Panfrost + `libclc` + `-Dlegacy-wayland=bind-wayland-display`.
- `recipes-nemomobile/mce/`: double-tap wake upstream restaurado, correção do brilho em blank/LPM e desligamento automático da tela por inatividade (`inhibit_blank_mode=0`, `tklock_blank_disable=0`, dim em 15 s, apagamento em 18 s).
- `recipes-nemomobile/sensorfw/`: correção de eixos e unidades do magnetômetro via IIO e `default_interval = 250` ms / `500` ms para evitar polling agressivo no `i2c-2`.
- `recipes-multimedia/pulseaudio/`: configuração mono para o alto-falante interno sem `module-rescue-streams`.
- `recipes-qt/qt6/qtmultimedia_%.bbappend`: remove `ffmpeg` do `PACKAGECONFIG` porque `LICENSE_FLAGS_ACCEPTED="commercial"` (necessário para `gstreamer1.0-libav`) liga o plugin FFmpeg do QtMultimedia, que exige headers X11 ausentes neste alvo Wayland/EGLFS.

O ajuste em `yocto/meta-asteroid/recipes-qt/qt6/qtwayland_%.bbappend` adiciona `DEPENDS += " libdrm virtual/egl"` para compilar o plugin `linux-dmabuf-unstable-v1`.

## Notas para compilar

Antes de rodar o `bitbake asteroid-image`:

1. Compile os daemons em Rust (`rust/daemons/`) para `aarch64-unknown-linux-gnu` em modo release e faça `strip --strip-unneeded`. A receita `ai35g-daemons_0.1.bb` usa `SRC_URI = "file:///srv/ai35g/..."`, então ajuste esses caminhos para o seu ambiente de build (ou copie os binários para lá).
2. Em `build/conf/local.conf`, adicione `LICENSE_FLAGS_ACCEPTED:append = " commercial"` porque `gstreamer1.0-libav`, `ffmpeg` e `mpv` exigem a flag comercial.

- `CONFIG_PM_DEBUG=y` e `CONFIG_PM_SLEEP_DEBUG=y`: ligados no `config-7.4-v128` em diante (incluindo o `v138`) para diagnóstico de suspend.
- `ai35g-powerd`: no `v138`, deixou de escrever `s2idle` em `/sys/power/mem_sleep` no arranque para não disputar corrida com o `ai35g-pmsys-load.service`.
- Extras de desenvolvimento usados no `local.conf` da VM de build (`yocto/`): `allow-root-login`, `empty-root-password`, `bash`, `htop` e `packagegroup-tools-bluetooth`.

Com o ambiente do AsteroidOS carregado (`MACHINE=ai35g`):

```sh
source src/oe-core/oe-init-build-env build
bitbake asteroid-image
```
