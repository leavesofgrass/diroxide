//! A panel: one focusable AccessKit list box whose options are the rows
//! the app shows in it ([`PanelView`]), as ADR-0007 decides.
//!
//! - The list box is named by its panel ("Left panel, Documents"); its
//!   header, the title line for the active panel, is drawn above the
//!   rows and is not a second node.
//! - Each row in the window is an option node (not a widget) named by the
//!   row's label and details, with its absolute position; the list
//!   carries the real number of rows and is multiselectable; a marked row
//!   is selected, an unavailable one disabled (on macOS both stay in the
//!   name; see [`crate::model::states_in_name`]).
//! - The focused row is the list's active descendant, so a screen reader
//!   follows the focus with no announcement of its own (textweaver's
//!   ADR-0027).
//! - The list clears the clip flag Masonry sets for its painting, or
//!   AccessKit's filter would leave out the options scrolled out of view
//!   (textweaver's ADR-0028).
//! - Option node ids come from a pool keyed by the row's id, so a row
//!   keeps its node while it stays in the window; another list (another
//!   place) starts the pool again, so its first row is a new node and is
//!   said. Masonry's `VirtualScroll` is not used: its accessibility is
//!   not designed yet (R26 section 5).
//! - Keys are the app's: the list takes the focus and leaves every key to
//!   the window's root, which hands it to the app. A click focuses the
//!   panel and its row; a double click opens the row; the wheel scrolls.
//!   A screen reader's Focus, Click or ScrollIntoView on an option moves
//!   the app's focus to that row.
//!
//! The folder tree's box can instead be the system's tree (alpha 7, lane
//! TR1: `tree.roles = tree`, on Windows), when its view has
//! [`PanelView::items`]: the drawing is the same, and the nodes are a tree
//! whose items carry their level, their place among their siblings and
//! their open or closed state as values, an open folder's items in a
//! group that carries how many there are. A box never changes between the
//! two: the driver puts a new one in its place (`Panels::replace_tree`).
//!
//! Adapted from textweaver's `crates/textweaver-xilem/src/dialog.rs`,
//! `ChoiceList` (the owner's own project).

use std::any::TypeId;
use std::collections::HashMap;

use diroxide_core::Side;
use diroxide_theme::PanelRole;
use masonry::accesskit::{Action, Node, NodeId, Rect as NodeRect, Role};
use masonry::core::{
    AccessCtx, AccessEvent, BrushIndex, ChildrenIds, EventCtx, LayoutCtx, MeasureCtx, PaintCtx,
    PointerButtonEvent, PointerEvent, PointerScrollEvent, PropertiesMut, PropertiesRef,
    RegisterCtx, Update, UpdateCtx, Widget, WidgetMut, render_text,
};
use masonry::dpi::{LogicalPosition, PhysicalPosition};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, Rect, Size, Stroke, Vec2};
use masonry::layout::{LenReq, Length};
use masonry::parley::Layout;

use super::paint;
use crate::model::{ItemView, PanelView};

/// What a panel tells the driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelAction {
    /// The panel took the keyboard focus (a click, a screen reader's
    /// focus): the app makes it the active panel.
    Focused(Side),
    /// How many rows the panel shows now: Page Up and Page Down move this
    /// many, and the window of nodes is built around them.
    Page(Side, usize),
    /// The wheel scrolled the rows; the first row drawn is now this one.
    Scrolled(Side, usize),
    /// A click, or a screen reader's action, put the focus on the row
    /// with this id.
    FocusRow(Side, String),
    /// A double click opened the row with this id.
    Open(Side, String),
}

/// What the folder tree's list box tells the driver (alpha 6, lane TW):
/// a panel's actions with no side, since the tree is no panel. A panel's
/// own actions are unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeAction {
    /// The tree's list took the keyboard focus by a click or a screen
    /// reader, not by the driver.
    Focused,
    /// How many rows the tree shows now.
    Page(usize),
    /// The wheel scrolled the tree; the first row drawn is now this one.
    Scrolled(usize),
    /// A click, or a screen reader's Focus or Click, on the row with this
    /// id (the folder's full place).
    FocusRow(String),
    /// A double click on the focused row with this id.
    Open(String),
    /// A screen reader's Expand on the tree item with this id; the focus
    /// does not move.
    Expand(String),
    /// A screen reader's Collapse on the tree item with this id.
    Collapse(String),
}

