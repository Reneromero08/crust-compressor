#!/usr/bin/env python3
"""Randomized human-like UI verification runner for crust-app.

Acts like a fresh human every run:
  1. Randomizes operation (lifecycle / route / deepfry), seed, zoom, and view toggles.
  2. Captures a 1280x820 desktop screenshot and a 920x600 compact screenshot.
  3. Generates a tiny 80x60 high-contrast PNG and captures it enlarged in Pixel Peep
     (nearest-neighbor) mode so individual pixels are visibly crunchy and pixelated.

Usage:
  python3 scripts/verify_ui.py [--image /path/to/photo.jpg] [--out-dir target/ui-verify]
"""

from __future__ import annotations

import argparse
import json
import os
import random
import struct
import subprocess
import sys
import time
import zlib
from pathlib import Path


def write_png_rgb(path: Path, width: int, height: int, pixels: bytes) -> None:
    """Write an uncompressed/zlib RGB PNG using only Python stdlib."""
    assert len(pixels) == width * height * 3

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw_rows = bytearray()
    stride = width * 3
    for y in range(height):
        raw_rows.append(0)  # filter type 0 (None)
        raw_rows.extend(pixels[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw_rows), level=6))
        + chunk(b"IEND", b"")
    )
    path.write_bytes(png)


