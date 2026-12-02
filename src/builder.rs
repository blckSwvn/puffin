use super::*;
use crate::layout::{
    Alignments as LayoutAlignments, Anchors as LayoutAnchors, Bound as LayoutBound,
    Bounds as LayoutBounds, LBound as LayoutLBound,
};
use std::{marker::PhantomData, num::NonZeroU16};
pub struct Builder<'a, C, E, S, K: Into<Parent> + Copy> {
    nodes: &'a mut Nodes,
    widgets: &'a mut Widgets<C, E>,
    k: K,
    z: u16,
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

impl<'a, C, E, S, K: Into<Parent> + Copy> Builder<'a, C, E, S, K> {
    pub fn add(self, w: impl Widget<C, E> + 'static) -> Builder<'a, C, E, NonEmpty, K> {
        add(self.nodes, self.widgets, self.k, w);
        Builder {
            nodes: self.nodes,
            widgets: self.widgets,
            k: self.k,
            z: self.z,
            marker: PhantomData,
        }
    }
    pub fn add_with_ref<L>(
        self,
        w: impl Widget<C, E> + 'static,
        b: L,
    ) -> Builder<'a, C, E, NonEmpty, K>
    where
        L: FnOnce(Lidx),
    {
        let l = add(self.nodes, self.widgets, self.k, w);
        b(l);
        Builder {
            nodes: self.nodes,
            widgets: self.widgets,
            k: self.k,
            z: self.z,
            marker: PhantomData,
        }
    }
    fn direction<B>(self, d: Direction, build: B) -> Builder<'a, C, E, NonEmpty, Parent>
    where
        B: FnOnce(Builder<'a, C, E, Empty, Parent>) -> Builder<'a, C, E, NonEmpty, Parent>,
    {
        let k = add_empty(self.nodes, d, self.k, LayoutBounds::default()).into();
        build(Builder {
            nodes: self.nodes,
            widgets: self.widgets,
            k,
            z: self.z,
            marker: PhantomData,
        })
    }
    pub fn vertical<B>(self, build: B) -> Builder<'a, C, E, NonEmpty, Parent>
    where
        B: FnOnce(Builder<'a, C, E, Empty, Parent>) -> Builder<'a, C, E, NonEmpty, Parent>,
    {
        self.direction(Direction::V, build).finish()
    }
    pub fn horizontal<B>(self, build: B) -> Builder<'a, C, E, NonEmpty, Parent>
    where
        B: FnOnce(Builder<'a, C, E, Empty, Parent>) -> Builder<'a, C, E, NonEmpty, Parent>,
    {
        self.direction(Direction::H, build).finish()
    }
    pub fn plane<B>(self, build: B) -> Builder<'a, C, E, NonEmpty, Pidx>
    where
        B: FnOnce(Builder<'a, C, E, Empty, Pidx>) -> Builder<'a, C, E, NonEmpty, Pidx>,
    {
        let k = add_plane(
            self.nodes,
            self.k,
            LayoutAlignments::default(),
            LayoutAnchors::default(),
            self.z + 1,
        );
        build(Builder {
            nodes: self.nodes,
            widgets: self.widgets,
            k,
            z: self.z + 1,
            marker: PhantomData,
        })
        .finish()
    }
}
impl<'a, C, E, K: Into<Parent> + Copy> Builder<'a, C, E, Empty, K> {
    pub fn bounds(self, bounds: Bounds) -> Self {
        match self.k.into() {
            Parent::R => {}
            Parent::S(x) => self.nodes[x].b = bounds.0,
            Parent::P(x) => self.nodes[x].b = bounds.0,
        }
        self
    }
}
impl<'a, C, E> Builder<'a, C, E, Empty, Parent> {
    pub fn new(
        nodes: &'a mut Nodes,
        widgets: &'a mut Widgets<C, E>,
        mut p: Parent,
    ) -> Builder<'a, C, E, Empty, Parent> {
        let z = loop {
            match p {
                Parent::R => break 0,
                Parent::S(i) => p = nodes[i].parent,
                Parent::P(i) => break nodes[i].z,
            }
        };
        Builder {
            nodes,
            widgets,
            k: p,
            z,
            marker: PhantomData,
        }
    }
}
impl<'a, C, E, K: Into<Parent> + Copy> Builder<'a, C, E, NonEmpty, K> {
    fn finish(self) -> Self {
        self.nodes.propegate_fit(self.widgets, self.k.into());
        self
    }
}
impl<'a, C, E> Builder<'a, C, E, Empty, Pidx> {
    pub fn align(self, align: Alignments) -> Self {
        self.nodes[self.k].align = align.0;
        self
    }
    pub fn anchors(self, anchors: Anchors) -> Self {
        self.nodes[self.k].anchor = anchors.0;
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
            nodes: self.nodes,
            widgets: self.widgets,
            k: self.k,
            z,
            marker: PhantomData,
        }
    }
}

fn add<C, E, P: Into<Parent>>(
    ns: &mut Nodes,
    ws: &mut Widgets<C, E>,
    p: P,
    w: impl Widget<C, E> + 'static,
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

impl From<()> for Alignments {
    fn from(_: ()) -> Self {
        Alignments(LayoutAlignments::default())
    }
}
impl From<()> for Bounds {
    fn from(_: ()) -> Self {
        Bounds(LayoutBounds::default())
    }
}
impl From<()> for Anchors {
    fn from(_: ()) -> Self {
        Anchors(LayoutAnchors::default())
    }
}
pub trait BoundsDsl: Sized {
    type Output;
    fn w(self, v: impl Into<Bound> + Copy) -> Self::Output;
    fn min_w(self, v: impl Into<Bound>) -> Self::Output;
    fn max_w(self, v: impl Into<Bound>) -> Self::Output;
    fn h(self, v: impl Into<Bound> + Copy) -> Self::Output;
    fn min_h(self, v: impl Into<Bound>) -> Self::Output;
    fn max_h(self, v: impl Into<Bound>) -> Self::Output;
    fn both_min(self, v: impl Into<Bound> + Copy) -> Self::Output
    where
        Self::Output: BoundsDsl<Output = Self::Output>,
    {
        self.min_w(v).min_h(v)
    }
    fn both_max(self, v: impl Into<Bound> + Copy) -> Self::Output
    where
        Self::Output: BoundsDsl<Output = Self::Output>,
    {
        self.max_w(v).max_h(v)
    }
}
impl BoundsDsl for () {
    type Output = Bounds;
    fn w(self, v: impl Into<Bound> + Copy) -> Self::Output {
        Bounds(LayoutBounds::default()).w(v)
    }
    fn min_w(self, v: impl Into<Bound>) -> Self::Output {
        Bounds(LayoutBounds::default()).min_w(v)
    }
    fn max_w(self, v: impl Into<Bound>) -> Self::Output {
        Bounds(LayoutBounds::default()).max_w(v)
    }
    fn h(self, v: impl Into<Bound> + Copy) -> Self::Output {
        Bounds(LayoutBounds::default()).h(v)
    }
    fn min_h(self, v: impl Into<Bound>) -> Self::Output {
        Bounds(LayoutBounds::default()).min_h(v)
    }
    fn max_h(self, v: impl Into<Bound>) -> Self::Output {
        Bounds(LayoutBounds::default()).max_h(v)
    }
}
impl BoundsDsl for Bounds {
    type Output = Self;
    fn w(self, v: impl Into<Bound> + Copy) -> Self {
        Bounds::w(self, v)
    }
    fn min_w(self, v: impl Into<Bound>) -> Self {
        Bounds::min_w(self, v)
    }
    fn max_w(self, v: impl Into<Bound>) -> Self {
        Bounds::max_w(self, v)
    }
    fn h(self, v: impl Into<Bound> + Copy) -> Self {
        Bounds::h(self, v)
    }
    fn min_h(self, v: impl Into<Bound>) -> Self {
        Bounds::min_h(self, v)
    }
    fn max_h(self, v: impl Into<Bound>) -> Self {
        Bounds::max_h(self, v)
    }
}
impl Dsl<Anchor> for Anchors {
    type Output = Self;
    fn x(self, v: Anchor) -> Self {
        Anchors::x(self, v)
    }
    fn y(self, v: Anchor) -> Self {
        Anchors::y(self, v)
    }
}
impl Dsl<Bound> for () {
    type Output = Bounds;
    fn x(self, v: Bound) -> Self::Output {
        Bounds(LayoutBounds::default()).w(v)
    }
    fn y(self, v: Bound) -> Self::Output {
        Bounds(LayoutBounds::default()).h(v)
    }
}
impl Dsl<Bound> for Bounds {
    type Output = Self;
    fn x(self, v: Bound) -> Self {
        self.w(v)
    }
    fn y(self, v: Bound) -> Self {
        self.h(v)
    }
}
impl Dsl<LBound> for () {
    type Output = Bounds;
    fn x(self, v: LBound) -> Self::Output {
        Bounds(LayoutBounds::default()).w(v)
    }
    fn y(self, v: LBound) -> Self::Output {
        Bounds(LayoutBounds::default()).h(v)
    }
}
impl Dsl<LBound> for Bounds {
    type Output = Self;
    fn x(self, v: LBound) -> Self {
        self.w(v)
    }
    fn y(self, v: LBound) -> Self {
        self.h(v)
    }
}
pub trait Dsl<T: Copy>: Sized {
    type Output;
    fn x(self, v: T) -> Self::Output;
    fn y(self, v: T) -> Self::Output;
    fn both(self, v: T) -> Self::Output
    where
        Self::Output: Dsl<T, Output = Self::Output>,
    {
        self.x(v).y(v)
    }
}

impl Dsl<Alignment> for () {
    type Output = Alignments;
    fn x(self, v: Alignment) -> Self::Output {
        Alignments(LayoutAlignments::default()).x(v)
    }
    fn y(self, v: Alignment) -> Self::Output {
        Alignments(LayoutAlignments::default()).y(v)
    }
}
impl Dsl<Alignment> for Alignments {
    type Output = Self;
    fn x(self, v: Alignment) -> Self {
        Alignments::x(self, v)
    }
    fn y(self, v: Alignment) -> Self {
        Alignments::y(self, v)
    }
}
impl Dsl<Anchor> for () {
    type Output = Anchors;
    fn x(self, v: Anchor) -> Self::Output {
        Anchors(LayoutAnchors::default()).x(v)
    }
    fn y(self, v: Anchor) -> Self::Output {
        Anchors(LayoutAnchors::default()).y(v)
    }
}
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
    Abs(u16),
    Rel(f32),
    Fill,
    Half,
    Third,
    Quarter,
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
            LBound::Half => Self::Rel(0.5),
            LBound::Quarter => Self::Rel(0.25),
            LBound::Third => LBound::Ratio(1, NonZeroU16::new(3).unwrap()).into(),
            LBound::Ratio(n, d) => Self::Rel(n as f32 / d.get() as f32),
        }
    }
}
#[derive(Clone, Copy)]
pub enum Bound {
    L(LBound),
    Fit,
}
impl From<LBound> for Bound {
    fn from(value: LBound) -> Self {
        Self::L(value)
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
            Bound::L(x) => LayoutBound::from(x),
            Bound::Fit => Self::Fit,
        }
    }
}