impl From<PanelAction> for TreeAction {
    fn from(action: PanelAction) -> Self {
        match action {
            PanelAction::Focused(_) => Self::Focused,
            PanelAction::Page(_, rows) => Self::Page(rows),
            PanelAction::Scrolled(_, top) => Self::Scrolled(top),
            PanelAction::FocusRow(_, id) => Self::FocusRow(id),
            PanelAction::Open(_, id) => Self::Open(id),
        }
    }
}

/// What a list box is, for the actions it sends: a panel's
/// ([`PanelKind`], [`PanelAction`]) or the folder tree's ([`TreeKind`],
/// [`TreeAction`]). The drawing and the accessibility are the same.
pub trait ListKind: 'static {
    /// The action the list box sends.
    type Action: std::fmt::Debug + Send + 'static;
    /// A panel's action as this kind's.
    fn action(action: PanelAction) -> Self::Action;
    /// A screen reader's Expand (`open`) or Collapse on the row with this
    /// id; `None` for a list whose rows have neither.
    fn set_open(id: String, open: bool) -> Option<Self::Action> {
        let _ = (id, open);
        None
    }
}

/// A panel's list box.
#[derive(Debug)]
pub struct PanelKind;

impl ListKind for PanelKind {
    type Action = PanelAction;
    fn action(action: PanelAction) -> PanelAction {
        action
    }
}

/// The folder tree's list box.
#[derive(Debug)]
pub struct TreeKind;

impl ListKind for TreeKind {
    type Action = TreeAction;
    fn action(action: PanelAction) -> TreeAction {
        TreeAction::from(action)
    }
    fn set_open(id: String, open: bool) -> Option<TreeAction> {
        Some(if open {
            TreeAction::Expand(id)
        } else {
            TreeAction::Collapse(id)
        })
    }
}

/// The folder tree's list box: a panel's list box that sends
/// [`TreeAction`]s, in a slot of its own.
pub type TreeBox = PanelBox<TreeKind>;

/// How far one step of a row's indent moves it, in logical pixels: two
/// cells of the row font, as the terminal indents a tree's row.
pub const INDENT_STEP: f64 = 2.0 * crate::model::TREE_CELL_PX;

/// The pool of option node ids, keyed by the rows' ids.
#[derive(Debug, Default)]
struct NodePool {
    generation: u64,
    ids: HashMap<String, NodeId>,
}

impl NodePool {
    /// The node id of a row, made when the row first enters the window.
    fn id(&mut self, row: &str) -> NodeId {
        *self
            .ids
            .entry(row.to_owned())
            .or_insert_with(AccessCtx::next_node_id)
    }

    /// Starts again for another list, and forgets rows long gone from
    /// the window, so the pool stays near the window's size.
    fn keep(&mut self, generation: u64, window: &[String]) {
        if generation != self.generation {
            self.generation = generation;
            self.ids.clear();
            return;
        }
        if self.ids.len() > window.len().max(64) * 4 {
            self.ids.retain(|id, _| window.contains(id));
        }
    }
}

/// The row height in logical pixels.
pub const ROW_HEIGHT: f64 = 28.0;
/// The header's height.
pub const HEADER_HEIGHT: f64 = 30.0;
const PAD: f64 = 8.0;

/// A panel's list box, or with [`TreeKind`] the folder tree's.
pub struct PanelBox<K: ListKind = PanelKind> {
    kind: std::marker::PhantomData<fn() -> K>,
    view: PanelView,
    focused: bool,
    visible: usize,
    width: f64,
    header: Option<Layout<BrushIndex>>,
    /// Whether the header was laid out for the active panel (bold).
    header_active: bool,
    /// The drawn rows' layouts, by absolute index, with their text, role
    /// and mark (a role's attributes shape the layout: bold folders).
    rows: HashMap<usize, (String, PanelRole, bool, Layout<BrushIndex>)>,
    empty: Option<Layout<BrushIndex>>,
    pool: NodePool,
    /// The nodes of the open folders' groups, by the folders' ids (a
    /// system's tree only).
    groups: NodePool,
    /// The empty list's one node.
    empty_id: Option<NodeId>,
    /// The page last told to the driver.
    told_page: usize,
}

