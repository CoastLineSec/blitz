//! Construction of the paint tree (`Node::paint_children` and
//! `Node::stacking_context`) from the laid-out box tree.
//!
//! The pass runs once per frame after layout and builds *topology* only: which
//! node ids each node paints itself and which z-indexed descendants are hoisted
//! to the nearest stacking-context root. Geometry (a hoisted box's offset from
//! its stacking-context root) is derived at use time from `final_layout()` and
//! memoised per geometry generation, so replaying a cached list for a clean
//! subtree can never paint or hit-test a box where layout no longer puts it.

use blitz_traits::node_id::NodeId;
use std::cell::Cell;
use std::range::Range;
use stylo_taffy::CopyStyleGetters;
use thin_vec::ThinVec;

use crate::layout::damage::ALL_DAMAGE;
use crate::tree::NodeTree;
use crate::{BaseDocument, Node};
use style::properties::generated::longhands::position::computed_value::T as Position;
use style::selector_parser::RestyleDamage;
use style::values::computed::Float;
use style::values::specified::box_::DisplayInside;
use taffy::{Point, Rect};

/// Offset of the hoisted child `child_id` from the border box of its
/// stacking-context root `sc_root_id`, excluding the child's own
/// `final_layout().location`: the sum of `location - scroll_offset` of every
/// box strictly between the two on the child's positioning chain.
///
/// Walks `Node::containing_block` (the out-of-flow containing block for boxes
/// hoisted by Taffy, otherwise `layout_parent`, which is set for every layout
/// child by `resolve_layout_children`, anonymous blocks included).
pub fn hoisted_child_position(tree: &NodeTree, sc_root_id: NodeId, child_id: NodeId) -> Point<f32> {
    let child = &tree[child_id];
    let mut position = Point::ZERO;
    let mut current = child.containing_block();

    let root = &tree[sc_root_id];
    let mut previous = child;

    while let Some(id) = current {
        let Some(node) = tree.get(id) else {
            break;
        };
        if node.is_root_element() && previous.position() == Position::Fixed {
            let scroll = node.scroll_offset();
            let viewport = tree.viewport_scroll();
            position.x += (scroll.x + viewport.x) as f32;
            position.y += (scroll.y + viewport.y) as f32;
        }
        if id == sc_root_id {
            break;
        }
        if root.escaped_paint_cbs.contains(&id) {
            // Stacking and positioning chains meet above this paint owner.
            // No transform can intervene: it would itself claim the box.
            let mut owner = root;
            while owner.id != id {
                let location = owner.final_layout().location;
                let scroll = owner.scroll_offset();
                position.x -= location.x - scroll.x as f32;
                position.y -= location.y - scroll.y as f32;
                let Some(parent) = owner.containing_block().and_then(|i| tree.get(i)) else {
                    break;
                };
                if parent.is_root_element() && owner.position() == Position::Fixed {
                    let viewport = tree.viewport_scroll();
                    position.x -= (parent.scroll_offset().x + viewport.x) as f32;
                    position.y -= (parent.scroll_offset().y + viewport.y) as f32;
                }
                owner = parent;
            }
            break;
        }
        let location = node.final_layout().location;
        let scroll_offset = *node.scroll_offset();
        position.x += location.x - scroll_offset.x as f32;
        position.y += location.y - scroll_offset.y as f32;
        current = node.containing_block();
        previous = node;
    }
    position
}

/// A child with a z_index that is hoisted up to it's containing Stacking Context for paint purposes
#[derive(Debug, Clone)]
pub struct HoistedPaintChild {
    pub node_id: NodeId,
    pub z_index: i32,
    #[cfg(feature = "legacy-hidden-filter-hoisting")]
    crossed_hidden_filter: bool,
    /// `(geometry generation, offset from the stacking-context root)`, see
    /// [`Self::position`]. Generation `0` is never current.
    position: Cell<(u64, Point<f32>)>,
}

