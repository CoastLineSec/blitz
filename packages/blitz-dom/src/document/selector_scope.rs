//! Opt-in selector relationships and document-local author style definitions.
//! Selector ownership can differ from rendered parentage. No layout wrappers
//! or alternate traversal tree are required for inheritance or layout.

use super::BaseDocument;
use crate::node::SelectorScopeData;
use blitz_traits::node_id::NodeId;
use style::author_styles::AuthorStyles;
use style::invalidation::element::restyle_hints::RestyleHint;
use style::servo_arc::Arc as ServoArc;
use style::stylesheets::{AllRules, CssRule, CustomMediaMap, StylesheetInDocument};
use style::stylesheets::{DocumentStyleSheet, Origin};

/// A document-local identity for an immutable selector scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SelectorScopeId {
    document_id: usize,
    serial: usize,
}

impl SelectorScopeId {
    /// The document which allocated this scope.
    pub fn document_id(self) -> usize {
        self.document_id
    }

    /// The monotonically allocated serial within the document.
    pub fn serial(self) -> usize {
        self.serial
    }
}

/// A stable handle, not a snapshot of the device-dependent cascade.
#[derive(Clone)]
pub struct SelectorScope {
    id: SelectorScopeId,
}

// Only definitions with conditional rules need to retain the ordered sheets.
// Each document owns its definitions, independent of the number of instances.
pub(super) enum ScopeStyles {
    Static(ServoArc<style::stylist::CascadeData>),
    Responsive(Box<AuthorStyles<DocumentStyleSheet>>),
}

impl ScopeStyles {
    fn data(&self) -> &ServoArc<style::stylist::CascadeData> {
        match self {
            Self::Static(data) => data,
            Self::Responsive(styles) => &styles.data,
        }
    }
}

impl SelectorScope {
    /// Return this selector scope's document-local identity.
    pub fn id(&self) -> SelectorScopeId {
        self.id
    }
}

/// A document-local identity for one selector scope instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SelectorScopeInstanceId {
    document_id: usize,
    serial: usize,
}

impl SelectorScopeInstanceId {
    /// The document which allocated this scope instance.
    pub fn document_id(self) -> usize {
        self.document_id
    }

    /// The monotonically allocated serial within the document.
    pub fn serial(self) -> usize {
        self.serial
    }
}

/// One instance-local use of a shared selector scope definition.
#[derive(Clone)]
pub struct SelectorScopeInstance {
    id: SelectorScopeInstanceId,
    scope_id: SelectorScopeId,
}

impl SelectorScopeInstance {
    /// Return this selector scope instance's document-local identity.
    pub fn id(&self) -> SelectorScopeInstanceId {
        self.id
    }

    /// Return the immutable scope definition used by this instance.
    pub fn scope_id(&self) -> SelectorScopeId {
        self.scope_id
    }
}

/// Selector-only element relationships for a node.
///
/// These relationships do not affect style inheritance, layout, painting, or
/// hit testing, all of which continue to use the document tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectorRelations {
    pub parent: Option<NodeId>,
    pub previous_sibling: Option<NodeId>,
    pub next_sibling: Option<NodeId>,
    pub first_child: Option<NodeId>,
}

/// Failure to construct or assign a selector scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectorScopeError {
    /// The finite document-local scope serial was exhausted.
    ScopeIdentityExhausted,
    /// The finite document-local scope-instance serial was exhausted.
    ScopeInstanceIdentityExhausted,
    /// A scope allocated by another document was supplied.
    ForeignScope,
    /// A referenced node does not exist in this document.
    MissingNode(NodeId),
    /// A referenced node is not an element and cannot participate in selector
    /// traversal.
    NonElementNode(NodeId),
    /// A node was assigned to a different immutable scope instance.
    ScopeMembershipConflict(NodeId),
    /// A node was assigned a different immutable selector relation.
    SelectorRelationsConflict(NodeId),
}

impl std::fmt::Display for SelectorScopeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ScopeIdentityExhausted => {
                formatter.write_str("selector scope identity exhausted")
            }
            Self::ScopeInstanceIdentityExhausted => {
                formatter.write_str("selector scope instance identity exhausted")
            }
            Self::ForeignScope => formatter.write_str("selector scope belongs to another document"),
            Self::MissingNode(node_id) => {
                write!(formatter, "selector node {node_id} does not exist")
            }
            Self::NonElementNode(node_id) => {
                write!(formatter, "selector node {node_id} is not an element")
            }
            Self::ScopeMembershipConflict(node_id) => {
                write!(
                    formatter,
                    "selector node {node_id} already has another scope"
                )
            }
            Self::SelectorRelationsConflict(node_id) => {
                write!(
                    formatter,
                    "selector node {node_id} already has other relations"
                )
            }
        }
    }
}

impl std::error::Error for SelectorScopeError {}

impl BaseDocument {
    /// Parse an author stylesheet without installing it globally.
    pub fn make_author_stylesheet(&self, css: impl AsRef<str>) -> DocumentStyleSheet {
        self.make_stylesheet(css, Origin::Author)
    }

