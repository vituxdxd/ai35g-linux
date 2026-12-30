Português (BR) | [English](en/UPDATE-CHANNEL.md)

# Canal de atualizações

Como este projeto mantém uma camada BSP própria (`meta-ai35g`) sem forkar o AsteroidOS inteiro, o canal de distribuição fica direto em GitHub Releases no repositório `vituxdxd/ai35g-linux`. Ainda não há releases publicadas; quando forem subidas, cada versão deve trazer quatro arquivos:

- `asteroid-boot.img.zst` (kernel Linux 7.4 mainline, initramfs e DTB no formato SPRD)
- `asteroidos.ext4.zst` (rootfs AsteroidOS limpo com `ai35g-daemons`, `ffmpeg`, `v4l-utils` e `mpv`)
- `SHA256SUMS`
- `manifest.json`

Os firmwares proprietários (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin` e `pm_sys`) nunca entram na release. O script `ai35g-extract-fw.sh` copia os arquivos de rádio e GNSS da eMMC do próprio relógio no primeiro boot, e `ai35g-pmsys-load.py` carrega `pm_sys` da partição local `mmcblk0p31`.

## Formato do manifesto

O script `scripts/make-release-manifest.py` gera o `manifest.json` e o `SHA256SUMS` a partir de uma pasta de release:

```sh
python3 scripts/make-release-manifest.py \
  --release-dir /caminho/da/release \
  --version v2026.12.26-k7.4-b108 \
  --channel stable \
  --kernel-version "7.4.0-ai35g" \
  --notes "Bring-up WCN, audio, GNSS e decoder VSP V4L2 H.264"
```

Os canais previstos são `stable`, `nightly` e `testing`. Um cliente no relógio pode consultar `https://github.com/vituxdxd/ai35g-linux/releases/latest/download/manifest.json` (ou uma tag fixa por canal) e comparar o campo `version` com o instalado localmente.

## Assinatura com Ed25519

Antes de ligar atualização automática no relógio, o `manifest.json` deve ser assinado com uma chave Ed25519 (`minisign` ou `openssl pkeyutl -sign`) e publicado junto com `manifest.json.sig`. A chave privada fica fora do repositório (por exemplo nos Secrets do GitHub Actions ou na máquina do mantenedor). A chave pública vai em `/etc/ai35g-updater/release.pub` dentro da imagem.

Um futuro binário em Rust (`ai35g-updater`) pode seguir este fluxo:

1. Baixar `manifest.json` e `manifest.json.sig`.
2. Validar a assinatura Ed25519 antes de ler qualquer URL ou hash.
3. Baixar apenas os artefatos que mudaram (`boot` e/ou `ext4`) para `/mnt/sdcard/media/0/update/`.
4. Conferir o SHA-256 de cada arquivo descompactado.
5. Trocar o `asteroidos.ext4` preservando o anterior como `asteroidos-prev.ext4`, criar `/mnt/sdcard/.ai35g-test-boot` para ativar o watchdog de 120 segundos e gravar `boot` (`p32`).
6. Se o boot novo não criar `/mnt/sdcard/adb_ok`, o `/wd` cai no TWRP, onde dá para reverter o arquivo anterior. Em boots normais, o flag é removido após a validação.

## Publicação manual via `gh`

Enquanto o `ai35g-updater` não existe, a publicação sai pelo `gh`:

```sh
gh release create v2026.12.26-k7.4-b108 \
  asteroid-boot.img.zst \
  asteroidos.ext4.zst \
  SHA256SUMS \
  manifest.json \
  --title "AI35G Linux 7.4 (b108)" \
  --notes-file release-notes.md
```

No GitHub Pro dá para hospedar releases públicas com até 2 GiB por arquivo, proteger branches e rodar GitHub Actions para checar patches, auditar privacidade e gerar o `manifest.json` a cada tag. O build completo do Yocto continua mais viável numa VM dedicada com disco e RAM de sobra.