impl HoistedPaintChild {
    /// Overflow clips bypassed by paint-order hoisting. Visit only
    /// containing blocks (the same chain as position) in root coordinates.
    /// An empty clip enforces a zero-opacity filter. Sample the current
    /// value: changing filter parameters need not rebuild stacking topology.
    pub fn overflow_clips<'a>(
        &self,
        tree: &'a NodeTree,
        root: NodeId,
    ) -> impl Iterator<Item = (&'a Node, Point<f32>, bool)> {
        use style::computed_values::filter::single_value::T as Filter;
        use style::values::computed::Overflow;
        let mut next = tree[self.node_id].containing_block();
        let mut origin = self.position(tree, root);
        let check_filter = self.crossed_hidden_filter();
        std::iter::from_fn(move || {
            while let Some(id) = next {
                if id == root || tree[root].escaped_paint_cbs.contains(&id) {
                    return None;
                }
                let node = tree.get(id)?;
                next = node.containing_block();
                let scroll = *node.scroll_offset();
                let offset = Point {
                    x: origin.x + scroll.x as f32,
                    y: origin.y + scroll.y as f32,
                };
                let location = node.final_layout().location;
                origin.x = offset.x - location.x;
                origin.y = offset.y - location.y;
                let Some(style) = node.primary_styles() else {
                    continue;
                };
                let empty = check_filter
                    && style
                        .get_effects()
                        .filter
                        .0
                        .iter()
                        .any(|f| matches!(f, Filter::Opacity(amount) if amount.0 == 0.0));
                if empty
                    || style.clone_overflow_x() != Overflow::Visible
                    || style.clone_overflow_y() != Overflow::Visible
                {
                    return Some((node, offset, empty));
                }
            }
            None
        })
    }

    fn crossed_hidden_filter(&self) -> bool {
        #[cfg(feature = "legacy-hidden-filter-hoisting")]
        {
            self.crossed_hidden_filter
        }
        #[cfg(not(feature = "legacy-hidden-filter-hoisting"))]
        {
            false
        }
    }

    fn new(node_id: NodeId, z_index: i32) -> Self {
        Self {
            node_id,
            z_index,
            #[cfg(feature = "legacy-hidden-filter-hoisting")]
            crossed_hidden_filter: false,
            position: Cell::new((0, Point::ZERO)),
        }
    }

    /// The child's offset from the border box of its stacking-context root
    /// (`sc_root_id`), excluding the child's own `final_layout().location`.
    /// Computed at most once per geometry generation.
    pub fn position(&self, tree: &NodeTree, sc_root_id: NodeId) -> Point<f32> {
        let generation = tree.geometry_generation();
        let (stamp, cached) = self.position.get();
        if stamp == generation {
            return cached;
        }
        let position = hoisted_child_position(tree, sc_root_id, self.node_id);
        self.position.set((generation, position));
        position
    }

    /// Whether [`Self::position`] is memoised for the current geometry generation.
    pub fn position_is_cached(&self, tree: &NodeTree) -> bool {
        self.position.get().0 == tree.geometry_generation()
    }
}

#[derive(Debug)]
pub struct StackingContext {
    pub children: ThinVec<HoistedPaintChild>,
    /// Some child has paint outside its reported scrollable bounds.
    pub(crate) has_escaped_child: bool,
    /// The number of hoisted point children with negative z_index
    pub negative_z_count: u32,
    /// `(geometry generation, bounding box of the hoisted children)`, see
    /// [`Self::hoisted_content_bbox`].
    hoisted_content_bbox: Cell<(u64, Rect<f32>)>,
}

impl StackingContext {
    /// Build a sorted stacking context from the hoisted entries collected for it.
    fn from_children(children: ThinVec<HoistedPaintChild>, has_escaped_child: bool) -> Self {
        let mut sc = Self {
            children,
            has_escaped_child,
            negative_z_count: 0,
            hoisted_content_bbox: Cell::new((0, Rect::ZERO)),
        };
        sc.sort();
        sc
    }

