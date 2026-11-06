//! Text in a formula, checked against the text font's own metrics.
//!
//! Test names follow the obligations in spec/mathtext.allium.

mod common;

use prelum_box::{Glue, Node};
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist, Atom, Class, Families, Formula, Item, Nucleus, Parameters, Size, Style,
    TextPiece,
};

/// The text font: `a` is half an em wide, and the interword space is 3/8 em
/// with 1/8 em of stretch and 1/16 em of shrink (fontdimen 2, 3 and 4).
fn font() -> Tfm {
    common::metrics(7, &[(1, 0x0006_0000), (2, 0x0002_0000), (3, 0x0001_0000)])
}

fn families(tfm: &Tfm) -> Families<'_> {
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..4 {
            fonts.set(size, family, id, tfm);
        }
    }
    fonts
}

fn set(tex: &str) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = font();
    mlist_to_hlist(&items, Style::Text, &families(&tfm), &Parameters::PLAIN).list
}

/// The box the text atom made.
fn text_box(nodes: &[Node]) -> &prelum_box::HList {
    match nodes.last() {
        Some(Node::HList(boxed)) => boxed,
        other => panic!("the text is a box, not {other:?}"),
    }
}

fn pieces(tex: &str) -> Vec<TextPiece> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Text(pieces) = &atom.nucleus else {
        panic!("the nucleus is text");
    };
    pieces.clone()
}

#[test]
fn rule_success_text_is_set_in_the_text_font() {
    // Two `a`s, each half an em wide, with no italic correction after them.
    let nodes = set(r"\text{aa}");
    let boxed = text_box(&nodes);
    assert_eq!(boxed.list.len(), 2, "two glyphs and nothing else");
    assert!(boxed.list.iter().all(|node| matches!(node, Node::Glyph(_))));
    assert_eq!(boxed.dims.width, 2 * 327_680);
}

#[test]
fn rule_failure_text_is_set_in_the_text_font_1() {
    // With no font loaded there is nothing to draw: an empty box.
    let items = Formula::parse(r"\text{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &Families::new(), &Parameters::PLAIN).list;
    assert!(text_box(&nodes).list.is_empty());
}

#[test]
fn rule_success_a_space_is_the_fonts_interword_glue() {
    let nodes = set(r"\text{a a}");
    let boxed = text_box(&nodes);
    let glues: Vec<_> = boxed
        .list
        .iter()
        .filter_map(|node| match node {
            Node::Glue(glue) => Some(*glue),
            _ => None,
        })
        .collect();
    assert_eq!(glues, vec![Glue::new(245_760, 81_920, 40_960)]);
}

#[test]
fn rule_success_text_keeps_its_spaces() {
    // A run of spaces is one space; escaped characters stand for themselves.
    assert_eq!(
        pieces(r"\text{a  b\{c\}}"),
        vec![
            TextPiece::Char(b'a'),
            TextPiece::Space,
            TextPiece::Char(b'b'),
            TextPiece::Char(b'{'),
            TextPiece::Char(b'c'),
            TextPiece::Char(b'}'),
        ]
    );
    assert_eq!(
        pieces(r"\text{\% \$}"),
        vec![
            TextPiece::Char(b'%'),
            TextPiece::Space,
            TextPiece::Char(b'$'),
        ]
    );
    assert_eq!(
        pieces(r"\text{a\ b}"),
        vec![
            TextPiece::Char(b'a'),
            TextPiece::Space,
            TextPiece::Char(b'b'),
        ]
    );
}

#[test]
fn rule_success_text_has_no_math_spacing() {
    // Text is one ordinary atom: no italic correction, no mu glue.
    let nodes = set(r"\text{aa}");
    let boxed = text_box(&nodes);
    assert!(!boxed
        .list
        .iter()
        .any(|node| matches!(node, Node::Kern(_) | Node::Glue(_))));
}

#[test]
fn rule_success_text_is_an_ordinary_atom() {
    let items = Formula::parse(r"\text{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Ord);
    assert!(matches!(atom.nucleus, Nucleus::Text(_)));
    // A caller can build the same atom directly.
    let direct = Atom::new(Class::Ord, Nucleus::Text(vec![TextPiece::Char(b'a')]));
    assert_eq!(direct.class, Class::Ord);
}

#[test]
fn an_unsupported_text_command_is_an_error() {
    assert!(matches!(
        Formula::parse(r"\text{a\alpha b}"),
        Err(prelum_math::Error::Unsupported {
            what: "a command in text",
            ..
        })
    ));
    assert!(matches!(
        Formula::parse(r"\text{é}"),
        Err(prelum_math::Error::Unsupported {
            what: "a non-ASCII character in text",
            ..
        })
    ));
    assert!(matches!(
        Formula::parse(r"\text{a"),
        Err(prelum_math::Error::Unclosed { .. })
    ));
    assert!(matches!(
        Formula::parse(r"\text a"),
        Err(prelum_math::Error::MissingArgument { .. })
    ));
}
