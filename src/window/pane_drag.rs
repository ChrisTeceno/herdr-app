//! App-owned pane grips and drag gestures, independent of header mods.
//!
//! A pane dragged off its tab's panes is offered to mods: while it is out there the shared
//! value `tabs.drag` is `{ pane, at }`, the drag layer stops occluding, and the release is
//! left to reach whatever is under the pointer (a tab row or sidebar mod that moves the
//! pane to a tab or a space). Released, the value carries `released: true` for a moment.
//!
//! The other way round, a tab row mod dragging a tab says so in the same value
//! (`{ tab, .. }`). While that is held over the tab in view the app shows where it would
//! land and names the place in `tabs.zone` as `{ zone, at }`: "left" or "right" (a full-height
//! pane along that edge), "center" (beside the last pane) or null off the tab. The mod does the move on its own mouse-up.
use super::*;
use crate::layout::Edge;

pub(super) struct PaneDrag {
    pane: String,
    tab: String,
    down: Point<Pixels>,
    moving: bool,
    target: Option<(String, Option<Edge>)>,
    /// Off every pane of its tab: in hand for mods (`tabs.drag`).
    outside: bool,
    /// Held at the middle of one of the tab's own edges: dropped there, the pane runs the
    /// whole length of that edge, with the rest of the tab beside it.
    edge: Option<Edge>,
}

/// The middle half of each edge of the tab, a band this deep, is the drop for "along this
/// whole edge". Nearer a corner, or further in, the pointer is over a pane as before.
fn tab_edge(area: Bounds<Pixels>, at: Point<Pixels>, band: Pixels) -> Option<Edge> {
    if !area.contains(&at) { return None; }
    let x = f32::from(at.x - area.origin.x) / f32::from(area.size.width).max(1.);
    let y = f32::from(at.y - area.origin.y) / f32::from(area.size.height).max(1.);
    let (left, right) = (at.x - area.origin.x, area.origin.x + area.size.width - at.x);
    let (top, bottom) = (at.y - area.origin.y, area.origin.y + area.size.height - at.y);
    let mid = |v: f32| (0.25..=0.75).contains(&v);
    if mid(y) && left <= band { Some(Edge::Left) }
    else if mid(y) && right <= band { Some(Edge::Right) }
    else if mid(x) && top <= band { Some(Edge::Top) }
    else if mid(x) && bottom <= band { Some(Edge::Bottom) }
    else { None }
}

/// The part of the tab a pane dropped on `edge` takes.
fn edge_strip(mut b: Bounds<Pixels>, edge: &Edge) -> Bounds<Pixels> {
    match edge {
        Edge::Left => b.size.width = b.size.width * 0.33,
        Edge::Right => { let w = b.size.width * 0.33; b.origin.x += b.size.width - w; b.size.width = w; }
        Edge::Top => b.size.height = b.size.height * 0.33,
        Edge::Bottom => { let h = b.size.height * 0.33; b.origin.y += b.size.height - h; b.size.height = h; }
    }
    b
}

/// Where a tab a mod is dragging would land: "left", "right", "center" or null.
const ZONE: &str = "tabs.zone";
/// The shared value mods read while a pane is dragged off its tab.
pub(super) const OFFERED: &str = "tabs.drag";
/// How long a released offer stays readable, so a mod's own mouse-up handler finds it.
const OFFER_LINGERS: Duration = Duration::from_millis(1500);

fn offer(pane: &str, released: bool) -> Value {
    let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    json!({ "pane": pane, "at": at, "released": released })
}

/// The outer quarter of a pane chooses its nearest edge; the middle swaps.
fn drop_zone(bounds: Bounds<Pixels>, at: Point<Pixels>) -> Option<Option<Edge>> {
    if !bounds.contains(&at) || bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        return None;
    }
    let x = f32::from(at.x - bounds.origin.x) / f32::from(bounds.size.width);
    let y = f32::from(at.y - bounds.origin.y) / f32::from(bounds.size.height);
    let (distance, edge) = [(x, Edge::Left), (1. - x, Edge::Right), (y, Edge::Top), (1. - y, Edge::Bottom)]
        .into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    Some((distance < 0.25).then_some(edge))
}

