# Arquivos do rootfs (overlay mínimo)

Copiar para o rootfs AsteroidOS (backup dos originais antes):

- `10-platform.conf` → `/var/lib/environment/compositor/10-platform.conf`
  (eglfs_kms + Panfrost + `PAN_MESA_DEBUG=noafbc` +
  `QT_WAYLAND_HARDWARE_INTEGRATION=linux-dmabuf-unstable-v1`).
- `ai35g-eglfs-kms.json` → `/etc/ai35g-eglfs-kms.json`.
- `etc-environment` → `/etc/environment` (mantém `PAN_MESA_DEBUG=noafbc`; na camada Yocto isso é feito pelo bbappend de `libpam`).
- `mce-builtin-gconf.values` → `/var/lib/mce/builtin-gconf.values`
  (`ps_enabled=false`, brilho 60, timeout etc.).
- `journald-ai35g.conf` → `/etc/systemd/journald.conf.d/ai35g.conf`
  (limita journal a 16M e mantém 48M livres).
- `os-release` → `/etc/os-release`, `machine-info` → `/etc/machine-info`
  (metadados do hardware + `@vituxdxd`).
- `000-default-digital.qml` → `/usr/share/asteroid-launcher/watchfaces/`
  (clamp do índice de cor para bateria desconhecida).

Os plugins `qml-asteroid` atualizados (que corrigem o swipe da borda para
voltar) e o app `asteroid-settings` com a página About (Maintainer/SoC/CPU/GPU)
são pacotes do build Yocto; veja `yocto/`. O overlay de desenvolvimento também
tem os binários instalados em `out/rootfs-overlay-2026-12-23/` no host.
