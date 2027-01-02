#!/usr/bin/env python3
"""Generate release manifest.json and SHA256SUMS for ai35g GitHub Releases."""

import argparse
import hashlib
import json
import shutil
import subprocess
from datetime import datetime, timezone
from pathlib import Path


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def artifact_kind(name: str) -> str:
    if "boot" in name:
        return "boot"
    if "ext4" in name or "rootfs" in name:
        return "rootfs"
    return "unknown"


def raw_metadata(path: Path):
    """Return (raw_size, raw_sha256) by streaming zstd -dc, or (None, None)."""
    zstd = shutil.which("zstd")
    if not zstd:
        return None, None
    h = hashlib.sha256()
    total = 0
    p = subprocess.Popen([zstd, "-dc", str(path)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    assert p.stdout is not None
    for chunk in iter(lambda: p.stdout.read(1024 * 1024), b""):
        h.update(chunk)
        total += len(chunk)
    stderr = p.stderr.read().decode(errors="replace") if p.stderr else ""
    rc = p.wait()
    if rc != 0:
        raise SystemExit(f"zstd -dc falhou em {path}: {stderr.strip()}")
    return total, h.hexdigest()


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--release-dir", required=True, help="Directory containing release artifacts")
    ap.add_argument("--version", required=True, help="Release tag, e.g. v2026.12.25-k7.4-b108")
    ap.add_argument("--channel", default="stable", choices=["stable", "nightly", "testing"])
    ap.add_argument("--kernel-version", required=True, help="Kernel uname string")
    ap.add_argument("--repo", default="vituxdxd/ai35g-linux")
    ap.add_argument("--notes", default="")
    ap.add_argument("--notes-file", default="")
    args = ap.parse_args()

    rdir = Path(args.release_dir).resolve()
    notes = args.notes
    if args.notes_file:
        notes = Path(args.notes_file).read_text(encoding="utf-8").strip()
    artifacts = []
    sha_lines = []
    raw_sha_lines = []
    for name in ("asteroid-boot.img.zst", "asteroidos.ext4.zst"):
        p = rdir / name
        if not p.is_file():
            continue
        digest = sha256_file(p)
        size = p.stat().st_size
        raw_size, raw_sha = raw_metadata(p)
        kind = artifact_kind(name)
        sha_lines.append(f"{digest}  {name}")
        if raw_sha:
            raw_sha_lines.append(f"{raw_sha}  {name[:-4]}")
        art = {
            "name": name,
            "kind": kind,
            "size_bytes": size,
            "sha256": digest,
            "url": f"https://github.com/{args.repo}/releases/download/{args.version}/{name}",
        }
        if raw_size is not None and raw_sha is not None:
            art["raw_size_bytes"] = raw_size
            art["raw_sha256"] = raw_sha
        artifacts.append(art)

    if not artifacts:
        raise SystemExit(f"No release artifacts found in {rdir}")

    (rdir / "SHA256SUMS").write_text("\n".join(sha_lines) + "\n", encoding="utf-8")
    if raw_sha_lines:
        (rdir / "UNCOMPRESSED_SHA256SUMS").write_text("\n".join(raw_sha_lines) + "\n", encoding="utf-8")

    manifest = {
        "schema": 2,
        "device": "ai35g",
        "channel": args.channel,
        "version": args.version,
        "kernel": args.kernel_version,
        "published_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "notes": notes,
        "artifacts": artifacts,
    }
    manifest_path = rdir / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Wrote {manifest_path} and {rdir / 'SHA256SUMS'} ({len(artifacts)} artifact(s))")
    if not raw_sha_lines:
        print("Aviso: zstd não encontrado; manifest sem raw_size_bytes/raw_sha256")


if __name__ == "__main__":
    main()
