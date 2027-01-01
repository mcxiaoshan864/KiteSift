use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use windows_sys::Win32::{
    System::SystemInformation::GetLocalTime,
    UI::{Shell::*, WindowsAndMessaging::*},
};

#[derive(Default, Serialize, Deserialize)]
pub struct Activity {
    pub completed: Vec<Record>,
    watches: HashMap<String, Watch>,
}
#[derive(Serialize, Deserialize)]
pub struct Record {
    pub title: String,
    pub path: PathBuf,
    pub time: String,
}
#[derive(Default, Serialize, Deserialize)]
struct Watch {
    latest: BTreeMap<String, (String, String)>,
    unread: bool,
}

impl Watch {
    fn observe(&mut self, lane: String, date: &str, version: &str) {
        if date.is_empty() || version.is_empty() {
            return;
        }
        if let Some((old, build)) = self.latest.get(&lane) {
            if date < old.as_str() {
                return;
            }
            if version != build && date > old.as_str() {
                self.unread = true;
            }
            if date == old.as_str() {
                return;
            }
        }
        self.latest.insert(lane, (date.into(), version.into()));
    }
}

impl Activity {
    pub fn load() -> Result<Self, String> {
        match std::fs::read(config::exe_dir().join("activity.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    fn save(&self) -> Result<(), String> {
        let file = config::exe_dir().join("activity.json");
        let tmp = file.with_added_extension("tmp");
        let data = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, data)
            .and_then(|_| std::fs::rename(&tmp, &file))
            .map_err(|e| e.to_string())
    }
    pub fn add(&mut self, title: String, path: PathBuf) {
        let mut t = Default::default();
        unsafe { GetLocalTime(&mut t) };
        let time = format!(
            "{:04}-{:02}-{:02}  {:02}:{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
        );
        self.completed.insert(0, Record { title, path, time });
        self.completed.truncate(100);
    }
    pub fn unread(&self, code: &str) -> bool {
        self.watches.get(code).is_some_and(|w| w.unread)
    }
    pub fn read(&mut self, code: &str) -> bool {
        self.watches
            .get_mut(code)
            .is_some_and(|w| std::mem::take(&mut w.unread))
    }
}

impl AppState {
    pub fn save_activity(&mut self) {
        if self.queue_lock.is_some() && self.activity_error.is_none() {
            if let Err(e) = self.activity.save() {
                self.activity_error = Some(e);
            }
        }
    }
    pub fn observe_favorites(&mut self) {
        self.activity
            .watches
            .retain(|key, _| self.settings.favorites.contains(key));
        for code in &self.settings.favorites {
            if let Some(roms) = self.cached.get(code) {
                let watch = self.activity.watches.entry(code.clone()).or_default();
                for r in roms {
                    watch.observe(
                        format!("{}|{}|{}", r.region, r.method, r.branch),
                        &r.date,
                        &r.version,
                    );
                }
            }
        }
        self.save_activity();
    }
    pub fn records_page(&self, ctx: &mut ViewContext<Self>) -> View {
        let rows: Vec<KeyedView> = self
            .activity
            .completed
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let path = r.path.clone();
                KeyedView::new(
                    format!("record-{i}-{}", r.time),
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto])
                        .column_spacing(14.)
                        .children((
                            StackPanel::new().spacing(5.).children((
                                TextBlock::new()
                                    .text(format!("{}    {}", r.time, r.title))
                                    .text_wrapping(TextWrapping::Wrap),
                                TextBlock::new()
                                    .text(r.path.display().to_string())
                                    .font_size(12.)
                                    .opacity(0.7)
                                    .text_wrapping(TextWrapping::Wrap),
                            )),
                            Button::new()
                                .grid_column(1)
                                .on_click(ctx.callback(move |_: ()| Msg::Folder(path.clone())))
                                .content("打开目录"),
                        )),
                )
            })
            .collect();
        let hint = if let Some(e) = &self.activity_error {
            format!("历史记录仅本次可用 · {e}")
        } else if rows.is_empty() {
            "暂无已完成的下载".into()
        } else if self.confirm_clear {
            "再次点击确认清空，仅删除记录，保留固件。".into()
        } else {
            "最近 100 次成功下载 · 清空记录不会删除固件".into()
        };
        Border::new()
            .padding(Thickness::uniform(24.))
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
                    .row_spacing(14.)
                    .children((
                        Grid::new()
                            .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
                            .column_spacing(10.)
                            .children((
                                TextBlock::new()
                                    .text("下载历史")
                                    .font_size(26.)
                                    .font_weight(FontWeight::BOLD),
                                Button::new()
                                    .grid_column(1)
                                    .is_enabled(!rows.is_empty())
                                    .on_click(ctx.callback(|_: ()| Msg::ClearRecords))
                                    .content(if self.confirm_clear {
                                        "确认清空"
                                    } else {
                                        "清空记录"
                                    }),
                                Button::new()
                                    .grid_column(2)
                                    .on_click(ctx.callback(|_: ()| Msg::Records(false)))
                                    .content("返回"),
                            )),
                        TextBlock::new()
                            .grid_row(1)
                            .text(hint)
                            .text_wrapping(TextWrapping::Wrap),
                        ListView::new()
                            .grid_row(2)
                            .collection_slot(ListViewSlot::Items, rows),
                    )),
            )
            .into()
    }
}