impl<K: ListKind> PanelBox<K> {
    /// A panel (or the tree) showing `view`.
    pub fn new(view: PanelView) -> Self {
        Self {
            kind: std::marker::PhantomData,
            view,
            focused: false,
            visible: 0,
            width: 0.0,
            header: None,
            header_active: false,
            rows: HashMap::new(),
            empty: None,
            pool: NodePool::default(),
            groups: NodePool::default(),
            empty_id: None,
            told_page: 0,
        }
    }

    /// What the panel shows.
    pub fn view(&self) -> &PanelView {
        &self.view
    }

    /// How many rows fit, from the last layout.
    pub fn visible_rows(&self) -> usize {
        self.visible
    }

    /// Whether the list has the keyboard focus.
    pub fn has_focus(&self) -> bool {
        self.focused
    }

    /// The node id the focused row has (the active descendant), once the
    /// tree was built.
    pub fn focused_node(&self) -> Option<NodeId> {
        let row = self.view.focused()?;
        self.pool.ids.get(&row.id).copied()
    }

    /// Shows `view`: a new window of rows, the focus, the header.
    pub fn set_view(this: &mut WidgetMut<'_, Self>, view: PanelView) {
        if this.widget.view == view {
            return;
        }
        let relayout = this.widget.view.header != view.header
            || this.widget.view.active != view.active
            || this.widget.view.top != view.top
            || this.widget.view.generation != view.generation
            || this.widget.view.rows != view.rows
            || this.widget.view.empty != view.empty;
        if this.widget.view.header != view.header || this.widget.view.active != view.active {
            this.widget.header = None;
        }
        // The list's own name and description (a tab's words, the
        // columns) change no drawing, but the tree must say them.
        // A tree item's values can change with nothing drawn changed.
        let renamed = this.widget.view.name != view.name
            || this.widget.view.columns != view.columns
            || this.widget.view.items != view.items;
        this.widget.view = view;
        if relayout {
            this.ctx.request_layout();
        }
        if renamed {
            this.ctx.request_accessibility_update();
        }
        this.ctx.request_render();
    }

    /// The row a node stands for.
    fn row_of(&self, node: NodeId) -> Option<String> {
        self.pool
            .ids
            .iter()
            .find(|(_, id)| **id == node)
            .map(|(row, _)| row.clone())
    }

    /// Where a row's node is, counted from the list's start; a row
    /// scrolled off has its place above or below the box.
    fn row_bounds(&self, index: usize) -> NodeRect {
        let y = HEADER_HEIGHT + (index as f64 - self.view.top as f64) * ROW_HEIGHT;
        NodeRect::new(0.0, y, self.width, y + ROW_HEIGHT)
    }

    /// The nodes of a system's tree, pushed into the update: gives the top
    /// items' ids. `items` are in the tree's order, each after the folder
    /// it is in ([`diroxide_app::App::tree_items`]).
    fn item_nodes(&mut self, ctx: &mut AccessCtx<'_>, items: &[ItemView]) -> Vec<NodeId> {
        let ids: Vec<String> = items.iter().map(|i| i.item.id.clone()).collect();
        self.pool.keep(self.view.generation, &ids);
        self.groups.keep(self.view.generation, &ids);
        let mut top = Vec::new();
        let mut inside: HashMap<&str, Vec<(NodeId, NodeRect)>> = HashMap::new();
        for view in items {
            let node = self.pool.id(&view.item.id);
            match view.item.parent.as_deref() {
                Some(parent) => inside
                    .entry(parent)
                    .or_default()
                    .push((node, self.row_bounds(view.item.index))),
                None => top.push(node),
            }
        }
        for ItemView { name, item } in items {
            let mut node = Node::new(Role::TreeItem);
            node.set_label(name.as_str());
            // AccessKit's level and position are zero-based; the Windows
            // adapter adds one to both. How many siblings there are is
            // read from what holds the item: the tree, or a group.
            node.set_level(item.level.saturating_sub(1));
            node.set_position_in_set(item.position);
            node.add_action(Action::Focus);
            node.add_action(Action::Click);
            node.add_action(Action::ScrollIntoView);
            if let Some(expanded) = item.expanded {
                node.set_expanded(expanded);
                node.add_action(if expanded {
                    Action::Collapse
                } else {
                    Action::Expand
                });
            }
            node.set_bounds(self.row_bounds(item.index));
            if let Some(children) = inside.remove(item.id.as_str()) {
                let mut group = Node::new(Role::Group);
                group.set_size_of_set(item.folders);
                if let Some(bounds) = children.iter().map(|(_, b)| *b).reduce(|a, b| a.union(b)) {
                    group.set_bounds(bounds);
                }
                group.set_children(children.iter().map(|(id, _)| *id).collect::<Vec<_>>());
                let id = self.groups.id(&item.id);
                ctx.tree_update().nodes.push((id, group));
                node.set_children(vec![id]);
            }
            let id = self.pool.id(&item.id);
            ctx.tree_update().nodes.push((id, node));
        }
        top
    }

