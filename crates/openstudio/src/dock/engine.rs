//! Window layout operations on top of `egui_dock`.
//!
//! [`DockEngine`] owns the egui_dock [`DockState`] plus the state egui_dock has no concept
//! of: auto-hidden (unpinned) groups, closed tool windows and the document well. All layout
//! mutations go through here so they can be unit tested without rendering.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use egui_dock::{
    DockState, Node, NodeIndex, NodePath, Split, SurfaceIndex, TabIndex, TabPath, Tree,
};

use crate::{
    AutoHideGroupSnapshot, DefaultDock, DockEdge, FloatingSnapshot, HiddenPane, LayoutNode,
    LayoutSnapshot, PaneRef, RestoreAnchor, SplitAnchor, SplitAxis, SplitDir, default_edge_size,
    sanitize_fraction,
};

/// An auto-hidden tab group.
pub type AutoHideGroup = AutoHideGroupSnapshot;

/// Where a pane currently is.
#[derive(Clone, Debug, PartialEq)]
pub enum PaneLocation {
    /// In a dock tab group.
    Docked {
        /// Path of the tab.
        path: TabPath,
        /// Whether it is in a floating window.
        floating: bool,
    },
    /// In an auto-hide group.
    AutoHidden {
        /// Group index.
        group: usize,
    },
    /// Closed, with a remembered location.
    Hidden,
    /// Unknown to the layout.
    Absent,
}

/// What [`DockEngine::show_tool`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShowOutcome {
    /// The pane is docked and was focused.
    Focused,
    /// The pane is auto-hidden; the caller should slide it out.
    OpenFlyout,
    /// The pane was added to the layout.
    Placed,
}

const DEFAULT_FLOAT_RECT: [f32; 4] = [240.0, 160.0, 480.0, 360.0];

/// Layout state of the studio.
#[derive(Clone)]
pub struct DockEngine {
    /// The egui_dock state (main window + floating windows).
    pub state: DockState<PaneRef>,
    /// Auto-hidden groups.
    pub auto_hidden: Vec<AutoHideGroup>,
    /// Closed tool windows and where they were.
    pub hidden: Vec<HiddenPane>,
    /// Where floated tool windows came from.
    pub float_anchors: Vec<HiddenPane>,
}

impl Default for DockEngine {
    fn default() -> Self {
        Self::from_snapshot(&LayoutSnapshot::builder().build())
    }
}

impl std::fmt::Debug for DockEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DockEngine")
            .field("snapshot", &self.snapshot())
            .finish()
    }
}

impl DockEngine {
    /// Builds the dock from a snapshot. The snapshot is sanitized first, and a document
    /// well is added if it has none.
    pub fn from_snapshot(snapshot: &LayoutSnapshot) -> Self {
        let mut snapshot = snapshot.clone();
        snapshot.sanitize();
        ensure_well_in_snapshot(&mut snapshot);

        let mut state = DockState::new(Vec::new());
        if let Some(main) = &snapshot.main {
            *state.main_surface_mut() = build_tree(main);
        }
        for window in &snapshot.floating {
            let surface = state.add_window(window.root.leftmost_tabs().to_vec());
            apply_node(&mut state[surface], NodeIndex::root(), &window.root);
            let [x, y, w, h] = window.rect.unwrap_or(DEFAULT_FLOAT_RECT);
            if let Some(window_state) = state.get_window_state_mut(surface) {
                window_state.set_position(pos2(x, y)).set_size(vec2(w, h));
            }
        }
        let mut translations = egui_dock::Translations::english();
        translations.tab_context_menu.eject_button = "Float".to_owned();
        translations.tab_context_menu.close_button = "Close".to_owned();
        state.translations = translations;
        Self {
            state,
            auto_hidden: snapshot.auto_hidden,
            hidden: snapshot.hidden,
            float_anchors: Vec::new(),
        }
    }

    /// Captures the current layout.
    pub fn snapshot(&self) -> LayoutSnapshot {
        let mut snapshot = LayoutSnapshot {
            main: capture_node(self.state.main_surface(), NodeIndex::root()),
            auto_hidden: self.auto_hidden.clone(),
            hidden: self.hidden.clone(),
            ..Default::default()
        };
        for surface in self.state.iter_surfaces() {
            if let egui_dock::Surface::Window(tree, window_state) = surface
                && let Some(root) = capture_node(tree, NodeIndex::root())
            {
                let rect = window_state.rect();
                let rect = (rect.is_finite() && rect.is_positive())
                    .then(|| [rect.min.x, rect.min.y, rect.width(), rect.height()]);
                snapshot.floating.push(FloatingSnapshot { rect, root });
            }
        }
        snapshot
    }

    /// Returns a copy of the layout with only the panes accepted by `keep`.
    ///
    /// If every document is removed, the first one is replaced by the document well
    /// placeholder so the well keeps its place.
    pub fn retained(&self, keep: impl Fn(&PaneRef) -> bool) -> DockEngine {
        let mut snapshot = self.snapshot();
        prune_keeping_well(&mut snapshot, &keep);
        let mut engine = DockEngine::from_snapshot(&snapshot);
        engine.float_anchors = self
            .float_anchors
            .iter()
            .filter(|h| keep(&h.pane))
            .cloned()
            .collect();
        engine
    }

    /// Finds a docked pane (main or floating).
    pub fn find(&self, pane: &PaneRef) -> Option<TabPath> {
        self.state.find_tab(pane)
    }

