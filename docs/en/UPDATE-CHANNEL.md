[Português (BR)](../UPDATE-CHANNEL.md) | English

# Update channel

The official channel uses GitHub Releases under `vituxdxd/ai35g-linux` for the images plus a signed pointer committed to the repository (`updates/<channel>/manifest.json` and `.sig`). The watch client reads that pointer, verifies the signature, and downloads the artifacts from the release it names, all from the **Updates** app without a computer or TWRP in the normal flow.

Each release ships the images and support files; the channel pointer is versioned in `updates/stable/` (or the matching channel directory):

- `asteroid-boot.img.zst` (Linux 7.4 kernel, initramfs, and SPRD-packed DTB)
- `asteroidos.ext4.zst` (AsteroidOS rootfs with the `ai35g` daemons and apps)
- `manifest.json` (version, channel, release notes, and each artifact URL/SHA-256, also copied to `updates/<channel>/`)
- `manifest.json.sig` (Ed25519 signature of the manifest, also copied to `updates/<channel>/`)
- `SHA256SUMS`

Proprietary firmware (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin`, and `pm_sys`) never goes into a release. `ai35g-extract-fw.sh` copies radio and GNSS blobs from the watch eMMC on first boot, and `ai35g-pmsys-load.py` loads the local `pm_sys` (`mmcblk0p31`).

## What runs on the watch

- `ai35g-updaterd`: Rust daemon (root) that talks to the update server, verifies signatures and hashes, downloads, decompresses, and installs. It listens on `/run/ai35g-updater.sock` (`root:wheel`, `0660`).
- `ai35g-updates`: Rust UI (`eframe`/`egui`, 412x502) installed as the **Updates** app. It shows the installed version, channel, release notes, download size, progress, and storage warnings.
- `ai35g-updater`: CLI for diagnostics and ADB (`status`, `check`, `install`, `cleanup`, `reboot`, and `verify`).
- `ai35g-localed`: Rust daemon that writes the selected language to `/etc/locale.conf` and `/home/.system/var/lib/environment/1000/locale.conf`, so translations survive a reboot.
- `ai35g-boot-ok.service`: confirms the new boot once `multi-user.target` and the Wayland compositor (`asteroid-launcher`) are up and stable, creates `/mnt/sdcard/adb_ok`, and removes the test flag. If boot hangs before that, the 120 s initramfs watchdog writes `boot-recovery` to `misc` and reboots into TWRP.
- `ai35g-migrate-user-data.service`: runs early on the first boot of a new rootfs, mounts `asteroidos-prev.ext4` read-only, and migrates user data (`/home/ceres`, Wi-Fi networks, Bluetooth pairings, locale, timezone, SSH keys/settings, user passwords, Muse state, and updater channel config) without touching the rollback image.

## Security checks

1. The daemon downloads `manifest.json` and `manifest.json.sig` from the configured base URL.
2. It verifies the Ed25519 signature with the public key at `/etc/ai35g-updater/release.pub` (raw 32-byte key as hex). The signed message is `ai35g-release-manifest-v1\n` followed by the exact `manifest.json` bytes.
3. Only after the signature passes does it parse the JSON. The manifest must declare `device = ai35g`, the configured `channel`, a valid version, one artifact per kind, and HTTPS URLs (HTTP is accepted only when `allow_insecure_http` is enabled for testing).
4. Artifacts are downloaded to `/mnt/sdcard/media/0/.ai35g-updater/downloads/` and checked for size and SHA-256 of the compressed file.
5. Files are decompressed with the system `libzstd`. When the manifest includes `raw_size_bytes` and `raw_sha256`, the uncompressed image is checked too. The rootfs image must also carry a valid ext4 magic.
6. The new rootfs is written as a sparse file (`asteroidos-new.ext4`), so only used blocks take space.

The private signing key stays outside the repository on the maintainer/EPYC machine at `/root/ai35g-signing/release-ed25519.key`. The matching public key is `45eb0206861e8783f13871b2a4927b3cee5b6208f83a00b7b350ae7a1b4d4bfb`, also stored in `yocto/meta-ai35g/recipes-core/ai35g-daemons/files/release.pub`.

## Install and rollback

1. The daemon checks free space and battery before downloading. It checks the battery again before installation and requires at least 15% charge or external power.
2. The app asks for two taps to confirm cleanup. The CLI runs cleanup immediately. Both remove known old backups and updater downloads. The daemon blocks cleanup and new installations while an update is pending.
3. The daemon records the pending update in `pending.json` and arms the watchdog before replacing images. It creates a hard link to the current rootfs at `asteroidos-prev.ext4` and atomically replaces `asteroidos.ext4`.
4. For a boot update, the daemon backs up the partition to `ai35g-boot-prev.img`. If the partition already matches the new image SHA-256, it skips flashing; otherwise it writes `/dev/mmcblk0p32` and verifies the SHA-256 by reading it back. It attempts to restore the backup on write failure. Power loss during the write may require TWRP recovery.
5. On the next boot the initramfs finds `/mnt/sdcard/.ai35g-test-boot` and starts the 120-second watchdog. Early in boot, `ai35g-migrate-user-data` copies user data from `asteroidos-prev.ext4` mounted read-only. Once `multi-user.target` and the Wayland compositor stay up cleanly, `ai35g-boot-ok` checks the installed image, records the version, creates `/mnt/sdcard/adb_ok` and removes the test flag.
6. If the watchdog expires, the watch reboots into TWRP. Restore the components that changed. Move `asteroidos-prev.ext4` back to `asteroidos.ext4` for the rootfs and flash `ai35g-boot-prev.img` to `boot` for the boot partition. Verify the restored images and remove `pending.json` and the test flag before rebooting.

The directory `/mnt/sdcard/media/0/.ai35g-updater/` persists across reboots. The file `state.json` records the last confirmed version. The daemon falls back to `/etc/ai35g-version` when the state file is absent.

## Configuration

`/etc/ai35g-updater/config.json`:

```json
{
  "channel": "stable",
  "base_url": "https://raw.githubusercontent.com/vituxdxd/ai35g-linux/main/updates/stable",
  "allow_insecure_http": false,
  "public_key_file": "/etc/ai35g-updater/release.pub"
}
```

Supported channels are `stable`, `nightly`, and `testing`. The manifest must match the configured channel. By default `base_url` points to `updates/stable` on `main`; use `updates/nightly` or `updates/testing` for the other channels. Local tests may use an HTTP server with `allow_insecure_http`, but the signature is always required.

## Publishing a signed release

`scripts/make-release-manifest.py` writes a `schema: 2` manifest with `kind` (`boot`/`rootfs`), compressed hashes, and, when `zstd` is installed, `raw_size_bytes` and `raw_sha256` for the uncompressed images:

```sh
python3 scripts/make-release-manifest.py \
  --release-dir /path/to/release \
  --version v2027.01.10-k7.4-v139 \
  --channel stable \
  --kernel-version "7.4.0-ai35g #16" \
  --notes-file release-notes.md
```

Then sign and verify:

```sh
python3 scripts/sign-release-manifest.py \
  --manifest /path/to/release/manifest.json \
  --key ~/ai35g-signing/release-ed25519.key \
  --pubkey ~/ai35g-signing/release-ed25519.pub

python3 scripts/sign-release-manifest.py \
  --manifest /path/to/release/manifest.json \
  --sig /path/to/release/manifest.json.sig \
  --pubkey ~/ai35g-signing/release-ed25519.pub --verify
```

`manifest.json.sig` holds the 64 raw Ed25519 signature bytes over `ai35g-release-manifest-v1\n` plus the `manifest.json` bytes, so any manifest change invalidates the signature.

On the watch a standalone manifest can be checked with:

```sh
ai35g-updater verify manifest.json manifest.json.sig /etc/ai35g-updater/release.pub
```

Publishing with `gh`:

```sh
gh release create v2027.01.10-k7.4-v139 \
  asteroid-boot.img.zst asteroidos.ext4.zst \
  manifest.json manifest.json.sig SHA256SUMS \
  --title "AI35G Linux 7.4 (v139)" --notes-file release-notes.md
```

Then copy the signed manifest to the channel pointer and commit it:

```sh
mkdir -p updates/stable
cp /path/to/release/manifest.json updates/stable/manifest.json
cp /path/to/release/manifest.json.sig updates/stable/manifest.json.sig
git add updates/stable/manifest.json updates/stable/manifest.json.sig
git commit -m "ai35g: publish signed stable manifest for v139"
git push origin main
```

The pointer under `updates/stable/` is what watches query; the release assets are still downloaded from the signed URLs inside the manifest.

If the key is rotated, update `release.pub` in the repository and at `/etc/ai35g-updater/release.pub` before publishing the next release.
