//! Actions shared by the window, shortcuts and the notification area.
use super::*;
use crate::{profile::MAX_LOOKS, view::Overlay};
impl Desktop {
    pub(super) fn render_changes(&mut self, previous: Profile, remember: bool) {
        if self.view.profile != previous {
            if previous.lights.typing != self.view.profile.lights.typing
                && keyboard_events(self.hwnd, self.view.profile.lights.typing).is_err()
            {
                self.view.profile.lights.typing = false;
                self.notice(crate::interface::label(
                    "无法读取键盘活动，已暂停敲字提亮",
                    "Typing glow paused. Keyboard activity unavailable.",
                ));
            }
            if previous.lights != self.view.profile.lights
                || previous.player != self.view.profile.player
                || previous.focus_apps != self.view.profile.focus_apps
            {
                if previous.player != self.view.profile.player
                    || previous.lights.rhythm != self.view.profile.lights.rhythm
                {
                    self.view.meter.review = None;
                    self.view.meter.live.reset();
                    self.view.status.track.clear();
                    self.view.status.artist.clear();
                    self.view.status.transport = Default::default();
                    self.view.status.art = Default::default();
                    self.view.status.cover = None;
                }
                self.runtime.change(&self.view.profile);
            }
            if remember {
                self.changes.changed(previous);
            }
            self.dirty = if self.store.is_some() && self.saved != self.view.profile {
                Some(Instant::now() + Duration::from_millis(350))
            } else {
                None
            };
        }
        self.view.dirty = self.dirty.is_some();
        self.changes.describe(&mut self.view);
        update_window(self.hwnd);
    }

