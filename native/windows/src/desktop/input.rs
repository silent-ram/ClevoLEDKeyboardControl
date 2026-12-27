//! Reuse Windows' native text edit while a field is focused. This gives
//! keyboard layouts, IME, paste, selection and local undo their normal behavior.
use super::*;
use windows::{
    core::HSTRING,
    Win32::UI::Controls::{EM_LIMITTEXT, EM_SETSEL},
};

pub(super) struct Editor {
    hwnd: HWND,
    pub(super) action: Action,
    font: HFONT,
    pub(super) background: HBRUSH,
}
impl Editor {
    pub(super) fn new(parent: HWND, view: &View, action: Action, scale: f32) -> Outcome<Self> {
        let (r, text, max) = view.edit_field(action).ok_or(crate::interface::label(
            "缺少输入框",
            "Input field unavailable",
        ))?;
        let px = |n: f32| (n * scale).round() as i32;
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                &HSTRING::from(text),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                px(r.0 + 11.),
                px(r.1 + r.3 / 2. - 11.),
                px(r.2 - 22.),
                px(23.),
                parent,
                None,
                GetModuleHandleW(None)?,
                None,
            )?;
            let font = CreateFontW(
                -px(15.),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                0,
                w!("Microsoft YaHei UI"),
            );
            let background =
                CreateSolidBrush(COLORREF(crate::interface::color(0x1e1615, 0xfffaf9)));
            let _ = SendMessageW(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            let _ = SendMessageW(hwnd, EM_LIMITTEXT, WPARAM(max), LPARAM(0));
            let _ = SetFocus(hwnd);
            let _ = SendMessageW(hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
            let _ = InvalidateRect(hwnd, None, true);
            Ok(Self {
                hwnd,
                action,
                font,
                background,
            })
        }
    }
    pub(super) fn value(&self) -> String {
        let mut buffer = [0u16; 65];
        let n = unsafe { GetWindowTextW(self.hwnd, &mut buffer) }.max(0) as usize;
        String::from_utf16_lossy(&buffer[..n])
    }
    pub(super) fn owns(&self, win: HWND) -> bool {
        self.hwnd == win
    }
    #[cfg(test)]
    pub(super) fn enter(&self, s: &str) {
        unsafe {
            SetWindowTextW(self.hwnd, &HSTRING::from(s)).unwrap();
        }
    }
}
impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteObject(self.font);
            let _ = DeleteObject(self.background);
        }
    }
}

impl Desktop {
    pub(super) fn begin_edit(&mut self, action: Action) {
        self.finish_edit();
        self.view.focus = Some(action);
        match Editor::new(self.hwnd, &self.view, action, self.scale) {
            Ok(edit) => self.editor = Some(edit),
            Err(_) => self.notice(crate::interface::label(
                "无法打开输入框，请重试",
                "Could not open the editor. Try again.",
            )),
        }
        update_window(self.hwnd);
    }
    pub(super) fn finish_edit(&mut self) {
        if let Some(e) = self.editor.take() {
            self.view.text_changed(e.action, e.value());
            drop(e);
            unsafe {
                let _ = SetFocus(self.hwnd);
            }
            update_window(self.hwnd);
        }
    }
    pub(super) fn field_key(&mut self, msg: &MSG) -> bool {
        if msg.message != WM_KEYDOWN || !self.editor.as_ref().is_some_and(|e| e.owns(msg.hwnd)) {
            return false;
        }
        match VIRTUAL_KEY(msg.wParam.0 as u16) {
            VK_ESCAPE => {
                self.finish_edit();
                if self.view.overlay.is_some() {
                    self.view.dismiss()
                } else {
                    self.invoke(Some(Action::Cancel), cursor())
                }
            }
            VK_RETURN => {
                let search = self
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.action == Action::Search);
                self.finish_edit();
                if !search {
                    self.invoke(Some(Action::Accept), cursor())
                }
            }
            VK_TAB => {
                self.finish_edit();
                self.view
                    .tab(unsafe { GetKeyState(VK_SHIFT.0 as i32) >= 0 });
                if let Some(
                    a @ (Action::PickHex | Action::Channel(_) | Action::Name | Action::Search),
                ) = self.view.focus
                {
                    self.begin_edit(a);
                }
            }
            _ => return false,
        }
        update_window(self.hwnd);
        true
    }
}

#[derive(Default)]
pub(super) struct Changes {
    before: Vec<Profile>,
    after: Vec<Profile>,
    drag: Option<Profile>,
}
impl Changes {
    fn remember(&mut self, profile: Profile) {
        if self.before.len() >= 32 {
            self.before.remove(0);
        }
        self.before.push(profile);
        self.after.clear();
    }
    pub(super) fn changed(&mut self, previous: Profile) {
        if self.drag.is_none() {
            self.remember(previous);
        }
    }
    pub(super) fn start_drag(&mut self, p: &Profile) {
        self.drag = Some(p.clone());
    }
    pub(super) fn finish_drag(&mut self, p: &Profile) {
        if let Some(old) = self.drag.take() {
            if &old != p {
                self.remember(old);
            }
        }
    }
    pub(super) fn travel(&mut self, current: &mut Profile, redo: bool) {
        self.finish_drag(current);
        let (from, to) = if redo {
            (&mut self.after, &mut self.before)
        } else {
            (&mut self.before, &mut self.after)
        };
        if let Some(next) = from.pop() {
            to.push(std::mem::replace(current, next));
        }
    }
    pub(super) fn describe(&self, v: &mut View) {
        v.undo = !self.before.is_empty();
        v.redo = !self.after.is_empty();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slider_drag_is_one_change_and_a_new_edit_clears_redo() {
        let mut stack = Changes::default();
        let mut p = Profile::default();
        stack.start_drag(&p);
        for value in 0..60 {
            stack.changed(p.clone());
            p.lights.brightness = value;
        }
        stack.finish_drag(&p);
        assert_eq!(stack.before.len(), 1);
        stack.travel(&mut p, false);
        assert_eq!(p.lights.brightness, 70);
        stack.travel(&mut p, true);
        assert_eq!(p.lights.brightness, 59);
        stack.travel(&mut p, false);
        stack.changed(p.clone());
        assert!(stack.after.is_empty());
    }
}
