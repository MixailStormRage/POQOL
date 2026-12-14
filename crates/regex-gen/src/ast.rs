//! Abstract syntax tree (AST) nodes for PoE 2 search regexes.

use serde::{Deserialize, Serialize};

/// Sign prefix immediately preceding a numeric roll placeholder (`+##` or `-##`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SignPrefix {
    Plus,
    Minus,
}

/// Options controlling `MIXED_OR` compilation (KI#45 mitigation).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MixedOrOptions {
    /// Strip leading `^` from all alternatives except the first.
    pub anchor_first_alt_only: bool,
}

/// Single placeholder slot inside a [`AstNode::MultiRange`].
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiRangeSlot {
    pub min: Option<u32>,
    pub max: Option<u32>,
    pub prefix: String,
}

/// Search regex AST compiled into PoE 2 stash/vendor/map filter strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AstNode {
    And(Vec<AstNode>),
    Or(Vec<AstNode>),
    MixedOr {
        children: Vec<AstNode>,
        options: MixedOrOptions,
    },
    Exclude(Box<AstNode>),
    Literal {
        value: String,
        token_id: Option<String>,
    },
    Range {
        min: Option<u32>,
        max: Option<u32>,
        suffix: Option<String>,
        prefix: Option<String>,
        exact: Option<bool>,
        anchor_start: bool,
        anchor_end: Option<String>,
        reversed: bool,
        colon_anchor: bool,
        threshold: bool,
        sign_prefix: Option<SignPrefix>,
    },
    MultiRange {
        slots: Vec<MultiRangeSlot>,
        suffix: String,
        exact: Option<bool>,
        threshold: bool,
    },
}

/// Builds an [`AstNode::And`] group.
#[must_use]
pub fn and(children: Vec<AstNode>) -> AstNode {
    AstNode::And(children)
}

/// Builds an [`AstNode::Or`] group.
#[must_use]
pub fn or(children: Vec<AstNode>) -> AstNode {
    AstNode::Or(children)
}

/// Builds an [`AstNode::MixedOr`] group (`OPT1|OPT2` inside an `AND` context).
#[must_use]
pub fn mixed_or(children: Vec<AstNode>, options: MixedOrOptions) -> AstNode {
    AstNode::MixedOr { children, options }
}

/// Builds an [`AstNode::Exclude`] negation node (`"!pattern"`).
#[must_use]
pub fn exclude(child: AstNode) -> AstNode {
    AstNode::Exclude(Box::new(child))
}

/// Builds an [`AstNode::Literal`] without a token ID.
#[must_use]
pub fn literal(value: impl Into<String>) -> AstNode {
    AstNode::Literal {
        value: value.into(),
        token_id: None,
    }
}

/// Builds an [`AstNode::Literal`] attached to a source `token_id`.
#[must_use]
pub fn literal_with_id(value: impl Into<String>, token_id: impl Into<String>) -> AstNode {
    AstNode::Literal {
        value: value.into(),
        token_id: Some(token_id.into()),
    }
}

/// Builds a simple [`AstNode::Range`] with optional `min`, `max`, and `suffix`.
#[must_use]
pub fn range(min: Option<u32>, max: Option<u32>, suffix: Option<String>) -> AstNode {
    AstNode::Range {
        min,
        max,
        suffix,
        prefix: None,
        exact: None,
        anchor_start: false,
        anchor_end: None,
        reversed: false,
        colon_anchor: false,
        threshold: false,
        sign_prefix: None,
    }
}

/// Builds an [`AstNode::MultiRange`] combining multiple placeholder filters in one quoted group.
#[must_use]
pub fn multi_range(
    slots: Vec<MultiRangeSlot>,
    suffix: impl Into<String>,
    exact: Option<bool>,
    threshold: bool,
) -> AstNode {
    AstNode::MultiRange {
        slots,
        suffix: suffix.into(),
        exact,
        threshold,
    }
}

/// Collects all `token_id` values present in [`AstNode::Literal`] leaves.
#[must_use]
pub fn collect_token_ids(node: &AstNode) -> Vec<String> {
    fn walk(n: &AstNode, ids: &mut Vec<String>) {
        match n {
            AstNode::And(children) | AstNode::Or(children) | AstNode::MixedOr { children, .. } => {
                for c in children {
                    walk(c, ids);
                }
            }
            AstNode::Exclude(child) => walk(child, ids),
            AstNode::Literal {
                token_id: Some(id), ..
            } => ids.push(id.clone()),
            AstNode::Literal { token_id: None, .. }
            | AstNode::Range { .. }
            | AstNode::MultiRange { .. } => {}
        }
    }
    let mut ids = Vec::new();
    walk(node, &mut ids);
    ids
}

/// Recursively unwraps nested [`AstNode::And`] nodes into a flat slice.
#[must_use]
pub fn flatten_and(node: &AstNode) -> Vec<AstNode> {
    match node {
        AstNode::And(children) => children.iter().flat_map(flatten_and).collect(),
        other => vec![other.clone()],
    }
}