    fn row_at(&self, y: f64) -> Option<usize> {
        let y = y - HEADER_HEIGHT;
        if y < 0.0 {
            return None;
        }
        let index = self.view.top + (y / ROW_HEIGHT) as usize;
        (index < self.view.total).then_some(index)
    }
}

impl<K: ListKind> Widget for PanelBox<K> {
    type Action = K::Action;

    fn accepts_focus(&self) -> bool {
        true
    }

    fn register_children(&mut self, _ctx: &mut RegisterCtx<'_>) {}

    fn property_changed(&mut self, ctx: &mut UpdateCtx<'_>, property_type: TypeId) {
        // Another theme: the rows' shapes may change too (bold, italic).
        if paint::is_colors(property_type) {
            self.rows.clear();
            self.header = None;
            ctx.request_layout();
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _props: &mut PropertiesMut<'_>, event: &Update) {
        if let Update::FocusChanged(focused) = event {
            self.focused = *focused;
            if *focused {
                ctx.submit_action::<K::Action>(K::action(PanelAction::Focused(self.view.side)));
            }
            ctx.request_render();
        }
    }

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _props: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Down(PointerButtonEvent { state, .. }) => {
                ctx.request_focus();
                let local = ctx.local_position(state.position);
                if let Some(index) = self.row_at(local.y)
                    && let Some(row) = self.view.row(index)
                {
                    let id = row.id.clone();
                    let side = self.view.side;
                    if state.count >= 2 && self.view.focus == Some(index) {
                        ctx.submit_action::<K::Action>(K::action(PanelAction::Open(side, id)));
                    } else {
                        ctx.submit_action::<K::Action>(K::action(PanelAction::FocusRow(side, id)));
                    }
                }
                ctx.set_handled();
            }
            PointerEvent::Scroll(PointerScrollEvent { delta, .. }) => {
                let scale = ctx.scale_factor();
                let pixels = delta.to_pixel_delta(
                    PhysicalPosition::new(ROW_HEIGHT * scale, ROW_HEIGHT * scale),
                    PhysicalPosition::new(ROW_HEIGHT * 8.0 * scale, ROW_HEIGHT * 8.0 * scale),
                );
                let LogicalPosition { y, .. } = pixels.to_logical::<f64>(scale);
                let rows = (-y / ROW_HEIGHT).round() as isize;
                let max_top = self.view.total.saturating_sub(self.visible.max(1));
                let top = (self.view.top as isize + rows).clamp(0, max_top as isize) as usize;
                if top != self.view.top {
                    ctx.submit_action::<K::Action>(K::action(PanelAction::Scrolled(
                        self.view.side,
                        top,
                    )));
                }
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn on_access_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _props: &mut PropertiesMut<'_>,
        event: &AccessEvent,
    ) {
        if let Action::Expand | Action::Collapse = event.action {
            // The focus does not move: no focus is asked for here.
            let open = event.action == Action::Expand;
            if let Some(row) = event.node.and_then(|node| self.row_of(node))
                && let Some(action) = K::set_open(row, open)
            {
                ctx.submit_action::<K::Action>(action);
                ctx.set_handled();
            }
            return;
        }
        if !matches!(
            event.action,
            Action::Focus | Action::Click | Action::ScrollIntoView
        ) {
            return;
        }
        let Some(node) = event.node else {
            if event.action == Action::Focus {
                ctx.request_focus();
                ctx.set_handled();
            }
            return;
        };
        if let Some(row) = self.row_of(node) {
            ctx.request_focus();
            ctx.submit_action::<K::Action>(K::action(PanelAction::FocusRow(self.view.side, row)));
            ctx.set_handled();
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
            (Axis::Horizontal, _) => Length::px(320.0),
            (Axis::Vertical, _) => Length::px(HEADER_HEIGHT + ROW_HEIGHT * 12.0),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, props: &PropertiesRef<'_>, size: Size) {
        let palette = paint::palette_of(props, ctx.property_cache());
        let visible = (((size.height - HEADER_HEIGHT) / ROW_HEIGHT).floor() as usize).max(1);
        self.visible = visible;
        if visible != self.told_page {
            self.told_page = visible;
            ctx.submit_action::<K::Action>(K::action(PanelAction::Page(self.view.side, visible)));
        }
        if (size.width - self.width).abs() > 0.5 {
            self.width = size.width;
        }
        if self.header.is_none() {
            let role = if self.view.active {
                PanelRole::ActiveTitle
            } else {
                PanelRole::InactiveTitle
            };
            self.header_active = self.view.active;
            self.header = Some(paint::styled_layout(
                ctx,
                &self.view.header,
                paint::TEXT_SIZE,
                palette.look(role).attrs,
            ));
        }
        let first = self.view.top;
        let last = (first + visible + 1).min(self.view.total);
        self.rows.retain(|index, _| (first..last).contains(index));
        for index in first..last {
            let Some(row) = self.view.row(index) else {
                continue;
            };
            let fresh = self
                .rows
                .get(&index)
                .is_some_and(|(text, role, marked, _)| {
                    *text == row.text && *role == row.role && *marked == row.selected
                });
            if !fresh {
                let text = row.text.clone();
                let mut attrs = palette.look(row.role).attrs;
                if row.selected {
                    attrs = attrs.with(palette.look(PanelRole::MarkedRow).attrs);
                }
                let layout = paint::styled_layout(ctx, &text, paint::TEXT_SIZE, attrs);
                self.rows
                    .insert(index, (text, row.role, row.selected, layout));
            }
        }
        self.empty = (self.view.total == 0)
            .then(|| paint::line_layout(ctx, &self.view.empty, paint::TEXT_SIZE, false));
        ctx.set_clip_path(size.to_rect());
    }

    fn paint(
        &mut self,
        ctx: &mut PaintCtx<'_>,
        props: &PropertiesRef<'_>,
        painter: &mut Painter<'_>,
    ) {
        let palette = paint::palette_of(props, ctx.property_cache());
        let size = ctx.content_box().size();
        painter
            .fill(size.to_rect(), paint::color(palette.page))
            .draw();
        // The header: the active panel's in the active title's band, the
        // other's in the inactive title's color on the page.
        let title = palette.look(if self.header_active {
            PanelRole::ActiveTitle
        } else {
            PanelRole::InactiveTitle
        });
        if title.bg != palette.page {
            painter
                .fill(
                    Rect::new(0.0, 0.0, size.width, HEADER_HEIGHT - 3.0),
                    paint::color(title.bg),
                )
                .draw();
        }
        if let Some(header) = &self.header {
            let y = (HEADER_HEIGHT - 3.0 - f64::from(header.height())) / 2.0;
            render_text(
                painter,
                Affine::translate(Vec2::new(PAD, y.max(0.0))),
                header,
                &[paint::color(title.fg).into()],
                true,
            );
        }
        // A line under the header, so the rows read as the header's.
        painter
            .fill(
                Rect::new(
                    PAD,
                    HEADER_HEIGHT - 2.0,
                    size.width - PAD,
                    HEADER_HEIGHT - 1.0,
                ),
                paint::color(palette.look(PanelRole::InactiveTitle).fg),
            )
            .draw();
        if let Some(empty) = &self.empty {
            let y = HEADER_HEIGHT + (ROW_HEIGHT - f64::from(empty.height())) / 2.0;
            render_text(
                painter,
                Affine::translate(Vec2::new(PAD, y)),
                empty,
                &[paint::color(palette.text).into()],
                true,
            );
        }
        let first = self.view.top;
        let last = (first + self.visible + 1).min(self.view.total);
        for index in first..last {
            let Some(row) = self.view.row(index) else {
                continue;
            };
            let y = HEADER_HEIGHT + (index - first) as f64 * ROW_HEIGHT;
            let bar = Rect::new(2.0, y + 1.0, size.width - 2.0, y + ROW_HEIGHT - 1.0);
            let focused = self.view.focus == Some(index);
            // The row's own look: unavailable, marked (its band), or what
            // it is (a folder, a link); the focused row in the active
            // panel takes the focus band.
            let look = if row.selected {
                palette.look(PanelRole::MarkedRow)
            } else {
                palette.look(row.role)
            };
            // A file group the theme maps to a role draws a plain file's
            // or an archive's text in that role's color (`[group-colors]`);
            // a marked row keeps its band's.
            let fg = match row.group_color() {
                Some(group) if !row.selected => palette.group_color(group),
                _ => look.fg,
            };
            let mut color = if row.enabled { fg } else { palette.dim };
            if row.enabled && look.bg != palette.page {
                painter.fill(bar, paint::color(look.bg)).draw();
            }
            let filled = focused && self.view.active;
            if filled {
                let band = palette.look(PanelRole::FocusedRow);
                painter.fill(bar, paint::color(band.bg)).draw();
                color = band.fg;
            }
            if focused {
                // The outline, in both panels: the focus's shape.
                paint::outline(painter, bar, &palette, filled);
            }
            if let Some((_, _, _, layout)) = self.rows.get(&index) {
                let ty = y + (ROW_HEIGHT - f64::from(layout.height())) / 2.0;
                render_text(
                    painter,
                    // A tree's row indented by its level, for the eye
                    // only, never more than half the list's width.
                    Affine::translate(Vec2::new(
                        PAD + (row.indent as f64 * INDENT_STEP).min(size.width / 2.0),
                        ty,
                    )),
                    layout,
                    &[paint::color(color).into()],
                    true,
                );
            }
        }
        if self.focused {
            // The ring of the panel with the keyboard focus.
            painter
                .stroke(
                    size.to_rect().inset(-1.5),
                    &Stroke::new(3.0),
                    paint::color(palette.ring),
                )
                .draw();
        }
    }

    fn accessibility_role(&self) -> Role {
        // Fixed for the box's life (the module comment).
        if self.view.items.is_some() {
            Role::Tree
        } else {
            Role::ListBox
        }
    }

    fn accessibility(
        &mut self,
        ctx: &mut AccessCtx<'_>,
        _props: &PropertiesRef<'_>,
        node: &mut Node,
    ) {
        node.set_label(self.view.name.as_str());
        // The columns as a header in words, said after the list's name.
        if !self.view.columns.is_empty() {
            node.set_description(self.view.columns.as_str());
        }
        // The painting is clipped, but every option in the window is a
        // node with its own bounds, so the list does not claim to clip
        // them (textweaver's ADR-0028: options vanish from the tree
        // otherwise).
        node.clear_clips_children();
        let mut children;
        if let Some(items) = self.view.items.take() {
            children = self.item_nodes(ctx, &items);
            node.set_size_of_set(children.len());
            self.view.items = Some(items);
        } else {
            if self.view.several {
                node.set_multiselectable();
            }
            node.set_size_of_set(self.view.total);
            let window: Vec<String> = self.view.rows.iter().map(|r| r.id.clone()).collect();
            self.pool.keep(self.view.generation, &window);
            let in_name = crate::model::states_in_name();
            children = Vec::with_capacity(self.view.rows.len().max(1));
            for (offset, row) in self.view.rows.iter().enumerate() {
                let index = self.view.first + offset;
                let id = self.pool.id(&row.id);
                let mut option = Node::new(Role::ListBoxOption);
                option.set_label(row.name.as_str());
                if !in_name {
                    if row.selected {
                        option.set_selected(true);
                    }
                    if !row.enabled {
                        option.set_disabled();
                    }
                }
                // AccessKit's position is zero-based; the adapters add one.
                option.set_position_in_set(index);
                option.add_action(Action::Focus);
                option.add_action(Action::Click);
                option.add_action(Action::ScrollIntoView);
                option.set_bounds(self.row_bounds(index));
                ctx.tree_update().nodes.push((id, option));
                children.push(id);
            }
        }
        if self.view.total == 0 {
            // An empty list has one line that says why ("Empty folder",
            // "Reading folder"), focused as the terminal's cursor is on
            // it; it is not an option, so it is not counted.
            let id = *self.empty_id.get_or_insert_with(AccessCtx::next_node_id);
            let mut line = Node::new(Role::Label);
            line.set_value(self.view.empty.as_str());
            line.set_bounds(NodeRect::new(
                0.0,
                HEADER_HEIGHT,
                self.width,
                HEADER_HEIGHT + ROW_HEIGHT,
            ));
            ctx.tree_update().nodes.push((id, line));
            children.push(id);
            node.set_active_descendant(id);
        } else if let Some(row) = self.view.focused() {
            let id = self.pool.id(&row.id);
            node.set_active_descendant(id);
        }
        node.set_children(children);
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }
}