    /// Bounding box (in CSS pixels relative to the stacking-context root
    /// `sc_root_id`, unscrolled) of the scrollable overflow of all hoisted
    /// children, including their transforms. `scale` is the device pixel
    /// ratio `scrollable_overflow` is stored in. Computed at most once per
    /// geometry generation.
    pub fn hoisted_content_bbox(
        &self,
        tree: &NodeTree,
        sc_root_id: NodeId,
        scale: f64,
    ) -> Rect<f32> {
        let generation = tree.geometry_generation();
        let (stamp, cached) = self.hoisted_content_bbox.get();
        if stamp == generation {
            return cached;
        }

        let child_rect = |child: &HoistedPaintChild| -> Option<Rect<f32>> {
            let node = tree.get(child.node_id)?;
            let position = child.position(tree, sc_root_id);
            let location = node.final_layout().location;
            let mut overflow = *node.scrollable_overflow();
            if let Some(transform) = node.transform().as_deref() {
                overflow = transform.transform_rect_bbox(overflow);
            }
            let left = position.x + location.x;
            let top = position.y + location.y;
            Some(Rect {
                left: left + (overflow.x0 / scale) as f32,
                top: top + (overflow.y0 / scale) as f32,
                right: left + (overflow.x1 / scale) as f32,
                bottom: top + (overflow.y1 / scale) as f32,
            })
        };

        // Children dropped by a DOM mutation since the last `resolve` yield
        // `None` and are left out, like hit testing skips them.
        let mut rects = self.children.iter().filter_map(child_rect);
        let mut area = rects.next().unwrap_or(Rect::ZERO);
        for pos in rects {
            area.left = area.left.min(pos.left);
            area.top = area.top.min(pos.top);
            area.right = area.right.max(pos.right);
            area.bottom = area.bottom.max(pos.bottom);
        }
        self.hoisted_content_bbox.set((generation, area));
        area
    }

    pub fn sort(&mut self) {
        self.children.sort_by_key(|c| c.z_index);
        self.negative_z_count = self.children.iter().take_while(|c| c.z_index < 0).count() as u32;
    }

    pub fn neg_z_range(&self) -> Range<usize> {
        Range::from(0..self.negative_z_count as usize)
    }

    pub fn pos_z_range(&self) -> Range<usize> {
        Range::from(self.negative_z_count as usize..self.children.len())
    }

    pub fn neg_z_hoisted_children(
        &self,
    ) -> impl ExactSizeIterator<Item = &HoistedPaintChild> + DoubleEndedIterator {
        self.children[self.neg_z_range()].iter()
    }

    pub fn pos_z_hoisted_children(
        &self,
    ) -> impl ExactSizeIterator<Item = &HoistedPaintChild> + DoubleEndedIterator {
        self.children[self.pos_z_range()].iter()
    }
}

impl BaseDocument {
    /// Rebuild `paint_children` and `stacking_context` for the tree rooted at
    /// `root_id` from the laid-out box tree.
    ///
    /// Each node's layout children are placed either in its `paint_children`
    /// (sorted by paint order) or, when they have a non-zero `z-index` and are
    /// positioned or flex/grid items, in the nearest ancestor stacking context.
    ///
    /// Subtrees whose stored damage lacks `REBUILD_STACKING_CONTEXT` are skipped: their
    /// own lists are still valid and the entries they contributed to the
    /// enclosing stacking context are replayed from `Node::sc_contribution_cache`.
    pub(crate) fn build_paint_tree(&mut self, root_id: NodeId) {
        self.build_paint_tree_impl(root_id, None);
    }

