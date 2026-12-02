mod builder;
mod layout;
mod screen;
mod storage;
pub use builder::Builder;
use builder::*;
pub use builder::{
    Alignments, Anchors, Bound, Bound::*, Bounds, BoundsDsl, Dsl, LBound, LBound::*,
};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, KeyEvent},
    execute,
    terminal::{Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode},
};
pub use crossterm::{event::KeyCode, style::Color};
use layout::Bounds as LayoutBounds;
use layout::*;
pub use layout::{Alignment, Anchor, Direction, FocusDirection, Rect};
pub use screen::Screen;
use std::io::{self, stdout};
use std::time::Duration;
use storage::*;
use storage::{
    nodes::{FOCUS, Lidx, Nidx, Nodes, Pidx, Sidx},
    widgets::Widgets,
};

pub struct LBounds(leaf::LBounds);
pub fn lbounds() -> LBounds {
    LBounds(leaf::LBounds::default())
}
impl From<LBounds> for LayoutBounds {
    fn from(value: LBounds) -> Self {
        value.0.into()
    }
}
impl LBounds {
    pub fn min_w(self, w: LBound) -> Self {
        LBounds(leaf::LBounds {
            min_w: w.into(),
            ..self.0
        })
    }
    pub fn max_w(self, w: LBound) -> Self {
        LBounds(leaf::LBounds {
            max_w: w.into(),
            ..self.0
        })
    }
    pub fn w(self, w: LBound) -> Self {
        self.min_w(w).max_w(w)
    }
    pub fn min_h(self, h: LBound) -> Self {
        LBounds(leaf::LBounds {
            min_h: h.into(),
            ..self.0
        })
    }
    pub fn max_h(self, h: LBound) -> Self {
        LBounds(leaf::LBounds {
            max_h: h.into(),
            ..self.0
        })
    }
    pub fn h(self, h: LBound) -> Self {
        self.min_h(h).max_h(h)
    }
}

pub trait Widget<C, E> {
    fn draw(&mut self, r: Rect, screen: &mut Screen, focused: bool);
    fn bounds(&self) -> LBounds {
        LBounds(leaf::LBounds::default())
    }
    fn behaviour(&mut self, event: KeyEvent, ctx: &mut C) -> Response<E>;
}

