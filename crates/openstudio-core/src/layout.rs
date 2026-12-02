//! Serializable window layout.
//!
//! [`LayoutSnapshot`] is the persisted form of the dock: a binary split tree for the main
//! window, floating windows, auto-hidden (unpinned) groups on the window edges and closed
//! tool windows together with the place they should return to.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{DocumentTypeId, InstanceId, ToolWindowId};

/// Current layout format version.
pub const LAYOUT_VERSION: u32 = 1;

/// A reference to something that can live in a dock tab.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PaneRef {
    /// A tool window instance.
    Tool {
        /// Tool window type.
        id: ToolWindowId,
        /// Instance number for multi-instance tool windows.
        #[serde(default)]
        instance: InstanceId,
    },
    /// An open document.
    Document {
        /// Document type.
        doc_type: DocumentTypeId,
        /// Document identity, unique per type (a path, URL, key, ...).
        uri: String,
    },
    /// Placeholder that keeps the document well alive while no document is open.
    DocumentWell,
}

impl PaneRef {
    /// The singleton instance of a tool window.
    pub fn tool(id: impl Into<ToolWindowId>) -> Self {
        PaneRef::Tool {
            id: id.into(),
            instance: InstanceId::SINGLE,
        }
    }

    /// A specific instance of a multi-instance tool window.
    pub fn tool_instance(id: impl Into<ToolWindowId>, instance: u32) -> Self {
        PaneRef::Tool {
            id: id.into(),
            instance: InstanceId(instance),
        }
    }

    /// A document.
    pub fn document(doc_type: impl Into<DocumentTypeId>, uri: impl Into<String>) -> Self {
        PaneRef::Document {
            doc_type: doc_type.into(),
            uri: uri.into(),
        }
    }

    /// `true` for tool windows.
    pub fn is_tool(&self) -> bool {
        matches!(self, PaneRef::Tool { .. })
    }

    /// `true` for documents.
    pub fn is_document(&self) -> bool {
        matches!(self, PaneRef::Document { .. })
    }

    /// `true` for documents and the document well placeholder.
    pub fn belongs_in_document_well(&self) -> bool {
        matches!(self, PaneRef::Document { .. } | PaneRef::DocumentWell)
    }

    /// The tool window id, if this is a tool window.
    pub fn tool_id(&self) -> Option<&ToolWindowId> {
        match self {
            PaneRef::Tool { id, .. } => Some(id),
            _ => None,
        }
    }

    /// The document type, if this is a document.
    pub fn document_type(&self) -> Option<&DocumentTypeId> {
        match self {
            PaneRef::Document { doc_type, .. } => Some(doc_type),
            _ => None,
        }
    }
}

/// An edge of the main window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockEdge {
    /// Left edge.
    Left,
    /// Right edge.
    #[default]
    Right,
    /// Top edge.
    Top,
    /// Bottom edge.
    Bottom,
}

impl DockEdge {
    /// All edges.
    pub const ALL: [DockEdge; 4] = [
        DockEdge::Left,
        DockEdge::Right,
        DockEdge::Top,
        DockEdge::Bottom,
    ];

    /// `true` for left and right.
    pub fn is_vertical_strip(self) -> bool {
        matches!(self, DockEdge::Left | DockEdge::Right)
    }
}

/// Orientation of a split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitAxis {
    /// Children side by side.
    LeftRight,
    /// Children stacked.
    TopBottom,
}

/// Side on which a node sits relative to its sibling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDir {
    /// Left of the sibling.
    Left,
    /// Right of the sibling.
    Right,
    /// Above the sibling.
    Above,
    /// Below the sibling.
    Below,
}

impl SplitDir {
    /// The matching window edge.
    pub fn edge(self) -> DockEdge {
        match self {
            SplitDir::Left => DockEdge::Left,
            SplitDir::Right => DockEdge::Right,
            SplitDir::Above => DockEdge::Top,
            SplitDir::Below => DockEdge::Bottom,
        }
    }
}

/// A node of the dock tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayoutNode {
    /// Two children separated by a splitter.
    Split {
        /// Orientation.
        axis: SplitAxis,
        /// Share of the first (left / top) child, in `0..=1`.
        fraction: f32,
        /// Left or top child.
        first: Box<LayoutNode>,
        /// Right or bottom child.
        second: Box<LayoutNode>,
    },
    /// A tab group.
    Leaf {
        /// Tabs in order.
        tabs: Vec<PaneRef>,
        /// Index of the selected tab.
        #[serde(default)]
        active: usize,
    },
}

