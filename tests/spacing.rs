//! Explicit math spacing: `\mskip`, `\mkern`, `\kern`, `\nonscript`.
//!
//! Test names follow the obligations in spec/mathspacing.allium.

mod common;

use prelum_box::{Glue, Node};
use prelum_math::{Formula, Item, Style};

fn set(tex: &str, style: Style) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    common::set(&items, style)
}

fn glues(nodes: &[Node]) -> Vec<Glue> {
    nodes
        .iter()
        .filter_map(|node| match node {
            Node::Glue(glue) => Some(*glue),
            _ => None,
        })
        .collect()
}

fn set_with_penalties(tex: &str, style: Style) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    common::set_with_penalties(&items, style)
}

fn penalties(nodes: &[Node]) -> Vec<i32> {
    nodes
        .iter()
        .filter_map(|node| match node {
            Node::Penalty(value) => Some(*value),
            _ => None,
        })
        .collect()
}

fn kerns(nodes: &[Node]) -> Vec<i32> {
    nodes
        .iter()
        .filter_map(|node| match node {
            Node::Kern(value) => Some(*value),
            _ => None,
        })
        .collect()
}

#[test]
fn rule_success_a_mu_skip_is_converted_at_the_current_size() {
    // One mu is the quad (one em) divided by 18, truncated: 36,408sp.
    // Three mu are 109,224sp.
    let nodes = set(r"\mskip 3mu", Style::Text);
    assert_eq!(glues(&nodes), vec![Glue::new(109_224, 0, 0)]);
}

#[test]
fn rule_success_a_mu_kern_is_converted_at_the_current_size() {
    let nodes = set(r"\mkern 3mu", Style::Text);
    assert_eq!(kerns(&nodes), vec![109_224]);
}

#[test]
fn rule_success_a_kern_is_in_points() {
    // `\kern` is an absolute dimension, not a math unit.
    let nodes = set(r"\kern 2pt", Style::Text);
    assert_eq!(kerns(&nodes), vec![2 * 65_536]);
}

#[test]
fn rule_success_an_explicit_kern_keeps_its_subtype_tag() {
    let nodes = set(r"\kern 2pt", Style::Text);
    assert!(
        matches!(
            nodes.as_slice(),
            [Node::Tag(tag), Node::Kern(width)]
                if *tag == prelum_box::KERN_TAG_EXPLICIT && *width == 2 * 65_536
        ),
        "{nodes:?}"
    );
    // `math_kern` gives a mu kern the explicit subtype too (tex.web:14128).
    let nodes = set(r"\mkern 3mu", Style::Text);
    assert!(
        matches!(
            nodes.as_slice(),
            [Node::Tag(tag), Node::Kern(width)]
                if *tag == prelum_box::KERN_TAG_EXPLICIT && *width == 109_224
        ),
        "{nodes:?}"
    );
    // LuaTeX's `math_kern` gives a mu kern the italic subtype (mlist.c:1957).
    let items = Formula::parse(r"\mkern 3mu")
        .expect("the formula parses")
        .items()
        .to_vec();
    let lua = common::set_lua(&items, Style::Text);
    assert!(
        matches!(
            lua.as_slice(),
            [Node::Tag(tag), Node::Kern(width)]
                if *tag == prelum_box::KERN_TAG_ITALIC && *width == 109_224
        ),
        "{lua:?}"
    );
}

#[test]
fn rule_success_a_mu_skip_keeps_its_stretch_and_shrink() {
    let nodes = set(r"\mskip 3mu plus 2mu minus 1mu", Style::Text);
    assert_eq!(glues(&nodes), vec![Glue::new(109_224, 2 * 36_408, 36_408)]);
}

#[test]
fn rule_success_a_nonscript_drops_the_following_glue_in_scripts() {
    // In text style the kern survives; in script style `\nonscript` drops
    // it (tex.web:14405).
    assert_eq!(
        kerns(&set(r"\nonscript\mkern 3mu", Style::Text)),
        vec![109_224]
    );
    assert!(kerns(&set(r"\nonscript\mkern 3mu", Style::Script)).is_empty());
    assert!(kerns(&set(r"\nonscript\mkern 3mu", Style::ScriptScript)).is_empty());
}

#[test]
fn rule_failure_a_nonscript_drops_the_following_glue_in_scripts_1() {
    // Without `\nonscript` the kern is there in every style.
    assert_eq!(kerns(&set(r"\mkern 3mu", Style::Script)), vec![109_224]);
}

#[test]
fn rule_success_explicit_spacing_is_read_as_an_item() {
    let items = Formula::parse(r"\mskip 3mu plus 2mu")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert!(matches!(items.as_slice(), [Item::MuGlue(_)]));

    let items = Formula::parse(r"\mkern -1.5mu")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert!(matches!(items.as_slice(), [Item::MuKern(_)]));

    let items = Formula::parse(r"\kern 1pt")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert!(matches!(items.as_slice(), [Item::ExplicitKern(65_536)]));

    let items = Formula::parse(r"\nonscript")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert!(matches!(items.as_slice(), [Item::NonScript]));

    assert!(matches!(
        Formula::parse(r"\mskip 3pt"),
        Err(prelum_math::Error::Unsupported {
            what: "a unit other than mu",
            ..
        })
    ));
}

#[test]
fn rule_success_a_relation_is_followed_by_its_penalty() {
    // `Append any new_hlist entries for q, and any appropriate penalties`
    // (tex.web:15092): the penalty follows the relation's own nodes and
    // comes before the space of the pair that follows, so the line breaker
    // can break after `=` at \relpenalty.
    let nodes = set_with_penalties(r"a=b", Style::Text);
    assert_eq!(penalties(&nodes), vec![500]);
    let at = nodes
        .iter()
        .position(|node| matches!(node, Node::Penalty(_)))
        .expect("the penalty is there");
    assert!(matches!(nodes[at - 1], Node::Glyph(_)), "{:?}", nodes);
    assert!(matches!(nodes[at + 1], Node::Glue(_)), "{:?}", nodes);
}

#[test]
fn rule_failure_a_relation_is_followed_by_its_penalty_1() {
    // The guard is `type(link(q))<>rel_noad` (tex.web:15095): `a==b` is
    // penalised once, after the second relation only.
    let nodes = set_with_penalties(r"a==b", Style::Text);
    assert_eq!(penalties(&nodes), vec![500]);
}

#[test]
fn rule_success_a_relation_is_followed_by_its_penalty_2() {
    let nodes = set_with_penalties(r"a+b", Style::Text);
    assert_eq!(penalties(&nodes), vec![700]);
}