    /// Build one immutable selector scope from already parsed author sheets.
    ///
    /// The returned scope can be shared by every matching scope instance in
    /// this document without reparsing the supplied stylesheets.
    pub fn create_selector_scope(
        &mut self,
        stylesheets: impl IntoIterator<Item = DocumentStyleSheet>,
    ) -> Result<SelectorScope, SelectorScopeError> {
        let serial = self
            .selector_styles
            .len()
            .checked_add(1)
            .ok_or(SelectorScopeError::ScopeIdentityExhausted)?;
        let guard = self.guard.read();
        let mut styles = AuthorStyles::<DocumentStyleSheet>::new();
        let custom_media = CustomMediaMap::default();
        for stylesheet in stylesheets {
            styles.stylesheets.append_stylesheet(stylesheet, &guard);
        }
        styles.flush(&mut self.stylist, &guard);
        // Inspect the parsed tree, including inactive nested media rules.
        let responsive = styles.stylesheets.iter().any(|sheet| {
            sheet
                .media(&guard)
                .is_some_and(|m| !m.media_queries.is_empty())
                || sheet
                    .contents(&guard)
                    .iter_rules::<AllRules, _>(self.stylist.device(), &custom_media, &guard)
                    .any(|rule| matches!(rule, CssRule::Media(_) | CssRule::Import(_)))
        });
        self.selector_styles.push(if responsive {
            ScopeStyles::Responsive(Box::new(styles))
        } else {
            ScopeStyles::Static(styles.data)
        });
        Ok(SelectorScope {
            id: SelectorScopeId {
                document_id: self.id,
                serial,
            },
        })
    }

    /// Create one instance-local use of a shared selector scope definition.
    pub fn create_selector_scope_instance(
        &mut self,
        scope: &SelectorScope,
    ) -> Result<SelectorScopeInstance, SelectorScopeError> {
        if scope.id.document_id != self.id {
            return Err(SelectorScopeError::ForeignScope);
        }
        let serial = self.next_selector_scope_instance_serial;
        self.next_selector_scope_instance_serial = serial
            .checked_add(1)
            .ok_or(SelectorScopeError::ScopeInstanceIdentityExhausted)?;
        Ok(SelectorScopeInstance {
            id: SelectorScopeInstanceId {
                document_id: self.id,
                serial,
            },
            scope_id: scope.id,
        })
    }

    /// Assign immutable selector-scope membership to an element.
    ///
    /// Callers should configure selector scopes before the first style
    /// resolution. This changes selector rule eligibility only.
    pub fn set_node_selector_scope(
        &mut self,
        node_id: NodeId,
        scope_root: NodeId,
        instance: &SelectorScopeInstance,
    ) -> Result<(), SelectorScopeError> {
        if instance.id.document_id != self.id {
            return Err(SelectorScopeError::ForeignScope);
        }
        self.validate_selector_element(node_id)?;
        self.validate_selector_element(scope_root)?;
        let membership = SelectorScopeData {
            scope_id: instance.scope_id,
            instance_id: instance.id,
            root: scope_root,
            cascade_data: self.selector_styles[instance.scope_id.serial - 1]
                .data()
                .clone(),
        };
        for target_id in [scope_root, node_id] {
            match self.nodes[target_id].selector_scope.as_ref() {
                Some(existing)
                    if existing.scope_id == membership.scope_id
                        && existing.instance_id == membership.instance_id
                        && existing.root == membership.root => {}
                Some(_) => return Err(SelectorScopeError::ScopeMembershipConflict(target_id)),
                None => {}
            }
        }
        for target_id in [scope_root, node_id] {
            if self.nodes[target_id].selector_scope.is_none() {
                self.nodes[target_id].selector_scope = Some(membership.clone());
            }
        }
        Ok(())
    }

    /// Assign selector-only element relationships to a node.
    ///
    /// Callers should configure the complete finite relation before the first
    /// style resolution. Rendered parentage remains unchanged.
    pub fn set_node_selector_relations(
        &mut self,
        node_id: NodeId,
        relations: SelectorRelations,
    ) -> Result<(), SelectorScopeError> {
        self.validate_selector_element(node_id)?;
        for related in [
            relations.parent,
            relations.previous_sibling,
            relations.next_sibling,
            relations.first_child,
        ]
        .into_iter()
        .flatten()
        {
            self.validate_selector_element(related)?;
        }
        match self.nodes[node_id].selector_relations {
            Some(existing) if existing == relations => {}
            Some(_) => return Err(SelectorScopeError::SelectorRelationsConflict(node_id)),
            None => self.nodes[node_id].selector_relations = Some(relations),
        }
        Ok(())
    }

    fn validate_selector_element(&self, node_id: NodeId) -> Result<(), SelectorScopeError> {
        let node = self
            .nodes
            .get(node_id)
            .ok_or(SelectorScopeError::MissingNode(node_id))?;
        if !node.is_element() {
            return Err(SelectorScopeError::NonElementNode(node_id));
        }
        Ok(())
    }

    pub(super) fn refresh_selector_styles(&mut self) {
        let mut changed = false;
        {
            let guard = self.guard.read();
            for definition in &mut self.selector_styles {
                let ScopeStyles::Responsive(styles) = definition else {
                    continue;
                };
                if styles.stylesheets.iter().all(|sheet| {
                    styles.data.media_feature_affected_matches(
                        sheet,
                        &guard,
                        self.stylist.device(),
                        self.stylist.quirks_mode(),
                    )
                }) {
                    continue;
                }
                styles.stylesheets.force_dirty();
                styles.flush(&mut self.stylist, &guard);
                changed = true;
            }
        }
        if !changed {
            return;
        }

        // Update all memberships before the next traversal, including siblings
        // of the scope root and detached nodes. Don't cache node IDs across
        // mutations: a removed row's slot can already belong to another row.
        let mut restyle = Vec::new();
        for (id, node) in self.nodes.iter_mut() {
            let Some(scope) = &mut node.selector_scope else {
                continue;
            };
            let data = self.selector_styles[scope.scope_id.serial - 1].data();
            if !ServoArc::ptr_eq(&scope.cascade_data, data) {
                scope.cascade_data = data.clone();
                restyle.push(id);
            }
        }
        for id in restyle {
            self.nodes[id].set_restyle_hint(RestyleHint::RESTYLE_SELF);
        }
        // No old cascade must be pinned solely by Stylo's per-device cache.
        self.stylist.remove_unique_author_data_cache_entries();
    }
}
