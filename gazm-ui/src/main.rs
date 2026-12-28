mod model;
use gpui::{
    div, prelude::*, px, rgb, size, uniform_list, App, Application, Bounds, Context, Div,
    FocusHandle, FontWeight, KeyDownEvent, ScrollStrategy, UniformListScrollHandle, Window,
    WindowBounds, WindowOptions,
};
use model::Model;
use std::path::PathBuf;
const BG: u32 = 0x10151e;
const SIDE: u32 = 0x151c27;
const LINE: u32 = 0x283343;
const FG: u32 = 0xdde6f2;
const DIM: u32 = 0x91a3bb;
const TEAL: u32 = 0x5adbc0;
const BLUE: u32 = 0x91baff;
const GOLD: u32 = 0xf3c58c;
const SELECT: u32 = 0x223950;

struct View {
    m: Model,
    pc: u16,
    group: usize,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    history: Vec<u16>,
    undo: Vec<String>,
    prompt: Option<(&'static str, String)>,
    message: String,
}
fn line() -> Div {
    div().flex().items_center().flex_none()
}
fn col() -> Div {
    div().flex().flex_col().min_h_0()
}
fn mono() -> Div {
    div().font_family("Menlo").text_size(px(12.))
}
fn title(t: impl Into<String>) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(DIM))
        .child(t.into())
}
fn border() -> Div {
    line()
        .h(px(41.))
        .px_4()
        .gap_3()
        .border_b_1()
        .border_color(rgb(LINE))
}
impl View {
    fn go(&mut self, pc: u16, push: bool) {
        if push && pc != self.pc {
            self.history.push(self.pc)
        }
        self.pc = pc;
        if let Some(ix) = self.m.index(pc) {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Center)
        }
        self.message.clear();
    }
    fn action(&mut self, key: &str) {
        match key {
            "Back" => {
                if let Some(pc) = self.history.pop() {
                    self.go(pc, false)
                }
            }
            "Go to" => self.prompt = Some(("Go to", String::new())),
            "Rename" => self.prompt = Some(("Rename", String::new())),
            "Comment" => {
                if self.m.index(self.pc).is_some() {
                    self.prompt = Some((
                        "Comment",
                        self.m
                            .project
                            .comments
                            .iter()
                            .find(|c| c.address == self.pc)
                            .map(|c| c.text.clone())
                            .unwrap_or_default(),
                    ))
                }
            }
            "Undo" => {
                if let Some(old) = self.undo.last() {
                    match self.m.apply(old.clone()) {
                        Ok(_) => {
                            self.undo.pop();
                            self.message = "Undone".into()
                        }
                        Err(e) => self.message = e,
                    }
                }
            }
            _ => {}
        }
    }
    fn submit(&mut self) {
        let Some((what, text)) = self.prompt.clone() else {
            return;
        };
        if what == "Go to" {
            let query = text.trim().trim_start_matches('$');
            let addr = u16::from_str_radix(query, 16).ok().or_else(|| {
                self.m
                    .analysis
                    .names
                    .iter()
                    .find(|(_, n)| n.eq_ignore_ascii_case(query))
                    .map(|(&a, _)| a)
            });
            if let Some(a) = addr {
                self.go(a, true);
                self.prompt = None
            } else {
                self.message = "Unknown address or symbol".into()
            }
        } else {
            match self
                .m
                .edit(self.pc, what == "Comment", text.trim())
                .and_then(|t| self.m.apply(t))
            {
                Ok(old) => {
                    self.undo.push(old);
                    self.prompt = None;
                    self.message = "Saved to project.toml".into()
                }
                Err(e) => self.message = e,
            }
        }
    }
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if k.modifiers.platform && matches!(k.key.as_str(), "w" | "q") {
            w.remove_window();
            return;
        }
        if self.prompt.is_some() {
            match k.key.as_str() {
                "escape" => {
                    self.prompt = None;
                    self.message.clear()
                }
                "enter" => self.submit(),
                "backspace" => {
                    self.prompt.as_mut().unwrap().1.pop();
                }
                _ => {
                    if let Some(s) = &k.key_char {
                        if s.chars().all(|c| !c.is_control()) {
                            self.prompt.as_mut().unwrap().1.push_str(s)
                        }
                    }
                }
            }
        } else {
            match k.key.as_str() {
                "g" => self.action("Go to"),
                "r" => self.action("Rename"),
                ";" => self.action("Comment"),
                "escape" | "backspace" => self.action("Back"),
                "z" if k.modifiers.platform => self.action("Undo"),
                "enter" => {
                    if let Some(t) = self.m.index(self.pc).and_then(|i| self.m.rows[i].target) {
                        self.go(t, true)
                    }
                }
                "up" | "down" => {
                    if let Some(i) = self.m.index(self.pc) {
                        let j = if k.key == "up" {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(self.m.rows.len() - 1)
                        };
                        self.go(self.m.rows[j].addr, false)
                    }
                }
                _ => return,
            }
        }
        cx.notify();
    }
    fn link(&self, pc: u16, ix: usize, label: String, cx: &mut Context<Self>) -> impl IntoElement {
        line()
            .id(ix)
            .gap_2()
            .px_3()
            .h(px(26.))
            .cursor_pointer()
            .when(pc == self.pc, |d| d.bg(rgb(SELECT)))
            .hover(|d| d.bg(rgb(LINE)))
            .child(mono().text_color(rgb(DIM)).child(format!("{pc:04X}")))
            .child(
                mono()
                    .overflow_hidden()
                    .text_color(rgb(if pc == self.pc { TEAL } else { FG }))
                    .child(label),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.go(pc, true);
                cx.notify()
            }))
    }
    fn listing(&self, ix: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let r = &self.m.rows[ix];
        let pc = r.addr;
        let pos = (pc - self.m.origin) as usize;
        let bytes = self.m.bytes[pos..pos + r.size.min(3)]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        let selected = pc <= self.pc && (self.pc - pc) < r.size as u16;
        let label = self.m.analysis.names.get(&pc).cloned().unwrap_or_default();
        let operand = if r.size > 3 {
            format!("{} …", r.operand.chars().take(19).collect::<String>())
        } else {
            r.operand.clone()
        };
        let mut row = line()
            .id(ix)
            .h(px(24.))
            .w_full()
            .font_family("Menlo")
            .text_size(px(12.))
            .cursor_pointer()
            .border_l_2()
            .border_color(rgb(if selected { TEAL } else { BG }))
            .pl_3()
            .when(selected, |d| d.bg(rgb(SELECT)))
            .when(!selected, |d| d.hover(|d| d.bg(rgb(0x1b2634))))
            .child(
                div()
                    .w(px(57.))
                    .text_color(rgb(if selected { TEAL } else { DIM }))
                    .child(format!("{pc:04X}")),
            )
            .child(div().w(px(84.)).text_color(rgb(0x8293ac)).child(bytes))
            .child(
                div()
                    .w(px(171.))
                    .text_color(rgb(if label.starts_with('.') {
                        0xc1a5f8
                    } else {
                        TEAL
                    }))
                    .overflow_hidden()
                    .child(label),
            )
            .child(
                div()
                    .w(px(44.))
                    .text_color(rgb(if r.op == "DB" { DIM } else { GOLD }))
                    .child(r.op.clone()),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.pc = pc;
                cx.notify()
            }));
        if let Some(dest) = r.target {
            row = row.child(
                div()
                    .id(("operand", ix))
                    .text_color(rgb(BLUE))
                    .hover(|d| d.underline())
                    .child(operand)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.go(dest, true);
                        cx.notify()
                    })),
            );
        } else {
            row = row.child(div().text_color(rgb(FG)).child(operand))
        }
        if self.m.project.comments.iter().any(|n| n.address == pc) {
            row = row.child(div().ml_3().text_color(rgb(TEAL)).child("●"))
        }
        row
    }
}
impl Render for View {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut top = line()
            .h(px(54.))
            .px_4()
            .gap_3()
            .bg(rgb(SIDE))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .text_color(rgb(TEAL))
                    .font_weight(FontWeight::BOLD)
                    .child("GAZM"),
            )
            .child(div().text_color(rgb(DIM)).child("/"))
            .child(
                div().font_weight(FontWeight::SEMIBOLD).child(
                    self.m
                        .folder
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                ),
            )
            .child(div().text_color(rgb(DIM)).child("C64   ·   6510"))
            .child(div().flex_1());
        for (ix, (action, hot)) in [
            ("Back", "Esc"),
            ("Go to", "G"),
            ("Rename", "R"),
            ("Comment", ";"),
            ("Undo", "⌘Z"),
        ]
        .into_iter()
        .enumerate()
        {
            top = top.child(
                line()
                    .id(("cmd", ix))
                    .gap_2()
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .hover(|d| d.bg(rgb(LINE)))
                    .child(action)
                    .child(mono().text_color(rgb(DIM)).child(hot))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.action(action);
                        cx.notify()
                    })),
            )
        }
        let mut tabs = border();
        for (i, label) in ["Code", "ZP", "RAM", "I/O"].into_iter().enumerate() {
            tabs = tabs.child(
                div()
                    .id(("tab", i))
                    .cursor_pointer()
                    .text_color(rgb(if i == self.group { TEAL } else { DIM }))
                    .hover(|d| d.text_color(rgb(FG)))
                    .child(label)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.group = i;
                        cx.notify()
                    })),
            )
        }
        let left = col()
            .flex_none()
            .w(px(232.))
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(tabs)
            .child(line().h(px(32.)).px_3().child(title(format!(
                "{} SYMBOLS",
                self.m.symbols[self.group].len()
            ))))
            .child(
                uniform_list(
                    ("symbols", self.group),
                    self.m.symbols[self.group].len(),
                    cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|i| {
                                let addr = s.m.symbols[s.group][i];
                                s.link(addr, i, s.m.name(addr), cx)
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1(),
            );
        let mut middle = col()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
                border()
                    .child(title("DISASSEMBLY"))
                    .child(div().flex_1())
                    .child(
                        mono()
                            .text_color(rgb(TEAL))
                            .child(format!("{} instructions", self.m.analysis.code.len())),
                    ),
            )
            .child(
                uniform_list(
                    "listing",
                    self.m.rows.len(),
                    cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                        range.map(|i| s.listing(i, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(self.scroll.clone())
                .flex_1(),
            );
        let mut hex = col()
            .flex_none()
            .border_t_1()
            .border_color(rgb(LINE))
            .px_4()
            .py_3()
            .gap_1()
            .child(title("MEMORY   /   PRE-ENTRY"));
        if self.m.index(self.pc).is_some() {
            let start = ((self.pc as usize) & !15)
                .saturating_sub(16)
                .max(self.m.origin as usize);
            for base in
                (start..(start + 64).min(self.m.origin as usize + self.m.bytes.len())).step_by(16)
            {
                let mut row = line().h(px(19.)).gap_2().child(
                    mono()
                        .w(px(52.))
                        .text_color(rgb(DIM))
                        .child(format!("{base:04X}")),
                );
                let mut ascii = String::new();
                for addr in base..(base + 16).min(self.m.origin as usize + self.m.bytes.len()) {
                    let b = self.m.bytes[addr - self.m.origin as usize];
                    ascii.push(if b.is_ascii_graphic() { b as char } else { '.' });
                    row = row.child(
                        mono()
                            .id(("byte", addr))
                            .cursor_pointer()
                            .text_color(rgb(if addr == self.pc as usize { TEAL } else { FG }))
                            .hover(|d| d.bg(rgb(LINE)))
                            .child(format!("{b:02X}"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.go(addr as u16, true);
                                cx.notify()
                            })),
                    )
                }
                hex = hex.child(row.child(mono().ml_2().text_color(rgb(DIM)).child(ascii)));
            }
        } else {
            hex = hex.child(
                div()
                    .text_color(rgb(DIM))
                    .child("Address outside the extracted range"),
            )
        }
        middle = middle.child(hex);
        let mut info = col()
            .gap_2()
            .p_4()
            .flex_none()
            .child(
                mono()
                    .text_color(rgb(TEAL))
                    .child(format!("${:04X}", self.pc)),
            )
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.m.name(self.pc)),
            );
        if let Some(i) = self.m.analysis.code.get(&self.pc) {
            info = info
                .child(mono().text_color(rgb(GOLD)).child(i.to_string()))
                .child(
                    div()
                        .text_color(rgb(DIM))
                        .child(format!("{}   ·   {} base cycles", i.mode, i.cycles)),
                );
        }
        for n in &self.m.project.comments {
            if n.address == self.pc {
                info = info.child(div().mt_2().text_color(rgb(FG)).child(n.text.clone()))
            }
        }
        let n = self.m.analysis.refs.get(&self.pc).map_or(0, Vec::len);
        let addr = self.pc;
        let mut right = col()
            .w(px(260.))
            .flex_none()
            .bg(rgb(SIDE))
            .border_l_1()
            .border_color(rgb(LINE))
            .child(border().child(title("INSPECTOR")))
            .child(info)
            .child(
                border()
                    .border_t_1()
                    .child(title(format!("REFERENCES    {n}"))),
            );
        if n == 0 {
            right = right
                .child(
                    div()
                        .p_4()
                        .text_color(rgb(DIM))
                        .child("No direct references"),
                )
                .child(div().flex_1());
        } else {
            right = right.child(
                uniform_list(
                    ("refs", addr as usize),
                    n,
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|i| {
                                let r = s.m.analysis.refs[&addr][i];
                                s.link(
                                    r.from,
                                    i,
                                    format!(
                                        "{:?}   {}",
                                        r.access,
                                        s.m.rows[s.m.index(r.from).unwrap()].op
                                    ),
                                    cx,
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1(),
            );
        }
        right = right.child(
            col()
                .flex_none()
                .p_4()
                .gap_2()
                .border_t_1()
                .border_color(rgb(LINE))
                .child(title("NAVIGATION"))
                .child(mono().text_color(rgb(DIM)).child("↑ ↓     Select row"))
                .child(mono().text_color(rgb(DIM)).child("Return  Follow operand"))
                .child(mono().text_color(rgb(DIM)).child("Esc     Go back")),
        );
        let mut root = col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(FG))
            .text_size(px(13.))
            .child(top);
        if let Some((what, text)) = &self.prompt {
            root = root.child(
                border()
                    .bg(rgb(SELECT))
                    .child(*what)
                    .child(mono().text_color(rgb(TEAL)).child(format!("{text}▏")))
                    .child(div().flex_1())
                    .child(title("RETURN   Confirm      ESC   Cancel")),
            )
        }
        root.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(left)
                .child(middle)
                .child(right),
        )
        .child(
            line()
                .h(px(30.))
                .px_3()
                .gap_3()
                .border_t_1()
                .border_color(rgb(LINE))
                .child(
                    mono()
                        .text_color(rgb(TEAL))
                        .child(format!("${:04X}", self.pc)),
                )
                .child(div().text_color(rgb(DIM)).child(format!(
                    "{} blocks   ·   {} bytes",
                    self.m.analysis.blocks.len(),
                    self.m.bytes.len()
                )))
                .child(div().flex_1())
                .child(div().text_color(rgb(GOLD)).child(self.message.clone())),
        )
    }
}

fn main() -> Result<(), String> {
    let folder = if let Some(arg) = std::env::args_os().nth(1) {
        PathBuf::from(arg)
    } else {
        std::env::current_exe()
            .map_err(|e| e.to_string())?
            .ancestors()
            .nth(4)
            .ok_or("expected project folder")?
            .join("Dropzone")
    };
    let origin = u16::from_str_radix(
        &std::env::args().nth(2).unwrap_or_else(|| "0820".into()),
        16,
    )
    .map_err(|e| e.to_string())?;
    let m = Model::load(folder, origin)?;
    Application::new().run(move |cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1260.), px(790.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Gazm • Disassembly".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |w, cx| {
                cx.new(move |cx| {
                    let focus = cx.focus_handle();
                    focus.focus(w);
                    View {
                        m,
                        pc: origin,
                        group: 0,
                        scroll: UniformListScrollHandle::new(),
                        focus,
                        history: vec![],
                        undo: vec![],
                        prompt: None,
                        message: String::new(),
                    }
                })
            },
        )
        .unwrap();
        cx.activate(true);
    });
    Ok(())
}