pub fn notify(title: String, id: u64) {
    std::thread::spawn(move || unsafe {
        let titlebar: Vec<_> = WINDOW_TITLE.encode_utf16().chain([0]).collect();
        let hwnd = FindWindowW(std::ptr::null(), titlebar.as_ptr());
        if hwnd.is_null() {
            return;
        }
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: id as u32,
            uFlags: NIF_ICON,
            hIcon: LoadIconW(std::ptr::null_mut(), IDI_INFORMATION),
            dwInfoFlags: NIIF_INFO | NIIF_RESPECT_QUIET_TIME,
            ..Default::default()
        };
        for (dst, src) in data
            .szInfoTitle
            .iter_mut()
            .zip("拾包鸢 · 下载完成".encode_utf16())
        {
            *dst = src;
        }
        for (dst, src) in data.szInfo.iter_mut().take(255).zip(title.encode_utf16()) {
            *dst = src;
        }
        if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
            data.uFlags = NIF_INFO;
            Shell_NotifyIconW(NIM_MODIFY, &data);
            std::thread::sleep(Duration::from_secs(15));
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
    });
}

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.trim_start_matches('v').split('.');
    let v = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(v)
}
pub fn check() -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }
    let res = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("KiteSift/", env!("CARGO_PKG_VERSION")))
        .build()
        .and_then(|c| {
            c.get("https://api.github.com/repos/mcxiaoshan864/KiteSift/releases/latest")
                .send()
        })
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let release: Release = serde_json::from_reader(res).map_err(|e| e.to_string())?;
    let v = version(&release.tag_name).ok_or("版本格式错误")?;
    Ok((v > version(env!("CARGO_PKG_VERSION")).unwrap()).then_some(release.tag_name))
}

#[test]
fn stable_versions() {
    assert!(version("v0.3.10") > version("0.3.9"));
    assert_eq!(version("v0.3.5-beta"), None);
    assert_eq!(version("0.3.5.1"), None);
}
#[test]
fn watch_does_not_regress_on_stale_catalog() {
    let mut w = Watch::default();
    for (date, v) in [
        ("2026-12-30", "A"),
        ("2026-12-29", "B"),
        ("2026-12-30", "A"),
    ] {
        w.observe("CN".into(), date, v);
    }
    w.observe("IN".into(), "2027-01-01", "C");
    assert!(!w.unread);
    w.observe("CN".into(), "2027-01-01", "D");
    assert!(w.unread);
}

#[test]
fn activity_round_trip_and_clear_keep_unread_state() {
    let mut a = Activity::default();
    for n in 0..101 {
        a.add(n.to_string(), PathBuf::from(format!("D:/固件/{n}.zip")));
    }
    a.watches.entry("test".into()).or_default().unread = true;
    let mut restored: Activity = serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
    assert_eq!(restored.completed.len(), 100);
    assert_eq!(restored.completed[0].title, "100");
    assert_eq!(restored.completed[99].title, "1");
    restored.completed.clear();
    assert!(restored.unread("test"));
    assert!(restored.read("test"));
    assert!(!restored.read("test"));
}
