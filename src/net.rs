//! HTTP helpers: Xiaomi CDN mirrors, Referer header, tracker data fetch.

use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

pub const REFERER: &str = "https://www.mi.com/";
pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                      (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

/// 同一份固件在小米官方各 CDN 上的主机名
pub const CDN_HOSTS: &[&str] = &[
    "bigota.d.miui.com",
    "cdnorg.d.miui.com",
    "hugeota.d.miui.com",
    "bn.d.miui.com",
    "bkt-sgp-miui-ota-update-alisgp.oss-ap-southeast-1.aliyuncs.com",
];

/// 版本数据源
const TRACKER_MIRRORS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/XiaomiFirmwareUpdater/miui-updates-tracker@master/",
    "https://fastly.jsdelivr.net/gh/XiaomiFirmwareUpdater/miui-updates-tracker@master/",
    "https://raw.githubusercontent.com/XiaomiFirmwareUpdater/miui-updates-tracker/master/",
];

type HttpClient = reqwest::blocking::Client;

fn build_client(proxy: Option<&str>) -> HttpClient {
    // With reqwest's blocking client this timeout applies to each streaming read.
    // A slow transfer can keep making progress, but a stalled read cannot delay a pause indefinitely.
    let mut builder = reqwest::blocking::Client::builder()
        .http2_adaptive_window(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .redirect(redirect_policy())
        .user_agent(UA);
    if let Some(url) = proxy {
        if let Ok(proxy) = reqwest::Proxy::all(url) {
            builder = builder.proxy(proxy);
        }
    }
    builder.build().expect("http client")
}

/// Parse a firmware URL before letting it determine the file name or the download host.
pub fn firmware_url(raw: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !CDN_HOSTS.contains(&url.host_str()?)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let name = url.path_segments()?.next_back()?;
    if !(name.ends_with(".zip") || name.ends_with(".tgz"))
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
    {
        return None;
    }
    let stem = name.split('.').next()?;
    let reserved = ["CON", "PRN", "AUX", "NUL"];
    if stem.is_empty()
        || reserved.iter().any(|word| stem.eq_ignore_ascii_case(word))
        || (stem.len() == 4
            && (stem[..3].eq_ignore_ascii_case("COM") || stem[..3].eq_ignore_ascii_case("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
    {
        return None;
    }
    Some(url)
}

pub fn firmware_filename(raw: &str) -> Option<String> {
    Some(firmware_url(raw)?.path_segments()?.next_back()?.to_string())
}

fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let previous = attempt.previous();
        if previous.len() >= 10 {
            return attempt.error("too many redirects");
        }
        if previous.first().is_some_and(|url| firmware_url(url.as_str()).is_some()) {
            let next = attempt.url();
            let last = &previous[previous.len() - 1];
            if firmware_url(next.as_str()).is_none()
                || next.path() != last.path()
                || (last.scheme() == "https" && next.scheme() != "https")
            {
                return attempt.error("固件链接重定向到了不同的地址");
            }
        }
        attempt.follow()
    })
}

static CLIENT: OnceLock<RwLock<Option<Arc<HttpClient>>>> = OnceLock::new();
static PROBE: OnceLock<RwLock<Option<Arc<HttpClient>>>> = OnceLock::new();

fn client_slot() -> &'static RwLock<Option<Arc<HttpClient>>> {
    CLIENT.get_or_init(|| RwLock::new(None))
}

fn probe_slot() -> &'static RwLock<Option<Arc<HttpClient>>> {
    PROBE.get_or_init(|| RwLock::new(None))
}

/// 按当前设置重建主客户端；proxy 为 None 时直连
pub fn configure(proxy: Option<String>) {
    let proxy = proxy.as_deref();
    let main = Arc::new(build_client(proxy));
    *client_slot().write().unwrap() = Some(main);
    let mut probe = reqwest::blocking::Client::builder()
        .http2_adaptive_window(true)
        .timeout(Duration::from_secs(6))
        .connect_timeout(Duration::from_secs(4))
        .redirect(redirect_policy())
        .user_agent(UA);
    if let Some(url) = proxy {
        if let Ok(p) = reqwest::Proxy::all(url) {
            probe = probe.proxy(p);
        }
    }
    *probe_slot().write().unwrap() = Some(Arc::new(probe.build().expect("probe client")));
}

pub fn client() -> Arc<HttpClient> {
    if let Some(client) = client_slot().read().unwrap().as_ref() {
        return Arc::clone(client);
    }
    configure(None);
    Arc::clone(client_slot().read().unwrap().as_ref().expect("client"))
}

