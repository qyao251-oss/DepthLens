"""Package a clean, compiled DepthLens checkout. No logs or runtime profiles."""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile


def git(*args):
    return subprocess.check_output(["git", *args]).decode("utf-8").strip()


def main():
    os.chdir(Path(__file__).resolve().parents[1])
    if git("status", "--porcelain", "--untracked-files=no"):
        raise SystemExit("Commit tracked changes and rebuild before packaging")
    commit = git("rev-parse", "HEAD")
    release = Path("target/release")
    desktop = release / "flowsurface.exe"
    probe = release / "examples/okx_probe.exe"
    launcher = release / "examples/depthlens.exe"
    for exe in (desktop, probe, launcher):
        if not exe.is_file() or exe.stat().st_size == 0:
            raise SystemExit(f"Missing binary: {exe}")
    if any(commit[:7].encode() not in exe.read_bytes() for exe in (desktop, launcher)):
        raise SystemExit("Desktop or launcher has no matching Git revision. Rebuild from HEAD.")
    name = f"DepthLens-Windows-x64-{commit[:12]}"
    out = release / (name + ".zip")
    launchers = [
        "Start-US.cmd", "Run-US.cmd", "Run-Windows.cmd", "Check-OKX.cmd", "Check-OKX-US.cmd",
        "Charts-Offline.cmd", "Charts-US.cmd", "Charts-Compat.cmd",
    ]
    docs = [
        "LICENSE", "README.md", "README.flowdepth.md", "RELEASE_NOTES.md",
        "DEPTHLENS.md", "QUICKSTART-CN.md", "CONTRIBUTING.md", "docs/depthlens-offline.png",
    ]
    with tempfile.TemporaryDirectory(dir=release) as tmp:
        source = Path(tmp) / "DepthLensDesktop-Source.zip"
        git("archive", "--format=zip", "--prefix=DepthLensDesktop/",
            "-o", str(source), commit)
        with zipfile.ZipFile(source) as src, zipfile.ZipFile(
            out, mode="w", compression=zipfile.ZIP_DEFLATED
        ) as package:
            paths = {n.removeprefix("DepthLensDesktop/") for n in src.namelist()}
            if {"HANDOFF.md", "DepthLens-reference.webp"} & paths:
                raise SystemExit("Unexpected private file in source")
            package.write(launcher, "DepthLens.exe")
            for path in launchers:
                script = src.read("DepthLensDesktop/" + path)
                if b"\n" in script.replace(b"\r\n", b"") or not script.isascii():
                    raise SystemExit(f"Windows launcher must use ASCII and CRLF: {path}")
            for path in launchers + docs:
                package.writestr(path, src.read("DepthLensDesktop/" + path))
            for path in sorted(paths):
                if path.startswith("assets/") and not path.endswith("/"):
                    package.writestr("bin/" + path, src.read("DepthLensDesktop/" + path))
                elif path.startswith(("data/indicators/", "indicators/sources/")) and not path.endswith("/"):
                    package.writestr(path, src.read("DepthLensDesktop/" + path))
            package.write(desktop, "bin/flowsurface.exe")
            package.write(probe, "bin/okx_probe.exe")
            package.write(source, "source/" + source.name, compress_type=zipfile.ZIP_STORED)
            package.writestr("REVISION.txt", commit + "\n")
    with zipfile.ZipFile(out) as package:
        if package.testzip() is not None:
            raise SystemExit("ZIP verification failed")
    checksum = hashlib.sha256(out.read_bytes()).hexdigest()
    Path(str(out) + ".sha256").write_text(f"{checksum}  {out.name}\n", encoding="ascii")
    print(out, checksum)


if __name__ == "__main__":
    main()