def generate_crunchy_small_png(path: Path, width: int = 80, height: int = 60) -> None:
    """Generate a tiny 80x60 high-contrast test image so enlarged pixels look crunchy."""
    buf = bytearray(width * height * 3)
    for y in range(height):
        for x in range(width):
            idx = (y * width + x) * 3
            if y < 12:
                # Top color bars
                palette = [
                    (232, 155, 45),
                    (217, 68, 58),
                    (76, 175, 122),
                    (240, 240, 240),
                    (40, 120, 210),
                ]
                r, g, b = palette[(x * len(palette)) // width]
            elif x < 24 and y >= 40:
                # 2px pixel checkerboard in bottom-left
                on = ((x // 2) + (y // 2)) % 2 == 0
                r, g, b = (242, 241, 236) if on else (22, 22, 24)
            elif abs((x - 40) * 3 - (y - 30) * 4) < 6:
                # Crisp diagonal amber stripe
                r, g, b = (232, 155, 45)
            elif ((x - 40) ** 2 + (y - 32) ** 2) < 15 * 15:
                # Warm portrait-like tonal disk with high-contrast eyes/mouth blocks
                dx, dy = x - 40, y - 32
                if (abs(dx) in (5, 6) and dy in (-4, -3)) or (abs(dx) <= 6 and dy in (5, 6)):
                    r, g, b = (18, 18, 20)
                else:
                    r = min(255, 195 + (dx * 2))
                    g = min(255, 145 + (dy * 2))
                    b = max(0, 110 - dx)
            else:
                # Subtle 8x8 tile background
                tile = ((x // 8) + (y // 8)) % 2 == 0
                r, g, b = (42, 46, 56) if tile else (28, 30, 36)
            buf[idx] = max(0, min(255, r))
            buf[idx + 1] = max(0, min(255, g))
            buf[idx + 2] = max(0, min(255, b))
    write_png_rgb(path, width, height, bytes(buf))


def generate_default_photo_png(path: Path, width: int = 640, height: int = 480) -> None:
    """Fallback synthetic test image if no --image path is supplied."""
    buf = bytearray(width * height * 3)
    for y in range(height):
        for x in range(width):
            idx = (y * width + x) * 3
            r = int((x / width) * 220)
            g = int((y / height) * 200)
            b = int((((x ^ y) & 63) / 63.0) * 240)
            if (x // 32 + y // 32) % 2 == 0:
                r = min(255, r + 25)
            buf[idx] = r
            buf[idx + 1] = g
            buf[idx + 2] = b
    write_png_rgb(path, width, height, bytes(buf))


def load_profile_ids(repo_root: Path) -> list[str]:
    catalog = json.loads((repo_root / "assets" / "platforms.json").read_text())
    return [p["id"] for p in catalog["profiles"]]


def random_session_env(rng: random.Random, profile_ids: list[str]) -> dict[str, str]:
    op = rng.choice(["lifecycle", "route", "deepfry"])
    seed = rng.randint(1, 999_999)
    zoom = rng.choice([1.0, 1.25, 1.5, 2.0, 2.5])
    split = rng.choice([True, False])
    peep = rng.choice([True, False])
    grid = rng.choice([True, False]) if zoom >= 1.5 else False
    compare = rng.choice(["previous", "original"])

    env: dict[str, str] = {
        "CRUST_UI_DEMO": op,
        "CRUST_UI_SEED": str(seed),
        "CRUST_UI_ZOOM": f"{zoom:.2f}",
        "CRUST_UI_SPLIT": "1" if split else "0",
        "CRUST_UI_PIXEL_PEEP": "1" if peep else "0",
        "CRUST_UI_GRID": "1" if grid else "0",
        "CRUST_UI_COMPARE": compare,
        "CRUST_UI_INSPECT": rng.choice(["normal", "normal", "diff", "ela"]),
        "CRUST_UI_SCREENSHOT_AFTER_RUN": "1",
        "CRUST_UI_EXIT_AFTER_SCREENSHOT": "1",
    }
    if op == "lifecycle":
        env["CRUST_UI_SURFACE"] = rng.choice(["natural", "medium"])
    elif op == "deepfry":
        env["CRUST_UI_FRY_LEVEL"] = rng.choice(["classic", "deepfried", "lowres"])
    else:
        hop_count = rng.randint(2, 4)
        env["CRUST_UI_ROUTE"] = ",".join(rng.sample(profile_ids, k=min(hop_count, len(profile_ids))))
    return env


def run_capture(binary: Path, env_overrides: dict[str, str], size: str, out_png: Path) -> None:
    env = os.environ.copy()
    env.update(env_overrides)
    env["CRUST_UI_SIZE"] = size
    env["CRUST_UI_SCREENSHOT"] = str(out_png)
    subprocess.run([str(binary)], env=env, check=True)
    if not out_png.exists():
        raise RuntimeError(f"Expected screenshot was not created: {out_png}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Randomized human-like UI verification for crust-app.")
    parser.add_argument("--image", type=Path, help="Optional source image for shots 1 & 2.")
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=Path("target/ui-verify"),
        help="Directory for timestamped verification screenshots.",
    )
    parser.add_argument("--skip-build", action="store_true", help="Skip cargo build -p crust-app.")
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parent.parent
    if not args.skip_build:
        subprocess.run(["cargo", "build", "-p", "crust-app"], cwd=repo_root, check=True)

    exe_name = "crust-app.exe" if os.name == "nt" else "crust-app"
    binary = repo_root / "target" / "debug" / exe_name
    if not binary.exists():
        raise FileNotFoundError(f"crust-app binary not found at {binary}")

    stamp = time.strftime("%Y%m%d-%H%M%S")
    run_dir = (repo_root / args.out_dir / stamp).resolve()
    run_dir.mkdir(parents=True, exist_ok=True)

    # Fresh OS entropy every run — acts like a new human every time.
    rng = random.SystemRandom()
    profile_ids = load_profile_ids(repo_root)

    if args.image and args.image.exists():
        main_img = args.image.resolve()
    else:
        main_img = run_dir / "synthetic_source.png"
        generate_default_photo_png(main_img)

    small_img = run_dir / "small_80x60.png"
    generate_crunchy_small_png(small_img, 80, 60)

    shot1_env = random_session_env(rng, profile_ids)
    shot1_env["CRUST_UI_IMAGE"] = str(main_img)
    shot1_png = run_dir / "01_random_1280x820.png"
    run_capture(binary, shot1_env, "1280x820", shot1_png)

    shot2_env = random_session_env(rng, profile_ids)
    shot2_env["CRUST_UI_IMAGE"] = str(main_img)
    shot2_png = run_dir / "02_responsive_920x600.png"
    run_capture(binary, shot2_env, "920x600", shot2_png)

    # Shot 3: Small 80x60 image enlarged into a 1280x820 view with nearest-neighbor Pixel Peep
    # so individual pixels are visibly crunchy and pixelated.
    shot3_seed = rng.randint(1, 999_999)
    shot3_op = rng.choice(["deepfry", "route"])
    shot3_env: dict[str, str] = {
        "CRUST_UI_IMAGE": str(small_img),
        "CRUST_UI_DEMO": shot3_op,
        "CRUST_UI_SEED": str(shot3_seed),
        "CRUST_UI_ZOOM": f"{rng.choice([1.2, 1.4, 1.6]):.2f}",
        "CRUST_UI_PIXEL_PEEP": "1",
        "CRUST_UI_SPLIT": "1",
        "CRUST_UI_GRID": rng.choice(["0", "1"]),
        "CRUST_UI_COMPARE": "original",
        "CRUST_UI_SCREENSHOT_AFTER_RUN": "1",
        "CRUST_UI_EXIT_AFTER_SCREENSHOT": "1",
    }
    if shot3_op == "deepfry":
        shot3_env["CRUST_UI_FRY_LEVEL"] = "lowres"
    else:
        shot3_env["CRUST_UI_ROUTE"] = "mms_carrier,discord_proxy"
    shot3_png = run_dir / "03_crunchy_small_enlarged.png"
    run_capture(binary, shot3_env, "1280x820", shot3_png)

    # Shot 4: Dedicated Amplified Diff or ELA inspection shot at 1280x820.
    shot4_inspect = rng.choice(["diff", "ela"])
    shot4_env = {
        "CRUST_UI_IMAGE": str(main_img),
        "CRUST_UI_DEMO": rng.choice(["deepfry", "route"]),
        "CRUST_UI_FRY_LEVEL": "classic",
        "CRUST_UI_ROUTE": "whatsapp_standard,facebook_legacy",
        "CRUST_UI_SEED": str(rng.randint(1, 999_999)),
        "CRUST_UI_ZOOM": "1.25",
        "CRUST_UI_PIXEL_PEEP": "0",
        "CRUST_UI_SPLIT": "1",
        "CRUST_UI_GRID": "0",
        "CRUST_UI_COMPARE": "original",
        "CRUST_UI_INSPECT": shot4_inspect,
        "CRUST_UI_SCREENSHOT_AFTER_RUN": "1",
        "CRUST_UI_EXIT_AFTER_SCREENSHOT": "1",
    }
    shot4_png = run_dir / f"04_inspect_{shot4_inspect}_1280x820.png"
    run_capture(binary, shot4_env, "1280x820", shot4_png)

    manifest = {
        "timestamp": stamp,
        "shots": [
            {"file": shot1_png.name, "size": "1280x820", "env": shot1_env},
            {"file": shot2_png.name, "size": "920x600", "env": shot2_env},
            {"file": shot3_png.name, "size": "1280x820", "env": shot3_env},
            {"file": shot4_png.name, "size": "1280x820", "env": shot4_env},
        ],
    }
    (run_dir / "run_manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"UI verification complete -> {run_dir}")
    for shot in manifest["shots"]:
        print(f"  {shot['file']} ({shot['size']}): demo={shot['env']['CRUST_UI_DEMO']} seed={shot['env']['CRUST_UI_SEED']} zoom={shot['env']['CRUST_UI_ZOOM']} peep={shot['env']['CRUST_UI_PIXEL_PEEP']} split={shot['env']['CRUST_UI_SPLIT']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
