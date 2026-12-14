"""Build and package both executables for the current desktop host."""
import json
import platform
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def mac_app(stage, binary, version):
    bundle = stage / "LUT Inverse.app"
    contents = bundle / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    shutil.copy2(binary, contents / "MacOS" / binary.name)
    plist = dict(CFBundleDisplayName="LUT Inverse", CFBundleName="LUT Inverse",
                 CFBundleExecutable=binary.name, CFBundleIconFile="AppIcon.icns",
                 CFBundleIdentifier="com.github.jedypod.lut-inverse",
                 CFBundlePackageType="APPL", CFBundleVersion=version,
                 CFBundleShortVersionString=version, NSHighResolutionCapable=True)
    (contents / "Info.plist").write_bytes(plistlib.dumps(plist))
    png = (ROOT / "assets/icon.png").read_bytes()
    # ICNS stores PNG payloads with big-endian chunk lengths. ic09 is 512x512.
    (contents / "Resources/AppIcon.icns").write_bytes(
        struct.pack(">4sI4sI", b"icns", len(png) + 16, b"ic09", len(png) + 8) + png)
    subprocess.run(["codesign", "--force", "--sign", "-", bundle], check=True)


def main():
    host = {"darwin": "macos", "win32": "windows", "linux": "linux"}[sys.platform]
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"], cwd=ROOT))
    target = Path(metadata["target_directory"])
    version = metadata["packages"][0]["version"]
    subprocess.run(["cargo", "build", "--locked", "--release", "--features", "gui",
                    "--bins"], cwd=ROOT, check=True)
    arch = platform.machine().lower().replace("amd64", "x86_64")
    name = f"lut-inverse-{version}-{host}-{arch}"
    suffix = ".exe" if host == "windows" else ""
    release = target / "release"
    dist = target / "dist"
    dist.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dist) as tmp:
        stage = Path(tmp) / name
        stage.mkdir()
        for doc in ["README.md", "LICENSE-MIT", "LICENSE-APACHE"]:
            shutil.copy2(ROOT / doc, stage)
        shutil.copytree(ROOT / "licenses", stage / "licenses")
        (stage / "assets").mkdir()
        shutil.copy2(ROOT / "assets/desktop.png", stage / "assets")
        shutil.copy2(release / ("lut-inverse" + suffix), stage)
        gui = release / ("lut-inverse-gui" + suffix)
        if host == "macos":
            mac_app(stage, gui, version)
        else:
            shutil.copy2(gui, stage)
        if host == "linux":
            shutil.copy2(ROOT / "assets/icon.png", stage / "lut-inverse.png")
            shutil.copy2(ROOT / "packaging/lut-inverse.desktop", stage)
        print(shutil.make_archive(str(dist / name), "gztar" if host == "linux" else "zip",
                                  root_dir=tmp, base_dir=name))


if __name__ == "__main__":
    main()
