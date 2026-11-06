//! Fractions with delimiters, checked against `make_fraction`'s last step.
//!
//! Test names follow the obligations in spec/mathfraction.allium.

use prelum_box::{HList, Node, VList};
use prelum_font_tfm::Tfm;
use prelum_math::{mlist_to_hlist, Families, Formula, Item, Parameters, Size, Style};

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// A char_info word: width index, italic index, height and depth indices,
/// tag, remainder.
fn word(width: u8, italic: u8, height: u8, depth: u8, tag: u8, remainder: u8) -> [u8; 4] {
    [width, (height << 4) | depth, (italic << 2) | tag, remainder]
}

/// A font with `a`, a parenthesis no taller than `delim2`, and a larger
/// parenthesis for display style.
///
/// Every character is half an em wide.  Heights and depths are quarter ems.
fn font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, ne, np) = (3, 4, 3, 1, 0, 22);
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
        (0x00_u16, word(1, 0, 3, 1, 0, 0)), // the large `(`: three quarters high
        (0x28, word(1, 0, 2, 1, 0, 0)),     // `(`: half an em high
        (0x29, word(1, 0, 2, 1, 0, 0)),     // `)`
        (0x5B, word(1, 0, 2, 1, 0, 0)),     // `[`
        (0x5D, word(1, 0, 2, 1, 0, 0)),     // `]`
        (0x61, word(1, 0, 2, 1, 0, 0)),     // `a`
    ] {
        put32(
            &mut b,
            char_at + usize::from(code) * 4,
            u32::from_be_bytes(info),
        );
    }
    let width_at = char_at + chars * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    let height_at = width_at + nw * 4;
    put32(&mut b, height_at + 4, 0x0004_0000); // 0.25em
    put32(&mut b, height_at + 8, 0x0008_0000); // 0.5em
    put32(&mut b, height_at + 12, 0x000C_0000); // 0.75em
    let depth_at = height_at + nh * 4;
    put32(&mut b, depth_at + 4, 0x0004_0000); // 0.25em
    let param_at = depth_at + nd * 4 + ni * 4 + ne * 4;
    for (index, value) in [
        (19, 0x0010_0000), // delim1: one em
        (20, 0x0008_0000), // delim2: 0.5em
        (21, 0x0004_0000), // axis height: 0.25em
    ] {
        put32(&mut b, param_at + index * 4, value);
    }
    Tfm::parse(&b).expect("the font is valid")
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

fn set(tex: &str, style: Style) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = font();
    mlist_to_hlist(&items, style, &families(&tfm), &Parameters::PLAIN).list
}

/// The fraction box at the end of a list, looking through the group that
/// `\binom`, `\frac` and `\genfrac` put around it.
fn fraction_box(nodes: &[Node]) -> HList {
    let Some(Node::HList(boxed)) = nodes.last() else {
        panic!("the fraction is a box");
    };
    if let [Node::HList(inner)] = boxed.list.as_slice() {
        return inner.clone();
    }
    boxed.clone()
}

/// The three parts of a fraction box: the left delimiter, the vlist and the
/// right delimiter.
fn parts(fraction: &HList) -> (&HList, &VList, &HList) {
    let [Node::HList(left), Node::VList(v), Node::HList(right)] = fraction.list.as_slice() else {
        panic!("a fraction is a left delimiter, a vlist and a right one");
    };
    (left, v, right)
}

fn glyph_code(boxed: &HList) -> Option<u32> {
    match boxed.list.first() {
        Some(Node::Glyph(glyph)) => Some(glyph.ch),
        _ => None,
    }
}

#[test]
fn rule_success_a_fraction_can_have_delimiters() {
    let nodes = set(r"\binom{a}{a}", Style::Text);
    let fraction = fraction_box(&nodes);
    let (left, _, right) = parts(&fraction);
    assert_eq!(glyph_code(left), Some(0x28));
    assert_eq!(glyph_code(right), Some(0x29));
    assert_eq!(left.dims.width, 327_680);
    assert_eq!(right.dims.width, 327_680);
    assert_eq!(fraction.dims.width, 327_680 + 327_680 + 327_680);
}

#[test]
fn rule_success_a_null_delimiter_leaves_its_space() {
    // `\over` has no delimiters, but TeX still puts a null box on each side
    // (tex.web:14656).
    let nodes = set(r"a\over b", Style::Text);
    let fraction = fraction_box(&nodes);
    let (left, _, right) = parts(&fraction);
    assert!(left.list.is_empty());
    assert!(right.list.is_empty());
    assert_eq!(left.dims.width, 78_643);
    assert_eq!(right.dims.width, 78_643);
}

#[test]
fn rule_success_the_delimiters_are_sized_by_the_style() {
    // In text style the tall parenthesis is enough for delim2; in display
    // style the larger one is needed for delim1.
    let text = set(r"\binom{a}{a}", Style::Text);
    assert_eq!(glyph_code(parts(&fraction_box(&text)).0), Some(0x28));

    let display = set(r"\binom{a}{a}", Style::Display);
    assert_eq!(glyph_code(parts(&fraction_box(&display)).0), Some(0x00));
}

#[test]
fn rule_success_a_choose_is_an_atop_with_parentheses() {
    let items = Formula::parse(r"a\choose b")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one fraction");
    };
    let prelum_math::Nucleus::Fraction(fraction) = &atom.nucleus else {
        panic!("the nucleus is a fraction");
    };
    assert_eq!(fraction.bar, prelum_math::Bar::None);
    assert_eq!(fraction.left.small, prelum_math::MathChar::new(0, 0x28));
    assert_eq!(fraction.right.small, prelum_math::MathChar::new(0, 0x29));
}

#[test]
fn rule_success_a_genfrac_reads_its_six_fields() {
    let items = Formula::parse(r"\genfrac{[}{]}{1pt}{0}{a}{b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one ordinary atom");
    };
    let prelum_math::Nucleus::List(inner) = &atom.nucleus else {
        panic!("the fraction is wrapped in a group");
    };
    assert_eq!(inner[0], Item::Style(Style::Display));
    let Item::Atom(fraction_atom) = &inner[1] else {
        panic!("the fraction follows the style");
    };
    let prelum_math::Nucleus::Fraction(fraction) = &fraction_atom.nucleus else {
        panic!("the nucleus is a fraction");
    };
    assert_eq!(fraction.bar, prelum_math::Bar::Thickness(65_536));
    assert_eq!(fraction.left.small, prelum_math::MathChar::new(0, 0x5B));
    assert_eq!(fraction.right.small, prelum_math::MathChar::new(0, 0x5D));
}