    /// `stacking_context` is the entry list of the nearest ancestor stacking
    /// context, or `None` when `node_id` is itself a stacking-context root.
    fn build_paint_tree_impl(
        &mut self,
        node_id: NodeId,
        stacking_context: Option<&mut ThinVec<HoistedPaintChild>>,
    ) {
        {
            let node = &self.nodes[node_id];
            // `propagate_damage_flags` stores the union of a node's own and
            // its descendants' damage on the node, so the absence of
            // `REBUILD_STACKING_CONTEXT` (which every heavier level implies)
            // means nothing in the subtree can have changed a paint list.
            // Anonymous boxes are never skipped: damage marking walks the DOM
            // parent chain, which bypasses them.
            //
            // Whether a node is a stacking-context root also depends on its
            // parent (z-indexed flex/grid items), which does not damage the
            // node itself, so the role the caller resolved must match the one
            // this node was last built with.
            let role_unchanged = node.stacking_context.is_some() == stacking_context.is_none();
            let clean = role_unchanged
                && !node
                    .damage()
                    .unwrap_or(ALL_DAMAGE)
                    .contains(RestyleDamage::REBUILD_STACKING_CONTEXT)
                && !node.is_anonymous();
            if clean {
                if let Some(stacking_context) = stacking_context {
                    stacking_context.extend(node.sc_contribution_cache.borrow().iter().cloned());
                }
                return;
            }
        }

        let Some(display) = self.nodes[node_id].display_style() else {
            return;
        };

        // Entries hoisted out of this subtree are collected directly into the
        // storage that will hold them afterwards: the node's own stacking
        // context for a root, otherwise its contribution cache (from which
        // they are copied into the enclosing stacking context below).
        let mut entries = {
            let node = &mut self.nodes[node_id];
            let mut entries = match stacking_context {
                None => node
                    .stacking_context
                    .take()
                    .map(|sc| sc.children)
                    .unwrap_or_default(),
                Some(_) => std::mem::take(&mut *node.sc_contribution_cache.borrow_mut()),
            };
            entries.clear();
            entries
        };

        let children = self.nodes[node_id].layout_children.borrow_mut().take();
        if let Some(children) = children {
            let is_flex_or_grid = matches!(
                display.inside(),
                DisplayInside::Flex | DisplayInside::Grid | DisplayInside::GridLanes
            );

            // Visit out-of-flow boxes at their structural position. Their
            // containing block still supplies geometry, never group membership.
            let is_layer_root =
                stacking_context.is_none() || self.nodes[node_id].is_paint_layer_root();
            let keyed_base = self.scratch.keyed_children.len();

            for &child_id in children.iter() {
                let child = &self.nodes[child_id];
                let is_sc_root = child.is_stacking_context_root(is_flex_or_grid);
                let first_entry = entries.len();

                // Contribute in pre-order: a lifted z-auto ancestor must
                // paint before any same-level descendants lifted past it.
                let z_index = child.z_index();
                let paint_order = node_to_paint_order(child, is_flex_or_grid);
                if is_sc_root && z_index != 0 {
                    entries.push(HoistedPaintChild::new(child_id, z_index))
                } else if child
                    .oof_containing_block
                    .get()
                    .is_some_and(|cb| cb != node_id)
                    || (!is_layer_root && child.is_in_flow_positioned())
                {
                    entries.push(HoistedPaintChild::new(child_id, 0))
                } else {
                    self.scratch.keyed_children.push((paint_order, child_id));
                }
                self.build_paint_tree_impl(
                    child_id,
                    if is_sc_root { None } else { Some(&mut entries) },
                );

                // An auto-level out-of-flow box normally paints at its
                // containing block. Stop earlier at any intervening stacking
                // context, but not at an ordinary overflow or positioned box.
                if is_layer_root && entries.len() > first_entry {
                    let subtree_entries: ThinVec<_> = entries.drain(first_entry..).collect();
                    for entry in subtree_entries {
                        let cb = self.nodes[entry.node_id].oof_containing_block.get();
                        if entry.z_index == 0
                            && (stacking_context.is_none() || cb.is_none_or(|id| id == node_id))
                        {
                            self.scratch
                                .keyed_children
                                .push(((2, paint_order.1), entry.node_id));
                        } else {
                            entries.push(entry);
                        }
                    }
                }
            }

            self.scratch.keyed_children[keyed_base..].sort_by_key(|&(paint_order, _)| paint_order);

            let mut paint_children = self.nodes[node_id]
                .paint_children
                .borrow_mut()
                .take()
                .unwrap_or_default();
            paint_children.clear();
            paint_children.extend(
                self.scratch
                    .keyed_children
                    .drain(keyed_base..)
                    .map(|(_, id)| id),
            );

            // Keep escape information on the actual paint path only.
            // Stop propagating each exception when we reach its layout owner.
            let mut escaped = std::mem::take(&mut self.nodes[node_id].escaped_paint_cbs);
            escaped.clear();
            for id in paint_children.iter().copied().chain(
                entries
                    .iter()
                    .filter(|_| stacking_context.is_none())
                    .map(|e| e.node_id),
            ) {
                let child = &self.nodes[id];
                for cb in child.escaped_paint_cbs.iter().copied().chain(
                    child
                        .oof_containing_block
                        .get()
                        .filter(|&id| id != node_id && child.escapes_overflow_of(node_id)),
                ) {
                    if cb != node_id && !escaped.contains(&cb) {
                        escaped.push(cb);
                    }
                }
            }
            let node = &mut self.nodes[node_id];
            node.escaped_paint_cbs = escaped;
            *node.paint_children.borrow_mut() = Some(paint_children);
            *node.layout_children.borrow_mut() = Some(children);
        }

        let has_escaped_child = stacking_context.is_none()
            && entries
                .iter()
                .any(|entry| self.nodes[entry.node_id].has_escaped_paint());
        let node = &mut self.nodes[node_id];
        if let Some(stacking_context) = stacking_context {
            node.stacking_context = None;
            // Only the hidden node's outgoing entries cross its filter. Flag
            // them here, after merging clean descendants' cached contributions.
            // No filter matching at paint or hit time for unrelated hoists.
            #[cfg(feature = "legacy-hidden-filter-hoisting")]
            if !entries.is_empty() && node.is_hidden_filter() {
                for child in &mut entries {
                    child.crossed_hidden_filter = true;
                }
            }
            stacking_context.extend(entries.iter().cloned());
            *node.sc_contribution_cache.borrow_mut() = entries;
        } else {
            node.sc_contribution_cache.borrow_mut().clear();
            node.stacking_context = Some(Box::new(StackingContext::from_children(
                entries,
                has_escaped_child,
            )));
        }
    }
}

