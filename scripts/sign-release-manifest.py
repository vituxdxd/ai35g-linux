#!/usr/bin/env python3
"""Sign or verify an ai35g release manifest with Ed25519 (OpenSSL).

Signature domain: b"ai35g-release-manifest-v1\n" + manifest.json bytes.
The detached raw Ed25519 signature is written to manifest.json.sig (64 bytes).
The private key must stay outside the repository. The public key is installed
at /etc/ai35g-updater/release.pub (hex) and in the repository for verification.
"""
import argparse
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

DOMAIN = b"ai35g-release-manifest-v1\n"


def write_message(manifest: Path, tmp: Path) -> Path:
    msg = tmp / "manifest.domain"
    msg.write_bytes(DOMAIN + manifest.read_bytes())
    return msg


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True)


def sign_manifest(manifest: Path, key: Path, sig: Path, pubkey: Path | None) -> None:
    openssl = shutil.which("openssl")
    if not openssl:
        raise SystemExit("openssl não encontrado no PATH")
    with tempfile.TemporaryDirectory() as td:
        msg = write_message(manifest, Path(td))
        r = run([openssl, "pkeyutl", "-sign", "-inkey", str(key), "-rawin", "-in", str(msg), "-out", str(sig)])
        if r.returncode != 0:
            raise SystemExit(f"openssl sign falhou: {r.stderr.strip()}")
    if sig.stat().st_size != 64:
        raise SystemExit(f"assinatura com tamanho inesperado: {sig.stat().st_size}")
    if pubkey:
        verify_manifest(manifest, sig, pubkey)
    print(f"Assinado: {sig} ({sig.stat().st_size} bytes)")


def verify_manifest(manifest: Path, sig: Path, pubkey: Path) -> None:
    openssl = shutil.which("openssl")
    if not openssl:
        raise SystemExit("openssl não encontrado no PATH")
    if sig.stat().st_size != 64:
        raise SystemExit("assinatura Ed25519 deve ter 64 bytes")
    with tempfile.TemporaryDirectory() as td:
        msg = write_message(manifest, Path(td))
        r = run([openssl, "pkeyutl", "-verify", "-pubin", "-inkey", str(pubkey), "-rawin", "-in", str(msg), "-sigfile", str(sig)])
        if r.returncode != 0 or "Success" not in (r.stdout + r.stderr):
            raise SystemExit(f"assinatura inválida: {(r.stdout + r.stderr).strip()}")
    print("Assinatura Ed25519 válida.")


def show_pubkey_hex(pubkey: Path) -> None:
    openssl = shutil.which("openssl")
    if not openssl:
        raise SystemExit("openssl não encontrado no PATH")
    r = subprocess.run([openssl, "pkey", "-pubin", "-in", str(pubkey), "-outform", "DER"], capture_output=True)
    if r.returncode != 0:
        raise SystemExit(f"openssl pkey falhou: {r.stderr.decode().strip()}")
    der = r.stdout
    if len(der) < 32:
        raise SystemExit("chave pública inválida")
    print(der[-32:].hex())


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", default="manifest.json")
    ap.add_argument("--sig", default=None)
    ap.add_argument("--key", default=None, help="chave privada Ed25519 PEM (nunca versionar)")
    ap.add_argument("--pubkey", default=None, help="chave pública PEM para verificação")
    ap.add_argument("--verify", action="store_true")
    ap.add_argument("--show-pubkey-hex", action="store_true")
    args = ap.parse_args()
    manifest = Path(args.manifest)
    sig = Path(args.sig) if args.sig else manifest.with_name(manifest.name + ".sig")
    if args.show_pubkey_hex:
        if not args.pubkey:
            raise SystemExit("--show-pubkey-hex requer --pubkey")
        show_pubkey_hex(Path(args.pubkey))
        return
    if args.verify:
        if not args.pubkey:
            raise SystemExit("--verify requer --pubkey")
        verify_manifest(manifest, sig, Path(args.pubkey))
        return
    if not args.key:
        raise SystemExit("assinatura requer --key (ou use --verify)")
    sign_manifest(manifest, Path(args.key), sig, Path(args.pubkey) if args.pubkey else None)


if __name__ == "__main__":
    main()
