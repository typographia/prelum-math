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

fn family_of(tex: &str) -> u8 {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Text { family, .. } = &atom.nucleus else {
        panic!("the nucleus is text");
    };
    *family
}

fn pieces(tex: &str) -> Vec<TextPiece> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Text { pieces, .. } = &atom.nucleus else {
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
    assert!(matches!(atom.nucleus, Nucleus::Text { .. }));
    // A caller can build the same atom directly.
    let direct = Atom::new(
        Class::Ord,
        Nucleus::Text {
            pieces: vec![TextPiece::Char(b'a')],
            family: 0,
        },
    );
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

/// A font whose `f` has a ligature program: `fi` becomes the single glyph
/// 0x0B.  The program is the same byte code `prelum-font-tfm::set_word`
/// reads for the interpreter and the hyphenation pass.
fn ligature_font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, nl, nk, ne, np) = (2, 2, 1, 1, 1, 0, 0, 7);
    let lf = 6 + 18 + chars + nw + nh + nd + ni + nl + nk + ne + np;
    let mut b = vec![0u8; lf * 4];
    let put16 = |b: &mut [u8], at: usize, v: u16| b[at..at + 2].copy_from_slice(&v.to_be_bytes());
    let put32 = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_be_bytes());
    for (i, v) in [
        lf as u16, 18, 0, 127, nw as u16, nh as u16, nd as u16, ni as u16, nl as u16, nk as u16,
        ne as u16, np as u16,
    ]
    .iter()
    .enumerate()
    {
        put16(&mut b, i * 2, *v);
    }
    put32(&mut b, 28, 10 << 20);
    let char_at = 96;
    // width 1, height 1, depth 0, italic 0, then tag and remainder.
    put32(&mut b, char_at + 0x0B * 4, 0x0110_0000);
    put32(&mut b, char_at + 0x66 * 4, 0x0110_0100); // `f`: lig tag, program 0
    put32(&mut b, char_at + 0x69 * 4, 0x0110_0000); // `i`
    let width_at = char_at + chars * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    let height_at = width_at + nw * 4;
    put32(&mut b, height_at + 4, 0x000C_0000); // 0.75em
    let lig_at = height_at + nh * 4 + nd * 4 + ni * 4;
    // stop, next `i`, op 0 (delete both, insert remainder), ligature 0x0B.
    put32(&mut b, lig_at, 0x8069_000B);
    let param_at = lig_at + nl * 4 + nk * 4 + ne * 4;
    put32(&mut b, param_at + 4, 0x0006_0000); // space: 0.375em
    Tfm::parse(&b).expect("the font is valid")
}

#[test]
fn rule_success_a_text_word_uses_the_fonts_ligature_program() {
    let items = Formula::parse(r"\text{fi}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = ligature_font();
    let nodes = mlist_to_hlist(&items, Style::Text, &families(&tfm), &Parameters::PLAIN).list;
    let Some(Node::HList(boxed)) = nodes.first() else {
        panic!("a box");
    };
    // `fi` is one ligature glyph, not two characters.
    assert_eq!(boxed.list.len(), 1);
    let Some(Node::Glyph(glyph)) = boxed.list.first() else {
        panic!("one glyph");
    };
    assert_eq!(glyph.ch, 0x0B);
}

#[test]
fn rule_failure_a_text_word_uses_the_fonts_ligature_program_1() {
    // With no lig/kern program the characters of a word stay separate
    // glyphs; `set_word` still sets the word, it simply finds nothing to
    // join or kern.
    let items = Formula::parse(r"\text{fi}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = font();
    let nodes = mlist_to_hlist(&items, Style::Text, &families(&tfm), &Parameters::PLAIN).list;
    let Some(Node::HList(boxed)) = nodes.first() else {
        panic!("a box");
    };
    assert_eq!(boxed.list.len(), 2);
    assert!(boxed.list.iter().all(|node| matches!(node, Node::Glyph(_))));
}

#[test]
fn rule_success_a_text_variant_names_its_family() {
    // The variants differ only in the family, the way plain.tex's `\bf` and
    // `\tt` do: roman is zero, bold six, italic one, sans five, mono seven.
    assert_eq!(family_of(r"\text{a}"), 0);
    assert_eq!(family_of(r"\textrm{a}"), 0);
    assert_eq!(family_of(r"\textbf{a}"), 6);
    assert_eq!(family_of(r"\textit{a}"), 1);
    assert_eq!(family_of(r"\textsf{a}"), 5);
    assert_eq!(family_of(r"\texttt{a}"), 7);
}
