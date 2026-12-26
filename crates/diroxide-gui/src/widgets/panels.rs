//! The two panels in the `layout` setting's arrangement: side by side
//! (the default, as in every orthodox manager), stacked (one above the
//! other, each row at full width: the fallback for a screen reader's
//! line and a 40-cell display), or single (the active panel alone; the
//! other is stashed, out of the drawing and the tree, until Tab). Each
//! panel is its sort buttons above its list box.
//!
//! The folder tree's list box (alpha 6, lane TW) sits at the panels'
//! left in a column of `tree.width` cells while Folder tree is on, its
//! node first. In single, or when the panels would keep fewer than 40
//! cells beside it, it takes the active panel's place while it has the
//! focus and is stashed otherwise; off, it is stashed.

use diroxide_app::config::Layout;
use diroxide_core::Side;
use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NewWidget, NoAction, PaintCtx, PropertiesRef,
    RegisterCtx, Widget, WidgetMut, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Rect, Size};
use masonry::layout::{LenReq, Length};

use super::buttons::ButtonRow;
use super::panel::{PanelBox, TreeBox};
use crate::model::{TREE_GAP_PX, tree_column_width};

/// The gap between the panels, in logical pixels.
const GAP: f64 = 6.0;
/// The sort buttons' height.
const SORT_HEIGHT: f64 = 32.0;

/// One panel: its sort buttons and its list box.
struct PanelPods {
    sort: WidgetPod<ButtonRow>,
    list: WidgetPod<PanelBox>,
}

/// How the folder tree's list box is shown (alpha 6, lane TW).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TreeShown {
    /// Folder tree is on.
    pub on: bool,
    /// The tree has the focus (`App::in_tree`).
    pub focused: bool,
    /// Its column's width in cells (`App::tree_width`).
    pub cells: u16,
}

/// The two panels, and the folder tree's list box at their left.
pub struct Panels {
    tree: WidgetPod<TreeBox>,
    left: PanelPods,
    right: PanelPods,
    layout: Layout,
    active: Side,
    shown: TreeShown,
}

impl Panels {
    /// The panels, each its sort buttons and its list box, in `layout`,
    /// `active` the one shown alone in single; the folder tree's list box
    /// `tree`, stashed while Folder tree is off.
    pub fn new(
        tree: NewWidget<TreeBox>,
        left: (NewWidget<ButtonRow>, NewWidget<PanelBox>),
        right: (NewWidget<ButtonRow>, NewWidget<PanelBox>),
        layout: Layout,
        active: Side,
        shown: TreeShown,
    ) -> Self {
        let side = |(sort, list): (NewWidget<ButtonRow>, NewWidget<PanelBox>)| PanelPods {
            sort: sort.to_pod(),
            list: list.to_pod(),
        };
        Self {
            tree: tree.to_pod(),
            left: side(left),
            right: side(right),
            layout,
            active,
            shown,
        }
    }

    /// The arrangement.
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Arranges the panels in `layout`, with `active` shown in single,
    /// and the tree as `shown` says.
    pub fn arrange(this: &mut WidgetMut<'_, Self>, layout: Layout, active: Side, shown: TreeShown) {
        if this.widget.layout == layout
            && this.widget.active == active
            && this.widget.shown == shown
        {
            return;
        }
        this.widget.layout = layout;
        this.widget.active = active;
        this.widget.shown = shown;
        this.ctx.request_layout();
    }

    /// Puts another box in the folder tree's place: a list where a
    /// system's tree was, or the other way. A new widget has a new node,
    /// so no node a screen reader holds changes its role under it.
    pub fn replace_tree(this: &mut WidgetMut<'_, Self>, tree: NewWidget<TreeBox>) {
        let old = std::mem::replace(&mut this.widget.tree, tree.to_pod());
        this.ctx.remove_child(old);
        this.ctx.children_changed();
        this.ctx.request_layout();
        this.ctx.request_accessibility_update();
    }
}

/// Lays out one panel in `area`: the sort buttons on top, the list box
/// under them.
fn place(ctx: &mut LayoutCtx<'_>, side: &mut PanelPods, area: Rect) {
    let sort_h = SORT_HEIGHT.min(area.height());
    ctx.run_layout(&mut side.sort, Size::new(area.width(), sort_h));
    ctx.place_child(&mut side.sort, Point::new(area.x0, area.y0));
    let list_h = (area.height() - sort_h).max(0.0);
    ctx.run_layout(&mut side.list, Size::new(area.width(), list_h));
    ctx.place_child(&mut side.list, Point::new(area.x0, area.y0 + sort_h));
}

