//! `\phantom`, `\hphantom`, `\vphantom`, `\smash` and `\mathstrut`,
//! checked against plain TeX's `finph@nt`.
//!
//! Test names follow the obligations in spec/mathphantom.allium.

mod common;

use prelum_box::Node;
use prelum_math::{
    mlist_to_hlist, Class, Families, Formula, Item, Nucleus, Parameters, Size, Style,
};

fn set(tex: &str) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = common::font();
    let rule = common::rule_font();
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..3 {
            fonts.set(size, family, id, &tfm);
        }
        fonts.set(size, 3, id, &rule);
    }
    mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list
}

/// The box a phantom made.
fn boxed(nodes: &[Node]) -> &prelum_box::HList {
    match nodes.last() {
        Some(Node::HList(boxed)) => boxed,
        other => panic!("the phantom is a box, not {other:?}"),
    }
}

fn phantom(tex: &str) -> prelum_math::Phantom {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Ord);
    let Nucleus::Phantom(phantom) = &atom.nucleus else {
        panic!("the nucleus is a phantom");
    };
    phantom.clone()
}

#[test]
fn rule_success_a_phantom_keeps_the_dimensions_of_its_body() {
    // `a` is half an em wide with an eighth of a point of italic correction,
    // three quarters high and a quarter deep.
    let nodes = set(r"\phantom{a}");
    let boxed = boxed(&nodes);
    assert!(boxed.list.is_empty(), "the ink is dropped");
    assert_eq!(boxed.dims.width, 409_600);
    assert_eq!(boxed.dims.height, 491_520);
    assert_eq!(boxed.dims.depth, 163_840);
}

#[test]
fn rule_success_an_hphantom_keeps_only_the_width() {
    let nodes = set(r"\hphantom{a}");
    let boxed = boxed(&nodes);
    assert!(boxed.list.is_empty());
    assert_eq!(boxed.dims.width, 409_600);
    assert_eq!(boxed.dims.height, 0);
    assert_eq!(boxed.dims.depth, 0);
}

#[test]
fn rule_success_a_vphantom_keeps_only_the_height() {
    let nodes = set(r"\vphantom{a}");
    let boxed = boxed(&nodes);
    assert!(boxed.list.is_empty());
    assert_eq!(boxed.dims.width, 0);
    assert_eq!(boxed.dims.height, 491_520);
    assert_eq!(boxed.dims.depth, 163_840);
}

#[test]
fn rule_success_a_smash_keeps_the_ink_but_hides_the_height() {
    let nodes = set(r"\smash{a}");
    let boxed = boxed(&nodes);
    assert!(!boxed.list.is_empty(), "the body is still drawn");
    assert_eq!(boxed.dims.width, 409_600);
    assert_eq!(boxed.dims.height, 0);
    assert_eq!(boxed.dims.depth, 0);
}

#[test]
fn rule_success_a_mathstrut_is_the_height_of_a_parenthesis() {
    // `\mathstrut` is `\vphantom(`, so it keeps the height and depth and
    // drops the width, with the parenthesis as its only body item.
    let phantom = phantom(r"\mathstrut");
    assert!(!phantom.width);
    assert!(phantom.height);
    assert!(!phantom.visible);
    assert_eq!(phantom.body.len(), 1);
    let Item::Atom(atom) = &phantom.body[0] else {
        panic!("one atom");
    };
    let Nucleus::Char(ch) = atom.nucleus else {
        panic!("the body is a character");
    };
    assert_eq!(ch.ch, u32::from(b'('));
}

#[test]
fn rule_success_a_phantom_is_read_as_one_ordinary_atom() {
    let phantom = phantom(r"\phantom{a}");
    assert!(phantom.width && phantom.height && !phantom.visible);
    assert_eq!(phantom.body.len(), 1);

    assert!(matches!(
        Formula::parse(r"\phantom"),
        Err(prelum_math::Error::MissingArgument { .. })
    ));
}