impl Node {
    /// Whether normal scrollable bounds can miss a painted descendant
    /// positioned by a containing block above this node.
    pub fn has_escaped_paint(&self) -> bool {
        !self.escaped_paint_cbs.is_empty()
    }

    /// CSS overflow only applies along the positioning chain. This does
    /// not exempt descendants from clip-path, opacity or stacking order.
    pub fn escapes_overflow_of(&self, ancestor: NodeId) -> bool {
        let mut next = self.containing_block();
        while let Some(id) = next {
            if id == ancestor {
                return false;
            }
            next = self.tree().get(id).and_then(Node::containing_block);
        }
        true
    }

    /// Whether this node paints its positioned descendants itself (CSS 2.1
    /// Appendix E step 8) rather than leaving them to an ancestor: positioned
    /// boxes, and boxes that clip their contents. Stacking-context roots are
    /// handled by the caller.
    fn is_paint_layer_root(&self) -> bool {
        use style::values::computed::{Contain, Overflow};

        let Some(style) = self.primary_styles() else {
            return true;
        };
        let box_style = style.get_box();
        style.clone_position() != Position::Static
            || !matches!(box_style.overflow_x, Overflow::Visible)
            || !matches!(box_style.overflow_y, Overflow::Visible)
            || box_style.slow_clone_contain().contains(Contain::PAINT)
            || self.element_data().is_some_and(|e| {
                e.raster_image_data().is_some()
                    || e.sub_doc_data().is_some()
                    || e.text_input_data().is_some()
            })
    }

    /// Whether this is a `position: relative` or `sticky` box.
    fn is_in_flow_positioned(&self) -> bool {
        self.primary_styles().is_some_and(|style| {
            matches!(
                style.clone_position(),
                Position::Relative | Position::Sticky
            )
        })
    }

    /// The offset from the border box of `painter_id` at which this node is
    /// painted, excluding its own `final_layout().location`, when it is in the
    /// paint list of `painter_id` without being laid out relative to it (a
    /// positioned box lifted past static ancestors).
    pub fn lifted_paint_offset(&self, painter_id: NodeId) -> Option<Point<f32>> {
        match self.containing_block() {
            Some(id) if id == painter_id => None,
            None => None,
            Some(_) => Some(hoisted_child_position(self.tree(), painter_id, self.id)),
        }
    }
}

#[inline(always)]
fn position_to_order(pos: Position) -> i32 {
    match pos {
        Position::Static => 0,
        // All positioned descendants with z-index: auto share one paint
        // level (CSS 2.1 Appendix E step 8); the stable sort keeps them in
        // tree order among themselves, above in-flow content and floats.
        Position::Relative | Position::Sticky | Position::Absolute | Position::Fixed => 2,
    }
}
#[inline(always)]
fn float_to_order(pos: Float) -> i32 {
    match pos {
        Float::None => 0,
        _ => 1,
    }
}

/// Paint sort key: (paint level, order-modified position). Positioned
/// (z-index: auto) descendants paint above in-flow content (CSS 2.1
/// Appendix E step 8); within a level the stable sort preserves
/// (order-modified) document order.
#[inline(always)]
fn node_to_paint_order(node: &Node, is_flex_or_grid: bool) -> (i32, i32) {
    let Some(style) = node.primary_styles() else {
        return (0, 0);
    };
    let position = style.clone_position();
    if is_flex_or_grid {
        match position {
            Position::Static => (0, style.clone_order()),
            Position::Relative | Position::Sticky => (2, style.clone_order()),
            // Out-of-flow children are not flex/grid items: `order` does
            // not apply; tree order does.
            Position::Absolute | Position::Fixed => (2, 0),
        }
    } else {
        (
            position_to_order(position) + float_to_order(style.clone_float()),
            0,
        )
    }
}
