#!/usr/bin/python3 -I
"""Migrate user data from asteroidos-prev.ext4 on first boot of an updated rootfs.

Runs early in boot (before user@1000, connman, bluetooth, sshd, musegadget)
and mounts asteroidos-prev.ext4 strictly read-only so TWRP rollback remains intact.
Works when upgrading both from v2026.12.31-k7.4-v138 and from newer releases.
"""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile

PREV_IMG = Path("/mnt/sdcard/media/0/asteroidos-prev.ext4")
CURR_IMG = Path("/mnt/sdcard/media/0/asteroidos.ext4")
TEST_BOOT_FLAG = Path("/mnt/sdcard/.ai35g-test-boot")
PENDING_FILE = Path("/mnt/sdcard/media/0/.ai35g-updater/pending.json")
MARKER = Path("/var/lib/ai35g-migrated")
MOUNT_DIR = Path("/run/ai35g-migrate")

SKIP_HOME_CACHE = {
    "qmlcache",
    "mesa_shader_cache",
    "mesa_shader_cache_db",
    "qtshadercache-arm64-little_endian-lp64",
    "qtshadercache",
}


def log(msg: str) -> None:
    line = f"ai35g-migrate: {msg}"
    print(line, flush=True)
    try:
        with open("/dev/kmsg", "w", encoding="utf-8") as kmsg:
            kmsg.write(line + "\n")
    except OSError:
        pass


def copy_entry(src: Path, dst: Path) -> None:
    """Copy a single file, symlink, or directory node preserving uid/gid/mode/mtime."""
    st = os.lstat(src)
    mode = st.st_mode
    if stat.S_ISLNK(mode):
        target = os.readlink(src)
        if dst.exists() or dst.is_symlink():
            if dst.is_dir() and not dst.is_symlink():
                shutil.rmtree(dst)
            else:
                dst.unlink()
        dst.parent.mkdir(parents=True, exist_ok=True)
        os.symlink(target, dst)
        try:
            os.lchown(dst, st.st_uid, st.st_gid)
        except OSError:
            pass
    elif stat.S_ISREG(mode):
        dst.parent.mkdir(parents=True, exist_ok=True)
        if dst.is_symlink() or dst.is_dir():
            if dst.is_dir() and not dst.is_symlink():
                shutil.rmtree(dst)
            else:
                dst.unlink()
        shutil.copyfile(src, dst)
        os.chown(dst, st.st_uid, st.st_gid)
        os.chmod(dst, stat.S_IMODE(mode))
        try:
            os.utime(dst, ns=(st.st_atime_ns, st.st_mtime_ns))
        except OSError:
            pass
    elif stat.S_ISDIR(mode):
        if dst.is_symlink() or (dst.exists() and not dst.is_dir()):
            dst.unlink()
        dst.mkdir(parents=True, exist_ok=True)
        os.chown(dst, st.st_uid, st.st_gid)
        os.chmod(dst, stat.S_IMODE(mode))


def copy_tree(src_root: Path, dst_root: Path, skip_rel: set[str] | None = None,
              skip_cache_subdirs: set[str] | None = None) -> int:
    """Recursively copy src_root into dst_root preserving metadata."""
    if not src_root.exists():
        return 0
    count = 0
    skip_rel = skip_rel or set()
    skip_cache_subdirs = skip_cache_subdirs or set()
    copy_entry(src_root, dst_root)
    dir_times: list[tuple[Path, int, int, int, int, int]] = []
    for root, dirs, files in os.walk(src_root, topdown=True, followlinks=False):
        cur = Path(root)
        rel = cur.relative_to(src_root)
        # Prune excluded subtrees
        kept_dirs = []
        for d in dirs:
            d_rel = (rel / d).as_posix() if str(rel) != "." else d
            if d_rel in skip_rel:
                continue
            if rel.as_posix() == ".cache" and (d in skip_cache_subdirs or d.startswith("qtshadercache")):
                continue
            kept_dirs.append(d)
        dirs[:] = kept_dirs

        dst_dir = dst_root / rel if str(rel) != "." else dst_root
        try:
            st = os.lstat(cur)
            copy_entry(cur, dst_dir)
            dir_times.append((dst_dir, st.st_uid, st.st_gid, stat.S_IMODE(st.st_mode), st.st_atime_ns, st.st_mtime_ns))
        except OSError as exc:
            log(f"warn dir {cur}: {exc}")
            continue

        for name in files:
            f_rel = (rel / name).as_posix() if str(rel) != "." else name
            if f_rel in skip_rel:
                continue
            s_file = cur / name
            d_file = dst_dir / name
            try:
                copy_entry(s_file, d_file)
                count += 1
            except OSError as exc:
                log(f"warn file {s_file}: {exc}")

    # Restore directory modes/timestamps bottom-up
    for d_path, uid, gid, mode, atime, mtime in reversed(dir_times):
        try:
            os.chown(d_path, uid, gid)
            os.chmod(d_path, mode)
            os.utime(d_path, ns=(atime, mtime))
        except OSError:
            pass
    return count