pub struct Ui<C, E> {
    pub focus: Lidx,
    widgets: Widgets<C, E>,
    nodes: Nodes,
    screen: Screen,
    quit: bool,
}
pub enum Response<Cmd> {
    Ignored,
    Consumed,
    Cmd(Cmd),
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
impl<C, E> Ui<C, E> {
    #[allow(private_bounds)]
    pub fn focus<F: Focus>(&mut self, f: F) {
        self.focus = f.focus(self.focus, &mut self.nodes);
    }
    pub fn close(&mut self) {
        if let Err(_) = self.nodes.close(&mut self.widgets, &mut self.focus) {
            self.quit()
        }
    }
    pub fn change_widget(&mut self, w: impl Widget<C, E> + 'static) {
        self.nodes.change_widget(self.focus, &mut self.widgets, w);
    }
    pub fn split(&mut self, d: Direction, w: Box<dyn Widget<C, E>>, split_b: Bounds) {
        self.nodes
            .split(&mut self.widgets, d, self.focus, w, split_b.into());
    }
    pub fn add(&mut self, w: Box<dyn Widget<C, E>>) {
        let p = self.nodes[self.focus].parent;
        Leaf::add(&mut self.nodes, &mut self.widgets, p, w);
    }
    pub fn spawn<K, B>(&mut self, build: B)
    where
        K: Into<Parent> + Copy,
        B: FnOnce(Builder<'_, C, E, Empty, Parent>) -> Builder<'_, C, E, NonEmpty, K>,
    {
        let p = self.nodes[self.focus].parent;
        build(Builder::new(&mut self.nodes, &mut self.widgets, p));
        self.nodes.recalc(&self.widgets, p);
    }
    pub fn quit(&mut self) {
        self.quit = true;
    }
}
use std::sync::{Arc, atomic::AtomicBool};
impl<C, E> Ui<C, E> {
    pub fn run<F>(&mut self, ctx: &mut C, mut handler: F) -> io::Result<()>
    where
        F: FnMut(KeyEvent, Response<E>, &mut C, &mut Ui<C, E>),
    {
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
                    let original =
                        Arc::try_unwrap(std::mem::replace(&mut self.original_hook, replacement))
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
        let _guard = guard()?;
        self.draw()?;
        while !self.quit {
            if crossterm::event::poll(Duration::from_millis(16))? {
                let event = crossterm::event::read()?;
                let mut handler = |x| {
                    let b = self.widgets[self.nodes[self.focus].w].behaviour(x, ctx);
                    handler(x, b, ctx, self)
                };
                match event {
                    Event::Resize(w, h) => {
                        self.screen = Screen::new(w, h);
                        self.nodes.resize(&self.widgets, w, h);
                    }
                    Event::Key(x) => handler(x),
                    Event::Mouse(_) => {
                        panic!("puffin does not and will not support mouse events")
                    }
                    _ => {}
                }
            }
            self.draw()?;
        }
        Ok(())
    }
    fn draw(&mut self) -> std::io::Result<()> {
        sketch(&self.nodes, &mut self.widgets, self.focus, &mut self.screen);
        self.screen.draw()?;
        Ok(())
    }
}

pub fn new<C, E>(
    direction: Direction,
    build: impl FnOnce(Builder<'_, C, E, Empty, Parent>) -> Builder<'_, C, E, NonEmpty, Parent>,
) -> Ui<C, E> {
    let (w, h) = crossterm::terminal::size().unwrap();
    let mut widgets = Widgets::new();
    let mut puffin = Ui {
        focus: FOCUS,
        nodes: Nodes::new(w, h, &mut widgets, direction),
        widgets,
        screen: Screen::new(w, h),
        quit: false,
    };
    build(Builder::new(
        &mut puffin.nodes,
        &mut puffin.widgets,
        Parent::R,
    ));
    puffin.nodes.recalc(&puffin.widgets, Parent::R);
    puffin
}

pub fn sketch<Ctx, Cmd>(
    n: &Nodes,
    widgets: &mut Widgets<Ctx, Cmd>,
    focus: Lidx,
    curr: &mut Screen,
) {
    fn draw_content<Ctx, Cmd>(
        n: &Nodes,
        w: &mut Widgets<Ctx, Cmd>,
        idx: Nidx,
        focus: Lidx,
        screen: &mut Screen,
        planes: &mut Vec<Pidx>,
    ) {
        match idx {
            Nidx::L(i) => {
                let l = &n[i];
                w[l.w].draw(l.r, screen, i == focus);
            }
            Nidx::S(i) => {
                let s = &n[i];
                for &child in &s.children {
                    draw_content(n, w, child, focus, screen, planes);
                }
            }
            Nidx::P(i) => {
                planes.push(i);
            }
        }
    }

    fn draw_layer<Ctx, Cmd>(
        n: &Nodes,
        w: &mut Widgets<Ctx, Cmd>,
        mut planes: Vec<Pidx>,
        focus: Lidx,
        screen: &mut Screen,
    ) {
        planes.sort_unstable_by_key(|&i| n[i].z);

        for i in planes {
            let p = &n[i];
            let mut nested = Vec::new();
            for &child in &p.children {
                draw_content(n, w, child, focus, screen, &mut nested);
            }
            draw_layer(n, w, nested, focus, screen);
        }
    }
    let mut planes = Vec::new();
    for &child in &n.root.children {
        draw_content(n, widgets, child, focus, curr, &mut planes);
    }
    draw_layer(n, widgets, planes, focus, curr);
}
