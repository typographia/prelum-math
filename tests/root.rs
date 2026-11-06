//! Root indices: `\root n \of` and `\sqrt[n]`, checked against plain TeX's
//! `\root` macro.
//!
//! Test names follow the obligations in spec/mathroot.allium.

use prelum_box::{Glyph, HList, Node};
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

/// A char_info word: width index, italic index, height and depth indices,
/// tag, remainder.
fn word(width: u8, italic: u8, height: u8, depth: u8, tag: u8, remainder: u8) -> [u8; 4] {
    [width, (height << 4) | depth, (italic << 2) | tag, remainder]
}

/// The font the root tests use: `a`, a digit for the index, and an
/// extensible radical sign.  `quad` is fontdimen 7, the math unit's base.
fn font(quad: u32) -> Tfm {
    let first = 0x30_u16; // `0`
    let last = 0x73_u16; // the module of the recipe
    let chars = usize::from(last - first + 1);
    let (nw, nh, nd, ni, ne, np) = (3, 4, 4, 2, 1, 22);
    let lf = 6 + 18 + chars + nw + nh + nd + ni + ne + np;
    let mut b = vec![0u8; lf * 4];
    for (i, v) in [
        lf as u16, 18, first, last, nw as u16, nh as u16, nd as u16, ni as u16, 0, 0, ne as u16,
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
        (0x33_u16, word(2, 0, 1, 0, 0, 0)), // `3`: a quarter em each way
        (0x61, word(1, 0, 1, 1, 0, 0)),     // `a`: half an em wide
        (0x70, word(1, 0, 0, 0, 3, 0)),     // the sign: extensible, recipe 0
        (0x71, word(1, 0, 3, 0, 0, 0)),     // top: three quarters high
        (0x72, word(1, 0, 0, 3, 0, 0)),     // bottom: three quarters deep
        (0x73, word(1, 0, 1, 1, 0, 0)),     // module: a quarter each way
    ] {
        put32(
            &mut b,
            char_at + usize::from(code - first) * 4,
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
    let ext_at = depth_at + nd * 4 + ni * 4;
    put32(&mut b, ext_at, 0x7100_7273); // top 0x71, no mid, bottom 0x72, module 0x73
    let param_at = ext_at + ne * 4;
    for (index, value) in [
        (5, quad),
        (7, 0x0000_8000),  // rule thickness: 0.03125em
        (11, 0x0006_0000), // null delimiter space: 0.375em
        (21, 0x0004_0000), // axis height: 0.25em
    ] {
        put32(&mut b, param_at + index * 4, value);
    }
    Tfm::parse(&b).expect("the font is valid")
}

fn set(tex: &str, style: Style) -> Vec<Node> {
    set_with(tex, style, [0x0010_0000; 3])
}

/// The same, with a quad for each of the three sizes.
fn set_with(tex: &str, style: Style, quads: [u32; 3]) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let fonts_of = [font(quads[0]), font(quads[1]), font(quads[2])];
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..4 {
            fonts.set(size, family, id, &fonts_of[size.index()]);
        }
    }
    mlist_to_hlist(&items, style, &fonts, &Parameters::PLAIN).list
}

fn indexed(nodes: &[Node]) -> HList {
    let Some(Node::HList(boxed)) = nodes.first() else {
        panic!("the indexed radical is a box");
    };
    boxed.clone()
}

fn children(boxed: &HList) -> (&HList, &HList) {
    let [Node::Kern(_), Node::HList(index), Node::Kern(_), Node::HList(core)] =
        boxed.list.as_slice()
    else {
        panic!("a kern, the index, a kern and the radical");
    };
    (index, core)
}

