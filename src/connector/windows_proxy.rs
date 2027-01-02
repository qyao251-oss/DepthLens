//! Honor an existing, static Windows loopback proxy for public exchange data.
//! No PAC execution, proxy discovery, credential handling or system changes.
use exchange::proxy::Proxy;

fn parse(server: &str, exceptions: &str) -> Option<Proxy> {
    if exceptions.split(';').any(|v| {
        let v = v.trim();
        !(v.is_empty()
            || v.eq_ignore_ascii_case("<local>")
            || v.eq_ignore_ascii_case("localhost")
            || v == "[::1]"
            || (v
                .bytes()
                .all(|c| c.is_ascii_digit() || c == b'.' || c == b'*')
                && ["10.", "127.", "192.168.", "172."]
                    .iter()
                    .any(|prefix| v.starts_with(prefix))))
    }) {
        return None;
    }
    let target = if server.contains('=') {
        server
            .split(';')
            .filter_map(|s| s.split_once('='))
            .find(|(scheme, _)| scheme.trim().eq_ignore_ascii_case("https"))?
            .1
    } else {
        server
    };
    let target = target.trim();
    let raw = if target.contains("://") {
        target.to_owned()
    } else {
        format!("http://{target}")
    };
    let u = url::Url::parse(&raw).ok()?;
    if !matches!(u.scheme(), "http" | "https")
        || !matches!(u.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || u.path() != "/"
        || u.port_or_known_default()? == 0
    {
        return None;
    }
    Proxy::try_from_url(&u).ok()
}

#[cfg(windows)]
pub(super) fn configured() -> Option<Proxy> {
    #[repr(C)]
    #[derive(Default)]
    struct Settings {
        auto: i32,
        pac: *mut u16,
        proxy: *mut u16,
        bypass: *mut u16,
    }
    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpGetIEProxyConfigForCurrentUser(config: *mut Settings) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalFree(mem: *mut u16) -> *mut u16;
    }
    if [
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "NO_PROXY",
        "no_proxy",
    ]
    .iter()
    .any(|name| std::env::var_os(name).is_some())
    {
        return None;
    }
    let mut settings = Settings::default();
    // SAFETY: WinHTTP fills the structure with nulls or owned UTF-16 strings.
    if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut settings) } == 0 {
        return None;
    }
    let read = |p: *mut u16| {
        if p.is_null() {
            return String::new();
        }
        // SAFETY: only called with the live terminated strings returned above.
        unsafe {
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
        }
    };
    let proxy = if settings.pac.is_null() {
        parse(&read(settings.proxy), &read(settings.bypass))
    } else {
        None
    };
    for ptr in [settings.pac, settings.proxy, settings.bypass] {
        if !ptr.is_null() {
            // SAFETY: each allocation returned by WinHTTP is freed once.
            unsafe {
                GlobalFree(ptr);
            }
        }
    }
    proxy
}

#[test]
fn windows_static_proxy_honors_exclusions_and_rejects_credentials() {
    assert_eq!(
        parse("http=127.0.0.1:8181;https=127.0.0.1:8123", "<local>")
            .unwrap()
            .port(),
        8123
    );
    assert!(parse("127.0.0.1:1234", "*.okx.com").is_none());
    assert!(parse("127.0.0.1:1234", "localhost;127.*;192.168.*;<local>").is_some());
    assert!(parse("user:pass@127.0.0.1:1234", "").is_none());
    assert!(parse("example.org:1234", "").is_none());
    assert!(parse("", "").is_none());
}
