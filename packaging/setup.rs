//! DepthLens offline package installer. The same extractor runs in host tests.
#![cfg_attr(windows, windows_subsystem = "windows")]
use flate2::read::ZlibDecoder;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
#[cfg(windows)]
unsafe extern "C" {
    fn prompt() -> i32;
    fn notice(text: *const u16);
    fn shortcut(exe: *const u16, dir: *const u16) -> i32;
}

fn valid(path: &str) -> bool {
    !path.is_empty()
        && path.split('/').all(|part| {
            let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            !part.is_empty()
                && !part.ends_with('.')
                && !matches!(stem.as_str(), "NUL" | "CON" | "PRN" | "AUX")
                && !(stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.as_bytes()[3].is_ascii_digit())
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
}

fn extract(to: &Path, payload: &[u8], verify: bool) -> io::Result<()> {
    let mut dec = ZlibDecoder::new(payload);
    let mut seen = std::collections::BTreeSet::new();
    let mut buf = [0u8; 32768];
    let mut check = [0u8; 32768];
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Package check failed");
    loop {
        let mut head = [0; 6];
        dec.read_exact(&mut head)?;
        let n = u16::from_le_bytes([head[0], head[1]]) as usize;
        let mut size = u32::from_le_bytes(head[2..].try_into().unwrap()) as usize;
        if n == 0 && size == 0 {
            break;
        }
        if n > 190 || n == 0 || size > 268435456 || seen.len() >= 2048 {
            return Err(invalid());
        }
        let mut name = vec![0; n];
        dec.read_exact(&mut name)?;
        let name = std::str::from_utf8(&name).map_err(|_| invalid())?;
        if !valid(name) || !seen.insert(name.to_ascii_lowercase()) {
            return Err(invalid());
        }
        let dest = to.join(name);
        if !verify {
            fs::create_dir_all(dest.parent().ok_or_else(invalid)?)?
        }
        let mut file = if verify {
            fs::File::open(&dest)?
        } else {
            fs::File::create_new(&dest)?
        };
        if verify && file.metadata()?.len() != size as u64 {
            return Err(invalid());
        }
        while size > 0 {
            let len = buf.len().min(size);
            dec.read_exact(&mut buf[..len])?;
            if verify {
                file.read_exact(&mut check[..len])?;
                if check[..len] != buf[..len] {
                    return Err(invalid());
                }
            } else {
                file.write_all(&buf[..len])?
            }
            size -= len;
        }
    }
    if dec.read(&mut buf[..1])? != 0
        || dec.total_in() != payload.len() as u64
        || ![
            "depthlens.exe",
            "bin/flowsurface.exe",
            "bin/okx_probe.exe",
            "license",
            "source/depthlensdesktop-source.zip",
        ]
        .iter()
        .all(|n| seen.contains(*n))
    {
        return Err(invalid());
    }
    Ok(())
}
fn install(base: PathBuf, version: &str, payload: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(&base)?;
    let target = base.join(version);
    if target.exists() {
        extract(&target, payload, true)?;
        return Ok(target);
    }
    let temp = base.join(format!(
        ".setup-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    ));
    fs::create_dir(&temp)?;
    if let Err(e) = extract(&temp, payload, false)
        .and_then(|_| extract(&temp, payload, true))
        .and_then(|_| fs::rename(&temp, &target))
    {
        let _ = fs::remove_dir_all(&temp);
        return Err(e);
    }
    Ok(target)
}

#[cfg(windows)]
fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}
#[cfg(windows)]
fn warn(s: &str) {
    let text = wide(s.as_ref());
    // SAFETY: text lives until the synchronous dialog returns.
    unsafe { notice(text.as_ptr()) }
}
#[cfg(windows)]
fn start() -> io::Result<()> {
    let base = PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .filter(|d| !d.is_empty())
            .ok_or_else(|| io::Error::other("LOCALAPPDATA unavailable"))?,
    )
    .join("Programs")
    .join("DepthLens");
    let dir = install(base, env!("DL_BUILD"), include_bytes!(env!("DL_PAYLOAD")))?;
    let exe = dir.join("DepthLens.exe");
    let (a, b) = (wide(exe.as_os_str()), wide(dir.as_os_str()));
    // SAFETY: paths are NUL-terminated and remain valid for the call.
    if unsafe { shortcut(a.as_ptr(), b.as_ptr()) } == 0 {
        warn(&format!(
            "已安装，桌面快捷方式创建失败。仍会尝试启动。\n{}",
            exe.display()
        ));
    }
    let mut child = std::process::Command::new(&exe).current_dir(&dir).spawn()?;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(200));
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                warn(&format!(
                    "工作台启动时退出。请查看安装目录中的 Charts-Compat.cmd。\n{}\n{}",
                    dir.display(),
                    status
                ));
            }
            break;
        }
    }
    Ok(())
}
#[cfg(windows)]
fn main() {
    // SAFETY: no resources cross the dialog boundary.
    if unsafe { prompt() } == 0 {
        return;
    }
    if let Err(e) = start() {
        warn(&format!("安装或启动未完成。可尝试便携版。\n{e}"));
        std::process::exit(1)
    }
}
#[cfg(not(windows))]
fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let data = fs::read(args.next().unwrap())?;
    let dir = install(PathBuf::from(args.next().unwrap()), "test", &data)?;
    extract(&dir, &data, true)
}