/// A side's area in `size` in `layout`: half each way side by side,
/// half each way stacked, the whole in single.
fn active_area(layout: Layout, side: Side, size: Size) -> Rect {
    match (layout, side) {
        (Layout::SideBySide, _) => {
            let w = ((size.width - GAP) / 2.0).max(0.0);
            match side {
                Side::Left => Rect::new(0.0, 0.0, w, size.height),
                Side::Right => Rect::new(w + GAP, 0.0, w + GAP + w, size.height),
            }
        }
        (Layout::Stacked, _) => {
            let h = ((size.height - GAP) / 2.0).max(0.0);
            match side {
                Side::Left => Rect::new(0.0, 0.0, size.width, h),
                Side::Right => Rect::new(0.0, h + GAP, size.width, h + GAP + h),
            }
        }
        (Layout::Single, _) => size.to_rect(),
    }
}

fn stash(ctx: &mut LayoutCtx<'_>, side: &mut PanelPods, stashed: bool) {
    ctx.set_stashed(&mut side.sort, stashed);
    ctx.set_stashed(&mut side.list, stashed);
}

impl Widget for Panels {
    type Action = NoAction;

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        // The tree's node comes before the left panel's (the lead's
        // ruling): a screen reader's browse order is tree, left, right.
        ctx.register_child(&mut self.tree);
        for side in [&mut self.left, &mut self.right] {
            ctx.register_child(&mut side.sort);
            ctx.register_child(&mut side.list);
        }
    }

    fn measure(
        &mut self,
        _ctx: &mut MeasureCtx<'_>,
        _props: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        _cross: Option<Length>,
    ) -> Length {
        match (axis, len_req) {
            (_, LenReq::FitContent(space)) => space,
            (Axis::Horizontal, _) => Length::px(640.0),
            (Axis::Vertical, _) => Length::px(400.0),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _props: &PropertiesRef<'_>, size: Size) {
        // In single the other panel is stashed: not drawn, not in the
        // tree, and not laid out.
        let single = self.layout == Layout::Single;
        let shown = self.shown;
        let column = if shown.on {
            tree_column_width(size.width, shown.cells, single)
        } else {
            None
        };
        // With no room for its column (single, or a narrow window) the
        // tree takes the active panel's place while it has the focus, and
        // is out of the tree otherwise; off, it is stashed.
        let in_place = shown.on && column.is_none() && shown.focused;
        ctx.set_stashed(&mut self.tree, column.is_none() && !in_place);
        let hide =
            |side: Side| (single && self.active != side) || (in_place && self.active == side);
        let (hide_left, hide_right) = (hide(Side::Left), hide(Side::Right));
        stash(ctx, &mut self.left, hide_left);
        stash(ctx, &mut self.right, hide_right);
        let mut size = size;
        let mut x0 = 0.0;
        if let Some(width) = column {
            ctx.run_layout(&mut self.tree, Size::new(width, size.height));
            ctx.place_child(&mut self.tree, Point::new(0.0, 0.0));
            x0 = width + TREE_GAP_PX;
            size.width = (size.width - x0).max(0.0);
        }
        if in_place {
            let area = active_area(self.layout, self.active, size);
            ctx.run_layout(&mut self.tree, area.size());
            ctx.place_child(&mut self.tree, area.origin());
            for (side, hidden) in [(Side::Left, hide_left), (Side::Right, hide_right)] {
                if hidden {
                    continue;
                }
                let pods = match side {
                    Side::Left => &mut self.left,
                    Side::Right => &mut self.right,
                };
                place(ctx, pods, active_area(self.layout, side, size));
            }
            return;
        }
        let shift = masonry::kurbo::Vec2::new(x0, 0.0);
        for (side, hidden) in [(Side::Left, hide_left), (Side::Right, hide_right)] {
            if hidden {
                continue;
            }
            let pods = match side {
                Side::Left => &mut self.left,
                Side::Right => &mut self.right,
            };
            place(ctx, pods, active_area(self.layout, side, size) + shift);
        }
    }

    fn paint(&mut self, _ctx: &mut PaintCtx<'_>, _props: &PropertiesRef<'_>, _p: &mut Painter<'_>) {
    }

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(
        &mut self,
        _ctx: &mut AccessCtx<'_>,
        _props: &PropertiesRef<'_>,
        _node: &mut Node,
    ) {
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[
            self.tree.id(),
            self.left.sort.id(),
            self.left.list.id(),
            self.right.sort.id(),
            self.right.list.id(),
        ])
    }
}