fn glyph(boxed: &HList) -> Option<&Glyph> {
    boxed.list.iter().find_map(|node| match node {
        Node::Glyph(glyph) => Some(glyph),
        Node::HList(inner) => inner.list.iter().find_map(|node| match node {
            Node::Glyph(glyph) => Some(glyph),
            _ => None,
        }),
        _ => None,
    })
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
fn rule_success_a_root_index_is_set_at_script_script() {
    let boxed = indexed(&set(r"\sqrt[3]{a}", Style::Text));
    let (index, _) = children(&boxed);
    assert_eq!(
        glyph(index).expect("the index is a glyph").font,
        9,
        "the script_script table"
    );
}

#[test]
fn rule_success_the_index_is_raised_by_three_fifths() {
    // The radical is 1,246,720 high and 238,080 deep, so the index rises by
    // three fifths of 1,008,640.
    let boxed = indexed(&set(r"\sqrt[3]{a}", Style::Text));
    let (index, _) = children(&boxed);
    assert_eq!(index.shift, -605_184);
}

#[test]
fn rule_success_the_index_stands_before_the_sign() {
    // One math unit is the quad divided by 18, truncated, as `x_over_n`
    // does; the quad is one em in this font, so 5mu is 182,040 and -10mu is
    // -364,080.
    let quad = 655_360;
    let mu = quad / 18;
    assert_eq!(mu, 36_408);
    let boxed = indexed(&set(r"\sqrt[3]{a}", Style::Text));
    assert_eq!(kerns(&boxed.list), vec![5 * mu, -10 * mu]);
    assert_eq!(boxed.dims.width, 637_160);
}

#[test]
fn the_math_unit_comes_from_the_style_the_root_is_set_in() {
    // The text quad is one em, the script quad half, and the
    // script_script quad a quarter; a root set in script style must take
    // the half-em one, not the quarter the index is set at.
    let boxed = indexed(&set_with(
        r"\sqrt[3]{a}",
        Style::Script,
        [0x0010_0000, 0x0008_0000, 0x0004_0000],
    ));
    let mu = 327_680 / 18;
    assert_eq!(mu, 18_204);
    assert_eq!(kerns(&boxed.list), vec![5 * mu, -10 * mu]);
}

#[test]
fn rule_success_a_sqrt_index_is_read_as_a_root() {
    let items = Formula::parse(r"\sqrt[3]{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Ord);
    let Nucleus::Radical(radical) = &atom.nucleus else {
        panic!("the nucleus is a radical");
    };
    assert_eq!(radical.index.as_ref().map(Vec::len), Some(1));
    assert_eq!(radical.body.len(), 1);

    // `\root 3 \of {a}` is the same atom.
    let items = Formula::parse(r"\root 3 \of {a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Radical(radical) = &atom.nucleus else {
        panic!("the nucleus is a radical");
    };
    assert_eq!(radical.index.as_ref().map(Vec::len), Some(1));
}

#[test]
fn rule_success_a_root_without_its_of_is_an_error() {
    assert!(matches!(
        Formula::parse(r"\root 3"),
        Err(prelum_math::Error::Unclosed { what: "\\root", .. })
    ));
}

#[test]
fn rule_success_an_of_without_its_root_is_an_error() {
    assert!(matches!(
        Formula::parse(r"\of"),
        Err(prelum_math::Error::UnmatchedOf { .. })
    ));
}

/// A radical without an index is the plain sign and body.
fn unindexed(tex: &str) -> HList {
    let nodes = set(tex, Style::Text);
    let Some(Node::HList(boxed)) = nodes.first() else {
        panic!("the radical is a box");
    };
    boxed.clone()
}

#[test]
fn rule_failure_a_root_index_is_set_at_script_script_1() {
    // With no index there is nothing to set in script_script style.
    assert_eq!(
        unindexed(r"\sqrt{a}").list.len(),
        2,
        "the sign and the body"
    );
}

#[test]
fn rule_failure_the_index_is_raised_by_three_fifths_1() {
    assert_eq!(kerns(&unindexed(r"\sqrt{a}").list).len(), 0);
}

#[test]
fn rule_failure_the_index_stands_before_the_sign_1() {
    assert_eq!(unindexed(r"\sqrt{a}").list.len(), 2);
}
