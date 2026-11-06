//! Fractions, checked against `make_fraction`.
//!
//! Test names follow the obligations in spec/mathfraction.allium.

mod common;

use common::{atom, set};
use prelum_box::{Node, Rule};
use prelum_math::{Atom, Bar, Class, Error, Formula, Fraction, Item, Nucleus, Style};

/// A fraction as an item of class inner, the way `\over` makes one.
fn fraction(bar: Bar, numerator: Vec<Item>, denominator: Vec<Item>) -> Item {
    Item::Atom(Atom::new(
        Class::Inner,
        Nucleus::Fraction(Box::new(Fraction::new(numerator, denominator, bar))),
    ))
}

/// The fraction inside an item.
fn as_fraction(item: &Item) -> &Fraction {
    match item {
        Item::Atom(atom) => match &atom.nucleus {
            Nucleus::Fraction(fraction) => fraction,
            _ => panic!("not a fraction"),
        },
        _ => panic!("not an atom"),
    }
}

/// The vlist a fraction is set into: the middle of the left delimiter, the
/// vlist itself and the right delimiter.
fn vlist(nodes: &[Node]) -> &prelum_box::VList {
    match nodes.last() {
        Some(Node::HList(boxed)) => match boxed.list.get(1) {
            Some(Node::VList(list)) => list,
            other => panic!("the fraction is a vlist, not {other:?}"),
        },
        other => panic!("the fraction is a box, not {other:?}"),
    }
}

#[test]
fn rule_success_a_fraction_is_set_in_the_num_and_denom_styles() {
    // In text style both halves are script size, so the glyphs name the
    // script table (identifier 8) rather than the text one.
    let nodes = set(
        &[fraction(
            Bar::Default,
            vec![atom(Class::Ord, b'a')],
            vec![atom(Class::Ord, b'a')],
        )],
        Style::Text,
    );
    let v = vlist(&nodes);
    let mut fonts = Vec::new();
    for node in &v.list {
        if let Node::HList(half) = node {
            fonts.extend(half.list.iter().filter_map(|node| match node {
                Node::Glyph(glyph) => Some(glyph.font),
                _ => None,
            }));
        }
    }
    assert_eq!(fonts, vec![8, 8]);
}

#[test]
fn rule_success_the_halves_are_made_equally_wide() {
    // The numerator is one `a`, the denominator two, so the numerator is
    // reboxed to the wider width.
    let nodes = set(
        &[fraction(
            Bar::Default,
            vec![atom(Class::Ord, b'a')],
            vec![atom(Class::Ord, b'a'), atom(Class::Ord, b'a')],
        )],
        Style::Text,
    );
    let v = vlist(&nodes);
    let halves: Vec<_> = v
        .list
        .iter()
        .filter_map(|node| match node {
            Node::HList(half) => Some(half.dims.width),
            _ => None,
        })
        .collect();
    assert_eq!(halves, vec![819_200, 819_200]);
    assert_eq!(v.dims.width, 819_200);
}

#[test]
fn rule_success_a_fraction_with_a_line_clears_it() {
    let nodes = set(
        &[fraction(
            Bar::Default,
            vec![atom(Class::Ord, b'a')],
            vec![atom(Class::Ord, b'a')],
        )],
        Style::Text,
    );
    let v = vlist(&nodes);
    // The rule is the extension font's thickness, 0.03125em, and spans the
    // halves.
    let rule = v
        .list
        .iter()
        .find_map(|node| match node {
            Node::Rule(rule) => Some(rule),
            _ => None,
        })
        .expect("the fraction has a rule");
    assert_eq!(*rule, Rule::new(409_600, 20_480, 0));
    // The kerns above and below the rule are the clearances.
    let kerns: Vec<_> = v
        .list
        .iter()
        .filter_map(|node| match node {
            Node::Kern(kern) => Some(*kern),
            _ => None,
        })
        .collect();
    assert_eq!(kerns, vec![30_720, 30_720]);
}