    /// Where `pane` is.
    pub fn location(&self, pane: &PaneRef) -> PaneLocation {
        if let Some(path) = self.find(pane) {
            return PaneLocation::Docked {
                path,
                floating: !path.surface.is_main(),
            };
        }
        if let Some(group) = self.auto_hidden.iter().position(|g| g.tabs.contains(pane)) {
            return PaneLocation::AutoHidden { group };
        }
        if self.hidden.iter().any(|h| &h.pane == pane) {
            return PaneLocation::Hidden;
        }
        PaneLocation::Absent
    }

    /// `true` when the pane is docked, floating or auto-hidden.
    pub fn is_visible(&self, pane: &PaneRef) -> bool {
        matches!(
            self.location(pane),
            PaneLocation::Docked { .. } | PaneLocation::AutoHidden { .. }
        )
    }

    /// Every docked, floating or auto-hidden pane.
    pub fn visible_panes(&self) -> Vec<PaneRef> {
        let mut panes: Vec<PaneRef> = self
            .state
            .iter_all_tabs()
            .map(|(_, pane)| pane.clone())
            .collect();
        for group in &self.auto_hidden {
            panes.extend(group.tabs.iter().cloned());
        }
        panes
    }

    /// The selected tab of the focused tab group.
    pub fn focused_pane(&self) -> Option<PaneRef> {
        let path = self.state.focused_leaf()?;
        let leaf = self.state.leaf(path).ok()?;
        leaf.tabs.get(leaf.active.0).cloned()
    }

    /// Selects a tab and focuses its group.
    pub fn focus_path(&mut self, path: TabPath) {
        let _ = self.state.set_active_tab(path);
        self.state.set_focused_node_and_surface(path.node_path());
    }

    /// Focuses a docked pane. Returns `false` if it is not docked.
    pub fn focus(&mut self, pane: &PaneRef) -> bool {
        match self.find(pane) {
            Some(path) => {
                self.focus_path(path);
                true
            }
            None => false,
        }
    }

    /// Describes where the tab at `path` sits, ignoring the tabs in `moving`.
    pub fn capture_anchor(&self, path: TabPath, moving: &[PaneRef]) -> RestoreAnchor {
        let Ok(leaf) = self.state.leaf(path.node_path()) else {
            return RestoreAnchor::default();
        };
        let leaf_peers: Vec<PaneRef> = leaf
            .tabs
            .iter()
            .filter(|tab| !moving.contains(tab))
            .cloned()
            .collect();
        let index_in_leaf = leaf
            .tabs
            .iter()
            .position(|tab| moving.contains(tab))
            .unwrap_or(path.tab.0);
        let tree = &self.state[path.surface];
        let node = path.node;

        let split = node.parent().and_then(|parent| {
            let horizontal = match &tree[parent] {
                Node::Horizontal(_) => true,
                Node::Vertical(_) => false,
                _ => return None,
            };
            let fraction = match &tree[parent] {
                Node::Horizontal(split) | Node::Vertical(split) => split.fraction,
                _ => return None,
            };
            let sibling = if node.is_left() {
                parent.right()
            } else {
                parent.left()
            };
            let mut sibling_tabs = Vec::new();
            collect_subtree_tabs(tree, sibling, &mut sibling_tabs);
            let dir = match (horizontal, node.is_left()) {
                (true, true) => SplitDir::Left,
                (true, false) => SplitDir::Right,
                (false, true) => SplitDir::Above,
                (false, false) => SplitDir::Below,
            };
            Some(SplitAnchor {
                dir,
                fraction,
                sibling_tabs,
            })
        });

        let root_rect = tree.root_node().and_then(Node::rect);
        let edge = leaf_edge(tree, node)
            .or_else(|| rect_edge(leaf.rect, root_rect))
            .or_else(|| split.as_ref().map(|s| s.dir.edge()))
            .unwrap_or(DockEdge::Right);
        let size = match root_rect {
            Some(root) if root.is_finite() && leaf.rect.is_finite() && root.is_positive() => {
                Some(if edge.is_vertical_strip() {
                    leaf.rect.width() / root.width()
                } else {
                    leaf.rect.height() / root.height()
                })
            }
            _ => None,
        }
        .map(|s| s.clamp(0.05, 0.9));

        RestoreAnchor {
            edge,
            leaf_peers,
            index_in_leaf,
            split,
            size,
        }
    }

    /// Unpins `pane` (and, with `whole_group`, the other tool windows of its tab group) to an
    /// auto-hide strip. Only tool windows docked in the main window can be unpinned.
    pub fn auto_hide(&mut self, pane: &PaneRef, whole_group: bool) -> bool {
        let Some(path) = self.find(pane) else {
            return false;
        };
        if !path.surface.is_main() || !pane.is_tool() {
            return false;
        }
        let Ok(leaf) = self.state.leaf(path.node_path()) else {
            return false;
        };
        let moving: Vec<PaneRef> = if whole_group {
            leaf.tabs.iter().filter(|t| t.is_tool()).cloned().collect()
        } else {
            vec![pane.clone()]
        };
        let leaf_rect = leaf.rect;
        let anchor = self.capture_anchor(path, &moving);
        let flyout_size = if leaf_rect.is_finite() && leaf_rect.is_positive() {
            if anchor.edge.is_vertical_strip() {
                leaf_rect.width()
            } else {
                leaf_rect.height()
            }
        } else {
            320.0
        }
        .clamp(120.0, 2000.0);
        let active = moving.iter().position(|t| t == pane).unwrap_or(0);
        for tab in &moving {
            self.remove_docked(tab);
        }
        self.auto_hidden.push(AutoHideGroup {
            edge: anchor.edge,
            tabs: moving,
            active,
            anchor,
            flyout_size,
        });
        self.ensure_document_well();
        true
    }