/// The top row of a pane without a top header.
const STRIP: f32 = 18.;

fn top_strip(mut bounds: Bounds<Pixels>, row: f32, at: Point<Pixels>) -> bool {
    bounds.size.height = bounds.size.height.min(settings::z(row));
    bounds.contains(&at)
}

fn inherited_movable(root: &Node, id: &str) -> Option<bool> {
    root.path_to(id)?.iter().rev().find_map(|id| root.find(id)?.movable)
}

impl AppWindow {
    pub(super) fn pane_movable(&self, pane: &str) -> bool {
        let Some(tab) = self.model.active_tab() else { return false };
        if tab.zoomed.is_some() || tab.root.panes().len() < 2 || !tab.root.find(pane).is_some_and(Node::is_pane) {
            return false;
        }
        let owner = self.shown_chrome().visible_blocks().into_iter().find(|n| matches!(n.content(), Some(Content::Context { .. })));
        inherited_movable(&tab.root, pane)
            .or_else(|| owner.and_then(|n| inherited_movable(self.shown_chrome(), &n.id)))
            .unwrap_or(true)
    }

    pub(super) fn pane_grip(&self, pane: &str, header: Option<f32>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = header.unwrap_or(STRIP).max(STRIP);
        self.pane_grip_rows.borrow_mut().insert(pane.to_owned(), row);
        if !self.pane_movable(pane) { return None; }
        let dragging = self.pane_drag.as_ref().is_some_and(|d| d.pane == pane);
        if self.pane_grip_hover.as_deref() != Some(pane) && !dragging { return None; }
        let pane = pane.to_owned();
        Some(div().id(SharedString::from(format!("grip-{pane}")))
            .absolute().top(settings::z((row - 18.) / 2.)).left(relative(0.5)).ml(-settings::z(14.))
            .w(settings::z(28.)).h(settings::z(18.)).rounded(settings::z(4.))
            .bg(c("background").opacity(0.85))
            .hover(|s| s.bg(c("hover")))
            .flex().flex_col().items_center().justify_center().gap(settings::z(3.)).occlude()
            .group("pane-grip")
            .cursor(if dragging { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.pane_press(&pane, ev.position, cx);
                cx.stop_propagation();
            }))
            .children((0..2).map(|_| div().flex().gap(settings::z(3.)).children((0..3).map(|_| div().size(settings::z(2.)).rounded_full()
                .bg(if dragging { c("foreground") } else { c("dim") })
                .group_hover("pane-grip", |s| s.bg(c("foreground")))))))
            .into_any_element())
    }

    fn pane_hover(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let hovered = self.model.active_tab().and_then(|tab| {
            let bounds = self.bounds.borrow();
            let rows = self.pane_grip_rows.borrow();
            tab.shown().visible_blocks().into_iter().find_map(|n| {
                let b = bounds.get(&n.id)?;
                let row = rows.get(&n.id).copied().unwrap_or(STRIP);
                (self.pane_movable(&n.id) && top_strip(*b, row, at)).then(|| n.id.clone())
            })
        });
        if hovered != self.pane_grip_hover {
            self.pane_grip_hover = hovered;
            cx.notify();
        }
    }

    pub(super) fn pane_press(&mut self, pane: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.pane_movable(pane) {
            self.pane_drag = Some(PaneDrag {
                pane: pane.to_owned(), tab: self.model.active_tab().unwrap().id.clone(),
                down: at, moving: false, target: None, outside: false, edge: None,
            });
            cx.notify();
        }
    }

    fn pane_target(&self, at: Point<Pixels>) -> Option<(String, Option<Edge>)> {
        let d = self.pane_drag.as_ref()?;
        let tab = self.model.active_tab().filter(|t| t.id == d.tab && t.zoomed.is_none())?;
        let bounds = self.bounds.borrow();
        tab.shown().visible_blocks().into_iter().filter(|n| n.is_pane() && n.id != d.pane)
            .find_map(|n| Some((n.id.clone(), drop_zone(*bounds.get(&n.id)?, at)?)))
    }

    fn pane_move(&mut self, at: Point<Pixels>, pressed: bool, cx: &mut Context<Self>) {
        let Some(d) = self.pane_drag.as_mut() else { return };
        if !pressed {
            self.cancel_pane_drag(cx);
            return;
        }
        if !d.moving && (at.x - d.down.x).abs().max((at.y - d.down.y).abs()) < settings::z(4.) {
            return;
        }
        d.moving = true;
        let edge = self.tab_area().and_then(|area| tab_edge(area, at, settings::z(56.)));
        let target = if edge.is_some() { None } else { self.pane_target(at) };
        let outside = edge.is_none() && target.is_none() && !self.over_tab_panes(at);
        let d = self.pane_drag.as_mut().unwrap();
        d.target = target;
        d.edge = edge;
        if outside != d.outside {
            d.outside = outside;
            mods::set_shared(OFFERED.into(), if outside { offer(&d.pane, false) } else { Value::Null });
        }
        cx.notify();
    }

    /// Over any pane of the dragged pane's tab, its own included.
    fn over_tab_panes(&self, at: Point<Pixels>) -> bool {
        let Some(d) = self.pane_drag.as_ref() else { return false };
        let Some(tab) = self.model.active_tab().filter(|t| t.id == d.tab) else { return false };
        let bounds = self.bounds.borrow();
        tab.shown().visible_blocks().into_iter().any(|n| bounds.get(&n.id).is_some_and(|b| b.contains(&at)))
    }

    /// The area the tab in view's panes cover.
    fn tab_area(&self) -> Option<Bounds<Pixels>> {
        let tab = self.model.active_tab()?;
        let bounds = self.bounds.borrow();
        tab.shown().visible_blocks().into_iter().filter_map(|n| bounds.get(&n.id).copied()).reduce(|a, b| a.union(&b))
    }

    /// Follows a tab a mod is dragging: which part of the tab in view it is over. The
    /// shared value is `{ zone, at }` and is written only while the button is down, so the
    /// mod's own mouse-up handler still finds the place the tab was let go at.
    fn tab_hover(&mut self, at: Point<Pixels>, pressed: bool, cx: &mut Context<Self>) {
        let held = pressed && self.pane_drag.is_none()
            && mods::shared(OFFERED).is_some_and(|v| v.get("tab").is_some_and(Value::is_string));
        if !held {
            if self.tab_zone.take().is_some() { cx.notify(); }
            self.tab_held = false;
            return;
        }
        let zone = self.tab_area().and_then(|b| {
            let below = at.y >= b.origin.y && at.y <= b.origin.y + b.size.height;
            // Past the tab's right side (a side panel, a docked column) still means its right edge.
            if below && at.x > b.origin.x + b.size.width { return Some("right"); }
            if !b.contains(&at) { return None; }
            let x = f32::from(at.x - b.origin.x) / f32::from(b.size.width).max(1.);
            let y = f32::from(at.y - b.origin.y) / f32::from(b.size.height).max(1.);
            // Left and right take the outer quarters; top and bottom the outer fifths between them.
            Some(if x < 0.25 { "left" } else if x > 0.75 { "right" } else if y < 0.2 { "top" } else if y > 0.8 { "bottom" } else { "center" })
        });
        if zone != self.tab_zone || !self.tab_held {
            self.tab_zone = zone;
            self.tab_held = true;
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
            mods::set_shared(ZONE.into(), json!({ "zone": zone, "at": now }));
            cx.notify();
        }
    }

    /// Takes back an offer no mod took: called on pointer moves once nothing is dragged.
    fn expire_offer(&mut self) {
        if self.pane_offer.is_some_and(|since| since.elapsed() > OFFER_LINGERS) {
            self.pane_offer = None;
            mods::set_shared(OFFERED.into(), Value::Null);
        }
    }

    pub(super) fn cancel_pane_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.pane_drag.take() {
            if d.outside { mods::set_shared(OFFERED.into(), Value::Null); }
            cx.notify();
        }
    }

    fn pane_release(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let target = self.pane_target(at);
        let Some(d) = self.pane_drag.take() else { return false };
        if !d.moving {
            cx.notify();
            return true;
        }
        if d.outside {
            // Let go off the tab's panes: the release goes on to the mod under the pointer.
            mods::set_shared(OFFERED.into(), offer(&d.pane, true));
            self.pane_offer = Some(Instant::now());
            cx.defer_in(window, |this, window, cx| this.restore_focus(window, cx));
            cx.notify();
            return false;
        }
        if let Some(edge) = d.edge {
            if self.pane_movable(&d.pane) && self.model.edge_pane(&d.pane, edge) {
                self.sync(window, cx);
            }
            cx.defer_in(window, |this, window, cx| this.restore_focus(window, cx));
            cx.notify();
            return true;
        }
        if self.pane_movable(&d.pane)
            && let Some((target, edge)) = target
            && self.model.move_pane(&d.pane, &target, edge)
        {
            self.sync(window, cx);
        }
        cx.defer_in(window, |this, window, cx| this.restore_focus(window, cx));
        cx.notify();
        true
    }

    pub(super) fn pane_drag_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let preview = self.pane_drag.as_ref().and_then(|d| d.target.as_ref()).and_then(|(id, edge)| {
            let mut b = *self.bounds.borrow().get(id)?;
            match edge {
                Some(Edge::Left) => b.size.width /= 2.,
                Some(Edge::Right) => { b.size.width /= 2.; b.origin.x += b.size.width; }
                Some(Edge::Top) => b.size.height /= 2.,
                Some(Edge::Bottom) => { b.size.height /= 2.; b.origin.y += b.size.height; }
                None => {}
            }
            Some(div().absolute().left(b.origin.x).top(b.origin.y).w(b.size.width).h(b.size.height)
                .bg(c("accent").opacity(0.18)).border_2().border_color(c("accent")).into_any_element())
        });
        // A pane held at the middle of one of the tab's edges: the strip it would fill.
        let preview = preview.or_else(|| {
            let edge = self.pane_drag.as_ref()?.edge.as_ref()?;
            let b = edge_strip(self.tab_area()?, edge);
            Some(div().absolute().left(b.origin.x).top(b.origin.y).w(b.size.width).h(b.size.height)
                .bg(c("accent").opacity(0.18)).border_2().border_color(c("accent")).into_any_element())
        });
        // A tab in a mod's hand: the strip it would fill, or the whole tab for "beside the last pane".
        let preview = preview.or_else(|| {
            let zone = self.tab_zone?;
            let b = self.tab_area()?;
            let b = match zone {
                "left" => edge_strip(b, &Edge::Left),
                "right" => edge_strip(b, &Edge::Right),
                "top" => edge_strip(b, &Edge::Top),
                "bottom" => edge_strip(b, &Edge::Bottom),
                _ => b,
            };
            Some(div().absolute().left(b.origin.x).top(b.origin.y).w(b.size.width).h(b.size.height)
                .bg(c("accent").opacity(if zone == "center" { 0.08 } else { 0.18 })).border_2().border_color(c("accent")).into_any_element())
        });
        // A pane in hand off its tab: say where it can go, beside the pointer.
        let carried = self.pane_drag.as_ref().filter(|d| d.outside).map(|_| {
            let at = self.pointer;
            div().absolute().left(at.x + settings::z(14.)).top(at.y + settings::z(14.))
                .px(settings::z(8.)).py(settings::z(4.)).rounded(settings::z(6.))
                .bg(c("accent")).text_color(c("background")).text_size(settings::z(11.5))
                .child("Drop on a tab, the tab bar or a space").into_any_element()
        });
        let this = cx.entity().downgrade();
        div().id("pane-drag-layer").absolute().inset_0()
            .when(self.pane_drag.as_ref().is_some_and(|d| !d.outside), |d| d.occlude().cursor(CursorStyle::ClosedHand))
            .children(preview).children(carried).child(canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let t = this.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = t.update(cx, |this, cx| {
                            this.pane_hover(ev.position, cx);
                            if this.pane_drag.is_none() { this.expire_offer(); }
                            if this.pane_drag.as_ref().is_some_and(|d| d.outside) { this.pointer = ev.position; }
                            this.tab_hover(ev.position, ev.pressed_button == Some(MouseButton::Left), cx);
                            this.pane_move(ev.position, ev.pressed_button == Some(MouseButton::Left), cx);
                        });
                    }
                });
                let t = this.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && ev.button == MouseButton::Left
                        && t.update(cx, |this, cx| this.pane_release(ev.position, window, cx)).unwrap_or(false)
                    { cx.stop_propagation(); }
                });
            },
        ).absolute().size_full()).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{STRIP, drop_zone, inherited_movable, top_strip};
    use crate::layout::{Axis, Content, Edge, Node};
    use gpui::{Bounds, point, px, size};
    #[test]
    fn zones_are_relative_to_the_pane_and_outside_cancels() {
        let b = Bounds::new(point(px(100.), px(200.)), size(px(800.), px(400.)));
        for (x, y, expected) in [(500., 400., Some(None)), (110., 400., Some(Some(Edge::Left))),
            (890., 400., Some(Some(Edge::Right))), (500., 210., Some(Some(Edge::Top))),
            (500., 590., Some(Some(Edge::Bottom))), (99., 400., None)] {
            assert_eq!(drop_zone(b, point(px(x), px(y))), expected);
        }
    }
    #[test]
    fn the_middle_of_each_tab_edge_is_its_own_drop() {
        use super::tab_edge;
        let b = Bounds::new(point(px(100.), px(200.)), size(px(800.), px(400.)));
        let band = px(56.);
        for (x, y, expected) in [(110., 400., Some(Edge::Left)), (890., 400., Some(Edge::Right)),
            (500., 210., Some(Edge::Top)), (500., 590., Some(Edge::Bottom)),
            // A corner, the middle, and just past the band are a pane's as before.
            (110., 210., None), (500., 400., None), (160., 400., None), (99., 400., None)] {
            assert_eq!(tab_edge(b, point(px(x), px(y)), band), expected, "at {x},{y}");
        }
    }
    #[test]
    fn hover_strip_is_only_the_panes_top_edge() {
        let b = Bounds::new(point(px(100.), px(200.)), size(px(800.), px(400.)));
        assert!(top_strip(b, STRIP, point(px(110.), px(201.))));
        assert!(!top_strip(b, STRIP, point(px(110.), px(250.))));
        assert!(!top_strip(b, STRIP, point(px(99.), px(201.))));
        assert!(!top_strip(b, STRIP, point(px(500.), px(199.))));
        // A 40px top header is the whole row.
        assert!(top_strip(b, 40., point(px(110.), px(235.))));
        assert!(!top_strip(b, 40., point(px(110.), px(245.))));
    }
    #[test]
    fn movable_uses_the_nearest_explicit_ancestor() {
        let mut root = Node::container("root", Axis::Row, vec![Node::container("inner", Axis::Column,
            vec![Node::block("pane", Content::Terminal { terminal: "t1".into() })])]);
        assert_eq!(inherited_movable(&root, "pane"), None);
        root.movable = Some(false);
        assert_eq!(inherited_movable(&root, "pane"), Some(false));
        root.find_mut("inner").unwrap().movable = Some(true);
        assert_eq!(inherited_movable(&root, "pane"), Some(true));
    }
}
