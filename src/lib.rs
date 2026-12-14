mod builder;
mod layout;
mod screen;
mod storage;
pub use builder::Builder;
use builder::*;
pub use builder::{Alignments, Anchors, Bound, Bounds, LBound, LBounds};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, KeyEvent},
    execute,
    terminal::{Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode},
};
pub use crossterm::{event::KeyCode, style::Color};
use layout::*;
pub use layout::{Alignment, Anchor, Direction, FocusDirection, Rect};
pub use screen::Screen;
use std::{
    collections::VecDeque,
    io::{self, stdout},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
pub use storage::nodes::Lidx;
use storage::{
    nodes::{FOCUS, Nidx, Nodes, Pidx, Sidx},
    widgets::Widgets,
    *,
};

static INVALIDATOR: OnceLock<WakeUp> = OnceLock::new();
pub fn redraw() {
    let i = INVALIDATOR.get().expect("UI not initialized");
    let mut p = i.0.lock().unwrap();
    if !p.pause {
        p.redraw = true;
        i.1.notify_one();
    }
}
pub fn recalc(idx: Lidx) {
    let i = INVALIDATOR.get().expect("UI not initialized");
    let mut a = i.0.lock().unwrap();
    if !a.pause {
        a.redraw = true;
        a.recalc.push(idx);
        i.1.notify_one();
    }
}

pub trait Widget<App, Res> {
    fn draw(&mut self, app: &App, r: Rect, screen: &mut Screen, focused: bool);
    #[allow(unused_variables)]
    fn bounds(&self, app: &App) -> LBounds {
        LBounds::default()
    }
    fn behaviour(&mut self, event: KeyEvent, app: &mut App, r: Rect) -> Res;
}

pub struct Pending {
    pause: bool,
    redraw: bool,
    recalc: Vec<Lidx>,
    events: VecDeque<Event>,
}
pub struct WakeUp(Mutex<Pending>, Condvar);
impl WakeUp {
    fn new() -> Self {
        Self(
            Mutex::new(Pending {
                pause: false,
                redraw: false,
                recalc: vec![],
                events: VecDeque::new(),
            }),
            Condvar::new(),
        )
    }
}

pub struct Ui<App, Res> {
    focus: Lidx,
    widgets: Widgets<App, Res>,
    nodes: Nodes,
    screen: Screen,
    quit: Arc<AtomicBool>,
    needs_finish: Vec<Parent>,
    guard: Option<Box<dyn Drop>>,
}
use std::io::Write;
trait Focus {
    fn focus(self, f: Lidx, ns: &mut Nodes) -> Lidx;
}
impl Focus for Lidx {
    fn focus(self, _: Lidx, _: &mut Nodes) -> Lidx {
        self
    }
}
impl Focus for FocusDirection {
    fn focus(self, f: Lidx, ns: &mut Nodes) -> Lidx {
        ns.focus(f, self).unwrap_or(f)
    }
}
impl<App, Res> Ui<App, Res> {
    pub fn get_focus(&self) -> Lidx {
        self.focus
    }
    #[allow(private_bounds)]
    pub fn focus<F: Focus>(&mut self, f: F) {
        self.focus = f.focus(self.focus, &mut self.nodes);
    }
    pub fn close(&mut self, app: &App) {
        if let Err(_) = self.nodes.close(&mut self.widgets, app, &mut self.focus) {
            self.quit()
        }
    }
    pub fn change_widget(&mut self, w: impl Widget<App, Res> + 'static, app: &App) {
        self.nodes
            .change_widget(self.focus, &mut self.widgets, w, app);
    }
    pub fn spawn<K, B>(&mut self, app: &App, build: B)
    where
        K: Into<Parent> + Copy,
        B: FnOnce(Builder<'_, App, Res, Empty, Parent>) -> Builder<'_, App, Res, NonEmpty, K>,
    {
        let p = self.nodes[self.focus].parent;
        build(Builder::new(
            &mut self.nodes,
            &mut self.widgets,
            &mut self.needs_finish,
            p,
        ));
        self.needs_finish
            .iter()
            .for_each(|&i| self.nodes.recalc(&self.widgets, &app, i));
        self.needs_finish.clear();
        self.nodes.recalc(&self.widgets, app, p);
    }
    pub fn quit(&mut self) {
        self.quit.store(true, Ordering::Relaxed);
        INVALIDATOR.get().unwrap().1.notify_all();
    }
    pub fn suspend(&mut self) {
        if self.guard.is_some() {
            let mut p = INVALIDATOR.get().unwrap().0.lock().unwrap();
            p.pause = true;
            p.events.clear();
            INVALIDATOR.get().unwrap().1.notify_all();
        }
        self.guard = None;
    }
    pub fn resume(&mut self) -> io::Result<()> {
        if self.guard.is_none() {
            self.guard = Some(Box::new(guard()?));
            self.screen = Screen::new(self.nodes.root.w, self.nodes.root.h);
            //critical needs to consume any leftover keys such as from proccesses that write to
            //stdin
            while crossterm::event::poll(Duration::ZERO)? {
                crossterm::event::read()?;
            }
            let mut p = INVALIDATOR.get().unwrap().0.lock().unwrap();
            p.events.clear();
            p.pause = false;
            p.redraw = true;
            INVALIDATOR.get().unwrap().1.notify_all();
        }
        Ok(())
    }
}
fn guard() -> io::Result<impl Drop> {
    use std::panic;
    use std::sync::atomic::Ordering;
    //critical cannot be omitted since LeaveAlternateScreen is not idempotent
    let exited = Arc::new(AtomicBool::new(false));
    let original_hook = Arc::new(panic::take_hook());
    let hook_exited = Arc::clone(&exited);
    let hook_original = Arc::clone(&original_hook);
    panic::set_hook(Box::new(move |info| {
        if !hook_exited.swap(true, Ordering::SeqCst) {
            let mut out = stdout();
            let _ = execute!(out, LeaveAlternateScreen, Show);
            let _ = disable_raw_mode();
            let _ = out.flush();
        }
        hook_original(info);
    }));
    struct T {
        exited: Arc<AtomicBool>,
        original_hook: Arc<Box<dyn Fn(&panic::PanicHookInfo<'_>) + Send + Sync>>,
    }
    impl Drop for T {
        fn drop(&mut self) {
            if !self.exited.swap(true, Ordering::SeqCst) {
                let mut out = stdout();
                let _ = execute!(out, LeaveAlternateScreen, Show);
                let _ = disable_raw_mode();
                let _ = out.flush();
            }
            let temporary_hook = panic::take_hook();
            drop(temporary_hook);
            let replacement: Arc<Box<dyn Fn(&panic::PanicHookInfo<'_>) + Send + Sync>> =
                Arc::new(Box::new(|_| {}));
            let original = Arc::try_unwrap(std::mem::replace(&mut self.original_hook, replacement))
                .unwrap_or_else(|_| unreachable!());
            panic::set_hook(original);
        }
    }
    let result = (|| {
        crossterm::terminal::enable_raw_mode()?;
        execute!(
            stdout(),
            EnterAlternateScreen,
            Clear(ClearType::All),
            MoveTo(0, 0),
            Hide
        )?;
        Ok::<_, io::Error>(())
    })();
    if let Err(err) = result {
        let _ = disable_raw_mode();
        let temporary_hook = panic::take_hook();
        drop(temporary_hook);
        let original = Arc::try_unwrap(original_hook).unwrap_or_else(|_| unreachable!());
        panic::set_hook(original);
        return Err(err);
    }
    Ok(T {
        exited,
        original_hook,
    })
}
impl<App, Res> Ui<App, Res> {
    pub fn run<F>(&mut self, app: &mut App, mut handler: F) -> io::Result<()>
    where
        F: FnMut(KeyEvent, Res, &mut App, &mut Ui<App, Res>),
    {
        self.guard = Some(Box::new(guard()?));
        self.needs_finish
            .iter()
            .for_each(|&i| self.nodes.recalc(&self.widgets, app, i));
        self.nodes.recalc(&self.widgets, app, Parent::R);
        self.needs_finish.clear();
        self.draw(app)?;
        let input_stop = self.quit.clone();
        let crossterm_thread = thread::spawn(move || -> io::Result<()> {
            while !input_stop.load(Ordering::Relaxed) {
                {
                    let mut pending = INVALIDATOR.get().unwrap().0.lock().unwrap();
                    while pending.pause && !input_stop.load(Ordering::Relaxed) {
                        pending = INVALIDATOR.get().unwrap().1.wait(pending).unwrap();
                    }
                }
                if input_stop.load(Ordering::Relaxed) {
                    break;
                }
                if crossterm::event::poll(Duration::from_millis(200)).map_err(|e| {
                    let _p = INVALIDATOR.get().unwrap().0.lock().unwrap();
                    input_stop.store(true, Ordering::Relaxed);
                    INVALIDATOR.get().unwrap().1.notify_all();
                    e
                })? {
                    let mut pending = INVALIDATOR.get().unwrap().0.lock().unwrap();
                    if pending.pause {
                        continue;
                    }
                    let event = crossterm::event::read().map_err(|e| {
                        input_stop.store(true, Ordering::Relaxed);
                        INVALIDATOR.get().unwrap().1.notify_all();
                        e
                    })?;
                    pending.events.push_back(event);
                    INVALIDATOR.get().unwrap().1.notify_one();
                }
            }
            Ok(())
        });
        let result = (|| -> io::Result<()> {
            while !self.quit.load(Ordering::Relaxed) {
                let (events, redraw, recalc) = {
                    let mut pending = INVALIDATOR.get().unwrap().0.lock().unwrap();
                    while !self.quit.load(Ordering::Relaxed)
                        && (pending.pause
                            || (pending.events.is_empty()
                                && !pending.redraw
                                && pending.recalc.is_empty()))
                    {
                        pending = INVALIDATOR.get().unwrap().1.wait(pending).unwrap();
                    }
                    if self.quit.load(Ordering::Relaxed) {
                        break;
                    }

                    (
                        std::mem::take(&mut pending.events),
                        std::mem::take(&mut pending.redraw),
                        std::mem::take(&mut pending.recalc),
                    )
                };
                for event in events {
                    match event {
                        Event::Resize(w, h) => {
                            self.screen = Screen::new(w, h);
                            self.nodes.resize(&self.widgets, app, w, h);
                            crate::redraw();
                        }
                        Event::Key(x) => {
                            let l = &self.nodes[self.focus];
                            let result = self.widgets[l.w].behaviour(x, app, l.r);

                            handler(x, result, app, self);
                            crate::redraw();
                        }
                        Event::Mouse(_) => {
                            panic!("puffin does not and will not support mouse events");
                        }
                        _ => {}
                    }

                    if INVALIDATOR.get().unwrap().0.lock().unwrap().pause {
                        break;
                    }
                }

                let paused = INVALIDATOR.get().unwrap().0.lock().unwrap().pause;
                let needs_draw = redraw || !recalc.is_empty();

                if !paused {
                    for l in recalc {
                        let p = self.nodes[l].parent;
                        self.nodes.recalc(&self.widgets, app, p);
                    }

                    if needs_draw {
                        self.draw(app)?;
                    }
                }
            }
            Ok(())
        })();
        let input_result = crossterm_thread
            .join()
            .map_err(|_| io::Error::other("Crossterm input thread panicked"))?;
        result?;
        input_result?;
        Ok(())
    }
    fn draw(&mut self, app: &mut App) -> std::io::Result<()> {
        sketch(
            &self.nodes,
            &mut self.widgets,
            self.focus,
            app,
            &mut self.screen,
        );
        self.screen.draw()?;
        Ok(())
    }
}
pub fn new<App, Res>(
    direction: Direction,
    build: impl FnOnce(Builder<'_, App, Res, Empty, Parent>) -> Builder<'_, App, Res, NonEmpty, Parent>,
) -> Ui<App, Res> {
    let (w, h) = crossterm::terminal::size().unwrap();
    let invalidator = WakeUp::new();
    let _ = INVALIDATOR.set(invalidator);
    let mut widgets = Widgets::new();
    let mut puffin = Ui {
        focus: FOCUS,
        nodes: Nodes::new(w, h, &mut widgets, direction),
        widgets,
        screen: Screen::new(w, h),
        quit: Arc::new(AtomicBool::new(false)),
        needs_finish: vec![],
        guard: None,
    };
    build(Builder::new(
        &mut puffin.nodes,
        &mut puffin.widgets,
        &mut puffin.needs_finish,
        Parent::R,
    ));
    puffin
}

pub fn sketch<App, Res>(
    n: &Nodes,
    widgets: &mut Widgets<App, Res>,
    focus: Lidx,
    app: &mut App,
    curr: &mut Screen,
) {
    let mut planes = Vec::new();
    for &child in &n.root.children {
        draw_content(n, widgets, child, focus, app, curr, &mut planes);
    }
    draw_layer(n, widgets, &mut planes, focus, app, curr, 0);
    fn draw_content<App, Res>(
        n: &Nodes,
        w: &mut Widgets<App, Res>,
        idx: Nidx,
        focus: Lidx,
        app: &mut App,
        screen: &mut Screen,
        planes: &mut Vec<Pidx>,
    ) {
        match idx {
            Nidx::L(i) => {
                let l = &n[i];
                w[l.w].draw(app, l.r, screen, i == focus);
            }
            Nidx::S(i) => {
                let s = &n[i];
                for &child in &s.children {
                    draw_content(n, w, child, focus, app, screen, planes);
                }
            }
            Nidx::P(i) => {
                planes.push(i);
            }
        }
    }
    fn draw_layer<App, Res>(
        ns: &Nodes,
        ws: &mut Widgets<App, Res>,
        mut planes: &mut Vec<Pidx>,
        focus: Lidx,
        app: &mut App,
        screen: &mut Screen,
        start: usize,
    ) {
        let end = planes.len();
        if start == end {
            return;
        }
        planes[start..].sort_unstable_by_key(|&i| ns[i].z);
        for i in start..end {
            if let Some(p) = planes.get(i).map(|&i| &ns[i]) {
                for &n in p.children.iter() {
                    draw_content(ns, ws, n, focus, app, screen, planes);
                }
            }
            draw_layer(ns, ws, &mut planes, focus, app, screen, end);
        }
        planes.truncate(end);
    }
}