    /// Pins an auto-hidden group back into the dock.
    pub fn pin_group(&mut self, group: usize) -> bool {
        if group >= self.auto_hidden.len() {
            return false;
        }
        let group = self.auto_hidden.remove(group);
        self.restore_tabs(group.tabs, &group.anchor, group.active);
        true
    }

    /// Pins the auto-hide group containing `pane`.
    pub fn pin(&mut self, pane: &PaneRef) -> bool {
        match self.auto_hidden.iter().position(|g| g.tabs.contains(pane)) {
            Some(group) => {
                if let Some(index) = self.auto_hidden[group].tabs.iter().position(|t| t == pane) {
                    self.auto_hidden[group].active = index;
                }
                self.pin_group(group)
            }
            None => false,
        }
    }

    /// Closes a tool window, remembering its location for when it is shown again.
    pub fn hide(&mut self, pane: &PaneRef) -> bool {
        let anchor = match self.location(pane) {
            PaneLocation::Docked { path, .. } => {
                let anchor = self.capture_anchor(path, std::slice::from_ref(pane));
                self.remove_docked(pane);
                anchor
            }
            PaneLocation::AutoHidden { group } => {
                let anchor = self.auto_hidden[group].anchor.clone();
                self.auto_hidden[group].tabs.retain(|t| t != pane);
                let len = self.auto_hidden[group].tabs.len();
                if len == 0 {
                    self.auto_hidden.remove(group);
                } else if self.auto_hidden[group].active >= len {
                    self.auto_hidden[group].active = 0;
                }
                anchor
            }
            PaneLocation::Hidden | PaneLocation::Absent => return false,
        };
        self.hidden.retain(|h| &h.pane != pane);
        self.hidden.push(HiddenPane {
            pane: pane.clone(),
            anchor,
        });
        self.ensure_document_well();
        true
    }

    /// Removes a pane from everywhere, without remembering it. Removing the last document
    /// puts the document well placeholder in its place.
    pub fn remove(&mut self, pane: &PaneRef) -> bool {
        let mut removed = false;
        if pane.belongs_in_document_well()
            && let Some(path) = self.find(pane)
        {
            let others = self
                .state
                .iter_all_tabs()
                .any(|(_, t)| t != pane && t.belongs_in_document_well());
            if !others && let Ok(leaf) = self.state.leaf_mut(path.node_path()) {
                let index = path.tab.0 + 1;
                leaf.insert_tab(TabIndex(index.min(leaf.tabs.len())), PaneRef::DocumentWell);
            }
        }
        removed |= self.remove_docked(pane);
        for group in &mut self.auto_hidden {
            let before = group.tabs.len();
            group.tabs.retain(|t| t != pane);
            removed |= group.tabs.len() != before;
            if group.active >= group.tabs.len() {
                group.active = 0;
            }
        }
        self.auto_hidden.retain(|g| !g.tabs.is_empty());
        let before = self.hidden.len();
        self.hidden.retain(|h| &h.pane != pane);
        removed |= self.hidden.len() != before;
        self.float_anchors.retain(|h| &h.pane != pane);
        self.ensure_document_well();
        removed
    }

    fn remove_docked(&mut self, pane: &PaneRef) -> bool {
        let mut removed = false;
        while let Some(path) = self.find(pane) {
            self.state.remove_tab(path);
            removed = true;
        }
        if self.state.main_surface().is_empty() {
            *self.state.main_surface_mut() = Tree::new(Vec::new());
        }
        removed
    }

    /// Shows a tool window: focuses it if docked, asks for the flyout if auto-hidden,
    /// restores it where it was if it was closed, or places it at `dock` otherwise.
    pub fn show_tool(&mut self, pane: &PaneRef, dock: DefaultDock, size: f32) -> ShowOutcome {
        match self.location(pane) {
            PaneLocation::Docked { path, .. } => {
                self.focus_path(path);
                ShowOutcome::Focused
            }
            PaneLocation::AutoHidden { group } => {
                if let Some(index) = self.auto_hidden[group].tabs.iter().position(|t| t == pane) {
                    self.auto_hidden[group].active = index;
                }
                ShowOutcome::OpenFlyout
            }
            PaneLocation::Hidden => {
                let index = self.hidden.iter().position(|h| &h.pane == pane);
                if let Some(index) = index {
                    let hidden = self.hidden.remove(index);
                    self.restore_tabs(vec![hidden.pane], &hidden.anchor, 0);
                }
                ShowOutcome::Placed
            }
            PaneLocation::Absent => {
                self.place_new(pane.clone(), dock, size);
                ShowOutcome::Placed
            }
        }
    }

    /// Opens or focuses a document in the document well.
    pub fn open_document(&mut self, pane: &PaneRef) {
        if self.focus(pane) {
            return;
        }
        self.ensure_document_well();
        let target = self.document_leaf();
        match target {
            Some(node_path) => {
                if let Ok(leaf) = self.state.leaf_mut(node_path) {
                    leaf.append_tab(pane.clone());
                }
                let placeholder =
                    self.state.leaf(node_path).ok().and_then(|leaf| {
                        leaf.tabs.iter().position(|t| *t == PaneRef::DocumentWell)
                    });
                if let Some(index) = placeholder {
                    self.state.remove_tab(TabPath::new(
                        node_path.surface,
                        node_path.node,
                        TabIndex(index),
                    ));
                }
                self.focus(pane);
            }
            None => {
                self.state.push_to_first_leaf(pane.clone());
                self.focus(pane);
            }
        }
    }

