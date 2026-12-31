#!/usr/bin/env python3
"""
Release helper for Festival Gift Studio Standalone (Pro Forever).
Builds release binary, packages Windows x64 ZIP (including verified x64 vcruntime140.dll if found),
signs with Ed25519 private key via `pack-vault sign`, updates `config/version.json`,
and optionally uploads to GitHub Releases via `gh`.
"""
import argparse
import json
import os
import shutil
import struct
import subprocess
import sys
import zipfile
from datetime import datetime, timezone
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
NATIVE_DIR = REPO_ROOT / "native"
DIST_DIR = REPO_ROOT / "dist"
CONFIG_DIR = REPO_ROOT / "config"
REPO_SLUG = "PhuongOS/new-year-tree-manager"


def is_pe_x64(path: Path) -> bool:
    try:
        data = path.read_bytes()
        if data[:2] != b"MZ" or len(data) < 0x40:
            return False
        pe_off = struct.unpack_from("<I", data, 0x3C)[0]
        if data[pe_off : pe_off + 4] != b"PE\0\0":
            return False
        machine = struct.unpack_from("<H", data, pe_off + 4)[0]
        return machine == 0x8664
    except OSError:
        return False


def find_x64_vcruntime() -> Path | None:
    candidates = [
        Path(r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Redist\MSVC"),
        Path(r"C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Redist\MSVC"),
        Path(r"C:\Program Files\Microsoft Visual Studio\2022\Professional\VC\Redist\MSVC"),
        Path(r"C:\Windows\System32\vcruntime140.dll"),
    ]
    for base in candidates:
        if base.is_file() and is_pe_x64(base):
            return base
        if base.is_dir():
            for dll in sorted(base.rglob("vcruntime140.dll"), reverse=True):
                if "x64" in str(dll).lower() and is_pe_x64(dll):
                    return dll
    return None


def run(cmd: list[str], env: dict | None = None, capture: bool = False) -> str:
    print(">>", " ".join(cmd))
    res = subprocess.run(cmd, env=env, text=True, capture_output=capture, check=True)
    return res.stdout if capture else ""


def main() -> None:
    parser = argparse.ArgumentParser(description="Build, sign, and package Festival Gift Studio Standalone")
    parser.add_argument("--version", required=True, help="Release semver, e.g. 2.0.0")
    parser.add_argument(
        "--key",
        default=str(Path.home() / ".fgs-release-keys" / "new-year-tree-manager-ed25519.pk8"),
        help="Path to Ed25519 PKCS#8 private key (outside repo)",
    )
    parser.add_argument("--changelog", action="append", default=[], help="Changelog bullet (repeatable)")
    parser.add_argument("--min-required", default="2.0.0", help="Minimum required version")
    parser.add_argument("--skip-build", action="store_true", help="Reuse existing release binary")
    parser.add_argument("--skip-bridge", action="store_true", help="Reuse existing runtime/fgs-tiktok-bridge.exe")
    parser.add_argument("--download-base", default="", help="Override base URL for downloadUrl (default: GitHub Releases tag)")
    parser.add_argument("--publish-gh", action="store_true", help="Create GitHub Release & upload ZIP via gh CLI")
    args = parser.parse_args()

    key_path = Path(args.key)
    if not key_path.is_file():
        sys.exit(f"Missing Ed25519 private key: {key_path}")

    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(NATIVE_DIR / "target")

    if not args.skip_build:
        run(
            ["cargo", "build", "--release", "--manifest-path", str(NATIVE_DIR / "Cargo.toml"), "--bin", "festival-gift-studio", "--bin", "pack-vault"],
            env=env,
        )

    release_dir = NATIVE_DIR / "target" / "release"
    app_exe = release_dir / "festival-gift-studio.exe"
    pack_exe = release_dir / "pack-vault.exe"
    if not app_exe.is_file():
        sys.exit(f"Missing built app: {app_exe}")

    bridge_exe = NATIVE_DIR / "runtime" / "fgs-tiktok-bridge.exe"
    if not args.skip_bridge:
        run(["node", str(REPO_ROOT / "tiktok-bridge" / "scripts" / "build-sea.mjs")], env=env)
    if not bridge_exe.is_file():
        sys.exit(f"Missing built TikTok bridge SEA: {bridge_exe}")

    ver = args.version.lstrip("v")
    zip_name = f"FestivalGiftStudio-v{ver}-win64.zip"
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    zip_path = DIST_DIR / zip_name

    vcruntime = find_x64_vcruntime()
    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        zf.write(app_exe, "festival-gift-studio.exe")
        zf.write(bridge_exe, "runtime/fgs-tiktok-bridge.exe")
        if vcruntime:
            print(f"Bundling verified x64 vcruntime140.dll from {vcruntime}")
            zf.write(vcruntime, "vcruntime140.dll")

    sig_json = json.loads(
        run(
            [str(pack_exe), "sign", "--key", str(key_path), "--version", ver, "--file", str(zip_path)],
            capture=True,
        )
    )

    dl_url = (
        f"{args.download_base.rstrip('/')}/{zip_name}"
        if args.download_base.strip()
        else f"https://github.com/{REPO_SLUG}/releases/download/v{ver}/{zip_name}"
    )
    version_manifest = {
        "version": ver,
        "releasedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "minRequired": args.min_required,
        "changelog": args.changelog or [f"Phiên bản Festival Gift Studio v{ver} (Độc lập · Pro vĩnh viễn)"],
        "downloadUrl": dl_url,
        "size": sig_json["size"],
        "sha256": sig_json["sha256"],
        "signature": sig_json["signature"],
    }
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    (CONFIG_DIR / "version.json").write_text(json.dumps(version_manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"\nCreated signed package: {zip_path} ({sig_json['size'] / 1048576:.2f} MB)")
    print(f"Updated: {CONFIG_DIR / 'version.json'}")

    if args.publish_gh:
        tag = f"v{ver}"
        notes = "\n".join(f"- {line}" for line in version_manifest["changelog"])
        run(["gh", "release", "create", tag, str(zip_path), "--repo", REPO_SLUG, "--title", f"Festival Gift Studio {tag}", "--notes", notes])


if __name__ == "__main__":
    main()