    fn profile_transfer(&mut self, save: bool) {
        let Some(path) = commands::profile_file(self.hwnd, save) else {
            return;
        };
        if save {
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            {
                self.notice(crate::interface::label(
                    "请选择 JSON 文件",
                    "Choose a JSON file.",
                ));
                return;
            }
            if Store::reserved(&path) {
                self.notice(crate::interface::label(
                    "请另选文件保存",
                    "Choose a different file for the export.",
                ));
                return;
            }
            self.notice(if Store::export(&path, &self.view.profile).is_ok() {
                crate::interface::label("设置已导出", "Settings exported")
            } else {
                crate::interface::label(
                    "导出失败，请检查写入权限",
                    "Check write access and try again.",
                )
            });
        } else {
            let Ok(p) = Store::read(&path) else {
                self.notice(crate::interface::label(
                    "请选择有效的 Klyra 配置",
                    "Choose a valid Klyra settings file.",
                ));
                return;
            };
            let result = unsafe {
                MessageBoxW(
                    self.hwnd,
                    if crate::interface::en() {
                        w!("Replace your lighting, palettes, looks, source and rules? Ctrl + Z undoes this.")
                    } else {
                        w!("替换灯光、色序、搭配、音源和场景？可用 Ctrl + Z 撤销。")
                    },
                    if crate::interface::en() {
                        w!("Import Klyra settings")
                    } else {
                        w!("导入 Klyra 设置")
                    },
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                )
            };
            if result == IDYES {
                self.view.profile = p;
                self.notice(crate::interface::label("设置已导入", "Settings imported"));
            }
        }
    }
    fn open_site(&mut self, link: &str) {
        let url = windows::core::HSTRING::from(link);
        if unsafe { ShellExecuteW(self.hwnd, w!("open"), &url, None, None, SW_SHOWNORMAL) }.0
            as isize
            <= 32
        {
            self.notice(crate::interface::label(
                "打开失败，请检查默认应用",
                "Could not open the link. Check the default browser.",
            ));
        }
    }
    fn save_usage(&mut self, on: bool) {
        if let Some(client) = &mut self.online {
            if client.set_usage(on, &mut self.view.online).is_err() {
                self.notice(crate::interface::label(
                    "设置保存失败，统计已暂停",
                    "Statistics paused. Cannot save preferences.",
                ));
            }
        }
    }
    pub(super) fn online_action(&mut self, a: Action) -> bool {
        use crate::{
            online::{Update, PROJECT, RELEASES},
            view::Web,
        };
        if let Some(Overlay::Welcome(first)) = self.view.overlay {
            match a {
                Action::Usage => self.view.welcome_usage = !self.view.welcome_usage,
                Action::Startup if !self.view.temporary => self.toggle_startup(),
                Action::Close | Action::Cancel | Action::Accept => {
                    if self.online.is_some()
                        && (first
                            || a == Action::Accept
                                && self.view.online.usage != self.view.welcome_usage)
                    {
                        self.save_usage(a == Action::Accept && self.view.welcome_usage);
                    }
                    self.view.interface.welcome = true;
                    self.persist_interface();
                    self.view.dismiss();
                }
                _ => {}
            }
            return true;
        }
        if self.view.modal() {
            return false;
        }
        match a {
            Action::Usage => self.save_usage(!self.view.online.usage),
            Action::CheckEvery(interval) => {
                if let Some(client) = &mut self.online {
                    if client
                        .set_interval(interval, &mut self.view.online)
                        .is_err()
                    {
                        self.notice(crate::interface::label(
                            "无法保存检查频率",
                            "Cannot save the check schedule.",
                        ));
                    }
                }
            }
            Action::CancelDownload => {
                if let Some(client) = &mut self.online {
                    client.cancel_download(&mut self.view.online);
                }
            }
            Action::CheckUpdate | Action::UpdateNow => {
                if a == Action::UpdateNow
                    && matches!(
                        self.view.online.update,
                        Update::Failed(_) | Update::Manual(_)
                    )
                {
                    self.open_site(&self.view.online.update.page());
                } else {
                    if matches!(
                        self.view.online.update,
                        Update::Ready(..) | Update::RetryInstall(..)
                    ) && a == Action::UpdateNow
                        && self.dirty.is_some()
                    {
                        self.save();
                        if self.dirty.is_some() {
                            self.notice(crate::interface::label(
                                "请先保存修改再安装",
                                "Save changes before installing.",
                            ));
                            return true;
                        }
                    }
                    if let Some(client) = &mut self.online {
                        let retry = matches!(self.view.online.update, Update::Failed(_))
                            && a == Action::CheckUpdate;
                        if let Update::Failed(release) = &self.view.online.update {
                            if retry {
                                self.view.online.update = Update::Available(release.clone());
                            }
                        }
                        client.update(&mut self.view.online, a == Action::CheckUpdate && !retry);
                    }
                }
            }
            Action::OpenWeb(link) => {
                let url = match link {
                    Web::Project => PROJECT.into(),
                    Web::Issues => format!("{PROJECT}/issues"),
                    Web::Releases => RELEASES.into(),
                    Web::Mirror => "https://pan.quark.cn/s/822575d75c7b".to_owned(),
                };
                self.open_site(&url);
            }
            _ => return false,
        }
        true
    }
    fn persist_interface(&mut self) {
        if self
            .store
            .as_ref()
            .is_some_and(|s| self.view.interface.save(&s.local_dir()).is_err())
        {
            self.notice(crate::interface::label(
                "界面偏好保存失败，请检查配置目录。",
                "Could not save preferences. Check the data folder.",
            ));
        }
    }
    pub(super) fn handle_action(&mut self, a: Action) -> Option<Intent> {
        if let Action::Interface(edit) = a {
            self.finish_edit();
            self.view.interface.apply(edit);
            self.view.interface.activate();
            self.persist_interface();
            if !matches!(edit, crate::interface::Edit::Visual(_)) {
                self.apply_appearance();
            }
            if matches!(edit, crate::interface::Edit::Scale(_)) {
                self.zoom();
            }
            self.view.hover = None;
            self.view.focus = None;
            self.view.hits.clear();
            return Some(Intent::None);
        }
        if let Action::TrayOnClose(on) = a {
            if self.view.interface.tray != on {
                self.view.interface.apply(crate::interface::Edit::Tray);
                self.persist_interface();
            }
            return Some(Intent::None);
        }
        if self.online_action(a) {
            return Some(Intent::None);
        }
        if matches!(
            a,
            Action::Name | Action::Channel(_) | Action::PickHex | Action::Search
        ) {
            self.begin_edit(a);
            return Some(Intent::None);
        }
        self.finish_edit();
        if self.view.overlay.is_some() {
            self.view.popup_action(a);
            return Some(Intent::None);
        }
        if self.view.sheet.is_some() {
            let was_sources = self.view.is_sources();
            match a {
                Action::Browse => {
                    if let Some(path) = commands::browse(self.hwnd) {
                        self.view.bind_file(path)
                    }
                }
                Action::Refresh => self.runtime.refresh_apps(),
                _ => self.view.sheet_action(a),
            }
            if matches!(self.view.overlay, Some(view::Overlay::SequenceName { .. })) {
                self.begin_edit(Action::Name);
            }
            if was_sources && !self.view.is_sources() {
                self.runtime.watch_apps(false)
            }
            return Some(Intent::None);
        }
        if self.view.policy_change(a) {
            return Some(Intent::None);
        }
        if a == Action::CompatDraw {
            let on = !self.view.compat_draw;
            match Canvas::for_window(self.hwnd, on) {
                Ok(canvas) => {
                    if self
                        .store
                        .as_ref()
                        .is_some_and(|s| s.set_compatibility(on).is_err())
                    {
                        self.notice(crate::interface::label(
                            "无法保存绘制偏好，已保留原方式",
                            "Could not save rendering preferences.",
                        ));
                        return Some(Intent::None);
                    }
                    self.view.compat_draw = on;
                    self.view.software_surface = canvas.software_surface();
                    self.canvas = canvas;
                    self.notice(if on {
                        crate::interface::label(
                            "已开启兼容绘制。若浮窗仍在，请重启 Klyra。",
                            "Compatibility mode enabled. Restart if the overlay remains.",
                        )
                    } else if self.view.software_surface {
                        crate::interface::label(
                            "兼容绘制已关闭，当前设备仍使用软件绘制",
                            "Compatibility mode off. Using software rendering on this device.",
                        )
                    } else {
                        crate::interface::label("已恢复默认绘制", "Default rendering restored")
                    });
                }
                Err(_) => self.notice(crate::interface::label(
                    "绘制方式未能切换",
                    "Could not change rendering mode",
                )),
            }
            return Some(Intent::None);
        }
        if a == Action::ExportFrames {
            if self.view.lab.is_none()
                && self.view.demo.is_none()
                && self.view.meter.review.is_none()
            {
                self.runtime.read_history(&mut self.view.meter.live);
            }
            let Some(body) = self.view.frame_report() else {
                self.notice(crate::interface::label(
                    "暂无可导出的记录",
                    "No frames to export yet",
                ));
                return Some(Intent::None);
            };
            if let Some(path) = commands::report_file(self.hwnd) {
                if !path
                    .extension()
                    .is_some_and(|v| v.eq_ignore_ascii_case("csv"))
                    || Store::reserved(&path)
                {
                    self.notice(crate::interface::label(
                        "请选择单独的 CSV 文件",
                        "Choose a separate CSV file.",
                    ));
                } else if Store::write_new(&path, body.as_bytes()).is_ok() {
                    self.notice(crate::interface::label(
                        "逐帧报告已保存",
                        "Frame report saved",
                    ));
                } else {
                    self.notice(crate::interface::label(
                        "请关闭占用的文件或检查写入权限",
                        "Close the file or check write access.",
                    ))
                }
            }
            return Some(Intent::None);
        }
        let v = &mut self.view;
        if v.tune_action(a) {
            if a == Action::ApplyTune {
                self.notice(crate::interface::label(
                    "调校已应用，可用 Ctrl + Z 撤销",
                    "Tuning applied. Ctrl + Z to undo.",
                ));
            }
            return Some(Intent::None);
        }
        match a {
            Action::Section(section) => {
                v.show_page(Page::Settings);
                v.jump_settings(section);
            }
            Action::Rule(_, target) => v.show_page(target),
            Action::Welcome => {
                v.welcome_usage = v.online.usage;
                v.open(Overlay::Welcome(false));
            }
            Action::PrivacyDetails => v.open(Overlay::Privacy),
            Action::License => v.open(Overlay::Licenses(0, 0)),
            Action::DataFolder => {
                if let Some(store) = self.store.as_ref() {
                    let folder = store.local_dir();
                    if folder.is_dir() {
                        self.open_site(&folder.to_string_lossy());
                    } else {
                        self.notice(crate::interface::label(
                            "尚未创建配置目录",
                            "No data folder yet",
                        ));
                    }
                } else {
                    self.notice(crate::interface::label(
                        "预览版不保存配置",
                        "Preview does not save changes.",
                    ));
                }
            }
            Action::Lab | Action::GoCompare => v.open_lab(),
            Action::Emphasis(n) => {
                let p = &mut v.profile.lights;
                let mut t = p
                    .tuning
                    .unwrap_or_else(|| clevo_engine::flow::Tuning::preset(p.motion));
                t.emphasis = n.min(3);
                p.tuning = (t != clevo_engine::flow::Tuning::preset(p.motion)).then_some(t);
            }
            Action::Details => v.show_page(if v.status.out.scene == Scene::Listening {
                Page::Sound
            } else {
                Page::Lights
            }),
            Action::GoEffects => v.show_page(Page::Lights),
            Action::Source | Action::ModeSource | Action::SetupSource => {
                self.runtime.watch_apps(true);
                v.source_sheet()
            }
            Action::ColorDaily => v.color_sheet(false),
            Action::ColorMusic => v.color_sheet(true),
            Action::ShortcutColor => v.color_sheet(v.status.out.scene == Scene::Listening),
            Action::Expand => v.expand_board(),
            Action::Transport(cmd) => self.runtime.transport(&v.status.transport.owner, cmd),
            Action::Seek | Action::Split => {}

            Action::SaveLook | Action::QuickSave | Action::NewLook => {
                if v.profile.looks.len() >= MAX_LOOKS {
                    self.notice(crate::interface::label(
                        "搭配已满，点 ··· 替换或移除",
                        "Four looks saved. Use ··· to replace one.",
                    ));
                    return Some(Intent::None);
                }
                let index = (1..=MAX_LOOKS + 1)
                    .find(|i| {
                        !v.profile
                            .looks
                            .iter()
                            .any(|l| l.name == crate::local_fmt!("搭配 {i}", "Look {i}"))
                    })
                    .unwrap_or(1);
                v.open(Overlay::Look {
                    index: None,
                    name: crate::local_fmt!("搭配 {index}", "Look {index}"),
                });
                self.begin_edit(Action::Name);
            }
            Action::Look(i) => {
                if let Some(look) = v.profile.looks.get(i) {
                    let title = look.name.clone();
                    look.apply(&mut v.profile.lights);
                    self.notice(crate::local_fmt!(
                        "已应用「{title}」，可用 Ctrl + Z 撤销",
                        "Applied “{title}”. Ctrl + Z to undo."
                    ));
                }
            }
            Action::LookMenu(i) => {
                if let Some(look) = v.profile.looks.get(i) {
                    v.open(Overlay::Look {
                        index: Some(i),
                        name: look.name.clone(),
                    });
                }
            }
            Action::Night => v.open(Overlay::Night {
                hours: v.profile.lights.night,
            }),
            Action::Info => v.open(Overlay::Guide),
            Action::GoSound => v.show_page(Page::Sound),
            Action::Demo => v.toggle_demo(),
            Action::Listen => v.meter.review = None,
            Action::Beat(forward) => v.meter.step(forward, true),
            Action::Span(index) if index < 3 => {
                v.meter.span = index;
                v.meter.review = None;
            }
            Action::Import => self.profile_transfer(false),
            Action::Export => self.profile_transfer(true),
            Action::Diagnose => {
                v.check = Some(
                    crate::check_app(v.compat_draw)
                        .map(|()| crate::interface::label("界面和灯光自检通过。设备连接状态见上方。","Display and lighting checks passed. See the connection status above.").into())
                        .map_err(|e| crate::local_fmt!("检查失败。{e}","Check failed. {e}")),
                );
            }
            Action::History | Action::PickHue | Action::PickSv => {}
            Action::Undo | Action::Redo => self.changes.travel(&mut v.profile, a == Action::Redo),
            _ => return None,
        }
        Some(Intent::None)
    }
}
