# Imagem rootfs limpa — 2026-12-23

Gerada no ambiente Yocto/AsteroidOS da VM de build com:

```sh
bitbake -c cleansstate ai35g-daemons mce
bitbake asteroid-image
```

## Artefato

| Item | Valor |
|---|---|
| Arquivo | `asteroid-image-ai35g.rootfs-20261223163740.ext4` |
| Tamanho | 797.741.056 bytes |
| SHA-256 | `9928b8615a4bad20797f53c185cfac879edd1ef5749d24b8e62229f0bfd31b66` |
| Manifest | `asteroid-image-ai35g.rootfs-20261223163740.manifest` (733 pacotes) |
| SHA-256 manifest | `bd821535110d785d62823b846620e00b50053cee78ee9f388c9e02cdf7d83ef7` |
| Kernel de teste | Linux 7.4.0 `ai35g-gebafe9a9cd7f` (`linux74-boot-v76-rootfs.img`, SHA `ed20d6754476303b9fbe35322eac491960547c394a1493e6bdd76fd974daca0c`) |

O arquivo também foi copiado para `out/clean-image-20261223/` no host de
desenvolvimento.

## Conteúdo / alterações na camada `meta-ai35g`

- Máquina `ai35g` sem providers Android/hybris/`android-system-image`;
  `IMAGE_FSTYPES += "ext4"`; `IMAGE_INSTALL` com `android-tools-adbd`,
  `ai35g-daemons`, `swclock-offset`, `asteroid-hrm`, `asteroid-compass`,
  `wireless-regdb-static`; sem `android-ai35g`, módulos vendor, `bluebinder`,
  `sensorfw-hybris-hal-plugins` ou `udev-droid-system`.
- `ai35g-daemons` só instala/habilita `ai35g-propd` (sysinit),
  `ai35g-powerd`, `ai35g-crownd` e `ai35g-usb-adb`, além de mascarar
  `usb-moded.service`, `init_gfs.service` e `android-tools-adbd.service`;
  `ai35g-usb-adb.service` com `Restart=always`, `StartLimitIntervalSec=0` e
  `OOMScoreAdjust=-1000`; binários Rust reconstruídos sem o serial de
  fábrica no fallback.
- Compositor: `10-platform.conf` com `eglfs_kms`, `PAN_MESA_DEBUG=noafbc`,
  `QT_QPA_EGLFS_KMS_ATOMIC=1`, `QT_WAYLAND_HARDWARE_INTEGRATION=linux-dmabuf-unstable-v1`
  e `/etc/ai35g-eglfs-kms.json`; `20-device.conf` sem hybris.
- `/etc/environment` recebe `PAN_MESA_DEBUG=noafbc` via bbappend de `libpam`
  (apps/boosters também herdam o workaround do T820).
- MCE `builtin-gconf.values`: `ps_enabled=false`, brilho 60, sem ALS, dim 15s.
- `/etc/os-release` e `/etc/machine-info`: `MAINTAINER="@vituxdxd"`,
  `HARDWARE_MODEL/CODENAME/SOC`, `KERNEL`, `PRETTY_NAME` e timezone
  `America/Sao_Paulo`; `/etc/hostname = ai35g`.
- `99-ai35g-persistent.conf` com `SystemMaxUse=16M`, `RuntimeMaxUse=8M`,
  `SystemKeepFree=48M`, `MaxRetentionSec=7day`.
- Watchface `000-default-digital.qml`: clamp do índice `chargecolor` (0..2).
- Patches About (`qml-asteroid` + `asteroid-settings`) com leitura
  procfs/sysfs via `readAll` e quebra de linha para textos longos.

## Validação no hardware (2026-12-23)

- Imagem colocada em `/mnt/sdcard/media/0/asteroidos.ext4` (p38); o rootfs
  anterior de desenvolvimento ficou em `asteroidos-work.ext4` e também está
  salvo no host de build.
- Boot com kernel v76 em ~17 s até ADB; hostname `ai35g`; `/etc/os-release`
  com `2.2-nightly (ai35g)`, `MAINTAINER=@vituxdxd`, `BUILD_ID` e campos de
  hardware.
- Serviços: `ai35g-propd`, `ai35g-powerd`, `ai35g-crownd` e `ai35g-usb-adb`
  ativos; `ai35g-usb-adb` com unit endurecida. Falhas esperadas no primeiro
  boot: `swclock-offset-boot.service` (arquivo de offset ainda ausente) e
  `wpa_supplicant.service` (sem driver Wi-Fi).
- UI: Settings abre; About mostra Maintainer `@vituxdxd`, SoC
  `UNISOC SC9832E/SL8541E (sharkle)` (quebrado em duas linhas), Processor
  `4x ARM Cortex-A53`, GPU `Mali-T820 (Panfrost)`; swipe da borda esquerda
  para voltar retorna ao menu sem fechar o Settings (mesmo PID). Capturas em
  `docs/screenshots/` e `out/screenshots/` do workspace.
- MCE: `get_battery_level=82`, `charger_state=on`, brilho 60
  (`/sys/class/backlight/co5300-oled/brightness=153`); `/sys/class/power_supply/sc2721-battery`
  82%, `Charging`.
- Data/hora: RTC estava ~35 h atrasado; ajustado com `date -s` + `hwclock -w`
  e conferido. Validar persistência/`swclock-offset` após um ciclo
  shutdown/boot limpo.

## Como reproduzir a troca no relógio (rootfs atual em uso)

No rootfs em execução (root), com o arquivo novo em `/mnt/sdcard/...`:

```sh
cd /mnt/sdcard/media/0
mv asteroidos.ext4 asteroidos-work.ext4
mv asteroidos-clean.ext4 asteroidos.ext4
sync && reboot
```

O initramfs monta `asteroidos.ext4`; se em 120 s o ADB não aparecer o
watchdog leva ao TWRP, de onde se pode inverter o `mv` para voltar ao rootfs
anterior.
