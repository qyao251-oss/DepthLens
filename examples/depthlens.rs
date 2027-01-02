//! Native Windows launcher. The default entry opens the complete desktop, not a chart test.
#![cfg_attr(windows, windows_subsystem = "windows")]
use std::{
    env,
    fs::{self, File},
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Options {
    offline: bool,
    gl: bool,
    no_pause: bool,
}

impl Options {
    fn parse(args: impl Iterator<Item = String>) -> io::Result<Self> {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--offline" => options.offline = true,
                "--gl" => options.gl = true,
                "--no-pause" => options.no_pause = true,
                _ => {
                    return Err(io::Error::other(
                        "DepthLens.exe [--offline] [--gl] [--no-pause]",
                    ));
                }
            }
        }
        Ok(options)
    }
}

fn profile() -> io::Result<PathBuf> {
    if let Some(path) = env::var_os("DEPTHLENS_TEST_DATA").filter(|v| !v.is_empty()) {
        return env::current_dir().map(|cwd| cwd.join(path));
    }
    env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join("DepthLensDesktop-Complete"))
        .ok_or_else(|| io::Error::other("无法找到 LOCALAPPDATA，请检查 Windows 用户目录。"))
}

fn desktop_command(root: &Path, data: &Path, options: &Options) -> io::Result<Command> {
    let desktop = root.join("bin").join("flowsurface.exe");
    if !desktop.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "找不到 bin\\flowsurface.exe。请先对 ZIP 选择“全部解压”，再从解压后的文件夹打开 DepthLens.exe。",
        ));
    }
    let mut cmd = Command::new(desktop);
    cmd.current_dir(root)
        // The ordinary launcher uses the documented global public endpoints. Region-specific
        // launchers remain available separately; never fail over between regions automatically.
        .env_remove("DEPTHLENS_OKX_US")
        .env("FLOWSURFACE_DATA_PATH", data);
    if options.offline {
        cmd.arg("--fixture-charts");
    }
    if options.gl {
        cmd.env("WGPU_BACKEND", "gl");
    }
    Ok(cmd)
}

#[cfg(windows)]
fn has_window(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
    };
    struct Search {
        pid: u32,
        found: bool,
    }
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> i32 {
        // SAFETY: EnumWindows calls us synchronously with the pointer below.
        let search = unsafe { &mut *(param as *mut Search) };
        let mut owner = 0;
        // SAFETY: hwnd comes from EnumWindows, owner is writable for the call.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut owner);
            search.found = owner == search.pid && IsWindowVisible(hwnd) != 0;
        }
        i32::from(!search.found)
    }
    let mut search = Search { pid, found: false };
    // SAFETY: search lives until EnumWindows returns. The callback never retains it.
    unsafe {
        EnumWindows(Some(visit), (&raw mut search) as LPARAM);
    }
    search.found
}

fn report(log: &mut Option<File>, message: &str) {
    println!("{message}");
    if let Some(file) = log {
        let _ = writeln!(file, "{message}");
    }
}

fn check_exit(code: Option<i32>) -> io::Result<()> {
    match code {
        Some(0) => Ok(()),
        Some(n) => Err(io::Error::other(format!(
            "图表进程退出，错误码 {n} (0x{n:08X})"
        ))),
        None => Err(io::Error::other("图表进程意外中止。")),
    }
}

fn run(options: &Options, log: &mut Option<File>) -> io::Result<()> {
    let exe = env::current_exe()?;
    let root = exe
        .parent()
        .ok_or_else(|| io::Error::other("无法定位程序目录。"))?;
    let mut data = profile()?;
    if options.offline {
        data.push("OfflinePreview");
    }
    fs::create_dir_all(&data)?;
    let path = data.join("launch.log");
    *log = File::create(&path).ok();
    if log.is_some() {
        println!("启动日志  {}", path.display());
    } else {
        println!("无法写入启动日志，错误将显示在本窗口。");
    }
    let revision = option_env!("FLOWSURFACE_GIT_SHA").unwrap_or("local");
    let mode = if options.offline {
        "离线模拟图表"
    } else {
        "完整工作台 · 公开行情"
    };
    report(
        log,
        &format!("DepthLens {revision}  |  {mode}  |  正在启动…"),
    );
    if options.gl {
        report(log, "已选择 OpenGL 兼容模式。");
    }
    if !root.join("bin/okx_probe.exe").is_file() {
        report(
            log,
            "缺少 bin\\okx_probe.exe，无法运行网络自检。请对外层 ZIP 选择“全部解压”。",
        );
    }
    let mut cmd = desktop_command(root, &data, options)?;
    let mut child = cmd.spawn().map_err(|err| {
        io::Error::new(
            err.kind(),
            format!("Windows 无法启动 bin\\flowsurface.exe。{err}"),
        )
    })?;
    report(
        log,
        &format!("进程 {} 已启动，正在等待图表窗口。", child.id()),
    );
    let start = Instant::now();
    let mut warned = false;
    loop {
        if let Some(status) = child.try_wait()? {
            check_exit(status.code())?;
            if start.elapsed() < Duration::from_secs(1) {
                return Err(io::Error::other("图表进程在启动后立即关闭。"));
            }
            return Ok(());
        }
        #[cfg(windows)]
        if has_window(child.id()) {
            report(log, "已检测到图表窗口。行情连接状态请查看图表顶部。");
            return check_exit(child.wait()?.code());
        }
        if !warned && start.elapsed() >= Duration::from_secs(15) {
            report(
                log,
                "15 秒内未检测到图表窗口。请用 Alt+Tab 检查，或关闭桌面进程后使用 DepthLens.exe --gl。",
            );
            warned = true;
        }
        thread::sleep(Duration::from_millis(if warned { 1000 } else { 200 }));
    }
}

