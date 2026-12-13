use super::*;
use crate::layout::{
    Alignments as LayoutAlignments, Anchors as LayoutAnchors, Bound as LayoutBound,
    Bounds as LayoutBounds, LBound as LayoutLBound, LBounds as LayoutLBounds,
};
use std::{marker::PhantomData, num::NonZeroU16};
pub struct Builder<'a, A, R, S, K: Into<Parent> + Copy> {
    nodes: &'a mut Nodes,
    widgets: &'a mut Widgets<A, R>,
    k: K,
    z: u16,
    needs_finish: &'a mut Vec<Parent>,
    marker: PhantomData<fn() -> S>,
}

pub mod k {
    #[derive(Clone, Copy)]
    pub struct Root;
    impl From<Root> for super::Parent {
        fn from(_: Root) -> Self {
            Self::R
        }
    }
}

pub struct Empty;
pub struct NonEmpty;

impl<'a, A, R, S, K: Into<Parent> + Copy> Builder<'a, A, R, S, K> {
    pub fn add(self, w: impl Widget<A, R> + 'static) -> Builder<'a, A, R, NonEmpty, K> {
        add(self.nodes, self.widgets, self.k, w);
        Builder {
            nodes: self.nodes,
            widgets: self.widgets,
            k: self.k,
            z: self.z,
            needs_finish: self.needs_finish,
            marker: PhantomData,
        }
    }
    pub fn add_with_ref<L>(
        self,
        w: impl Widget<A, R> + 'static,
        b: L,
    ) -> Builder<'a, A, R, NonEmpty, K>
    where
        L: FnOnce(Lidx),
    {
        let l = add(self.nodes, self.widgets, self.k, w);
        b(l);
        Builder {
            needs_finish: self.needs_finish,
            nodes: self.nodes,
            widgets: self.widgets,
            k: self.k,
            z: self.z,
            marker: PhantomData,
        }
    }
    // pub fn split_from_ref(
    //     self,
    //     w: impl Widget<A, R> + 'static,
    //     l: Lidx,
    //     d: Direction,
    // ) -> Builder<'a, A, R, NonEmpty, Sidx> {
    //     let k = self
    //         .nodes
    //         .split(self.widgets, d, l, Box::new(w), layout::Bounds::default());
    //     Builder {
    //         nodes: self.nodes,
    //         widgets: self.widgets,
    //         k,
    //         z: self.z,
    //         marker: PhantomData,
    //     }
    // }
    fn direction<B>(self, d: Direction, build: B) -> Builder<'a, A, R, NonEmpty, Parent>
    where
        B: FnOnce(Builder<'a, A, R, Empty, Parent>) -> Builder<'a, A, R, NonEmpty, Parent>,
    {
        let k = add_empty(self.nodes, d, self.k, LayoutBounds::default()).into();
        build(Builder {
            needs_finish: self.needs_finish,
            nodes: self.nodes,
            widgets: self.widgets,
            k,
            z: self.z,
            marker: PhantomData,
        })
        .finish()
    }
    pub fn vertical<B>(self, build: B) -> Builder<'a, A, R, NonEmpty, Parent>
    where
        B: FnOnce(Builder<'a, A, R, Empty, Parent>) -> Builder<'a, A, R, NonEmpty, Parent>,
    {
        let (k, z) = (self.k.into(), self.z);
        let new = self.direction(Direction::V, build).finish();
        Builder { k, z, ..new }
    }
    pub fn horizontal<B>(self, build: B) -> Builder<'a, A, R, NonEmpty, Parent>
    where
        B: FnOnce(Builder<'a, A, R, Empty, Parent>) -> Builder<'a, A, R, NonEmpty, Parent>,
    {
        let (k, z) = (self.k.into(), self.z);
        let new = self.direction(Direction::H, build).finish();
        Builder { k, z, ..new }
    }
    pub fn plane<B>(self, build: B) -> Builder<'a, A, R, NonEmpty, Pidx>
    where
        B: FnOnce(Builder<'a, A, R, Empty, Pidx>) -> Builder<'a, A, R, NonEmpty, Pidx>,
    {
        let k = add_plane(
            self.nodes,
            self.k,
            LayoutAlignments::default(),
            LayoutAnchors::default(),
            self.z + 1,
        );
        build(Builder {
            needs_finish: self.needs_finish,
            nodes: self.nodes,
            widgets: self.widgets,
            k,
            z: self.z + 1,
            marker: PhantomData,
        })
        .finish()
    }
}
impl<'a, A, R, K: Into<Parent> + Copy> Builder<'a, A, R, Empty, K> {
    pub fn bounds(self, bounds: impl FnOnce(Bounds) -> Bounds) -> Self {
        match self.k.into() {
            Parent::R => {}
            Parent::S(x) => self.nodes[x].b = bounds(Bounds::default()).into(),
            Parent::P(x) => self.nodes[x].b = bounds(Bounds::default()).into(),
        }
        self
    }
}
impl<'a, A, R> Builder<'a, A, R, Empty, Parent> {
    pub fn new(
        nodes: &'a mut Nodes,
        widgets: &'a mut Widgets<A, R>,
        needs_finish: &'a mut Vec<Parent>,
        mut p: Parent,
    ) -> Builder<'a, A, R, Empty, Parent> {
        let z = loop {
            match p {
                Parent::R => break 0,
                Parent::S(i) => p = nodes[i].parent,
                Parent::P(i) => break nodes[i].z,
            }
        };
        Builder {
            needs_finish,
            nodes,
            widgets,
            k: p,
            z,
            marker: PhantomData,
        }
    }
}
impl<'a, A, R, K: Into<Parent> + Copy> Builder<'a, A, R, NonEmpty, K> {
    fn finish(self) -> Self {
        self.needs_finish.push(self.k.into());
        self
    }
}
impl<'a, A, R> Builder<'a, A, R, Empty, Pidx> {
    pub fn align(self, align: impl FnOnce(Alignments) -> Alignments) -> Self {
        self.nodes[self.k].align = align(Alignments::default()).into();
        self
    }
    pub fn anchors(self, anchors: impl FnOnce(Anchors) -> Anchors) -> Self {
        self.nodes[self.k].anchor = anchors(Anchors::default()).into();
        self
    }
    pub fn z(self, z_off: u16) -> Self {
        let z = self
            .z
            .checked_sub(1)
            .and_then(|z| z.checked_add(z_off))
            .expect("invalid z offset");
        self.nodes[self.k].z = z;
        Self {
            needs_finish: self.needs_finish,
            nodes: self.nodes,
            widgets: self.widgets,
            k: self.k,
            z,
            marker: PhantomData,
        }
    }
}

fn add<A, R, P: Into<Parent>>(
    ns: &mut Nodes,
    ws: &mut Widgets<A, R>,
    p: P,
    w: impl Widget<A, R> + 'static,
) -> Lidx {
    let w = ws.insert(Box::new(w));
    let p = p.into();
    let i = ns.l.insert(Leaf {
        parent: p,
        w,
        r: Rect::ZERO,
    });
    p.mut_children(ns).push(i.into());
    i
}
fn add_empty<P: Into<Parent> + Copy>(
    ns: &mut Nodes,
    direction: Direction,
    p: P,
    b: LayoutBounds,
) -> Sidx {
    let i = ns.s.insert(Split {
        parent: p.into(),
        focus: 0,
        direction,
        children: vec![],
        b,
        r: Rect::ZERO,
    });
    p.into().mut_children(ns).push(i.into());
    i
}

fn add_plane<P: Into<Parent> + Copy>(
    ns: &mut Nodes,
    p: P,
    align: LayoutAlignments,
    anchor: LayoutAnchors,
    z: u16,
) -> Pidx {
    let i = ns.p.insert(Plane {
        parent: p.into(),
        children: vec![],
        direction: Direction::V,
        r: Rect::ZERO,
        b: LayoutBounds::default(),
        align,
        anchor,
        focus: 0,
        z,
    });
    p.into().mut_children(ns).push(i.into());
    i
}

impl Default for LayoutAlignments {
    fn default() -> Self {
        Self {
            x: Alignment::default(),
            y: Alignment::default(),
        }
    }
}
impl Default for Alignment {
    fn default() -> Self {
        Self::Start
    }
}
impl Default for LayoutAnchors {
    fn default() -> Self {
        Self {
            x: Anchor::default(),
            y: Anchor::default(),
        }
    }
}
impl Default for Anchor {
    fn default() -> Self {
        Self::Rel2Parent(0.0)
    }
}

impl From<Alignments> for LayoutAlignments {
    fn from(value: Alignments) -> Self {
        value.0
    }
}
impl From<Anchors> for LayoutAnchors {
    fn from(value: Anchors) -> Self {
        value.0
    }
}
#[derive(Default)]
pub struct Alignments(LayoutAlignments);
impl Alignments {
    pub fn x(self, x: Alignment) -> Self {
        Self(LayoutAlignments { x, ..self.0 })
    }
    pub fn y(self, y: Alignment) -> Self {
        Self(LayoutAlignments { y, ..self.0 })
    }
    pub fn both(self, a: Alignment) -> Self {
        Self(LayoutAlignments {
            x: a,
            y: a,
            ..self.0
        })
    }
}
#[derive(Default)]
pub struct Anchors(LayoutAnchors);
impl Anchors {
    pub fn x(self, x: Anchor) -> Self {
        Self(LayoutAnchors { x, ..self.0 })
    }
    pub fn y(self, y: Anchor) -> Self {
        Self(LayoutAnchors { y, ..self.0 })
    }
    pub fn both(self, a: Anchor) -> Self {
        Self(LayoutAnchors {
            x: a,
            y: a,
            ..self.0
        })
    }
}
#[derive(Default)]
pub struct Bounds(LayoutBounds);
impl Bounds {
    pub fn w(self, w: impl Into<Bound> + Copy) -> Self {
        self.min_w(w).max_w(w)
    }
    pub fn h(self, h: impl Into<Bound> + Copy) -> Self {
        self.min_h(h).max_h(h)
    }
    pub fn max_w(self, w: impl Into<Bound>) -> Self {
        let w: LayoutBound = w.into().into();
        Self(LayoutBounds { max_w: w, ..self.0 })
    }
    pub fn max_h(self, h: impl Into<Bound>) -> Self {
        let h: LayoutBound = h.into().into();
        Self(LayoutBounds { max_h: h, ..self.0 })
    }
    pub fn min_w(self, w: impl Into<Bound>) -> Self {
        let w: LayoutBound = w.into().into();
        Self(LayoutBounds { min_w: w, ..self.0 })
    }
    pub fn min_h(self, h: impl Into<Bound>) -> Self {
        let h: LayoutBound = h.into().into();
        Self(LayoutBounds { min_h: h, ..self.0 })
    }
    pub fn both(self, b: Bound) -> Self {
        self.w(b).h(b)
    }
}
#[derive(Default, PartialEq)]
pub struct LBounds(LayoutLBounds);
impl LBounds {
    pub fn w(self, w: impl Into<LBound> + Copy) -> Self {
        self.min_w(w).max_w(w)
    }
    pub fn h(self, h: impl Into<LBound> + Copy) -> Self {
        self.min_h(h).max_h(h)
    }
    pub fn max_w(self, w: impl Into<LBound>) -> Self {
        let w: LayoutLBound = w.into().into();
        Self(LayoutLBounds { max_w: w, ..self.0 })
    }
    pub fn max_h(self, h: impl Into<LBound>) -> Self {
        let h: LayoutLBound = h.into().into();
        Self(LayoutLBounds { max_h: h, ..self.0 })
    }
    pub fn min_w(self, w: impl Into<LBound>) -> Self {
        let w: LayoutLBound = w.into().into();
        Self(LayoutLBounds { min_w: w, ..self.0 })
    }
    pub fn min_h(self, h: impl Into<LBound>) -> Self {
        let h: LayoutLBound = h.into().into();
        Self(LayoutLBounds { min_h: h, ..self.0 })
    }
}
impl From<LBounds> for LayoutLBounds {
    fn from(value: LBounds) -> Self {
        Self {
            max_w: value.0.max_w.into(),
            min_w: value.0.min_w.into(),
            max_h: value.0.max_h.into(),
            min_h: value.0.min_h.into(),
        }
    }
}
impl From<LBounds> for LayoutBounds {
    fn from(value: LBounds) -> Self {
        value.0.into()
    }
}
impl From<Bounds> for LayoutBounds {
    fn from(value: Bounds) -> Self {
        Self {
            max_w: value.0.max_w.into(),
            min_w: value.0.min_w.into(),
            max_h: value.0.max_h.into(),
            min_h: value.0.min_h.into(),
        }
    }
}
#[derive(Clone, Copy)]
pub enum LBound {
    //leaves cannot contain children therefore cant have fit
    Abs(u16),
    Rel(f32),
    Fill,
    Ratio(u16, NonZeroU16),
    Percent(f32),
}
impl From<LBound> for LayoutLBound {
    fn from(value: LBound) -> Self {
        match value {
            LBound::Abs(x) => Self::Abs(x),
            LBound::Rel(x) => Self::Rel(x),
            LBound::Percent(x) => Self::Rel(x / 100.0),
            LBound::Fill => Self::Rel(1.0),
            LBound::Ratio(n, d) => Self::Rel(n as f32 / d.get() as f32),
        }
    }
}
#[derive(Clone, Copy)]
pub enum Bound {
    Abs(u16),
    Rel(f32),
    Fill,
    Ration(u16, NonZeroU16),
    Percent(f32),
    Fit,
}
impl From<LBound> for Bound {
    fn from(v: LBound) -> Self {
        match v {
            LBound::Abs(x) => Self::Abs(x),
            LBound::Fill => Self::Fill,
            LBound::Rel(x) => Self::Rel(x),
            LBound::Percent(x) => Self::Percent(x),
            LBound::Ratio(a, b) => Self::Ration(a, b),
        }
    }
}
impl From<LBound> for LayoutBound {
    fn from(value: LBound) -> Self {
        (LayoutLBound::from(value)).into()
    }
}
impl From<Bound> for LayoutBound {
    fn from(value: Bound) -> Self {
        match value {
            Bound::Abs(x) => Self::Abs(x),
            Bound::Ration(n, d) => Self::Rel(n as f32 / d.get() as f32),
            Bound::Rel(x) => Self::Rel(x),
            Bound::Percent(x) => Self::Rel(x / 100.0),
            Bound::Fill => Self::Rel(1.0),
            Bound::Fit => Self::Fit,
        }
    }
}