/// Read the current user's manual proxy directly, without launching reg.exe.
pub fn system_proxy() -> Option<String> {
    use windows_sys::core::w;
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    let mut enabled = 0u32;
    let mut size = std::mem::size_of_val(&enabled) as u32;
    // SAFETY: the key and value names are terminated UTF-16 strings, and each
    // output buffer remains live with its byte capacity passed in size.
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, key, w!("ProxyEnable"), RRF_RT_REG_DWORD,
            std::ptr::null_mut(), (&raw mut enabled).cast(), &mut size) != 0 || enabled == 0 {
            return None;
        }
    }
    let mut buf = [0u16; 4096];
    size = std::mem::size_of_val(&buf) as u32;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, key, w!("ProxyServer"), RRF_RT_REG_SZ,
            std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) != 0 {
            return None;
        }
    }
    let end = buf.iter().position(|&c| c == 0)?;
    proxy_address(&String::from_utf16(&buf[..end]).ok()?)
}

fn proxy_address(value: &str) -> Option<String> {
    let value = value.trim();
    let address = if value.contains('=') {
        ["http", "https"].iter().find_map(|kind| {
            value.split(';').find_map(|entry| {
                let (name, addr) = entry.split_once('=')?;
                (name.trim().eq_ignore_ascii_case(kind) && !addr.trim().is_empty())
                    .then_some(addr.trim())
            })
        })?
    } else {
        value
    };
    if address.is_empty() { return None; }
    let url = if address.contains("://") {
        address.to_string()
    } else {
        format!("http://{address}")
    };
    reqwest::Proxy::all(&url).ok().map(|_| url)
}

#[test]
fn parses_windows_proxy_settings() {
    for value in ["127.0.0.1:7890", "http://127.0.0.1:7890",
                  "https=other:8080; HTTP=127.0.0.1:7890", "https=127.0.0.1:7890"] {
        assert_eq!(proxy_address(value).as_deref(), Some("http://127.0.0.1:7890"));
    }
    for value in ["", "http=;https=", "socks=localhost:1080", "bad host:abc"] {
        assert_eq!(proxy_address(value), None);
    }
}

/// 测速专用客户端：整体 6 秒超时，避免慢节点拖住启动
pub fn probe_client() -> Arc<HttpClient> {
    if let Some(client) = probe_slot().read().unwrap().as_ref() {
        return Arc::clone(client);
    }
    configure(None);
    Arc::clone(probe_slot().read().unwrap().as_ref().expect("probe"))
}

pub fn fetch_text(url: &str) -> Result<String, String> {
    let resp = client()
        .get(url)
        .header("Referer", REFERER)
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.text().map_err(|e| e.to_string())
}

pub fn fetch_tracker(path: &str, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    let mut last = String::from("没有可用的数据源");
    for mirror in TRACKER_MIRRORS {
        if cancelled() { return Err("已取消".into()); }
        let url = format!("{mirror}{path}");
        match fetch_text(&url) {
            Ok(text) if text.len() > 32 => return Ok(text),
            Ok(_) => continue,
            Err(err) => last = err,
        }
    }
    Err(last)
}

/// 从任意 CDN 链接中取出路径部分（含文件名）
pub fn url_path(url: &str) -> Option<String> {
    let scheme = url.find("://")?;
    let rest = &url[scheme + 3..];
    let path_start = rest.find('/')?;
    Some(rest[path_start..].to_string())
}

/// 这些主机上 http(80) 实测明显快于 https（cdnorg: 4.6 vs 1.9 MB/s）
pub const HTTP_PREFERRED: &[&str] = &["cdnorg.d.miui.com", "bn.d.miui.com"];

fn host_of(url: &str) -> Option<&str> {
    let rest = &url[url.find("://")? + 3..];
    Some(rest.split('/').next().unwrap_or(rest))
}

/// 同一路径在各 CDN 上的候选地址（第一个是原始链接）
pub fn mirror_candidates(url: &str) -> Vec<String> {
    let Some(path) = url_path(url) else {
        return vec![url.to_string()];
    };
    let mut out = vec![url.to_string()];
    for host in CDN_HOSTS {
        let candidate = format!("https://{host}{path}");
        if !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    // 附加 http 变体：交给测速去挑，谁快用谁
    for candidate in out.clone() {
        let Some(host) = host_of(&candidate) else { continue };
        if HTTP_PREFERRED.contains(&host) {
            let http = candidate.replacen("https://", "http://", 1);
            if !out.contains(&http) {
                out.push(http);
            }
        }
    }
    out
}