#[cfg(windows)]
fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let body = wide(message);
    let title = wide("DepthLens 启动失败");
    // SAFETY: both UTF-16 buffers are NUL terminated and live through the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn main() -> ExitCode {
    let mut log = None;
    let args = Options::parse(env::args().skip(1));
    let no_pause = args.as_ref().is_ok_and(|o| o.no_pause);
    if let Err(err) = args.and_then(|o| run(&o, &mut log)) {
        report(&mut log, &format!("启动失败  {err}"));
        #[cfg(windows)]
        if !no_pause {
            show_error(&err.to_string());
        }
        if err.kind() != io::ErrorKind::NotFound {
            println!("可尝试 DepthLens.exe --gl。离线图表检查请用 Charts-Offline.cmd。");
            println!(
                "图表日志通常位于 %LOCALAPPDATA%\\DepthLensDesktop-Complete\\logs\\flowsurface-current.log"
            );
        }
        if !no_pause && io::stdin().is_terminal() {
            println!("按回车键关闭此窗口。");
            let _ = io::stdin().read_line(&mut String::new());
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_codes_are_never_success() {
        assert!(check_exit(Some(0)).is_ok());
        assert!(check_exit(Some(1)).is_err());
        assert!(check_exit(None).is_err());
        let err = check_exit(Some(-1073741819)).unwrap_err();
        assert!(err.to_string().contains("0xC0000005"));
    }

    #[test]
    fn incomplete_extract_has_actionable_error() {
        let err = desktop_command(Path::new("missing"), Path::new("data"), &Options::default())
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(err.to_string().contains("bin\\flowsurface.exe"));
    }

    #[test]
    fn paths_and_modes_reach_the_desktop_without_a_shell() {
        let root =
            env::temp_dir().join(format!("DepthLens check (测试) & ! {}", std::process::id()));
        let bin = root.join("bin");
        let data = root.join("profile");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&bin).unwrap();
        let file = bin.join("flowsurface.exe");
        fs::write(&file, b"stub").unwrap();
        for (offline, gl) in [(false, false), (false, true), (true, false)] {
            let options = Options {
                offline,
                gl,
                no_pause: true,
            };
            let cmd = desktop_command(&root, &data, &options).unwrap();
            assert_eq!(cmd.get_program(), file);
            assert_eq!(cmd.get_current_dir(), Some(root.as_path()));
            let args = cmd.get_args().collect::<Vec<_>>();
            if offline {
                assert_eq!(args, ["--fixture-charts"]);
            } else {
                assert!(args.is_empty(), "default must open the full desktop");
            }
            let vars = cmd.get_envs().collect::<std::collections::HashMap<_, _>>();
            assert_eq!(vars[std::ffi::OsStr::new("DEPTHLENS_OKX_US")], None);
            assert_eq!(
                vars[std::ffi::OsStr::new("FLOWSURFACE_DATA_PATH")],
                Some(data.as_os_str())
            );
            assert_eq!(
                vars.get(std::ffi::OsStr::new("WGPU_BACKEND"))
                    .copied()
                    .flatten(),
                gl.then_some(std::ffi::OsStr::new("gl"))
            );
        }
        fs::remove_file(file).unwrap();
        fs::remove_dir(bin).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn only_explicit_flags_enable_fixture_or_gl() {
        let default = Options::parse(std::iter::empty()).unwrap();
        assert!(!default.offline && !default.gl && !default.no_pause);
        let flags = Options::parse(
            ["--offline", "--gl", "--no-pause"]
                .into_iter()
                .map(String::from),
        )
        .unwrap();
        assert!(flags.offline && flags.gl && flags.no_pause);
        assert!(Options::parse(std::iter::once("--other".into())).is_err());
    }
}