const MIN_FRACTION: f32 = 0.02;
const MAX_FRACTION: f32 = 0.98;

/// Clamps a split fraction into a safe range, mapping non-finite values to `0.5`.
pub fn sanitize_fraction(fraction: f32) -> f32 {
    if fraction.is_finite() {
        fraction.clamp(MIN_FRACTION, MAX_FRACTION)
    } else {
        0.5
    }
}

impl LayoutNode {
    /// A tab group with the first tab selected.
    pub fn leaf(tabs: Vec<PaneRef>) -> Self {
        LayoutNode::Leaf { tabs, active: 0 }
    }

    /// A split.
    pub fn split(axis: SplitAxis, fraction: f32, first: LayoutNode, second: LayoutNode) -> Self {
        LayoutNode::Split {
            axis,
            fraction,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    /// All panes in depth-first, left-to-right order.
    pub fn panes(&self) -> Vec<&PaneRef> {
        let mut out = Vec::new();
        self.collect_panes(&mut out);
        out
    }

    fn collect_panes<'a>(&'a self, out: &mut Vec<&'a PaneRef>) {
        match self {
            LayoutNode::Leaf { tabs, .. } => out.extend(tabs.iter()),
            LayoutNode::Split { first, second, .. } => {
                first.collect_panes(out);
                second.collect_panes(out);
            }
        }
    }

    /// Whether `pane` is somewhere in this subtree.
    pub fn contains(&self, pane: &PaneRef) -> bool {
        match self {
            LayoutNode::Leaf { tabs, .. } => tabs.contains(pane),
            LayoutNode::Split { first, second, .. } => {
                first.contains(pane) || second.contains(pane)
            }
        }
    }

    /// Tabs of the first (left-most / top-most) leaf.
    pub fn leftmost_tabs(&self) -> &[PaneRef] {
        match self {
            LayoutNode::Leaf { tabs, .. } => tabs,
            LayoutNode::Split { first, .. } => first.leftmost_tabs(),
        }
    }

    /// Removes panes rejected by `keep`, collapsing splits with an empty side.
    /// Returns `None` when nothing is left.
    pub fn pruned(self, keep: &mut dyn FnMut(&PaneRef) -> bool) -> Option<LayoutNode> {
        match self {
            LayoutNode::Leaf { tabs, active } => {
                let selected = tabs.get(active).cloned();
                let tabs: Vec<PaneRef> = tabs.into_iter().filter(|pane| keep(pane)).collect();
                if tabs.is_empty() {
                    return None;
                }
                let active = selected
                    .and_then(|selected| tabs.iter().position(|pane| *pane == selected))
                    .unwrap_or(0);
                Some(LayoutNode::Leaf { tabs, active })
            }
            LayoutNode::Split {
                axis,
                fraction,
                first,
                second,
            } => match (first.pruned(keep), second.pruned(keep)) {
                (Some(first), Some(second)) => Some(LayoutNode::Split {
                    axis,
                    fraction,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            },
        }
    }

    /// Clamps fractions and active indices and removes panes already in `seen`.
    pub fn sanitized(self, seen: &mut HashSet<PaneRef>) -> Option<LayoutNode> {
        let mut keep = |pane: &PaneRef| seen.insert(pane.clone());
        let mut node = self.pruned(&mut keep)?;
        node.clamp_values();
        Some(node)
    }

    fn clamp_values(&mut self) {
        match self {
            LayoutNode::Leaf { tabs, active } => {
                if *active >= tabs.len() {
                    *active = 0;
                }
            }
            LayoutNode::Split {
                fraction,
                first,
                second,
                ..
            } => {
                *fraction = sanitize_fraction(*fraction);
                first.clamp_values();
                second.clamp_values();
            }
        }
    }
}

/// Where a tool window returns to when it is pinned again or re-opened.
///
/// Anchors are semantic (they name neighbouring panes) because node indices of the dock
/// tree change whenever the tree is edited.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RestoreAnchor {
    /// Edge used when no neighbour can be found any more.
    pub edge: DockEdge,
    /// Panes that shared the tab group.
    #[serde(default)]
    pub leaf_peers: Vec<PaneRef>,
    /// Tab position inside the group.
    #[serde(default)]
    pub index_in_leaf: usize,
    /// The split the group was part of.
    #[serde(default)]
    pub split: Option<SplitAnchor>,
    /// Edge-relative size used for the edge fallback (fraction of the window).
    #[serde(default)]
    pub size: Option<f32>,
}

impl RestoreAnchor {
    /// An anchor that only knows the edge.
    pub fn edge(edge: DockEdge) -> Self {
        Self {
            edge,
            ..Default::default()
        }
    }
}

/// The split a tab group belonged to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitAnchor {
    /// Side of the group relative to its sibling subtree.
    pub dir: SplitDir,
    /// The split's fraction (share of the left / top child).
    pub fraction: f32,
    /// All panes of the sibling subtree.
    pub sibling_tabs: Vec<PaneRef>,
}

/// A floating window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FloatingSnapshot {
    /// `[x, y, width, height]` in points, if known.
    #[serde(default)]
    pub rect: Option<[f32; 4]>,
    /// Dock tree inside the window.
    pub root: LayoutNode,
}