    /// Moves a docked pane into a floating window near `near`.
    pub fn float(&mut self, pane: &PaneRef) -> bool {
        let Some(path) = self.find(pane) else {
            return false;
        };
        if !path.surface.is_main() {
            return false;
        }
        let anchor = self.capture_anchor(path, std::slice::from_ref(pane));
        let rect = self
            .state
            .leaf(path.node_path())
            .ok()
            .map(|leaf| leaf.rect)
            .filter(|r| r.is_finite() && r.is_positive())
            .map(|r| {
                Rect::from_min_size(r.min + vec2(32.0, 32.0), r.size().max(vec2(320.0, 240.0)))
            })
            .unwrap_or_else(|| {
                Rect::from_min_size(
                    pos2(DEFAULT_FLOAT_RECT[0], DEFAULT_FLOAT_RECT[1]),
                    vec2(DEFAULT_FLOAT_RECT[2], DEFAULT_FLOAT_RECT[3]) / 0.8,
                )
            });
        self.float_anchors.retain(|h| &h.pane != pane);
        self.float_anchors.push(HiddenPane {
            pane: pane.clone(),
            anchor,
        });
        let surface = self.state.detach_tab(path, rect);
        if let Some(window) = self.state.get_window_state_mut(surface) {
            window.set_position(rect.min);
        }
        self.ensure_document_well();
        true
    }

    /// Docks a floating pane back where it came from (or at `dock`).
    pub fn dock(&mut self, pane: &PaneRef, dock: DefaultDock, size: f32) -> bool {
        let Some(path) = self.find(pane) else {
            return false;
        };
        if path.surface.is_main() {
            return false;
        }
        self.remove_docked(pane);
        let anchor = self
            .float_anchors
            .iter()
            .position(|h| &h.pane == pane)
            .map(|index| self.float_anchors.remove(index).anchor);
        match anchor {
            Some(anchor) => self.restore_tabs(vec![pane.clone()], &anchor, 0),
            None => {
                let dock = if dock == DefaultDock::Float {
                    DefaultDock::Right
                } else {
                    dock
                };
                self.place_new(pane.clone(), dock, size);
            }
        }
        true
    }

    /// Moves a pane (docked anywhere, or floating) to a new full-length group along an
    /// outer edge of the main window, like dropping it on a VS outer docking guide.
    pub fn dock_to_edge(&mut self, pane: &PaneRef, edge: DockEdge) -> bool {
        if *pane == PaneRef::DocumentWell || !self.remove_docked(pane) {
            return false;
        }
        self.float_anchors.retain(|h| &h.pane != pane);
        self.ensure_document_well();
        self.dock_at_edge(vec![pane.clone()], edge, default_edge_size(edge));
        self.focus(pane);
        true
    }

    /// Puts tabs back where `anchor` says, falling back to the anchor's window edge.
    pub fn restore_tabs(&mut self, tabs: Vec<PaneRef>, anchor: &RestoreAnchor, active: usize) {
        if tabs.is_empty() {
            return;
        }
        let selected = tabs.get(active).cloned().unwrap_or_else(|| tabs[0].clone());

        if let Some(path) = anchor.leaf_peers.iter().find_map(|peer| self.find(peer))
            && let Ok(leaf) = self.state.leaf_mut(path.node_path())
        {
            let start = anchor.index_in_leaf.min(leaf.tabs.len());
            for (offset, tab) in tabs.into_iter().enumerate() {
                leaf.insert_tab(TabIndex(start + offset), tab);
            }
            self.focus(&selected);
            return;
        }

        if let Some(split) = &anchor.split {
            let tree = self.state.main_surface();
            let nodes: Vec<NodeIndex> = split
                .sibling_tabs
                .iter()
                .filter_map(|tab| tree.find_tab(tab).map(|(node, _)| node))
                .collect();
            if let Some(lca) = lowest_common_ancestor(&nodes) {
                self.state.split(
                    NodePath::new(SurfaceIndex::main(), lca),
                    split_dir_to_egui(split.dir),
                    sanitize_fraction(split.fraction),
                    Node::leaf_with(tabs),
                );
                self.focus(&selected);
                return;
            }
        }

        let size = anchor
            .size
            .unwrap_or_else(|| default_edge_size(anchor.edge));
        self.dock_at_edge(tabs, anchor.edge, size);
        self.focus(&selected);
    }

    fn place_new(&mut self, pane: PaneRef, dock: DefaultDock, size: f32) {
        let edge = match dock {
            DefaultDock::Left => DockEdge::Left,
            DefaultDock::Right => DockEdge::Right,
            DefaultDock::Top => DockEdge::Top,
            DefaultDock::Bottom => DockEdge::Bottom,
            DefaultDock::Document => {
                self.ensure_document_well();
                match self.document_leaf() {
                    Some(path) => {
                        if let Ok(leaf) = self.state.leaf_mut(path) {
                            leaf.append_tab(pane.clone());
                        }
                    }
                    None => self.state.push_to_first_leaf(pane.clone()),
                }
                self.focus(&pane);
                return;
            }
            DefaultDock::Float => {
                let surface = self.state.add_window(vec![pane.clone()]);
                if let Some(window) = self.state.get_window_state_mut(surface) {
                    let [x, y, w, h] = DEFAULT_FLOAT_RECT;
                    window.set_position(pos2(x, y)).set_size(vec2(w, h));
                }
                self.focus(&pane);
                return;
            }
        };
        let size = sanitize_fraction(size).clamp(0.08, 0.8);

        let tree = self.state.main_surface();
        let existing = (0..tree.len()).map(NodeIndex).find(|&node| {
            matches!(&tree[node], Node::Leaf(leaf) if !leaf.tabs.is_empty() && leaf.tabs.iter().all(PaneRef::is_tool))
                && leaf_edge(tree, node) == Some(edge)
        });
        if let Some(node) = existing {
            if let Ok(leaf) = self.state.main_surface_mut().leaf_mut(node) {
                leaf.append_tab(pane.clone());
            }
            self.focus(&pane);
            return;
        }

        if matches!(edge, DockEdge::Top | DockEdge::Bottom)
            && let Some(well) = self.document_leaf().filter(|p| p.surface.is_main())
        {
            let (split, fraction) = if edge == DockEdge::Bottom {
                (Split::Below, 1.0 - size)
            } else {
                (Split::Above, size)
            };
            self.state
                .split(well, split, fraction, Node::leaf(pane.clone()));
            self.focus(&pane);
            return;
        }
        self.dock_at_edge(vec![pane.clone()], edge, size);
        self.focus(&pane);
    }

