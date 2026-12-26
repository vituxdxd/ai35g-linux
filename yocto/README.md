# Camada Yocto `meta-ai35g`

Não há fork do AsteroidOS neste repositório. O build usa os repositórios oficiais do AsteroidOS (`meta-asteroid`, `meta-asteroid-community`, `meta-qt6`, `oe-core`) e adiciona apenas a camada `yocto/meta-ai35g` como BSP para a máquina `ai35g`.

A cópia em `yocto/meta-ai35g/` é a versão atual usada na imagem de release (kernel 7.4, WCN Marlin2, áudio VBC/SC2721, GNSS GE2, extração automática de firmware no primeiro boot, NTP em `pool.ntp.org`, agendamento de AOD e navegador Servo).

## O que a camada instala e altera

- Máquina `conf/machine/ai35g.conf` sem `libhybris`, `bluebinder`, `android-system` nem módulos de kernel vendor, mantendo `android-tools-adbd` via FunctionFS e 512 MiB extras na imagem ext4 (`IMAGE_ROOTFS_EXTRA_SPACE = "524288"`).
- `recipes-core/ai35g-daemons/`: binários Rust (`ai35g-propd`, `ai35g-powerd`, `ai35g-crownd`, `ai35g-sensord`), `ai35g-usb-adb.service`, `ai35g-wcn-init.service`, `ai35g-extract-fw.{sh,service}`, `ai35g-ntp.conf` (`pool.ntp.org`), `connman-main.conf`, regras `wpa_supplicant` sem P2P e tabela de calibração `ai35g_wcn_cali.bin` (sem MAC nem serial).
- `recipes-connectivity/servo-bin/`: baixa e empacota o tarball oficial ARM64 do Servo 0.9.0 (`2026-12-16`) em `/opt/servo/servoshell`, já com `strip --strip-unneeded`.
- `recipes-connectivity/ai35g-browser/`: empacota o wrapper em Rust `ai35g-browser`, o zipapp puro em Python `yt-dlp`, `servo-prefs.json` (formato plano com underscores), `watch.css`, toolbar flutuante (`ai35g-toolbar.user.js`), arquivo `.desktop` e ícone SVG em `hicolor` e `asteroid`.
- `recipes-asteroid/`: ajustes do compositor (`eglfs_kms`, `PAN_MESA_DEBUG=noafbc`, `linux-dmabuf-unstable-v1`), modo ambiente DRM para AOD, página About (`@vituxdxd`, SoC, CPU, GPU) e agenda de horário do AOD no Settings.
- `recipes-graphics/mesa/`: Panfrost + `libclc` + `-Dlegacy-wayland=bind-wayland-display`.
- `recipes-nemomobile/mce/`: double-tap wake upstream restaurado e correção do brilho em blank/LPM.
- `recipes-nemomobile/sensorfw/`: correção de eixos e unidades do magnetômetro via IIO.
- `recipes-multimedia/pulseaudio/`: configuração mono para o alto-falante interno sem `module-rescue-streams`.
- `recipes-qt/qt6/qtmultimedia_%.bbappend`: remove `ffmpeg` do `PACKAGECONFIG` porque `LICENSE_FLAGS_ACCEPTED="commercial"` (necessário para `gstreamer1.0-libav`) liga o plugin FFmpeg do QtMultimedia, que exige headers X11 ausentes neste alvo Wayland/EGLFS.

O ajuste em `yocto/meta-asteroid/recipes-qt/qt6/qtwayland_%.bbappend` adiciona `DEPENDS += " libdrm virtual/egl"` para compilar o plugin `linux-dmabuf-unstable-v1`.

## Notas para compilar

Antes de rodar o `bitbake asteroid-image`:

1. Compile os daemons e o navegador em Rust (`rust/daemons/`) para `aarch64-unknown-linux-gnu` em modo release e faça `strip --strip-unneeded`. As receitas `ai35g-daemons_0.1.bb` e `ai35g-browser_0.1.bb` usam `SRC_URI = "file:///srv/ai35g/..."`, então ajuste esses caminhos para o seu ambiente de build (ou copie os binários para lá).
2. Baixe o zipapp oficial `yt-dlp` para `/srv/ai35g/downloads/ai35g-extras/yt-dlp` (ou ajuste o caminho em `ai35g-browser_0.1.bb`).
3. Em `build/conf/local.conf`, adicione `LICENSE_FLAGS_ACCEPTED:append = " commercial"` porque `gstreamer1.0-libav` depende do FFmpeg.

Com o ambiente do AsteroidOS carregado (`MACHINE=ai35g`):

```sh
source src/oe-core/oe-init-build-env build
bitbake asteroid-image
```
