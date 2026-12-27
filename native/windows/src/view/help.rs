//! Offline first-run help, disclosures and redistributable license text.
use super::*;
use crate::interface::{Edit, Language, Theme};
pub(super) const LINES: usize = 20;
const GPL: &str = include_str!("../../../../LICENSE");
const NOTICE: &str = include_str!("../../../../NOTICE");
const THIRD_PARTY: &str = include_str!("../../../../docs/klyra/THIRD-PARTY-NOTICES.txt");
fn document(index: u8) -> &'static str {
    match index {
        1 => NOTICE,
        2 => THIRD_PARTY,
        _ => GPL,
    }
}
pub(super) fn last_page(index: u8) -> usize {
    document(index).lines().count().saturating_sub(1) / LINES
}
impl View {
    pub(super) fn credits(&mut self, c: &Canvas, r: Rect, index: u8, page: usize) {
        let Rect(x, y, w, _) = r;
        self.segment(
            c,
            Rect(x + 26., y + 64., w - 52., 40.),
            &[
                ("GNU GPL v3", Action::LicenseTab(0)),
                (t("版权声明", "Notices"), Action::LicenseTab(1)),
                (
                    t("第三方许可", "Third-party licenses"),
                    Action::LicenseTab(2),
                ),
            ],
            Action::LicenseTab(index),
        );
        c.fill(Rect(x + 26., y + 120., w - 52., 450.), 9., ui::field());
        for (i, line) in document(index)
            .lines()
            .skip(page * LINES)
            .take(LINES)
            .enumerate()
        {
            c.text(
                Rect(x + 41., y + 132. + i as f32 * 21.3, w - 82., 21.),
                line,
                12,
                false,
                ui::text(),
                Left,
            );
        }
        let last = last_page(index);
        if page > 0 {
            self.button(
                c,
                Rect(x + 26., y + 589., 111., 37.),
                t("上一页", "Previous"),
                Action::LicensePage(false),
                Some(Icon::Left),
                false,
            );
        }
        if page < last {
            self.button(
                c,
                Rect(x + 247., y + 589., 111., 37.),
                t("下一页", "Next"),
                Action::LicensePage(true),
                Some(Icon::Chevron),
                false,
            );
        }
        c.text(
            Rect(x + 139., y + 589., 106., 37.),
            &format!("{} / {}", page + 1, last + 1),
            13,
            true,
            ui::secondary(),
            Center,
        );
    }
    pub(super) fn onboarding(&mut self, c: &Canvas, r: Rect, first: bool) {
        let Rect(x, y, w, _) = r;
        let left = x + 27.;
        let width = w - 54.;
        let col = left + 161.;
        let span = width - 161.;
        let pref = self.interface;
        let set = Action::Interface;
        let title = |offset: f32, name: &str| {
            c.text(
                Rect(left, y + offset, 153., 38.),
                name,
                14,
                true,
                ui::text(),
                Left,
            )
        };
        title(70., t("界面语言", "Language"));
        self.segment(
            c,
            Rect(col, y + 70., span, 38.),
            &[
                ("简体中文", set(Edit::Language(Language::Chinese))),
                ("English", set(Edit::Language(Language::English))),
                (
                    t("跟随系统", "System"),
                    set(Edit::Language(Language::System)),
                ),
            ],
            set(Edit::Language(pref.language)),
        );
        title(122., t("主题", "Theme"));
        self.segment(
            c,
            Rect(col, y + 122., span, 38.),
            &[
                (t("浅色", "Light"), set(Edit::Theme(Theme::Light))),
                (t("深色", "Dark"), set(Edit::Theme(Theme::Dark))),
                (t("跟随系统", "System"), set(Edit::Theme(Theme::System))),
            ],
            set(Edit::Theme(pref.theme)),
        );
        title(174., t("导航", "Navigation"));
        self.segment(
            c,
            Rect(col, y + 174., span, 38.),
            &[
                (t("左侧", "Left"), set(Edit::Top(false))),
                (t("顶部", "Top"), set(Edit::Top(true))),
            ],
            set(Edit::Top(pref.top)),
        );
        title(226., t("开机自启动", "Start at sign-in"));
        c.text(
            Rect(col, y + 234., span - 76., 22.),
            if self.temporary {
                t("预览版不改动启动项", "Unavailable in preview.")
            } else {
                t(
                    "登录 Windows 后在托盘运行，可随时在设置中关闭",
                    "Runs in the tray after sign-in. Change it any time in Settings.",
                )
            },
            13,
            false,
            ui::secondary(),
            Left,
        );
        if !self.temporary {
            self.switch(c, x + w - 52., y + 245., Action::Startup, self.startup);
        }
        let top = y + 283.;
        c.fill(Rect(left, top, width, 179.), 11., ui::field());
        for (i, (icon, name, note)) in [
            (
                Icon::Keyboard,
                t("日常灯效", "Everyday lighting"),
                t(
                    "在「灯效」选颜色、亮度和变化方式。",
                    "Pick an effect, color and brightness in Lights.",
                ),
            ),
            (
                Icon::Sound,
                t("跟随声音", "Sync to sound"),
                t(
                    "打开音乐模式。点首页音源，可只听一个应用。",
                    "Turn on Music, then pick a source on Home.",
                ),
            ),
            (
                Icon::Wave,
                t("看清每一拍", "Review a beat"),
                t(
                    "拖动波形看历史，右侧键盘始终显示实时灯光。",
                    "Drag the graph to review history. The keyboard stays live.",
                ),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let cy = top + 30. + i as f32 * 59.;
            symbol(c, icon, left + 27., cy, 20., ui::accent());
            c.text(
                Rect(left + 49., cy - 15., 149., 30.),
                name,
                14,
                true,
                ui::text(),
                Left,
            );
            c.text(
                Rect(left + 205., cy - 15., width - 221., 30.),
                note,
                13,
                false,
                ui::secondary(),
                Left,
            );
        }
        if self.online.available {
            caption(c,left,y+510.,width-75.,t("使用统计","Usage statistics"),t("仅发送随机安装 ID、版本与安装、升级或每日活跃事件。可在设置中关闭。","Random ID, version and install, update or daily active event. Manage in Settings."));
            self.switch(c, x + w - 52., y + 510., Action::Usage, self.welcome_usage);
            c.text(
                Rect(left, y + 553., width - 137., 42.),
                if first {
                    t(
                        "点「开始使用」后生效。关闭本页不发送统计。",
                        "Starts after confirmation. Closing this page disables reports.",
                    )
                } else {
                    t(
                        "不会上传声音、按键或应用名。",
                        "Audio, keystrokes and app names stay on this PC.",
                    )
                },
                12,
                false,
                ui::secondary(),
                Left,
            );
        } else {
            c.text(
                Rect(left, y + 486., width, 34.),
                t(
                    "预览版只在窗口中显示灯光，不写入键盘或设置。",
                    "Preview mode does not change hardware or save settings.",
                ),
                14,
                false,
                ui::secondary(),
                Left,
            );
        }
    }
    pub(super) fn privacy_info(&mut self, c: &Canvas, r: Rect) {
        let Rect(x, y, w, _) = r;
        for (i,(label,note)) in [
            (t("使用统计","Usage statistics"),t("原项目的腾讯云函数接收随机安装 ID、版本和事件类型。","The original project's Tencent Cloud function receives ID, version and event.")),
            (t("如何计数","Counting"),t("首次安装和升级各记一次。没有版本变化时，每个 UTC 日最多记一次活跃。","Each install and version change counts once. Other activity is counted daily in UTC.")),
            (t("声音与键盘","Audio & keyboard"),t("分析播放端声音，不使用麦克风。敲字提亮只看按键活动，不读取按键内容。","Playback only, no microphone. Typing effects use activity, never key contents.")),
            (t("配置与导出","Files"),t("配置可包含应用路径。逐帧报告仅含相对时间、声音特征和灯色。","Profiles may contain app paths. Frame reports contain times, levels and lighting.")),
            (t("检查更新","Updates"),t("检查更新会访问 GitHub。关闭使用统计不影响更新。","Updates contact GitHub independently of usage statistics.")),
        ].into_iter().enumerate(){
            let cy=y+98.+i as f32*70.;
            if i>0{divide(c,x+26.,cy-35.,w-52.);}
            caption(c,x+27.,cy,w-54.,label,note);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn license_reader_reaches_the_last_line_and_has_attribution() {
        for i in 0..=2 {
            let text = document(i);
            assert!(text.lines().count() > 20);
            assert!(text
                .lines()
                .skip(last_page(i) * LINES)
                .take(LINES)
                .last()
                .is_some_and(|s| Some(s) == text.lines().next_back()));
        }
        assert!(THIRD_PARTY.contains("roxmltree"));
        assert!(NOTICE.contains("Copyright") && NOTICE.contains("ClevoLEDKeyboardControl"));
    }
}