    fn dock_at_edge(&mut self, tabs: Vec<PaneRef>, edge: DockEdge, size: f32) {
        let size = sanitize_fraction(size);
        let tree = self.state.main_surface_mut();
        if tree.is_empty() || tree.num_tabs() == 0 {
            *tree = Tree::new(tabs);
            return;
        }
        let (split, fraction) = match edge {
            DockEdge::Left => (Split::Left, size),
            DockEdge::Right => (Split::Right, 1.0 - size),
            DockEdge::Top => (Split::Above, size),
            DockEdge::Bottom => (Split::Below, 1.0 - size),
        };
        self.state
            .split(NodePath::MAIN_ROOT, split, fraction, Node::leaf_with(tabs));
    }

    /// The tab group documents open into: the focused group if it holds documents,
    /// otherwise the first group holding documents or the document well placeholder.
    pub fn document_leaf(&self) -> Option<NodePath> {
        if let Some(focused) = self.state.focused_leaf()
            && let Ok(leaf) = self.state.leaf(focused)
            && leaf.tabs.iter().any(PaneRef::belongs_in_document_well)
        {
            return Some(focused);
        }
        self.state
            .iter_leaves()
            .find(|(_, leaf)| leaf.tabs.contains(&PaneRef::DocumentWell))
            .or_else(|| {
                self.state
                    .iter_leaves()
                    .find(|(_, leaf)| leaf.tabs.iter().any(PaneRef::belongs_in_document_well))
            })
            .map(|(path, _)| path)
    }

    /// Makes sure the document well exists somewhere.
    pub fn ensure_document_well(&mut self) {
        let has_well = self
            .state
            .iter_all_tabs()
            .any(|(_, tab)| tab.belongs_in_document_well());
        if has_well {
            return;
        }
        let tree = self.state.main_surface_mut();
        if tree.is_empty() || tree.num_tabs() == 0 {
            *tree = Tree::new(vec![PaneRef::DocumentWell]);
            return;
        }
        self.state.split(
            NodePath::MAIN_ROOT,
            Split::Right,
            0.3,
            Node::leaf(PaneRef::DocumentWell),
        );
    }

    /// Rect of a docked pane's tab group, if it has been laid out.
    pub fn leaf_rect(&self, pane: &PaneRef) -> Option<Rect> {
        let path = self.find(pane)?;
        let rect = self.state.leaf(path.node_path()).ok()?.rect;
        (rect.is_finite() && rect.is_positive()).then_some(rect)
    }

    /// Top-left of the main surface, if laid out.
    pub fn main_origin(&self) -> Option<Pos2> {
        self.state
            .main_surface()
            .root_node()
            .and_then(Node::rect)
            .filter(|r| r.is_finite())
            .map(|r| r.min)
    }

    /// Size of the main surface, if laid out.
    pub fn main_size(&self) -> Option<Vec2> {
        self.state
            .main_surface()
            .root_node()
            .and_then(Node::rect)
            .filter(|r| r.is_finite())
            .map(|r| r.size())
    }
}

fn split_dir_to_egui(dir: SplitDir) -> Split {
    match dir {
        SplitDir::Left => Split::Left,
        SplitDir::Right => Split::Right,
        SplitDir::Above => Split::Above,
        SplitDir::Below => Split::Below,
    }
}

fn collect_subtree_tabs(tree: &Tree<PaneRef>, node: NodeIndex, out: &mut Vec<PaneRef>) {
    if node.0 >= tree.len() {
        return;
    }
    match &tree[node] {
        Node::Leaf(leaf) => out.extend(leaf.tabs.iter().cloned()),
        Node::Horizontal(_) | Node::Vertical(_) => {
            collect_subtree_tabs(tree, node.left(), out);
            collect_subtree_tabs(tree, node.right(), out);
        }
        Node::Empty => {}
    }
}

fn subtree_has_well(tree: &Tree<PaneRef>, node: NodeIndex) -> bool {
    if node.0 >= tree.len() {
        return false;
    }
    match &tree[node] {
        Node::Leaf(leaf) => leaf.tabs.iter().any(PaneRef::belongs_in_document_well),
        Node::Horizontal(_) | Node::Vertical(_) => {
            subtree_has_well(tree, node.left()) || subtree_has_well(tree, node.right())
        }
        Node::Empty => false,
    }
}

/// The side of the document well a node is docked on.
fn leaf_edge(tree: &Tree<PaneRef>, node: NodeIndex) -> Option<DockEdge> {
    let mut current = node;
    while let Some(parent) = current.parent() {
        let sibling = if current.is_left() {
            parent.right()
        } else {
            parent.left()
        };
        if subtree_has_well(tree, sibling) {
            return match (&tree[parent], current.is_left()) {
                (Node::Horizontal(_), true) => Some(DockEdge::Left),
                (Node::Horizontal(_), false) => Some(DockEdge::Right),
                (Node::Vertical(_), true) => Some(DockEdge::Top),
                (Node::Vertical(_), false) => Some(DockEdge::Bottom),
                _ => None,
            };
        }
        current = parent;
    }
    None
}

