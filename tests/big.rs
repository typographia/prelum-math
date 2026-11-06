//! LaTeX's `\big` family, checked against a real LaTeX run.
//!
//! Test names follow the obligations in spec/mathbig.allium.

use prelum_box::Node;
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist, Class, Families, Formula, Item, Nucleus, Parameters, Size, Style,
};

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

fn word(width: u8, italic: u8, height: u8, depth: u8, tag: u8, remainder: u8) -> [u8; 4] {
    [width, (height << 4) | depth, (italic << 2) | tag, remainder]
}

/// A font with two sizes of `(`: the small one is a whole em tall including
/// its depth, the large one twice that.
fn font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, ne, np) = (3, 4, 4, 1, 0, 22);
    let lf = 6 + 18 + chars + nw + nh + nd + ni + ne + np;
    let mut b = vec![0u8; lf * 4];
    for (i, v) in [
        lf as u16, 18, 0, 127, nw as u16, nh as u16, nd as u16, ni as u16, 0, 0, ne as u16,
        np as u16,
    ]
    .iter()
    .enumerate()
    {
        put16(&mut b, i * 2, *v);
    }
    put32(&mut b, 28, 10 << 20);

    let char_at = 24 + 18 * 4;
    for (code, info) in [
        (0x00_u16, word(2, 0, 3, 3, 0, 0)), // the large `(` (family 3)
        (0x28, word(2, 0, 3, 1, 0, 0)),     // the small `(` (family 0)
    ] {
        put32(
            &mut b,
            char_at + usize::from(code) * 4,
            u32::from_be_bytes(info),
        );
    }
    let width_at = char_at + chars * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    put32(&mut b, width_at + 8, 0x0004_0000); // 0.25em
    let height_at = width_at + nw * 4;
    put32(&mut b, height_at + 4, 0x0004_0000); // 0.25em
    put32(&mut b, height_at + 8, 0x0008_0000); // 0.5em
    put32(&mut b, height_at + 12, 0x000C_0000); // 0.75em
    let depth_at = height_at + nh * 4;
    put32(&mut b, depth_at + 4, 0x0004_0000);
    put32(&mut b, depth_at + 8, 0x0008_0000);
    put32(&mut b, depth_at + 12, 0x000C_0000);
    let param_at = depth_at + nd * 4 + ni * 4 + ne * 4;
    put32(&mut b, param_at + 21 * 4, 0x0004_0000); // axis height: 0.25em
    Tfm::parse(&b).expect("the font is valid")
}

fn set(tex: &str, style: Style) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = font();
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..4 {
            fonts.set(size, family, id, &tfm);
        }
    }
    mlist_to_hlist(&items, style, &fonts, &Parameters::PLAIN).list
}

fn parsed(tex: &str) -> (Class, prelum_box::Scaled) {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::BigDelimiter { height, .. } = atom.nucleus else {
        panic!("the nucleus is a sized delimiter");
    };
    (atom.class, height)
}

/// The first glyph of a laid-out formula.
fn first_glyph(tex: &str, style: Style) -> Option<u32> {
    let nodes = set(tex, style);
    let Some(Node::HList(boxed)) = nodes.first() else {
        panic!("a box");
    };
    let Some(Node::HList(delimiter)) = boxed.list.first() else {
        panic!("the delimiter is the first box");
    };
    match delimiter.list.first() {
        Some(Node::Glyph(glyph)) => Some(glyph.ch),
        _ => None,
    }
}

#[test]
fn rule_success_a_big_delimiter_is_sized_by_its_height() {
    // LaTeX's four sizes are 8.5, 11.5, 14.5 and 17.5 points.
    assert_eq!(parsed(r"\big(").1, 557_056);
    assert_eq!(parsed(r"\Big(").1, 753_664);
    assert_eq!(parsed(r"\bigg(").1, 950_272);
    assert_eq!(parsed(r"\Bigg(").1, 1_146_880);
    // The small `(` is not tall enough for the 8.5pt box, so the large one
    // is used.
    assert_eq!(first_glyph(r"\big(", Style::Text), Some(0x00));
}

#[test]
fn rule_success_a_big_l_or_r_or_m_sets_the_class() {
    assert_eq!(parsed(r"\big(").0, Class::Ord);
    assert_eq!(parsed(r"\bigl(").0, Class::Open);
    assert_eq!(parsed(r"\bigr)").0, Class::Close);
    assert_eq!(parsed(r"\bigm|").0, Class::Rel);
    assert_eq!(parsed(r"\Biggl[").0, Class::Open);
}

#[test]
fn rule_success_a_big_delimiter_ignores_the_style() {
    // The inner hbox starts in text style, so a `\big(` in a superscript is
    // the same size; a real LaTeX run gives the same 8.5pt + 3.5pt in all
    // three styles.
    assert_eq!(
        first_glyph(r"\big(", Style::Script),
        first_glyph(r"\big(", Style::Text)
    );
    assert_eq!(
        first_glyph(r"\big(", Style::ScriptScript),
        first_glyph(r"\big(", Style::Text)
    );
}

#[test]
fn rule_success_a_null_big_delimiter_is_a_null_box() {
    let nodes = set(r"\big.", Style::Text);
    let Some(Node::HList(boxed)) = nodes.first() else {
        panic!("a box");
    };
    let Some(Node::HList(delimiter)) = boxed.list.first() else {
        panic!("the delimiter is the first box");
    };
    assert!(delimiter.list.is_empty());
    assert_eq!(delimiter.dims.width, 78_643);
}

#[test]
fn rule_failure_a_null_big_delimiter_is_a_null_box_1() {
    // A delimiter that names a character is drawn.
    let nodes = set(r"\big(", Style::Text);
    let Some(Node::HList(boxed)) = nodes.first() else {
        panic!("a box");
    };
    let Some(Node::HList(delimiter)) = boxed.list.first() else {
        panic!("the delimiter is the first box");
    };
    assert!(!delimiter.list.is_empty());
}