/// A group of unpinned (auto-hidden) tool windows on a window edge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutoHideGroupSnapshot {
    /// Edge the tabs are shown on.
    pub edge: DockEdge,
    /// Tool windows in the group.
    pub tabs: Vec<PaneRef>,
    /// Last selected tab.
    #[serde(default)]
    pub active: usize,
    /// Where the group returns when pinned.
    #[serde(default)]
    pub anchor: RestoreAnchor,
    /// Width (left/right) or height (top/bottom) of the slide-out panel in points.
    #[serde(default = "default_flyout_size")]
    pub flyout_size: f32,
}

fn default_flyout_size() -> f32 {
    320.0
}

/// A closed tool window and where it should reopen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HiddenPane {
    /// The closed pane.
    pub pane: PaneRef,
    /// Its previous location.
    pub anchor: RestoreAnchor,
}

/// The complete persisted window layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutSnapshot {
    /// Format version.
    #[serde(default = "layout_version")]
    pub version: u32,
    /// Main window dock tree.
    #[serde(default)]
    pub main: Option<LayoutNode>,
    /// Floating windows.
    #[serde(default)]
    pub floating: Vec<FloatingSnapshot>,
    /// Auto-hidden groups.
    #[serde(default)]
    pub auto_hidden: Vec<AutoHideGroupSnapshot>,
    /// Closed tool windows.
    #[serde(default)]
    pub hidden: Vec<HiddenPane>,
}

fn layout_version() -> u32 {
    LAYOUT_VERSION
}

impl Default for LayoutSnapshot {
    fn default() -> Self {
        Self {
            version: LAYOUT_VERSION,
            main: None,
            floating: Vec::new(),
            auto_hidden: Vec::new(),
            hidden: Vec::new(),
        }
    }
}

impl LayoutSnapshot {
    /// Starts a [`LayoutBuilder`].
    pub fn builder() -> LayoutBuilder {
        LayoutBuilder::default()
    }

    /// `true` when nothing is docked, floating or auto-hidden.
    pub fn is_empty(&self) -> bool {
        self.main.is_none() && self.floating.is_empty() && self.auto_hidden.is_empty()
    }

    /// Every visible pane: docked, floating and auto-hidden (not closed ones).
    pub fn visible_panes(&self) -> Vec<&PaneRef> {
        let mut out = Vec::new();
        if let Some(main) = &self.main {
            out.extend(main.panes());
        }
        for window in &self.floating {
            out.extend(window.root.panes());
        }
        for group in &self.auto_hidden {
            out.extend(group.tabs.iter());
        }
        out
    }

    /// Whether `pane` is visible somewhere.
    pub fn contains(&self, pane: &PaneRef) -> bool {
        self.main.as_ref().is_some_and(|main| main.contains(pane))
            || self.floating.iter().any(|w| w.root.contains(pane))
            || self.auto_hidden.iter().any(|g| g.tabs.contains(pane))
    }

