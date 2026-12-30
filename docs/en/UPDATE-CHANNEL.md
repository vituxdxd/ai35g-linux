[Português (BR)](../UPDATE-CHANNEL.md) | English

# Update channel

Because this project maintains a standalone BSP layer (`meta-ai35g`) without forking AsteroidOS, releases are designed to live directly in GitHub Releases under `vituxdxd/ai35g-linux`. No releases have been uploaded yet; once published, each release ships four files:

- `asteroid-boot.img.zst` (mainline Linux 7.4 kernel, initramfs, and SPRD-packed DTB)
- `asteroidos.ext4.zst` (clean AsteroidOS rootfs with `ai35g-daemons`, `ffmpeg`, `v4l-utils`, and `mpv`)
- `SHA256SUMS`
- `manifest.json`

Proprietary firmwares (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin`, and `pm_sys`) are never included. `ai35g-extract-fw.sh` copies radio and GNSS blobs from the watch's own eMMC on first boot, and `ai35g-pmsys-load.py` loads `pm_sys` from local `mmcblk0p31`.

## Manifest format

`scripts/make-release-manifest.py` builds `manifest.json` and `SHA256SUMS` from a release directory:

```sh
python3 scripts/make-release-manifest.py \
  --release-dir /path/to/release \
  --version v2026.12.26-k7.4-b108 \
  --channel stable \
  --kernel-version "7.4.0-ai35g" \
  --notes "WCN, audio, GNSS, and VSP V4L2 H.264 decoder bring-up"
```

Planned channels are `stable`, `nightly`, and `testing`. A client on the watch can query `https://github.com/vituxdxd/ai35g-linux/releases/latest/download/manifest.json` (or a per-channel tag) and compare `version` against the local installation.

## Ed25519 signing

Before enabling automatic updates on the watch, `manifest.json` should be signed with an Ed25519 key (`minisign` or `openssl pkeyutl -sign`) and published alongside `manifest.json.sig`. Keep the private key outside the repo (GitHub Actions Secrets or maintainer hardware) and embed only the public key at `/etc/ai35g-updater/release.pub`.

A future Rust updater (`ai35g-updater`) can follow these steps:

1. Download `manifest.json` and `manifest.json.sig`.
2. Verify the Ed25519 signature before trusting any URL or hash.
3. Download only changed artifacts (`boot` and/or `ext4`) into `/mnt/sdcard/media/0/update/`.
4. Verify SHA-256 checksums for every decompressed image.
5. Swap `asteroidos.ext4` while retaining `asteroidos-prev.ext4`, touch `/mnt/sdcard/.ai35g-test-boot` to enable the 120 s watchdog, and flash `boot` (`p32`).
6. If the new boot fails to create `/mnt/sdcard/adb_ok`, `/wd` falls back to TWRP where the previous rootfs can be restored. Remove the flag after a successful check.

## Manual publishing with `gh`

Until `ai35g-updater` is implemented, publish via `gh`:

```sh
gh release create v2026.12.26-k7.4-b108 \
  asteroid-boot.img.zst \
  asteroidos.ext4.zst \
  SHA256SUMS \
  manifest.json \
  --title "AI35G Linux 7.4 (b108)" \
  --notes-file release-notes.md
```

GitHub Pro supports public release assets up to 2 GiB each, branch protection, and GitHub Actions for patch checks, privacy audits, and `manifest.json` generation. Full Yocto builds remain more practical on a dedicated VM with plenty of disk and RAM.
