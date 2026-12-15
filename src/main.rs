#![forbid(unsafe_code)]
#[cfg(feature = "rehearsal")]
mod capture;
mod engine;
mod render;
mod skin;
use egui::{
    self as e, pos2 as p, vec2 as v, Color32 as C, Context, Event, Modifiers, Pos2, Rect, Sense,
    Stroke, StrokeKind, TextureHandle, Ui,
};
use egui_phosphor::regular as i;
use engine::{Input, Record, Signal, Snapshot};
use minifb::{
    CursorStyle, Key, KeyRepeat, MouseButton, MouseMode, ScaleMode, Window, WindowOptions,
};
use skin::*;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};
include!("input.rs");

fn short(label: &str, len: usize) -> String {
    let mut text: String = label
        .chars()
        .filter(|x| !x.is_control())
        .take(len)
        .collect();
    if label.chars().count() > len {
        text.push('…')
    }
    text
}
fn fit(ui: &Ui, label: &str, width: f32, face: &str, size: f32) -> String {
    let mut s = short(label, 80);
    let fits = |v: &str| {
        ui.painter()
            .layout_no_wrap(v.to_owned(), font(face, size), WHITE)
            .size()
            .x
            <= width
    };
    if fits(&s) {
        return s;
    }
    while !s.is_empty() {
        s.pop();
        let shortened = format!("{s}…");
        if fits(&shortened) {
            return shortened;
        }
    }
    String::new()
}
fn round(ui: &Ui, r: Rect, radius: f32, c: C) {
    ui.painter().rect_filled(r, radius, c);
}
fn frame(ui: &Ui, r: Rect, radius: f32, c: C) {
    ui.painter()
        .rect_stroke(r, radius, Stroke::new(1.0f32, c), StrokeKind::Inside);
}
#[derive(Clone)]
struct Album {
    rec: Record,
    pics: Vec<TextureHandle>,
    dir: PathBuf,
}
impl Album {
    fn new(ctx: &Context, s: Snapshot) -> Self {
        let pics = s
            .images
            .into_iter()
            .enumerate()
            .map(|(i, img)| {
                ctx.load_texture(
                    format!("{}:{i}", s.rec.source),
                    img,
                    e::TextureOptions::LINEAR,
                )
            })
            .collect();
        Self {
            rec: s.rec,
            pics,
            dir: s.dir,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Choose,
    Result,
}
#[derive(Clone, Copy, PartialEq)]
enum View {
    Replay,
    Difference,
    Receipt,
}
#[derive(Clone)]
enum Act {
    Home,
    Open,
    Example(bool),
    Choose(String),
    Append,
    Rewind(usize),
    Run,
    Fixed,
    Step(usize),
    Tab(View),
    Play,
    Saved(usize),
    Reduce,
    Back,
    Area(bool),
    Pager(usize),
    PathEntry,
    ImportPath,
    Sidebar,
    Group(String),
    Zoom,
}
// Check and Reports keep their own context: a switch never discards an
// unfinished assertion or the replay position of the last report.
struct ContextState {
    page: Page,
    view: View,
    target: Option<Input>,
    album: Option<Album>,
    selected: String,
    expected: String,
    frame: usize,
    divider: f32,
    zoom: bool,
    error: String,
}
impl Default for ContextState {
    fn default() -> Self {
        Self {
            page: Page::Home,
            view: View::Replay,
            target: None,
            album: None,
            selected: String::new(),
            expected: String::new(),
            frame: 0,
            divider: 0.5,
            zoom: false,
            error: String::new(),
        }
    }
}
struct App {
    home: PathBuf,
    page: Page,
    view: View,
    mark: TextureHandle,
    target: Option<Input>,
    album: Option<Album>,
    recent: Vec<(PathBuf, String, bool)>,
    history_page: usize,
    history_total: usize,
    worker: Option<engine::Handle>,
    stage: String,
    stream: Option<TextureHandle>,
    stage_index: usize,
    error: String,
    selected: String,
    expected: String,
    frame: usize,
    play: Option<Instant>,
    since: Instant,
    changed: Instant,
    reduce: bool,
    controls: std::collections::HashMap<String, Rect>,
    divider: f32,
    reports: bool,
    parked: ContextState,
    sidebar: bool,
    folded: std::collections::HashSet<String>,
    zoom: bool,
    hero: Option<TextureHandle>,
    known: std::collections::HashMap<String, Input>,
    step_at: Instant,
    path_edit: bool,
    path_text: String,
    file_changed: bool,
    file_check: Instant,
    file_meta: Option<(std::time::SystemTime, u64)>,
}
impl App {
    fn new(ctx: &Context, home: PathBuf) -> Self {
        let mut app = Self {
            home,
            page: Page::Home,
            view: View::Replay,
            mark: setup(ctx),
            target: None,
            album: None,
            recent: vec![],
            history_page: 0,
            history_total: 0,
            worker: None,
            stage: String::new(),
            stream: None,
            stage_index: 0,
            error: String::new(),
            selected: String::new(),
            expected: String::new(),
            frame: 0,
            play: None,
            since: Instant::now(),
            changed: Instant::now(),
            reduce: false,
            controls: Default::default(),
            divider: 0.5,
            reports: false,
            parked: Default::default(),
            sidebar: true,
            folded: Default::default(),
            zoom: false,
            hero: None,
            known: Default::default(),
            step_at: Instant::now(),
            path_edit: false,
            path_text: String::new(),
            file_changed: false,
            file_check: Instant::now(),
            file_meta: None,
        };
        app.refresh();
        app
    }
    fn switch_to(&mut self, reports: bool) {
        if reports == self.reports {
            return;
        }
        self.reports = reports;
        self.play = None;
        self.file_changed = false;
        self.file_meta = None;
        macro_rules! swap { ($($k:ident),+) => {$(std::mem::swap(&mut self.$k,&mut self.parked.$k);)+}}
        swap!(page, view, target, album, selected, expected, frame, divider, zoom, error);
        self.changed = Instant::now();
        self.step_at = self.changed;
    }
    fn refresh(&mut self) {
        let dirs = engine::history(&self.home);
        self.history_total = dirs.len();
        self.history_page = self
            .history_page
            .min(self.history_total.saturating_sub(1) / 5);
        self.recent = dirs
            .into_iter()
            .skip(self.history_page * 5)
            .take(5)
            .filter_map(|d| {
                let s = engine::restore(&d).ok()?;
                Some((d, s.rec.file.clone(), s.rec.passed()))
            })
            .collect()
    }
    fn last_frame(&self) -> usize {
        self.album.as_ref().map(|a| a.rec.end()).unwrap_or(0)
    }
    fn start(&mut self, input: Input, test: bool) {
        let prefix = if test {
            self.album
                .as_ref()
                .map(|a| a.rec.prefix())
                .unwrap_or_default()
        } else {
            vec![]
        };
        self.start_path(input, test, prefix, None);
    }
    fn start_path(
        &mut self,
        input: Input,
        test: bool,
        prefix: Vec<String>,
        pinned: Option<String>,
    ) {
        if self.worker.is_some() {
            return;
        }
        self.play = None;
        self.path_edit = false;
        self.error.clear();
        self.stream = None;
        self.stage_index = 0;
        let selected_source = if self.page == Page::Choose {
            self.album.as_ref().map(|a| a.rec.source.clone())
        } else {
            None
        };
        let action = test.then(|| {
            (
                self.selected.clone(),
                self.expected.trim().to_owned(),
                selected_source,
            )
        });
        self.stage = if test {
            "Opening a fresh copy"
        } else if !prefix.is_empty() {
            "Previewing your next step"
        } else {
            "Finding buttons"
        }
        .into();
        self.worker = Some(engine::start(
            self.home.clone(),
            input.clone(),
            action,
            prefix,
            pinned,
        ));
        self.target = Some(input);
        self.since = Instant::now();
    }
    fn load(&mut self, ctx: &Context, s: Snapshot) {
        let report = s.rec.mode == "test";
        if let Some(target) = self.target.clone() {
            self.known
                .insert(format!("{}:{}", s.rec.source, s.rec.file), target);
        }
        self.switch_to(report);
        self.target = s.rec.sample.map(Input::Example).or_else(|| {
            self.known
                .get(&format!("{}:{}", s.rec.source, s.rec.file))
                .cloned()
        });
        self.changed = Instant::now();
        self.step_at = self.changed;
        self.view = View::Replay;
        self.error.clear();
        self.play = None;
        self.zoom = false;
        self.file_changed = false;
        self.file_meta = None;
        self.page = if report { Page::Result } else { Page::Choose };
        if report {
            self.frame = s.rec.end();
            self.divider = s.rec.frames[s.rec.final_click()]
                .region
                .map(|[x, _, w, _]| {
                    if x > 400. {
                        ((x - 52.) / 960.).clamp(0.12, 0.88)
                    } else {
                        ((x + w + 52.) / 960.).clamp(0.12, 0.88)
                    }
                })
                .unwrap_or(0.5);
            self.selected = s.rec.label.clone();
            self.expected = s.rec.expected.clone();
            self.folded.remove(&s.rec.file);
            if !self.recent.iter().any(|(path, _, _)| path == &s.dir) {
                self.history_page = 0;
                self.refresh();
            }
        } else {
            self.frame = 0;
            self.selected.clear();
            self.expected.clear();
            if matches!(self.target, Some(Input::Example(_))) {
                self.expected = "Saved to list".into();
            }
        }
        self.album = Some(Album::new(ctx, s));
    }
    fn saved(&mut self, ctx: &Context, n: usize) {
        if let Some((dir, _, _)) = self.recent.get(n) {
            match engine::restore(dir) {
                Ok(s) => {
                    self.switch_to(true);
                    self.target = s.rec.sample.map(Input::Example).or_else(|| {
                        self.known
                            .get(&format!("{}:{}", s.rec.source, s.rec.file))
                            .cloned()
                    });
                    self.load(ctx, s);
                }
                Err(e) => {
                    self.switch_to(true);
                    self.page = Page::Home;
                    self.album = None;
                    self.target = None;
                    self.error = e;
                    self.refresh();
                }
            }
        }
    }
    fn watch_file(&mut self) {
        if self.worker.is_some()
            || self.page != Page::Result
            || self.file_check.elapsed().as_millis() < 350
        {
            return;
        }
        self.file_check = Instant::now();
        if let (Some(t @ Input::Own(path)), Some(a)) = (&self.target, &self.album) {
            let meta = path
                .symlink_metadata()
                .ok()
                .filter(|v| v.is_file())
                .and_then(|v| v.modified().ok().map(|m| (m, v.len())));
            if self.file_meta != meta {
                self.file_changed = t
                    .load()
                    .is_ok_and(|txt| engine::sha(txt.as_bytes()) != a.rec.source);
                self.file_meta = meta;
            }
        }
    }
    fn tick(&mut self, ctx: &Context) {
        self.watch_file();
        if let Some(rx) = &self.worker {
            match rx.rx.try_recv() {
                Ok(Signal::Stage(s, pixels)) => {
                    if let Some(im) = pixels {
                        self.stream = Some(ctx.load_texture(
                            "uncommitted-browser-frame",
                            im,
                            e::TextureOptions::LINEAR,
                        ));
                    }
                    self.stage_index = match s.as_str() {
                        "Opened" => 1,
                        "Clicked" => 2,
                        "Reloaded" => 3,
                        _ => 0,
                    };
                    self.stage = match s.as_str() {
                        "Inspect" => "Finding buttons",
                        "Opened" => "Following your steps",
                        txt if txt.starts_with("Step ") => "Following your steps",
                        "Clicked" => "Reloading the page",
                        _ => "Checking the captures",
                    }
                    .into();
                    self.step_at = Instant::now();
                }
                Ok(Signal::End(result)) => {
                    self.worker = None;
                    self.stream = None;
                    match result {
                        Ok(s) => self.load(ctx, s),
                        Err(e) => {
                            self.error = e;
                            if self.page == Page::Choose
                                && (self.error.starts_with("That label")
                                    || self.error.starts_with("The label did not"))
                            {
                                return;
                            }
                            self.target = None;
                            self.page = Page::Home;
                            self.album = None;
                            self.changed = Instant::now();
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.stream = None;
                    self.page = Page::Home;
                    self.album = None;
                    self.target = None;
                    self.error = "Check interrupted. No verdict.".into();
                }
                _ => {}
            }
        }
        if let Some(t) = self.play {
            let next = (t.elapsed().as_secs_f32() / 1.25) as usize;
            let end = self.last_frame();
            if self.frame != next.min(end) {
                self.step_at = Instant::now();
            }
            self.frame = next.min(end);
            if next > end {
                self.play = None;
            }
        }
    }
    fn act(&mut self, ctx: &Context, a: Act) {
        if self.worker.is_some() {
            return;
        }
        if !matches!(a, Act::Play | Act::Sidebar | Act::Group(_)) {
            self.play = None;
        }
        if !matches!(a, Act::Area(_) | Act::Sidebar | Act::Group(_) | Act::Reduce) {
            self.error.clear();
        }
        match a {
            Act::Area(reports) => {
                self.switch_to(reports);
                if reports
                    && self.album.is_none()
                    && !self.recent.is_empty()
                    && self.error.is_empty()
                {
                    self.saved(ctx, 0);
                }
            }
            Act::Pager(page) => {
                self.history_page = page;
                self.refresh();
            }
            Act::Sidebar => self.sidebar = !self.sidebar,
            Act::Group(s) => {
                if !self.folded.remove(&s) {
                    self.folded.insert(s);
                }
            }
            Act::Zoom => {
                self.zoom = !self.zoom;
                self.step_at = Instant::now();
            }
            Act::PathEntry => {
                self.switch_to(false);
                self.page = Page::Home;
                self.path_edit = !self.path_edit;
                self.path_text.clear();
                self.error.clear();
                self.changed = Instant::now();
            }
            Act::ImportPath => {
                let src = self.path_text.trim().to_string();
                if !src.is_empty() {
                    self.start(Input::Own(PathBuf::from(src)), false);
                }
            }
            Act::Home => {
                self.switch_to(false);
                self.page = Page::Home;
                self.path_edit = false;
                self.target = None;
                self.album = None;
                self.selected.clear();
                self.expected.clear();
                self.changed = Instant::now();
                self.error.clear();
            }
            Act::Open => match engine::pick() {
                Ok(Some(t)) => {
                    self.switch_to(false);
                    self.start(t, false);
                }
                Ok(None) => (),
                Err(e) => self.error = e,
            },
            Act::Example(fix) => {
                self.switch_to(false);
                self.start(Input::Example(fix), false);
            }
            Act::Choose(label) => {
                self.selected = label;
                self.step_at = Instant::now();
            }
            Act::Append | Act::Rewind(_) => {
                if self.page != Page::Choose {
                    return;
                }
                let Some(target @ Input::Own(_)) = self.target.clone() else {
                    return;
                };
                let Some(shot) = &self.album else {
                    return;
                };
                let mut path = shot.rec.prefix();
                if let Act::Rewind(n) = a {
                    // Rewind leaves the saved draft unchanged until a new preview succeeds.
                    if n >= path.len() {
                        return;
                    }
                    path.truncate(n);
                } else {
                    if path.len() >= 3
                        || !self.expected.trim().is_empty()
                        || !shot.rec.choices.iter().any(|b| b.label == self.selected)
                    {
                        return;
                    }
                    path.push(self.selected.clone());
                }
                let pinned = Some(shot.rec.source.clone());
                self.start_path(target, false, path, pinned);
            }
            Act::Run => {
                if let Some(source) = self.target.clone() {
                    self.start(source, true);
                }
            }
            Act::Fixed => self.start(Input::Example(true), true),
            Act::Step(index) => {
                self.frame = index.min(self.last_frame());
                self.view = View::Replay;
                self.step_at = Instant::now();
            }
            Act::Tab(view) => {
                self.view = view;
                self.changed = Instant::now();
                self.step_at = self.changed;
            }
            Act::Play => {
                self.view = View::Replay;
                if self.play.is_some() {
                    self.play = None;
                } else {
                    self.frame = if self.frame == self.last_frame() {
                        0
                    } else {
                        self.frame
                    };
                    self.play =
                        Some(Instant::now() - Duration::from_secs_f32(self.frame as f32 * 1.25));
                    self.step_at = Instant::now();
                }
            }
            Act::Saved(n) => self.saved(ctx, n),
            Act::Reduce => {
                self.reduce = !self.reduce;
                self.play = None;
            }
            Act::Back => {
                if let Some(t) = self.target.clone() {
                    self.switch_to(false);
                    self.start(t, false);
                }
            }
        }
    }
}
mod scene;
include!("navtests.rs");
struct Runtime {
    ctx: Context,
    desk: App,
    cpu: render::Cpu,
    began: Instant,
    cursor: e::CursorIcon,
    show_pointer: bool,
}
impl Runtime {
    fn new(home: PathBuf) -> Self {
        let ctx = Context::default();
        Self {
            desk: App::new(&ctx, home),
            ctx,
            cpu: Default::default(),
            began: Instant::now(),
            cursor: e::CursorIcon::Default,
            show_pointer: false,
        }
    }
    fn frame(&mut self, w: usize, h: usize, events: Vec<Event>, mods: Modifiers) {
        self.desk.tick(&self.ctx);
        let raw = e::RawInput {
            screen_rect: Some(rect(0., 0., w as f32, h as f32)),
            time: Some(self.began.elapsed().as_secs_f64()),
            events,
            modifiers: mods,
            ..Default::default()
        };
        let mut action = None;
        let frame = self.ctx.run(raw, |ctx| {
            e::CentralPanel::default()
                .frame(e::Frame::NONE)
                .show(ctx, |ui| {
                    action = self.desk.draw(ui, w as f32, h as f32);
                });
            if self.show_pointer {
                let (position, down) =
                    ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_down()));
                if let Some(at) = position {
                    let paint = ctx.layer_painter(e::LayerId::new(
                        e::Order::Tooltip,
                        e::Id::new("capture-pointer"),
                    ));
                    if down {
                        paint.circle_filled(at, 21., C::from_rgba_unmultiplied(255, 96, 62, 80));
                    }
                    paint.circle_filled(at, 8., C::from_black_alpha(180));
                    paint.circle_filled(at, 6., WHITE);
                    paint.circle_filled(at, 4., ACCENT);
                }
            }
            if !ctx.wants_keyboard_input() && self.desk.worker.is_none() {
                ctx.input(|input| {
                    let key = |key| input.key_pressed(key);
                    if key(e::Key::Escape) {
                        action = Some(if self.desk.zoom {
                            Act::Zoom
                        } else if self.desk.reports {
                            Act::Area(false)
                        } else {
                            Act::Home
                        })
                    }
                    if self.desk.page == Page::Result {
                        if key(e::Key::Space) {
                            action = Some(Act::Play)
                        }
                        if key(e::Key::Z) && self.desk.view == View::Replay {
                            action = Some(Act::Zoom)
                        }
                        if key(e::Key::ArrowLeft) {
                            action = Some(Act::Step(self.desk.frame.saturating_sub(1)))
                        }
                        if key(e::Key::ArrowRight) {
                            action =
                                Some(Act::Step((self.desk.frame + 1).min(self.desk.last_frame())))
                        }
                    }
                });
            }
        });
        self.cursor = frame.platform_output.cursor_icon;
        self.cpu.paint(&self.ctx, frame, w, h);
        if let Some(a) = action {
            self.desk.act(&self.ctx, a)
        }
    }
}
fn window(home: PathBuf, source: Option<Input>) -> Result<(), String> {
    let mut win = Window::new(
        "Hardcase · Optical Replay",
        1360,
        840,
        WindowOptions {
            resize: true,
            scale_mode: ScaleMode::AspectRatioStretch,
            ..Default::default()
        },
    )
    .map_err(|_| "Desktop display unavailable. Use --check-ui FOLDER for the local walkthrough.")?;
    let mut rt = Runtime::new(home);
    if let Some(input) = source {
        rt.desk.start(input, false)
    }
    let text = TextEvents::default();
    win.set_input_callback(Box::new(text.clone()));
    win.set_target_fps(60);
    let (mut prev, mut pressed) = (None, false);
    let mut last = Instant::now();
    let mut dirty = true;
    while win.is_open() {
        let (ww, wh) = win.get_size();
        let (w, h) = (ww.clamp(1120, 1920), wh.clamp(714, 1200));
        let scale = (ww as f32 / w as f32).min(wh as f32 / h as f32).max(0.001);
        let mut events = vec![];
        let pos = win
            .get_unscaled_mouse_pos(MouseMode::Discard)
            .map(|(x, y)| {
                p(
                    (x - (ww as f32 - w as f32 * scale) * 0.5) / scale,
                    (y - (wh as f32 - h as f32 * scale) * 0.5) / scale,
                )
            });
        let ctrl = win.is_key_down(Key::LeftCtrl) || win.is_key_down(Key::RightCtrl);
        let mods = Modifiers {
            ctrl,
            command: ctrl,
            shift: win.is_key_down(Key::LeftShift) || win.is_key_down(Key::RightShift),
            ..Modifiers::default()
        };
        if prev != pos {
            events.push(pos.map(Event::PointerMoved).unwrap_or(Event::PointerGone));
            prev = pos
        }
        let down = win.get_mouse_down(MouseButton::Left) && win.is_active();
        if down != pressed {
            events.push(click_event(pos.unwrap_or(p(-100., -100.)), down));
            pressed = down
        }
        let entered = std::mem::take(&mut *text.0.borrow_mut());
        if win.is_active() {
            if !ctrl && rt.ctx.wants_keyboard_input() && !entered.is_empty() {
                events.push(Event::Text(entered))
            }
            for key in win.get_keys_pressed(KeyRepeat::No) {
                if let Some(k) = keycode(key) {
                    events.push(key_event(k, true, mods))
                }
            }
            for key in win.get_keys_released() {
                if let Some(k) = keycode(key) {
                    events.push(key_event(k, false, mods))
                }
            }
        }
        let moving = rt.desk.worker.is_some()
            || rt.desk.page != Page::Result && !rt.desk.reduce
            || rt.desk.play.is_some()
            || (!rt.desk.reduce
                && (rt.desk.changed.elapsed().as_millis() < 800
                    || rt.desk.step_at.elapsed().as_millis() < 800));
        if dirty
            || !events.is_empty()
            || w != rt.cpu.w
            || h != rt.cpu.h
            || last.elapsed() > Duration::from_millis(if moving { 25 } else { 175 })
        {
            dirty = !events.is_empty();
            rt.frame(w, h, events, mods);
            win.set_cursor_style(match rt.cursor {
                e::CursorIcon::PointingHand => CursorStyle::OpenHand,
                e::CursorIcon::Text => CursorStyle::Ibeam,
                e::CursorIcon::ResizeHorizontal => CursorStyle::ResizeLeftRight,
                _ => CursorStyle::Arrow,
            });
            last = Instant::now()
        }
        win.update_with_buffer(&rt.cpu.buf, w, h)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
#[cfg(feature = "rehearsal")]
fn verify(dest: &Path) -> Result<(), String> {
    std::fs::create_dir(dest).map_err(|_| "Choose a new output folder.")?;
    let history = dest.join("history");
    let mut rt = Runtime::new(history.clone());
    let draw =
        |rt: &mut Runtime, events: Vec<Event>| rt.frame(1360, 840, events, Modifiers::default());
    let snap = |rt: &mut Runtime, name: &str| -> Result<(), String> {
        draw(rt, vec![Event::PointerGone]);
        draw(rt, vec![]);
        rt.cpu.save(&dest.join(format!("{name}.png")))?;
        eprintln!("Native frame: {name}");
        Ok(())
    };
    let click = |rt: &mut Runtime, key: &str| -> Result<(), String> {
        let center = rt
            .desk
            .controls
            .get(key)
            .ok_or_else(|| format!("Missing action {key}: {}", rt.desk.error))?
            .center();
        draw(rt, vec![Event::PointerMoved(center)]);
        draw(rt, vec![click_event(center, true)]);
        draw(rt, vec![click_event(center, false)]);
        draw(rt, vec![]);
        Ok(())
    };
    let wait = |rt: &mut Runtime| -> Result<(), String> {
        let start = Instant::now();
        while rt.desk.worker.is_some() {
            if start.elapsed() > Duration::from_secs(45) {
                return Err("Browser timeout.".into());
            }
            std::thread::sleep(Duration::from_millis(45));
            draw(rt, vec![]);
        }
        if !rt.desk.error.is_empty() {
            return Err(rt.desk.error.clone());
        }
        draw(rt, vec![]);
        Ok(())
    };
    let check = |rt: &Runtime, pass: bool| -> Result<(), String> {
        let r = rt.desk.album.as_ref().ok_or("Missing capture.")?;
        if rt.desk.page != Page::Result
            || r.rec.passed() != pass
            || r.rec.frames[1].digest.eq(&r.rec.frames[2].digest) != pass
        {
            return Err("Unexpected visual result.".into());
        }
        engine::restore(&r.dir)?;
        eprintln!(
            "{} {}: {:?} {}",
            r.rec.file,
            r.rec.source,
            r.rec.frames.iter().map(|f| f.visible).collect::<Vec<_>>(),
            r.dir.display()
        );
        Ok(())
    };
    snap(&mut rt, "01-start")?;
    click(&mut rt, "sample")?;
    wait(&mut rt)?;
    snap(&mut rt, "02-select")?;
    click(&mut rt, "button0")?;
    snap(&mut rt, "03-ready")?;
    click(&mut rt, "run")?;
    wait(&mut rt)?;
    check(&rt, false)?;
    snap(&mut rt, "04-failure")?;
    click(&mut rt, "zoom")?;
    if !rt.desk.zoom {
        return Err("Zoom did not engage.".into());
    }
    std::thread::sleep(Duration::from_millis(510));
    snap(&mut rt, "04-zoom")?;
    click(&mut rt, "zoom")?;
    click(&mut rt, "check_area")?;
    if rt.desk.page != Page::Choose
        || rt.desk.selected != "Save article"
        || rt.desk.expected != "Saved to list"
    {
        return Err("Check did not restore.".into());
    }
    snap(&mut rt, "04-return-draft")?;
    click(&mut rt, "reports_area")?;
    check(&rt, false)?;
    click(&mut rt, "family0")?;
    if rt.desk.controls.contains_key("saved0") {
        return Err("Group did not collapse".into());
    }
    click(&mut rt, "family0")?;
    if !rt.desk.controls.contains_key("saved0") {
        return Err("Group did not expand".into());
    }
    click(&mut rt, "sidebar")?;
    snap(&mut rt, "04-cinema")?;
    click(&mut rt, "sidebar")?;
    click(&mut rt, "motion")?;
    if !rt.desk.reduce {
        return Err("Reduced motion toggle did not engage.".into());
    }
    click(&mut rt, "motion")?;

    click(&mut rt, "step1")?;
    if rt.desk.frame != 1 {
        return Err("Step did not open.".into());
    }
    snap(&mut rt, "05-click")?;
    click(&mut rt, "tab1")?;
    if rt.desk.view != View::Difference {
        return Err("Compare failed.".into());
    }
    snap(&mut rt, "06-compare")?;
    click(&mut rt, "tab2")?;
    if rt.desk.view != View::Receipt {
        return Err("Evidence tab failed.".into());
    }
    snap(&mut rt, "07-receipt")?;
    click(&mut rt, "fixed")?;
    wait(&mut rt)?;
    check(&rt, true)?;
    snap(&mut rt, "08-fixed")?;
    rt = Runtime::new(history);
    draw(&mut rt, vec![]);
    draw(&mut rt, vec![]);
    click(&mut rt, "reports_area")?;
    click(&mut rt, "saved1")?;
    check(&rt, false)?;
    snap(&mut rt, "09-reopen")?;
    click(&mut rt, "play")?;
    if rt.desk.frame != 0 || rt.desk.play.is_none() {
        return Err("Play did not start.".into());
    }
    snap(&mut rt, "10-replay-start")?;
    while rt.desk.frame == 0 {
        std::thread::sleep(Duration::from_millis(40));
        draw(&mut rt, vec![])
    }
    snap(&mut rt, "11-replay-click")?;
    while rt.desk.play.is_some() {
        std::thread::sleep(Duration::from_millis(40));
        draw(&mut rt, vec![])
    }
    if rt.desk.frame != 2 {
        return Err("Preview did not finish.".into());
    }
    snap(&mut rt, "12-replay-reload")?;
    for (w, h) in [(1120, 714), (1440, 900)] {
        rt.frame(w, h, vec![], Modifiers::default());
        rt.frame(w, h, vec![], Modifiers::default());
        rt.cpu.save(&dest.join(format!("13-{w}x{h}.png")))?;
    }
    // Independent document: it is read from the filesystem, not Input::Example.
    let owned = dest.join("Desk-clock.html");
    std::fs::write(&owned, include_str!("../fixtures/Desk-clock.html"))
        .map_err(|_| "Could not prepare the file check.")?;
    draw(&mut rt, vec![]);
    draw(&mut rt, vec![]);
    click(&mut rt, "new")?;
    click(&mut rt, "path_option")?;
    click(&mut rt, "path_text")?;
    draw(
        &mut rt,
        vec![Event::Text(owned.to_string_lossy().to_string())],
    );
    click(&mut rt, "load_file")?;
    wait(&mut rt)?;
    if rt.desk.album.as_ref().unwrap().rec.choices.len() != 2 || !rt.desk.expected.is_empty() {
        return Err("File choices are wrong.".into());
    }
    snap(&mut rt, "14-page")?;
    click(&mut rt, "button1")?;
    if rt.desk.selected != "24 hours" {
        return Err("Wrong file button selected.".into());
    }
    click(&mut rt, "entry")?;
    draw(&mut rt, vec![Event::Text("24-hour format enabled".into())]);
    snap(&mut rt, "15-entered")?;
    if rt.desk.expected != "24-hour format enabled" {
        return Err("Expected text was lost.".into());
    }
    click(&mut rt, "run")?;
    wait(&mut rt)?;
    check(&rt, true)?;
    if rt.desk.album.as_ref().unwrap().rec.sample.is_some() {
        return Err("Incorrect example label.".into());
    }
    snap(&mut rt, "16-file-passed")?;
    click(&mut rt, "play")?;
    draw(&mut rt, vec![]);
    if rt.desk.frame != 0 {
        return Err("File replay did not open.".into());
    }
    click(&mut rt, "step2")?;
    if rt.desk.frame != 2 || rt.desk.play.is_some() {
        return Err("File replay scrub did not work.".into());
    }
    click(&mut rt, "new")?;
    let runs = engine::history(&rt.desk.home);
    rt.desk.start(Input::Own(owned), false);
    draw(&mut rt, vec![]);
    click(&mut rt, "stop")?;
    if wait(&mut rt).unwrap_err() != "Check stopped. No verdict."
        || engine::history(&rt.desk.home) != runs
    {
        return Err("Stop must not issue a verdict.".into());
    }
    snap(&mut rt, "17-stopped")?;
    eprintln!("File run passed. Cancellation: no verdict. History unchanged.");
    Ok(())
}
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(feature = "rehearsal")]
    if args.len() == 2 && args[0] == "--check-ui" {
        return verify(Path::new(&args[1]));
    }
    #[cfg(feature = "rehearsal")]
    if args.len() == 2 && args[0] == "--record-example" {
        return capture::record(Path::new(&args[1]), None);
    }
    #[cfg(feature = "rehearsal")]
    if (7..=10).contains(&args.len()) && args[0] == "--record-local" {
        let local = capture::Rehearsal::read(&args[2..])?;
        return capture::record(Path::new(&args[1]), Some(local));
    }
    let workspace = std::env::current_exe()
        .map_err(|_| "Unable to find Hardcase.")?
        .parent()
        .unwrap()
        .join("local-history");
    if args.is_empty() {
        return window(workspace, None);
    }
    if args.len() == 2 && args[0] == "--open" {
        return window(workspace, Some(Input::Own(PathBuf::from(&args[1]))));
    }
    Err("Use Hardcase, Hardcase --open FILE.html or Hardcase --check-ui NEW_FOLDER.".into())
}