    /// Removes every pane rejected by `keep` (from all parts, including closed panes).
    pub fn prune(&mut self, mut keep: impl FnMut(&PaneRef) -> bool) {
        if let Some(main) = self.main.take() {
            self.main = main.pruned(&mut keep);
        }
        self.floating = std::mem::take(&mut self.floating)
            .into_iter()
            .filter_map(|window| {
                Some(FloatingSnapshot {
                    rect: window.rect,
                    root: window.root.pruned(&mut keep)?,
                })
            })
            .collect();
        for group in &mut self.auto_hidden {
            let selected = group.tabs.get(group.active).cloned();
            group.tabs.retain(|pane| keep(pane));
            group.active = selected
                .and_then(|s| group.tabs.iter().position(|p| *p == s))
                .unwrap_or(0);
        }
        self.auto_hidden.retain(|group| !group.tabs.is_empty());
        self.hidden.retain(|hidden| keep(&hidden.pane));
    }

    /// Repairs a snapshot loaded from disk: removes duplicate panes, clamps fractions,
    /// indices and sizes, and drops empty parts. The result is always safe to apply.
    pub fn sanitize(&mut self) {
        self.version = LAYOUT_VERSION;
        let mut seen: HashSet<PaneRef> = HashSet::new();
        if let Some(main) = self.main.take() {
            self.main = main.sanitized(&mut seen);
        }
        self.floating = std::mem::take(&mut self.floating)
            .into_iter()
            .filter_map(|window| {
                let root = window.root.sanitized(&mut seen)?;
                let rect = window
                    .rect
                    .filter(|r| r.iter().all(|v| v.is_finite()) && r[2] > 10.0 && r[3] > 10.0);
                Some(FloatingSnapshot { rect, root })
            })
            .collect();
        for group in &mut self.auto_hidden {
            group.tabs.retain(|pane| seen.insert(pane.clone()));
            if group.active >= group.tabs.len() {
                group.active = 0;
            }
            if !group.flyout_size.is_finite() {
                group.flyout_size = default_flyout_size();
            }
            group.flyout_size = group.flyout_size.clamp(80.0, 4000.0);
            sanitize_anchor(&mut group.anchor);
        }
        self.auto_hidden.retain(|group| !group.tabs.is_empty());
        self.hidden
            .retain(|hidden| seen.insert(hidden.pane.clone()));
        for hidden in &mut self.hidden {
            sanitize_anchor(&mut hidden.anchor);
        }
    }
}

fn sanitize_anchor(anchor: &mut RestoreAnchor) {
    if let Some(split) = &mut anchor.split {
        split.fraction = sanitize_fraction(split.fraction);
    }
    anchor.size = anchor
        .size
        .filter(|s| s.is_finite())
        .map(|s| s.clamp(0.05, 0.9));
}

/// Builds a VS-style layout: a document well in the middle, tool window groups around it.
///
/// Bottom and top groups span the width of the document well; left and right groups span the
/// full height of the window.
#[derive(Clone, Debug, Default)]
pub struct LayoutBuilder {
    documents: Vec<PaneRef>,
    left: Vec<Vec<PaneRef>>,
    right: Vec<Vec<PaneRef>>,
    top: Vec<Vec<PaneRef>>,
    bottom: Vec<Vec<PaneRef>>,
    sizes: [Option<f32>; 4],
    auto_hidden: Vec<AutoHideGroupSnapshot>,
    floating: Vec<FloatingSnapshot>,
}

fn edge_slot(edge: DockEdge) -> usize {
    match edge {
        DockEdge::Left => 0,
        DockEdge::Right => 1,
        DockEdge::Top => 2,
        DockEdge::Bottom => 3,
    }
}

/// Default size of an edge as a fraction of the window.
pub fn default_edge_size(edge: DockEdge) -> f32 {
    match edge {
        DockEdge::Left | DockEdge::Right => 0.22,
        DockEdge::Top | DockEdge::Bottom => 0.28,
    }
}

impl LayoutBuilder {
    /// Opens documents in the document well.
    pub fn documents(mut self, documents: impl IntoIterator<Item = PaneRef>) -> Self {
        self.documents.extend(documents);
        self
    }

    /// Adds a tab group docked on `edge`. Several groups on the same edge are stacked.
    pub fn dock(mut self, edge: DockEdge, tabs: impl IntoIterator<Item = PaneRef>) -> Self {
        let tabs: Vec<PaneRef> = tabs.into_iter().collect();
        if tabs.is_empty() {
            return self;
        }
        match edge {
            DockEdge::Left => self.left.push(tabs),
            DockEdge::Right => self.right.push(tabs),
            DockEdge::Top => self.top.push(tabs),
            DockEdge::Bottom => self.bottom.push(tabs),
        }
        self
    }