#[test]
fn rule_success_a_fraction_without_a_line_clears_its_halves() {
    let nodes = set(
        &[fraction(
            Bar::None,
            vec![atom(Class::Ord, b'a')],
            vec![atom(Class::Ord, b'a')],
        )],
        Style::Text,
    );
    let v = vlist(&nodes);
    assert!(v.list.iter().all(|node| !matches!(node, Node::Rule(_))));
    let gap = v
        .list
        .iter()
        .find_map(|node| match node {
            Node::Kern(kern) => Some(*kern),
            _ => None,
        })
        .expect("a kern separates the halves");
    // Three rule thicknesses in text style.
    assert_eq!(gap, 61_440);
}

#[test]
fn rule_success_the_fraction_box_has_the_shifted_height() {
    let text = set(
        &[fraction(
            Bar::Default,
            vec![atom(Class::Ord, b'a')],
            vec![atom(Class::Ord, b'a')],
        )],
        Style::Text,
    );
    // num2 and denom2 are 0.5625em each, and the halves are 0.75em high and
    // 0.25em deep, so the box is 0.75+0.5625em tall and 0.25+0.5625em deep.
    assert_eq!(vlist(&text).dims.height, 860_160);
    assert_eq!(vlist(&text).dims.depth, 532_480);

    // In display style the halves are text size and num1/denom1 are 0.625em.
    let display = set(
        &[fraction(
            Bar::Default,
            vec![atom(Class::Ord, b'a')],
            vec![atom(Class::Ord, b'a')],
        )],
        Style::Display,
    );
    assert_eq!(vlist(&display).dims.height, 901_120);
    assert_eq!(vlist(&display).dims.depth, 573_440);
}

#[test]
fn rule_success_a_bar_takes_the_list_so_far() {
    let items = Formula::parse(r"a+b\over c")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [item] = items.as_slice() else {
        panic!("the whole formula is one fraction");
    };
    let fraction = as_fraction(item);
    assert_eq!(fraction.numerator.len(), 3);
    assert_eq!(fraction.denominator.len(), 1);
    assert_eq!(fraction.bar, Bar::Default);

    // The same inside a group, where the bar stops at the closing brace.
    let items = Formula::parse(r"{a\over b}c")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert_eq!(items.len(), 2);
    let Item::Atom(group) = &items[0] else {
        panic!("the braces are a group");
    };
    let Nucleus::List(inner) = &group.nucleus else {
        panic!("the group holds a list");
    };
    assert_eq!(as_fraction(&inner[0]).numerator.len(), 1);
}

#[test]
fn rule_success_a_fraction_command_reads_two_fields() {
    let items = Formula::parse(r"\frac{a}{b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one ordinary atom");
    };
    assert_eq!(atom.class, Class::Ord);
    let Nucleus::List(inner) = &atom.nucleus else {
        panic!("the fraction is wrapped in a group");
    };
    assert_eq!(as_fraction(&inner[0]).numerator.len(), 1);

    // \dfrac sets the group's style before the fraction.
    let items = Formula::parse(r"\dfrac{a}{b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one ordinary atom");
    };
    let Nucleus::List(inner) = &atom.nucleus else {
        panic!("the fraction is wrapped in a group");
    };
    assert_eq!(inner[0], Item::Style(Style::Display));
    assert_eq!(as_fraction(&inner[1]).bar, Bar::Default);
}

#[test]
fn rule_success_an_above_reads_its_thickness() {
    let items = Formula::parse(r"a\above 1pt b")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [item] = items.as_slice() else {
        panic!("the whole formula is one fraction");
    };
    assert_eq!(as_fraction(item).bar, Bar::Thickness(65_536));

    // A fraction of a point, and a negative thickness.
    let items = Formula::parse(r"a\above 0.5pt b")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert_eq!(as_fraction(&items[0]).bar, Bar::Thickness(32_768));
    let items = Formula::parse(r"a\above-2pt b")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert_eq!(as_fraction(&items[0]).bar, Bar::Thickness(-131_072));

    // A font-relative unit needs a font, which the parser has not got.
    assert!(matches!(
        Formula::parse(r"a\above 1em b"),
        Err(Error::Unsupported {
            what: "a font-relative unit",
            ..
        })
    ));
}
