# Yocto — camada meta-ai35g / patches

- `meta-smartwatch/meta-smartwatch-ai35g.patch`: diff combinado da camada
  `meta-ai35g` sobre o upstream `db797c5` (receitas mortas de
  `android-init`/`android-ai35g`, `libhybris`, `libgbinder`, initramfs
  Android e módulos vendor removidas; coleção renomeada para `ai35g`):
  - máquina mainline sem hybris (sem `android-system-image`/`bluebinder`/
    `sensorfw-hybris`/módulos vendor; mantém `android-tools-adbd`);
  - Mesa/Panfrost (`mesa.bbappend` com `panfrost libclc` e
    `-Dlegacy-wayland=bind-wayland-display`);
  - `ai35g-daemons` só com propd/powerd/crownd/usb-adb;
  - MCE com double-tap upstream restaurado (remove o patch 0001 de emulação
    por longpress e adiciona o patch 0009 que exporta
    `evin_iomon_generate_activity` para o patch de tilt-to-wake);
  - ambiente do compositor (`10-platform.conf` eglfs_kms/noafbc/dmabuf,
    `/etc/ai35g-eglfs-kms.json`, `20-device.conf` sem hybris);
  - defaults do MCE (proximity off, brilho 60, sem ALS, dim 15s);
  - limite do journald; `/etc/machine-info` e campos de `/etc/os-release`;
  - patches da página About (qml-asteroid/asteroid-settings) e clamp de cor
    do watchface.
- `meta-asteroid/recipes-qt/qt6/qtwayland_%.bbappend`: `DEPENDS += " libdrm virtual/egl"`
  para compilar o plugin `linux-dmabuf-unstable-v1` do QtWayland.
- `meta-ai35g/...`: cópia descompactada dos arquivos alterados/adicionados
  na camada (útil para revisão).

Build (na árvore Yocto do AsteroidOS, como `builder`):

```sh
bitbake mesa
bitbake qtwayland
bitbake qml-asteroid asteroid-settings
```

A imagem rootfs limpa foi gerada com `bitbake asteroid-image` (ext4,
2026-12-23, 733 pacotes, sem libhybris/bluebinder/android-system) e bootada
no relógio; detalhes/hashes em `../docs/clean-image-2026-12-23.md`.