    /// Sets the size of an edge as a fraction of the window.
    pub fn size(mut self, edge: DockEdge, fraction: f32) -> Self {
        self.sizes[edge_slot(edge)] = Some(fraction);
        self
    }

    /// Shorthand for [`dock`](Self::dock) on the left edge.
    pub fn left(self, tabs: impl IntoIterator<Item = PaneRef>) -> Self {
        self.dock(DockEdge::Left, tabs)
    }

    /// Shorthand for [`dock`](Self::dock) on the right edge.
    pub fn right(self, tabs: impl IntoIterator<Item = PaneRef>) -> Self {
        self.dock(DockEdge::Right, tabs)
    }

    /// Shorthand for [`dock`](Self::dock) on the bottom edge.
    pub fn bottom(self, tabs: impl IntoIterator<Item = PaneRef>) -> Self {
        self.dock(DockEdge::Bottom, tabs)
    }

    /// Shorthand for [`dock`](Self::dock) on the top edge.
    pub fn top(self, tabs: impl IntoIterator<Item = PaneRef>) -> Self {
        self.dock(DockEdge::Top, tabs)
    }

    /// Adds an auto-hidden (unpinned) group on `edge`.
    pub fn auto_hide(mut self, edge: DockEdge, tabs: impl IntoIterator<Item = PaneRef>) -> Self {
        let tabs: Vec<PaneRef> = tabs.into_iter().collect();
        if !tabs.is_empty() {
            self.auto_hidden.push(AutoHideGroupSnapshot {
                edge,
                tabs,
                active: 0,
                anchor: RestoreAnchor::edge(edge),
                flyout_size: default_flyout_size(),
            });
        }
        self
    }

    /// Adds a floating window.
    pub fn float(mut self, rect: [f32; 4], tabs: impl IntoIterator<Item = PaneRef>) -> Self {
        let tabs: Vec<PaneRef> = tabs.into_iter().collect();
        if !tabs.is_empty() {
            self.floating.push(FloatingSnapshot {
                rect: Some(rect),
                root: LayoutNode::leaf(tabs),
            });
        }
        self
    }

    /// Builds the snapshot.
    pub fn build(self) -> LayoutSnapshot {
        fn stack(groups: Vec<Vec<PaneRef>>, axis: SplitAxis) -> Option<LayoutNode> {
            let count = groups.len();
            let mut iter = groups.into_iter().rev();
            let mut node = LayoutNode::leaf(iter.next()?);
            for (index, group) in iter.enumerate() {
                let remaining = index + 2;
                node =
                    LayoutNode::split(axis, 1.0 / remaining as f32, LayoutNode::leaf(group), node);
            }
            debug_assert!(count >= 1);
            Some(node)
        }
        let size = |edge: DockEdge| {
            self.sizes[edge_slot(edge)]
                .map(sanitize_fraction)
                .unwrap_or_else(|| default_edge_size(edge))
        };

        let center = if self.documents.is_empty() {
            vec![PaneRef::DocumentWell]
        } else {
            self.documents.clone()
        };
        let mut node = LayoutNode::leaf(center);
        if let Some(bottom) = stack(self.bottom.clone(), SplitAxis::LeftRight) {
            node = LayoutNode::split(
                SplitAxis::TopBottom,
                1.0 - size(DockEdge::Bottom),
                node,
                bottom,
            );
        }
        if let Some(top) = stack(self.top.clone(), SplitAxis::LeftRight) {
            node = LayoutNode::split(SplitAxis::TopBottom, size(DockEdge::Top), top, node);
        }
        if let Some(right) = stack(self.right.clone(), SplitAxis::TopBottom) {
            node = LayoutNode::split(
                SplitAxis::LeftRight,
                1.0 - size(DockEdge::Right),
                node,
                right,
            );
        }
        if let Some(left) = stack(self.left.clone(), SplitAxis::TopBottom) {
            node = LayoutNode::split(SplitAxis::LeftRight, size(DockEdge::Left), left, node);
        }
        let mut snapshot = LayoutSnapshot {
            version: LAYOUT_VERSION,
            main: Some(node),
            floating: self.floating,
            auto_hidden: self.auto_hidden,
            hidden: Vec::new(),
        };
        for group in &mut snapshot.auto_hidden {
            group.anchor.size = Some(size(group.edge));
        }
        snapshot.sanitize();
        snapshot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: &str) -> PaneRef {
        PaneRef::tool(id)
    }

