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
    io::{self, stdout},
    time::Duration,
};
pub use storage::nodes::Lidx;
use storage::{
    nodes::{FOCUS, Nidx, Nodes, Pidx, Sidx},
    widgets::Widgets,
    *,
};

pub trait Widget<App, Cmd, Err> {
    fn draw(&mut self, app: &mut App, r: Rect, screen: &mut Screen, focused: bool);
    fn bounds(&self) -> LBounds {
        LBounds::default()
    }
    fn behaviour(&mut self, event: KeyEvent, app: &mut App) -> Res<Cmd, Err>;
}

pub struct Ui<App, Cmd, Err> {
    pub focus: Lidx,
    widgets: Widgets<App, Cmd, Err>,
    nodes: Nodes,
    screen: Screen,
    quit: bool,
}
pub enum Res<Cmd, Err> {
    Ignored,
    Consumed,
    Cmd(Cmd),
    Err(Err),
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
impl<App, Cmd, Err> Ui<App, Cmd, Err> {
    #[allow(private_bounds)]
    pub fn focus<F: Focus>(&mut self, f: F) {
        self.focus = f.focus(self.focus, &mut self.nodes);
    }
    pub fn close(&mut self) {
        if let Err(_) = self.nodes.close(&mut self.widgets, &mut self.focus) {
            self.quit()
        }
    }
    pub fn change_widget(&mut self, w: impl Widget<App, Cmd, Err> + 'static) {
        self.nodes.change_widget(self.focus, &mut self.widgets, w);
    }
    pub fn spawn<K, B>(&mut self, build: B)
    where
        K: Into<Parent> + Copy,
        B: FnOnce(
            Builder<'_, App, Cmd, Err, Empty, Parent>,
        ) -> Builder<'_, App, Cmd, Err, NonEmpty, K>,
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
impl<App, Cmd, Err> Ui<App, Cmd, Err> {
    pub fn run<F>(&mut self, app: &mut App, mut handler: F) -> io::Result<()>
    where
        F: FnMut(KeyEvent, Res<Cmd, Err>, &mut App, &mut Ui<App, Cmd, Err>),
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
        self.draw(app)?;
        while !self.quit {
            if crossterm::event::poll(Duration::from_millis(34))? {
                let event = crossterm::event::read()?;
                let mut handler = |x| {
                    let b = self.widgets[self.nodes[self.focus].w].behaviour(x, app);
                    handler(x, b, app, self)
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
            self.draw(app)?;
        }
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

pub fn new<App, Cmd, Err>(
    direction: Direction,
    build: impl FnOnce(
        Builder<'_, App, Cmd, Err, Empty, Parent>,
    ) -> Builder<'_, App, Cmd, Err, NonEmpty, Parent>,
) -> Ui<App, Cmd, Err> {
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

pub fn sketch<App, Cmd, Err>(
    n: &Nodes,
    widgets: &mut Widgets<App, Cmd, Err>,
    focus: Lidx,
    app: &mut App,
    curr: &mut Screen,
) {
    fn draw_content<App, Cmd, Err>(
        n: &Nodes,
        w: &mut Widgets<App, Cmd, Err>,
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

    fn draw_layer<App, Cmd, Err>(
        n: &Nodes,
        w: &mut Widgets<App, Cmd, Err>,
        mut planes: Vec<Pidx>,
        focus: Lidx,
        app: &mut App,
        screen: &mut Screen,
    ) {
        planes.sort_unstable_by_key(|&i| n[i].z);

        for i in planes {
            let p = &n[i];
            let mut nested = Vec::new();
            for &child in &p.children {
                draw_content(n, w, child, focus, app, screen, &mut nested);
            }
            draw_layer(n, w, nested, focus, app, screen);
        }
    }
    let mut planes = Vec::new();
    for &child in &n.root.children {
        draw_content(n, widgets, child, focus, app, curr, &mut planes);
    }
    draw_layer(n, widgets, planes, focus, app, curr);
}
