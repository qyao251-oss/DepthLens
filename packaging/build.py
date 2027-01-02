"""Cross-package the portable release and per-user installer from the same ZIP."""
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def build(out, work):
    target = "x86_64-pc-windows-gnu"
    deps = Path(os.getenv("CARGO_TARGET_DIR", "target")).resolve() / target / "release/deps"
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"]).decode().strip()
    run(sys.executable, "scripts/package-depthlens.py")
    archive = Path(f"target/release/DepthLens-Windows-x64-{revision[:12]}.zip")
    out.mkdir(parents=True, exist_ok=True)
    portable = out / "DepthLens-Desktop-RC2-x64.zip"
    shutil.copyfile(archive, portable)
    payload = work / "payload.z"
    compressor = zlib.compressobj(6)
    with zipfile.ZipFile(portable) as src, payload.open("wb") as f:
        for entry in src.infolist():
            name = entry.filename.encode("ascii")
            data = src.read(entry)
            f.write(compressor.compress(struct.pack("<HI", len(name), len(data)) + name))
            f.write(compressor.compress(data))
        f.write(compressor.compress(bytes(6)))
        f.write(compressor.flush())
    shell = work / "shell.o"
    res = work / "res.o"
    gcc = "x86_64-w64-mingw32-gcc"
    run(gcc, "-Os", "-Wall", "-Werror", "-c", "packaging/shell.c", "-o", shell)
    run("x86_64-w64-mingw32-windres", "-i", "packaging/app.rc", "-O", "coff", "-o", res)
    links = [shell, res, "-lole32", "-lshell32", "-luuid", "-luser32", "-lmsvcrt", "-lkernel32"]
    installer = out / "DepthLens-Desktop-RC2-Setup-x64.exe"
    lib = max(deps.glob("libflate2-*.rlib"), key=lambda p: p.stat().st_mtime_ns)
    run("rustc", "--edition", "2024", "--target", target, "-Clinker=" + gcc,
        "-Copt-level=1", "-Cstrip=symbols", *[f"-Clink-arg={s}" for s in links],
        "--extern", f"flate2={lib}", "-L", f"dependency={deps}", "packaging/setup.rs",
        "-o", installer, env=dict(os.environ, DL_BUILD="RC2-" + revision[:12],
                                  DL_PAYLOAD=str(payload)))
    blob = installer.read_bytes()
    if not blob.startswith(b"MZ") or payload.read_bytes() not in blob:
        raise RuntimeError("Installer payload mismatch")


if __name__ == "__main__":
    output = Path(sys.argv[1]).resolve()
    os.chdir(Path(__file__).resolve().parents[1])
    with tempfile.TemporaryDirectory() as tmp:
        build(output, Path(tmp).resolve())
