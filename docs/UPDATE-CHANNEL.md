# Canal de atualizações

Como este projeto mantém uma camada BSP própria (`meta-ai35g`) sem forkar o AsteroidOS inteiro, o canal de distribuição fica direto em GitHub Releases no repositório `vituxdxd/ai35g-linux`. Cada versão publicada traz quatro arquivos:

- `asteroid-boot.img.zst` (kernel Linux 7.4 mainline, initramfs e DTB no formato SPRD)
- `asteroidos.ext4.zst` (rootfs AsteroidOS limpo com `ai35g-daemons`, `ffmpeg`, `v4l-utils` e `mpv`)
- `SHA256SUMS`
- `manifest.json`

Os firmwares proprietários (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin`) nunca entram na release. O script `ai35g-extract-fw.sh` copia esses arquivos direto da eMMC do próprio relógio no primeiro boot.

## Formato do manifesto

O script `scripts/make-release-manifest.py` gera o `manifest.json` e o `SHA256SUMS` a partir de uma pasta de release:

```sh
python3 scripts/make-release-manifest.py \
  --release-dir /caminho/da/release \
  --version v2026.12.25-k7.4-b108 \
  --channel stable \
  --kernel-version "7.4.0-ai35g" \
  --notes "Bring-up WCN, audio, GNSS e decoder VSP V4L2 H.264"
```

Os canais previstos são `stable`, `nightly` e `testing`. Um cliente no relógio pode consultar `https://github.com/vituxdxd/ai35g-linux/releases/latest/download/manifest.json` (ou uma tag fixa por canal) e comparar o campo `version` com o instalado localmente.

## Assinatura com Ed25519

Antes de habilitar atualização automática no relógio, a etapa recomendada é assinar o `manifest.json` com uma chave Ed25519 (por exemplo com `minisign` ou `openssl pkeyutl -sign`) e publicar `manifest.json.sig` junto da release. A chave privada fica fora do repositório (por exemplo nos Secrets do GitHub Pro em um workflow privado ou na máquina do mantenedor). A chave pública vai instalada em `/etc/ai35g-updater/release.pub` dentro da imagem.

Um futuro binário em Rust (`ai35g-updater`) pode seguir este fluxo:

1. Baixar `manifest.json` e `manifest.json.sig`.
2. Validar a assinatura Ed25519 antes de ler qualquer URL ou hash.
3. Baixar apenas os artefatos que mudaram (`boot` e/ou `ext4`) para `/mnt/sdcard/media/0/update/`.
4. Conferir o SHA-256 de cada arquivo descompactado.
5. Trocar o `asteroidos.ext4` preservando o anterior como `asteroidos-prev.ext4`, criar `/mnt/sdcard/.ai35g-test-boot` para ativar o watchdog de 120 segundos e gravar `boot` (`p32`).
6. Se o boot novo não desarmar `/mnt/sdcard/adb_ok`, o `/wd` cai automaticamente no TWRP, onde o usuário pode reverter o arquivo anterior. Em boots normais, o flag é removido após a validação.

## Fluxo manual de publicação com GitHub Pro

Enquanto o `ai35g-updater` não existe, a publicação é feita pelo `gh`:

```sh
gh release create v2026.12.25-k7.4-b108 \
  asteroid-boot.img.zst \
  asteroidos.ext4.zst \
  SHA256SUMS \
  manifest.json \
  --title "AI35G Linux 7.4 (b108)" \
  --notes-file release-notes.md
```

Com GitHub Pro dá para manter releases públicas com até 2 GiB por arquivo, branches protegidas e GitHub Actions com mais minutos para checar patches, rodar auditoria de privacidade e gerar o `manifest.json` em cada tag. O build Yocto em si continua mais prático em uma VM dedicada com bastante disco e RAM.
