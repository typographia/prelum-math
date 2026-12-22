//! `\overline` and `\underline`, checked against `make_over` and
//! `make_under`.
//!
//! Test names follow the obligations in spec/mathoverline.allium.

mod common;

use prelum_box::{is_running, Node};
use prelum_math::{
    mlist_to_hlist, Atom, Class, Families, Formula, Item, Nucleus, Parameters, Size, Style,
};

/// The items set in `style`, with the symbol font in families zero to two
/// and the rule font in family three.
fn set(items: &[Item], style: Style) -> Vec<Node> {
    let tfm = common::font();
    let rule = common::rule_font();
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..3 {
            fonts.set(size, family, id, &tfm);
        }
        fonts.set(size, 3, id, &rule);
    }
    mlist_to_hlist(items, style, &fonts, &Parameters::PLAIN).list
}

/// The body of an `\overline` or `\underline`.
fn accented(tex: &str) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    set(&items, Style::Text)
}

fn kerns(list: &[Node]) -> Vec<i32> {
    list.iter()
        .filter_map(|node| match node {
            Node::Kern(value) => Some(*value),
            _ => None,
        })
        .collect()
}

#[test]
fn rule_success_an_overline_puts_a_rule_over_the_body() {
    // The rule is one thickness thick and the clearance under it three.
    let nodes = accented(r"\overline{a}");
    let Some(Node::VList(v)) = nodes.first() else {
        panic!("the accent is a vlist");
    };
    assert_eq!(v.list.len(), 4, "a kern, the rule, a kern and the body");
    assert_eq!(kerns(&v.list), vec![20_480, 61_440]);
    let Some(Node::Rule(rule)) = v.list.get(1) else {
        panic!("the rule is over the body");
    };
    assert_eq!(rule.dims.height, 20_480);
    assert!(is_running(rule.dims.width), "the rule takes the box width");
    assert_eq!(v.dims.width, 409_600);
    assert_eq!(v.dims.height, 593_920);
    assert_eq!(v.dims.depth, 163_840);
}

#[test]
fn rule_success_an_underline_puts_a_rule_under_the_body() {
    let nodes = accented(r"\underline{a}");
    let Some(Node::VList(v)) = nodes.first() else {
        panic!("the accent is a vlist");
    };
    assert_eq!(v.list.len(), 3, "the body, a kern and the rule");
    assert_eq!(kerns(&v.list), vec![61_440]);
    let Some(Node::Rule(rule)) = v.list.get(2) else {
        panic!("the rule is under the body");
    };
    assert_eq!(rule.dims.height, 20_480);
    assert!(is_running(rule.dims.width), "the rule takes the box width");
    assert_eq!(v.dims.width, 409_600);
    assert_eq!(v.dims.height, 491_520, "the body's own height");
    assert_eq!(v.dims.depth, 266_240);
}

#[test]
fn rule_success_an_overline_is_read_as_a_nucleus() {
    let items = Formula::parse(r"\overline{a+b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Ord);
    let Nucleus::Over(body) = &atom.nucleus else {
        panic!("the nucleus is an overline");
    };
    assert_eq!(body.len(), 3);

    let items = Formula::parse(r"\underline{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert!(matches!(atom.nucleus, Nucleus::Under(_)));
}

#[test]
fn an_overline_of_a_group_is_the_group() {
    // The body is a list, so a group inside an overline stays a group.
    let items = vec![Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Over(vec![common::atom(Class::Ord, b'a')]),
    ))];
    let nodes = set(&items, Style::Text);
    let Some(Node::VList(v)) = nodes.first() else {
        panic!("the accent is a vlist");
    };
    let Some(Node::HList(body)) = v.list.last() else {
        panic!("the body is a box");
    };
    assert_eq!(common::glyphs(&body.list).len(), 1);
}