def merge_shadow(old_shadow: Path, new_shadow: Path, users: tuple[str, ...] = ("root", "ceres")) -> bool:
    """Copy password hash fields for selected accounts without replacing new system accounts."""
    if not old_shadow.is_file() or not new_shadow.is_file():
        return False
    old_hashes: dict[str, str] = {}
    for line in old_shadow.read_text(encoding="utf-8", errors="surrogateescape").splitlines():
        parts = line.split(":")
        if len(parts) >= 2 and parts[0] in users:
            old_hashes[parts[0]] = parts[1]
    if not old_hashes:
        return False

    new_lines = new_shadow.read_text(encoding="utf-8", errors="surrogateescape").splitlines()
    changed = False
    out_lines = []
    for line in new_lines:
        parts = line.split(":")
        if len(parts) >= 2 and parts[0] in old_hashes and parts[1] != old_hashes[parts[0]]:
            parts[1] = old_hashes[parts[0]]
            changed = True
        out_lines.append(":".join(parts))
    if not changed:
        return False

    st = os.stat(new_shadow)
    with tempfile.NamedTemporaryFile(dir=new_shadow.parent, delete=False, mode="w",
                                     encoding="utf-8", errors="surrogateescape") as tmp:
        tmp.write("\n".join(out_lines) + "\n")
        tmp.flush()
        os.fsync(tmp.fileno())
        tmp_path = Path(tmp.name)
    os.chown(tmp_path, st.st_uid, st.st_gid)
    os.chmod(tmp_path, stat.S_IMODE(st.st_mode))
    os.replace(tmp_path, new_shadow)
    return True


