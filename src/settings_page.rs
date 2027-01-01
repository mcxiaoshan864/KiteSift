//! A scrollable WinUI settings page with fixed navigation and actions.
use super::*;

fn heading(title: &str) -> View {
    TextBlock::new()
        .text(title)
        .font_size(15.)
        .font_weight(FontWeight::MEDIUM)
        .margin(Thickness::new(2., 12., 0., 4.))
        .into()
}

fn row(title: &str, hint: &str, control: impl Into<View>) -> View {
    Border::new()
        .background(Brush::Theme(ThemeBrush::CardBackground))
        .border_brush(Brush::Theme(ThemeBrush::CardStroke))
        .border_thickness(Thickness::uniform(1.))
        .corner_radius(CornerRadius::uniform(8.))
        .padding(Thickness::new(18., 11., 18., 11.))
        .content(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(14.)
                .children((
                    StackPanel::new()
                        .spacing(3.)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((
                            TextBlock::new().text(title).font_size(14.),
                            TextBlock::new()
                                .text(hint)
                                .text_wrapping(TextWrapping::Wrap)
                                .font_size(12.)
                                .opacity(0.72),
                        )),
                    Border::new()
                        .grid_column(1)
                        .vertical_alignment(VerticalAlignment::Center)
                        .content(control),
                )),
        )
}

impl AppState {
    pub(super) fn settings_page(&self, context: &mut ViewContext<Self>) -> View {
        let enabled = !self.saving_settings;
        let theme = ComboBox::new()
            .width(196.)
            .is_enabled(enabled)
            .items_source(["跟随系统", "浅色", "深色"])
            .selected_index(Some(match self.draft.theme {
                config::Theme::System => 0,
                config::Theme::Light => 1,
                config::Theme::Dark => 2,
            }))
            .on_selection_changed(context.callback(Msg::Theme));
        let index = net::CDN_HOSTS
            .iter()
            .position(|&host| Some(host) == self.draft.preferred_host.as_deref());
        let names: Vec<String> = std::iter::once("自动选线".to_string())
            .chain(net::CDN_HOSTS.iter().map(|host| {
                if host.ends_with("aliyuncs.com") {
                    "新加坡 OSS".to_string()
                } else {
                    host.to_string()
                }
            }))
            .collect();
        let route = ComboBox::new()
            .width(196.)
            .is_enabled(enabled)
            .items_source(names)
            .selected_index(Some(index.map_or(0, |i| i + 1)))
            .on_selection_changed(context.callback(Msg::Route));
        let number = |value: f64, min: f64, max: f64| {
            NumberBox::new()
                .width(120.)
                .is_enabled(enabled)
                .minimum(min)
                .maximum(max)
                .value(value)
        };
        let folder = TextBox::new()
            .is_enabled(enabled)
            .text(self.draft.download_dir.clone())
            .on_text_changed(context.callback(Msg::SetDir));
        let sections = StackPanel::new().spacing(4.).children([
            heading("外观"),
            row("应用主题", "选择后立即预览，取消可恢复原主题。", theme),
            heading("下载"),
            Border::new()
                .padding(Thickness::new(18., 11., 18., 14.))
                .background(Brush::Theme(ThemeBrush::CardBackground))
                .border_brush(Brush::Theme(ThemeBrush::CardStroke))
                .border_thickness(Thickness::uniform(1.))
                .corner_radius(CornerRadius::uniform(8.))
                .content(
                    StackPanel::new()
                        .spacing(7.)
                        .children((TextBlock::new().text("固件保存位置"), folder)),
                ),
            row(
                "首选线路",
                "新建或继续下载时生效。首选线路不可用时自动选择其他线路。",
                route,
            ),
            row(
                "每个任务的连接数",
                "最多 64 个连接，实际并发随网速调整。",
                number(self.draft.connections as f64, 1., 64.)
                    .on_value_changed(context.callback(Msg::SetConns)),
            ),
            row(
                "同时下载的任务数",
                "允许 1 到 5 个任务，其余任务排队等待。",
                number(self.draft.max_tasks as f64, 1., 5.)
                    .on_value_changed(context.callback(Msg::SetMaxTasks)),
            ),
            row(
                "全局限速",
                "所有任务共享，单位 MiB/s。填 0 不限速。",
                number(self.draft.limit_mib as f64, 0., 10240.)
                    .on_value_changed(context.callback(Msg::GlobalLimit)),
            ),
            row(
                "下载完成通知",
                "成功后发送 Windows 系统通知，遵循系统免打扰设置。",
                ComboBox::new()
                    .width(196.)
                    .is_enabled(enabled)
                    .items_source(["开启", "关闭"])
                    .selected_index(Some(self.draft.mute_notifications as usize))
                    .on_selection_changed(context.callback(Msg::Notices)),
            ),
            heading("存储"),
            row(
                "目录缓存",
                "仅清理机型和历史版本数据，保留固件、收藏及下载进度。",
                Button::new()
                    .is_enabled(enabled && !self.loading)
                    .on_click(context.callback(|_: ()| Msg::ClearCache))
                    .content("清除缓存"),
            ),
            heading("关于拾包鸢"),
            row(
                concat!("KiteSift  v", env!("CARGO_PKG_VERSION")),
                &self.update_hint,
                Button::new()
                    .is_enabled(!self.checking && enabled)
                    .on_click(context.callback(|_: ()| Msg::CheckUpdate))
                    .content(if self.available {
                        "前往下载"
                    } else if self.checking {
                        "检查中…"
                    } else {
                        "检查更新"
                    }),
            ),
        ]);
        let header = Grid::new()
            .grid_row(0)
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                TextBlock::new()
                    .text("设置")
                    .font_size(28.)
                    .font_weight(FontWeight::BOLD),
                TextBlock::new()
                    .grid_column(1)
                    .text(concat!("KiteSift  /  v", env!("CARGO_PKG_VERSION")))
                    .vertical_alignment(VerticalAlignment::Center)
                    .opacity(0.68),
            ));
        let footer = Grid::new()
            .grid_row(2)
            .column_spacing(12.)
            .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
            .children((
                TextBlock::new()
                    .text(self.settings_note.clone())
                    .text_wrapping(TextWrapping::Wrap)
                    .vertical_alignment(VerticalAlignment::Center),
                Button::new()
                    .grid_column(1)
                    .width(96.)
                    .is_enabled(enabled)
                    .on_click(context.callback(|_: ()| Msg::CloseSettings(false)))
                    .content("取消"),
                Button::new()
                    .grid_column(2)
                    .width(110.)
                    .is_enabled(enabled)
                    .style(ButtonStyle::Accent)
                    .on_click(context.callback(|_: ()| Msg::CloseSettings(true)))
                    .content(if enabled { "保存" } else { "保存中…" }),
            ));
        Border::new()
            .max_width(880.)
            .padding(Thickness::new(24., 20., 24., 18.))
            .content(
                Grid::new()
                    .row_spacing(12.)
                    .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                    .children((
                        header,
                        ScrollViewer::new().grid_row(1).content(sections),
                        footer,
                    )),
            )
    }
}