    #[test]
    fn builder_wraps_document_well() {
        let layout = LayoutSnapshot::builder()
            .left([tool("a.left")])
            .right([tool("a.right1")])
            .right([tool("a.right2")])
            .bottom([tool("a.out"), tool("a.err")])
            .auto_hide(DockEdge::Bottom, [tool("a.hidden")])
            .build();
        let main = layout.main.as_ref().unwrap();
        let panes: Vec<_> = main.panes().into_iter().cloned().collect();
        assert_eq!(
            panes,
            vec![
                tool("a.left"),
                PaneRef::DocumentWell,
                tool("a.out"),
                tool("a.err"),
                tool("a.right1"),
                tool("a.right2"),
            ]
        );
        match main {
            LayoutNode::Split { axis, fraction, .. } => {
                assert_eq!(*axis, SplitAxis::LeftRight);
                assert!((fraction - 0.22).abs() < 1e-6);
            }
            LayoutNode::Leaf { .. } => panic!("expected split"),
        }
        assert!(layout.contains(&tool("a.hidden")));
    }

    #[test]
    fn prune_collapses_empty_sides() {
        let mut layout = LayoutSnapshot::builder()
            .left([tool("x.left")])
            .right([tool("y.right")])
            .auto_hide(DockEdge::Left, [tool("x.auto")])
            .build();
        layout.hidden.push(HiddenPane {
            pane: tool("x.closed"),
            anchor: RestoreAnchor::default(),
        });
        layout.prune(|pane| pane.tool_id().is_none_or(|id| id.namespace() != "x"));
        let panes: Vec<_> = layout.visible_panes().into_iter().cloned().collect();
        assert_eq!(panes, vec![PaneRef::DocumentWell, tool("y.right")]);
        assert!(layout.auto_hidden.is_empty());
        assert!(layout.hidden.is_empty());
    }

    #[test]
    fn sanitize_repairs_bad_values() {
        let mut layout = LayoutSnapshot {
            main: Some(LayoutNode::split(
                SplitAxis::LeftRight,
                f32::NAN,
                LayoutNode::Leaf {
                    tabs: vec![tool("a.one"), tool("a.two")],
                    active: 7,
                },
                LayoutNode::split(
                    SplitAxis::TopBottom,
                    4.0,
                    LayoutNode::leaf(vec![tool("a.one")]),
                    LayoutNode::leaf(vec![tool("a.three")]),
                ),
            )),
            floating: vec![FloatingSnapshot {
                rect: Some([0.0, 0.0, f32::INFINITY, 10.0]),
                root: LayoutNode::leaf(vec![tool("a.two"), tool("a.four")]),
            }],
            ..Default::default()
        };
        layout.sanitize();
        let LayoutNode::Split {
            fraction,
            first,
            second,
            ..
        } = layout.main.as_ref().unwrap()
        else {
            panic!("expected split");
        };
        assert_eq!(*fraction, 0.5);
        assert!(matches!(**first, LayoutNode::Leaf { active: 0, .. }));
        assert_eq!(**second, LayoutNode::leaf(vec![tool("a.three")]));
        assert_eq!(layout.floating.len(), 1);
        assert_eq!(layout.floating[0].rect, None);
        assert_eq!(
            layout.floating[0].root,
            LayoutNode::leaf(vec![tool("a.four")])
        );
    }

    #[test]
    fn snapshot_json_roundtrip() {
        let layout = LayoutSnapshot::builder()
            .documents([PaneRef::document("sql.query", "query-1")])
            .left([tool("sql.explorer")])
            .auto_hide(DockEdge::Right, [PaneRef::tool_instance("ai.chat", 2)])
            .float([10.0, 20.0, 300.0, 200.0], [tool("sql.props")])
            .build();
        let json = serde_json::to_string_pretty(&layout).unwrap();
        let back: LayoutSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back, layout);
    }
}
