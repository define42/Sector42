#!/usr/bin/env python3
"""Build a static weapon bundle from locally supplied PK3s. No network access."""
import argparse
from io import BytesIO
from pathlib import Path
import re
import stat
import tempfile
import wave
import zipfile

ROOT = Path(__file__).resolve().parents[1]
MIB = 1024 * 1024
MODEL = re.compile(r"models/weapons2?/([a-z0-9][a-z0-9_-]{0,62})/\1\.md3")
MEDIA = re.compile(r"(models/(weapons2?|weaphits)/[a-z0-9_./-]+\.(md3|jpg|jpeg|png|tga|skin)"
                   r"|icons/iconw_[a-z0-9_-]+\.(jpg|jpeg|png|tga)"
                   r"|scripts/weapon[a-z0-9_-]*\.shader"
                   r"|sound/weapons/[a-z0-9_-]+/[a-z0-9_-]+\.wav)")
NOTICE = re.compile(r"(copying|license|credits|authors)([-_.][a-z0-9_.-]+)?|sound/weapons/credits")


def read_entry(archive, item, name):
    cap = 1 if name.endswith((".wav", ".shader")) else 8
    if item.file_size > cap * MIB or stat.S_ISLNK(item.external_attr >> 16):
        raise ValueError(f"Oversized entry or link: {name}")
    data = archive.read(item)
    if name.endswith(".md3") and (len(data) < 108 or data[:8] != b"IDP3\x0f\0\0\0"):
        raise ValueError(f"Invalid MD3 header: {name}")
    if name.endswith(".wav"):
        with wave.open(BytesIO(data), "rb") as wav:
            if (wav.getnchannels() > 2 or wav.getsampwidth() > 2 or
                    not 8000 <= wav.getframerate() <= 96000 or
                    wav.getnframes() > 4 * wav.getframerate()):
                return None
    return data


def bundle(folder, output):
    sources = sorted((p for p in folder.iterdir() if p.suffix.lower() == ".pk3"),
                     key=lambda p: (p.name.lower(), p.name))
    if not sources or len(sources) > 64:
        raise ValueError(f"Supply 1 to 64 local weapon PK3 files in {folder}")
    files = {}
    remaining = 128 * MIB
    for number, path in enumerate(sources):
        with zipfile.ZipFile(path) as archive:
            for item in archive.infolist():
                name = item.filename.lower().replace("\\", "/")
                if item.is_dir() or not (MEDIA.fullmatch(name) or NOTICE.fullmatch(name)):
                    continue
                if any(part in ("", ".", "..") for part in name.split("/")) or len(name) > 256:
                    raise ValueError(f"Invalid path: {name}")
                remaining -= item.file_size
                if remaining < 0 or len(files) >= 8192:
                    raise ValueError("Weapon data exceeds the bundle limits")
                data = read_entry(archive, item, name)
                if data is None:
                    continue
                if NOTICE.fullmatch(name):
                    name = f"notices/{number:02d}/{name}"
                files[name] = data
    models = sorted(name for name in files if MODEL.fullmatch(name))
    if not models or len(models) > 256:
        raise ValueError("Expected 1 to 256 main MD3 models in the supplied packs")
    output.mkdir(parents=True, exist_ok=True)
    # No archive paths are extracted to disk. Publish only after all inputs pass.
    with tempfile.TemporaryDirectory(dir=output) as temp:
        pack = Path(temp) / "weapons.pk3"
        with zipfile.ZipFile(pack, "w") as archive:
            for name in sorted(files):
                archive.writestr(zipfile.ZipInfo(name), files[name], zipfile.ZIP_DEFLATED)
        if pack.stat().st_size > 64 * MIB:
            raise ValueError("Compressed weapon pack exceeds 64 MiB")
        manifest = Path(temp) / "index.json"
        manifest.write_text('["weapons.pk3"]\n', encoding="utf-8")
        pack.replace(output / pack.name)
        manifest.replace(output / manifest.name)
    return models


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=ROOT / "assets/weapons")
    parser.add_argument("--output", type=Path, default=ROOT / "web/armory")
    args = parser.parse_args()
    try:
        models = bundle(args.input, args.output)
    except (ValueError, OSError, RuntimeError, EOFError, wave.Error, zipfile.BadZipFile) as exc:
        parser.exit(1, f"Could not bundle weapons. {exc}\n")
    print(f"Bundled {len(models)} models in {args.output / 'weapons.pk3'}")
