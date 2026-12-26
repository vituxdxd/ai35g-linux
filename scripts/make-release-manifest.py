#!/usr/bin/env python3
"""Generate release manifest.json and SHA256SUMS for ai35g GitHub Releases."""

import argparse
import hashlib
import json
from datetime import datetime, timezone
from pathlib import Path


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--release-dir", required=True, help="Directory containing release artifacts")
    ap.add_argument("--version", required=True, help="Release tag, e.g. v2026.12.25-k7.4-b108")
    ap.add_argument("--channel", default="stable", choices=["stable", "nightly", "testing"])
    ap.add_argument("--kernel-version", required=True, help="Kernel uname string")
    ap.add_argument("--repo", default="vituxdxd/ai35g-linux")
    ap.add_argument("--notes", default="")
    args = ap.parse_args()

    rdir = Path(args.release_dir).resolve()
    artifacts = []
    sha_lines = []
    for name in ("asteroid-boot.img.zst", "asteroidos.ext4.zst"):
        p = rdir / name
        if not p.is_file():
            continue
        digest = sha256_file(p)
        size = p.stat().st_size
        sha_lines.append(f"{digest}  {name}")
        artifacts.append({
            "name": name,
            "size_bytes": size,
            "sha256": digest,
            "url": f"https://github.com/{args.repo}/releases/download/{args.version}/{name}",
        })

    if not artifacts:
        raise SystemExit(f"No release artifacts found in {rdir}")

    (rdir / "SHA256SUMS").write_text("\n".join(sha_lines) + "\n", encoding="utf-8")

    manifest = {
        "schema": 1,
        "device": "ai35g",
        "channel": args.channel,
        "version": args.version,
        "kernel": args.kernel_version,
        "published_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "notes": args.notes,
        "artifacts": artifacts,
    }
    manifest_path = rdir / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Wrote {manifest_path} and {rdir / 'SHA256SUMS'} ({len(artifacts)} artifact(s))")


if __name__ == "__main__":
    main()
