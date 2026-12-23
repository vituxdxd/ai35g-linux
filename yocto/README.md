# Yocto — camada meta-ai35g / patches

- `meta-smartwatch/meta-smartwatch-ai35g.patch`: diff combinado da camada
  `meta-ai35g` sobre o upstream `db797c5` (máquina mainline sem hybris,
  Mesa/Panfrost, `mesa.bbappend` com `-Dlegacy-wayland=bind-wayland-display`,
  About metadata em qml-asteroid/asteroid-settings, serial USB lido do
  cmdline em vez de fixo).
- `meta-asteroid/recipes-qt/qt6/qtwayland_%.bbappend`: `DEPENDS += " libdrm virtual/egl"`
  para compilar o plugin `linux-dmabuf-unstable-v1` do QtWayland.
- `meta-ai35g/recipes-asteroid/...`: bbappends/patches de About (também
  incluídos na série do meta-smartwatch).

Build (na árvore Yocto do AsteroidOS, como `builder`):

```sh
bitbake mesa
bitbake qtwayland
bitbake qml-asteroid asteroid-settings
```

Os binários resultantes (ipk/sysroots-components) foram copiados manualmente
para o rootfs em desenvolvimento; ainda falta gerar uma imagem limpa completa.