fn rect_edge(rect: Rect, root: Option<Rect>) -> Option<DockEdge> {
    let root = root?;
    if !rect.is_finite() || !root.is_finite() || !root.is_positive() {
        return None;
    }
    let center = rect.center();
    let distances = [
        (DockEdge::Left, (center.x - root.left()) / root.width()),
        (DockEdge::Right, (root.right() - center.x) / root.width()),
        (DockEdge::Top, (center.y - root.top()) / root.height()),
        (DockEdge::Bottom, (root.bottom() - center.y) / root.height()),
    ];
    distances
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(edge, _)| edge)
}

fn lowest_common_ancestor(nodes: &[NodeIndex]) -> Option<NodeIndex> {
    let mut iter = nodes.iter().copied();
    let first = iter.next()?;
    Some(iter.fold(first, |a, b| {
        let (mut a, mut b) = (a, b);
        while a != b {
            if a.0 > b.0 {
                a = a.parent().unwrap_or(NodeIndex::root());
            } else {
                b = b.parent().unwrap_or(NodeIndex::root());
            }
        }
        a
    }))
}

fn capture_node(tree: &Tree<PaneRef>, node: NodeIndex) -> Option<LayoutNode> {
    if node.0 >= tree.len() {
        return None;
    }
    match &tree[node] {
        Node::Empty => None,
        Node::Leaf(leaf) => {
            if leaf.tabs.is_empty() {
                None
            } else {
                Some(LayoutNode::Leaf {
                    tabs: leaf.tabs.clone(),
                    active: leaf.active.0.min(leaf.tabs.len() - 1),
                })
            }
        }
        Node::Horizontal(split) | Node::Vertical(split) => {
            let axis = if tree[node].is_horizontal() {
                SplitAxis::LeftRight
            } else {
                SplitAxis::TopBottom
            };
            match (
                capture_node(tree, node.left()),
                capture_node(tree, node.right()),
            ) {
                (Some(first), Some(second)) => {
                    Some(LayoutNode::split(axis, split.fraction, first, second))
                }
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}

fn build_tree(root: &LayoutNode) -> Tree<PaneRef> {
    let mut tree = Tree::new(root.leftmost_tabs().to_vec());
    apply_node(&mut tree, NodeIndex::root(), root);
    tree
}

fn apply_node(tree: &mut Tree<PaneRef>, index: NodeIndex, node: &LayoutNode) {
    match node {
        LayoutNode::Leaf { active, .. } => {
            if let Ok(leaf) = tree.leaf_mut(index) {
                let _ = leaf.set_active_tab(TabIndex(*active));
            }
        }
        LayoutNode::Split {
            axis,
            fraction,
            first,
            second,
        } => {
            let split = match axis {
                SplitAxis::LeftRight => Split::Right,
                SplitAxis::TopBottom => Split::Below,
            };
            tree.split(
                index,
                split,
                sanitize_fraction(*fraction),
                Node::leaf_with(second.leftmost_tabs().to_vec()),
            );
            apply_node(tree, index.left(), first);
            apply_node(tree, index.right(), second);
        }
    }
}

fn snapshot_has_well(snapshot: &LayoutSnapshot) -> bool {
    snapshot
        .main
        .iter()
        .flat_map(LayoutNode::panes)
        .any(PaneRef::belongs_in_document_well)
        || snapshot
            .floating
            .iter()
            .flat_map(|w| w.root.panes())
            .any(PaneRef::belongs_in_document_well)
}

fn ensure_well_in_snapshot(snapshot: &mut LayoutSnapshot) {
    if snapshot_has_well(snapshot) {
        return;
    }
    let well = LayoutNode::leaf(vec![PaneRef::DocumentWell]);
    snapshot.main = Some(match snapshot.main.take() {
        None => well,
        Some(main) => LayoutNode::split(SplitAxis::LeftRight, 0.3, main, well),
    });
}

fn replace_first_document(node: &mut LayoutNode, keep: &dyn Fn(&PaneRef) -> bool) -> bool {
    match node {
        LayoutNode::Leaf { tabs, .. } => {
            if let Some(tab) = tabs
                .iter_mut()
                .find(|t| t.belongs_in_document_well() && !keep(t))
            {
                *tab = PaneRef::DocumentWell;
                true
            } else {
                false
            }
        }
        LayoutNode::Split { first, second, .. } => {
            replace_first_document(first, keep) || replace_first_document(second, keep)
        }
    }
}

/// Prunes a snapshot but keeps the document well's position when every document goes away.
pub(crate) fn prune_keeping_well(snapshot: &mut LayoutSnapshot, keep: &dyn Fn(&PaneRef) -> bool) {
    let survivors = snapshot
        .visible_panes()
        .into_iter()
        .any(|p| p.belongs_in_document_well() && keep(p));
    if !survivors {
        let replaced = snapshot
            .main
            .as_mut()
            .is_some_and(|main| replace_first_document(main, keep));
        if !replaced {
            for window in &mut snapshot.floating {
                if replace_first_document(&mut window.root, keep) {
                    break;
                }
            }
        }
    }
    snapshot.prune(|p| *p == PaneRef::DocumentWell || keep(p));
    ensure_well_in_snapshot(snapshot);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: &str) -> PaneRef {
        PaneRef::tool(id)
    }

    fn doc(uri: &str) -> PaneRef {
        PaneRef::document("t.doc", uri)
    }

    fn vs_layout() -> LayoutSnapshot {
        LayoutSnapshot::builder()
            .documents([doc("a"), doc("b")])
            .left([tool("t.explorer"), tool("t.classes")])
            .right([tool("t.props")])
            .bottom([tool("t.output"), tool("t.errors")])
            .build()
    }

    #[test]
    fn snapshot_roundtrip_is_identity() {
        let layout = vs_layout();
        let engine = DockEngine::from_snapshot(&layout);
        assert_eq!(engine.snapshot(), layout);
        let again = DockEngine::from_snapshot(&engine.snapshot());
        assert_eq!(again.snapshot(), layout);
    }

    #[test]
    fn floating_windows_roundtrip() {
        let layout = LayoutSnapshot::builder()
            .left([tool("t.explorer")])
            .float(
                [10.0, 20.0, 300.0, 200.0],
                [tool("t.props"), tool("t.output")],
            )
            .build();
        let engine = DockEngine::from_snapshot(&layout);
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.floating.len(), 1);
        assert_eq!(
            snapshot.floating[0].root,
            LayoutNode::leaf(vec![tool("t.props"), tool("t.output")])
        );
        assert!(matches!(
            engine.location(&tool("t.props")),
            PaneLocation::Docked { floating: true, .. }
        ));
    }

    #[test]
    fn auto_hide_and_pin_restores_exact_layout() {
        let layout = vs_layout();
        let mut engine = DockEngine::from_snapshot(&layout);
        assert!(engine.auto_hide(&tool("t.output"), true));
        assert_eq!(engine.auto_hidden.len(), 1);
        assert_eq!(engine.auto_hidden[0].edge, DockEdge::Bottom);
        assert_eq!(
            engine.auto_hidden[0].tabs,
            vec![tool("t.output"), tool("t.errors")]
        );
        assert!(
            !engine
                .state
                .iter_all_tabs()
                .any(|(_, t)| *t == tool("t.output"))
        );

        assert!(engine.pin(&tool("t.output")));
        assert!(engine.auto_hidden.is_empty());
        assert_eq!(engine.snapshot().main, layout.main);
    }

    #[test]
    fn auto_hide_edges_follow_document_well() {
        let mut engine = DockEngine::from_snapshot(&vs_layout());
        engine.auto_hide(&tool("t.explorer"), true);
        engine.auto_hide(&tool("t.props"), true);
        let edges: Vec<_> = engine.auto_hidden.iter().map(|g| g.edge).collect();
        assert_eq!(edges, vec![DockEdge::Left, DockEdge::Right]);
    }

    #[test]
    fn single_tab_auto_hide_returns_to_its_group() {
        let mut engine = DockEngine::from_snapshot(&vs_layout());
        engine.auto_hide(&tool("t.classes"), false);
        assert_eq!(
            engine.auto_hidden[0].anchor.leaf_peers,
            vec![tool("t.explorer")]
        );
        assert_eq!(engine.auto_hidden[0].anchor.index_in_leaf, 1);
        engine.pin(&tool("t.classes"));
        let restored = engine.snapshot().main.unwrap();
        let original = vs_layout().main.unwrap();
        assert_eq!(restored.panes(), original.panes());
        assert_eq!(engine.focused_pane(), Some(tool("t.classes")));
    }

    #[test]
    fn restore_uses_sibling_when_peers_are_gone() {
        let mut engine = DockEngine::from_snapshot(&vs_layout());
        engine.auto_hide(&tool("t.props"), true);
        engine.hide(&tool("t.output"));
        engine.hide(&tool("t.errors"));
        engine.pin(&tool("t.props"));
        let main = engine.snapshot().main.unwrap();
        match main {
            LayoutNode::Split {
                axis: SplitAxis::LeftRight,
                second,
                ..
            } => match *second {
                LayoutNode::Split {
                    axis: SplitAxis::LeftRight,
                    ref second,
                    ..
                } => assert_eq!(**second, LayoutNode::leaf(vec![tool("t.props")])),
                ref other => panic!("unexpected {other:?}"),
            },
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn restore_falls_back_to_edge() {
        let layout = LayoutSnapshot::builder()
            .auto_hide(DockEdge::Left, [tool("t.explorer")])
            .build();
        let mut engine = DockEngine::from_snapshot(&layout);
        engine.pin(&tool("t.explorer"));
        match engine.snapshot().main.unwrap() {
            LayoutNode::Split {
                axis,
                fraction,
                first,
                second,
            } => {
                assert_eq!(axis, SplitAxis::LeftRight);
                assert!((fraction - default_edge_size(DockEdge::Left)).abs() < 1e-6);
                assert_eq!(*first, LayoutNode::leaf(vec![tool("t.explorer")]));
                assert_eq!(*second, LayoutNode::leaf(vec![PaneRef::DocumentWell]));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn hide_then_show_restores_position() {
        let layout = vs_layout();
        let mut engine = DockEngine::from_snapshot(&layout);
        assert!(engine.hide(&tool("t.errors")));
        assert_eq!(engine.location(&tool("t.errors")), PaneLocation::Hidden);
        assert_eq!(
            engine.show_tool(&tool("t.errors"), DefaultDock::Right, 0.2),
            ShowOutcome::Placed
        );
        let restored = engine.snapshot().main.unwrap();
        let original = layout.main.unwrap();
        assert_eq!(restored.panes(), original.panes());
        assert_eq!(
            engine.focused_pane(),
            Some(tool("t.errors")),
            "shown tool window gets focus"
        );
    }

    #[test]
    fn new_tools_join_existing_edge_groups() {
        let mut engine = DockEngine::from_snapshot(&vs_layout());
        engine.show_tool(&tool("t.new"), DefaultDock::Left, 0.2);
        let path = engine.find(&tool("t.new")).unwrap();
        let leaf = engine.state.leaf(path.node_path()).unwrap();
        assert!(leaf.tabs.contains(&tool("t.explorer")));

        engine.show_tool(&tool("t.bottom"), DefaultDock::Bottom, 0.3);
        let path = engine.find(&tool("t.bottom")).unwrap();
        let leaf = engine.state.leaf(path.node_path()).unwrap();
        assert!(leaf.tabs.contains(&tool("t.output")));
    }

    #[test]
    fn new_bottom_tool_splits_document_well() {
        let layout = LayoutSnapshot::builder().left([tool("t.explorer")]).build();
        let mut engine = DockEngine::from_snapshot(&layout);
        engine.show_tool(&tool("t.output"), DefaultDock::Bottom, 0.25);
        let main = engine.snapshot().main.unwrap();
        let LayoutNode::Split { second, .. } = main else {
            panic!("expected split");
        };
        match *second {
            LayoutNode::Split {
                axis,
                fraction,
                ref first,
                ref second,
            } => {
                assert_eq!(axis, SplitAxis::TopBottom);
                assert!((fraction - 0.75).abs() < 1e-6);
                assert_eq!(**first, LayoutNode::leaf(vec![PaneRef::DocumentWell]));
                assert_eq!(**second, LayoutNode::leaf(vec![tool("t.output")]));
            }
            ref other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn documents_replace_and_restore_placeholder() {
        let mut engine = DockEngine::from_snapshot(&LayoutSnapshot::builder().build());
        engine.open_document(&doc("x"));
        assert!(engine.find(&PaneRef::DocumentWell).is_none());
        engine.open_document(&doc("y"));
        engine.remove(&doc("x"));
        assert!(engine.find(&PaneRef::DocumentWell).is_none());
        engine.remove(&doc("y"));
        assert!(engine.find(&PaneRef::DocumentWell).is_some());
        assert_eq!(
            engine.snapshot().main,
            Some(LayoutNode::leaf(vec![PaneRef::DocumentWell]))
        );
    }

    #[test]
    fn retained_keeps_well_position() {
        let engine = DockEngine::from_snapshot(&vs_layout());
        let pruned = engine.retained(|p| !p.is_document() && *p != tool("t.props"));
        let snapshot = pruned.snapshot();
        assert!(snapshot.contains(&PaneRef::DocumentWell));
        assert!(!snapshot.contains(&tool("t.props")));
        assert!(snapshot.contains(&tool("t.output")));
        let LayoutNode::Split { first, .. } = snapshot.main.unwrap() else {
            panic!("expected split");
        };
        assert_eq!(
            *first,
            LayoutNode::leaf(vec![tool("t.explorer"), tool("t.classes")])
        );
    }

    #[test]
    fn float_and_dock_roundtrip() {
        let layout = vs_layout();
        let mut engine = DockEngine::from_snapshot(&layout);
        assert!(engine.float(&tool("t.props")));
        assert!(matches!(
            engine.location(&tool("t.props")),
            PaneLocation::Docked { floating: true, .. }
        ));
        assert!(engine.dock(&tool("t.props"), DefaultDock::Right, 0.2));
        assert_eq!(engine.snapshot().main, layout.main);
        assert!(engine.snapshot().floating.is_empty());
    }

    #[test]
    fn floating_tool_docks_to_outer_edge() {
        let mut engine = DockEngine::from_snapshot(&vs_layout());
        assert!(engine.float(&tool("t.output")));
        assert!(engine.dock_to_edge(&tool("t.output"), DockEdge::Bottom));
        let snapshot = engine.snapshot();
        assert!(snapshot.floating.is_empty());
        // A full-width group: the root splits with the tool below everything else.
        let LayoutNode::Split {
            axis,
            first,
            second,
            ..
        } = snapshot.main.unwrap()
        else {
            panic!("expected split");
        };
        assert_eq!(axis, SplitAxis::TopBottom);
        assert!(first.contains(&doc("a")));
        assert_eq!(*second, LayoutNode::leaf(vec![tool("t.output")]));
        assert_eq!(engine.focused_pane(), Some(tool("t.output")));
    }

    #[test]
    fn docked_tool_moves_to_outer_edge() {
        let mut engine = DockEngine::from_snapshot(&vs_layout());
        assert!(engine.dock_to_edge(&tool("t.props"), DockEdge::Left));
        let LayoutNode::Split {
            axis,
            first,
            second,
            ..
        } = engine.snapshot().main.unwrap()
        else {
            panic!("expected split");
        };
        assert_eq!(axis, SplitAxis::LeftRight);
        assert_eq!(*first, LayoutNode::leaf(vec![tool("t.props")]));
        assert!(second.contains(&doc("a")));
        assert!(!engine.dock_to_edge(&PaneRef::DocumentWell, DockEdge::Top));
        assert!(!engine.dock_to_edge(&tool("t.missing"), DockEdge::Top));
    }

    #[test]
    fn removing_everything_never_panics() {
        let mut engine = DockEngine::from_snapshot(&vs_layout());
        for pane in engine.visible_panes() {
            engine.remove(&pane);
        }
        assert_eq!(
            engine.snapshot().main,
            Some(LayoutNode::leaf(vec![PaneRef::DocumentWell]))
        );
        engine.show_tool(&tool("t.output"), DefaultDock::Bottom, 0.3);
        engine.auto_hide(&tool("t.output"), true);
        engine.pin(&tool("t.output"));
        assert!(engine.find(&tool("t.output")).is_some());
    }
}
