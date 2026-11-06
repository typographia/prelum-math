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
    assert!(matches!(items.as_slice(), [Item::Kern(65_536)]));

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