def migrate_from(old_root: Path, dst_root: Path = Path("/")) -> dict[str, int]:
    """Migrate user data and device state from mounted old_root to dst_root."""
    stats: dict[str, int] = {}

    # Check free space before copying /home/ceres/.cache
    skip_home: set[str] = set()
    try:
        stv = os.statvfs(dst_root)
        free_mb = (stv.f_bavail * stv.f_frsize) // (1024 * 1024)
        if free_mb < 160:
            skip_home.add(".cache")
            log(f"low free space ({free_mb} MB), skipping /home/ceres/.cache")
    except OSError:
        pass

    # 1. User home and system user env
    stats["home_ceres"] = copy_tree(
        old_root / "home/ceres",
        dst_root / "home/ceres",
        skip_rel=skip_home,
        skip_cache_subdirs=SKIP_HOME_CACHE,
    )
    stats["home_system"] = copy_tree(old_root / "home/.system", dst_root / "home/.system")

    # 2. Networking, Bluetooth, timed, swclock-offset
    for rel in ("var/lib/connman", "var/lib/bluetooth", "var/lib/timed", "var/cache/timed", "var/cache/swclock-offset"):
        if (old_root / rel).is_dir():
            stats[rel] = copy_tree(old_root / rel, dst_root / rel)

    # 3. Muse Watch state (keep new commands.d from updated image)
    if (old_root / "var/lib/musegadget").is_dir():
        stats["muse_state"] = copy_tree(old_root / "var/lib/musegadget", dst_root / "var/lib/musegadget")
    for rel in ("etc/musegadget/sdk_token", "etc/musegadget/watch-prefs.json"):
        src = old_root / rel
        if src.exists() or src.is_symlink():
            copy_entry(src, dst_root / rel)
            stats[rel] = 1

    # 4. Locale, timezone, hostname (keep new rootfs /etc/machine-id so journald stays in sync)
    for rel in ("etc/locale.conf", "etc/localtime", "etc/timezone", "etc/hostname"):
        src = old_root / rel
        if src.exists() or src.is_symlink():
            copy_entry(src, dst_root / rel)
            stats[rel] = 1

    # 5. SSH host keys, settings, authorized_keys, socket enablement
    old_ssh = old_root / "etc/ssh"
    if old_ssh.is_dir():
        copied_keys = 0
        for p in old_ssh.iterdir():
            if p.name.startswith("ssh_host_"):
                copy_entry(p, dst_root / "etc/ssh" / p.name)
                copied_keys += 1
        stats["ssh_host_keys"] = copied_keys
    ssh_unit_changed = False
    for rel in ("etc/ssh/sshd_config.d/00-ai35g.conf", "etc/systemd/system/sshd.socket.d/90-ai35g-port.conf"):
        src = old_root / rel
        if src.is_file():
            copy_entry(src, dst_root / rel)
            stats[rel] = 1
            ssh_unit_changed = True
    # Mirror intentional sshd.socket disablement if SSH was configured by ai35g-ssh
    old_wants = old_root / "etc/systemd/system/sockets.target.wants/sshd.socket"
    new_wants = dst_root / "etc/systemd/system/sockets.target.wants/sshd.socket"
    if (old_root / "etc/ssh/sshd_config.d/00-ai35g.conf").is_file():
        if not old_wants.exists() and not old_wants.is_symlink():
            if new_wants.exists() or new_wants.is_symlink():
                new_wants.unlink()
                ssh_unit_changed = True
                stats["sshd_disabled"] = 1
    if (old_root / "root/.ssh").is_dir():
        stats["root_ssh"] = copy_tree(old_root / "root/.ssh", dst_root / "root/.ssh")

    # 6. User passwords (root & ceres)
    if merge_shadow(old_root / "etc/shadow", dst_root / "etc/shadow"):
        stats["shadow_merged"] = 1

    # 7. Updater channel config (only if valid JSON)
    old_up_cfg = old_root / "etc/ai35g-updater/config.json"
    if old_up_cfg.is_file():
        try:
            parsed = json.loads(old_up_cfg.read_text(encoding="utf-8"))
            if isinstance(parsed, dict) and "channel" in parsed:
                copy_entry(old_up_cfg, dst_root / "etc/ai35g-updater/config.json")
                stats["updater_config"] = 1
        except (OSError, ValueError):
            pass

    if ssh_unit_changed:
        stats["_ssh_unit_changed"] = 1
    return stats


def mount_ro(image: Path, target: Path) -> None:
    target.mkdir(mode=0o700, parents=True, exist_ok=True)
    for opts in ("ro,loop,noload", "ro,loop"):
        res = subprocess.run(
            ["/bin/mount", "-t", "ext4", "-o", opts, str(image), str(target)],
            capture_output=True,
            text=True,
        )
        if res.returncode == 0:
            return
    raise RuntimeError(f"failed to mount {image} read-only: {res.stderr.strip()}")


def main() -> int:
    if MARKER.exists():
        return 0
    if not PREV_IMG.is_file():
        return 0
    if not TEST_BOOT_FLAG.exists() and not PENDING_FILE.exists():
        log("no update pending flag; skipping migration")
        return 0
    try:
        if CURR_IMG.is_file() and PREV_IMG.stat().st_ino == CURR_IMG.stat().st_ino:
            log("prev and current rootfs share inode; skipping migration")
            return 0
    except OSError as exc:
        log(f"stat failed: {exc}")
        return 0

    mounted = False
    try:
        mount_ro(PREV_IMG, MOUNT_DIR)
        mounted = True
        log(f"mounted {PREV_IMG} ro; migrating user data")
        stats = migrate_from(MOUNT_DIR, Path("/"))
        ssh_changed = bool(stats.pop("_ssh_unit_changed", 0))
        MARKER.parent.mkdir(parents=True, exist_ok=True)
        MARKER.write_text(json.dumps({"prev_inode": PREV_IMG.stat().st_ino, "migrated": stats}) + "\n", encoding="utf-8")
        os.chmod(MARKER, 0o644)
        if ssh_changed:
            Path("/run/ai35g-reload-sshd").write_text("1\n", encoding="utf-8")
        os.sync()
        log(f"migration complete: {stats}")
        return 0
    except Exception as exc:
        log(f"ERROR during migration: {exc}")
        return 1
    finally:
        if mounted:
            subprocess.run(["/bin/umount", str(MOUNT_DIR)], check=False, timeout=10)
        try:
            MOUNT_DIR.rmdir()
        except OSError:
            pass


if __name__ == "__main__":
    sys.exit(main())
