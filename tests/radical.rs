//! Delimiters and radicals, checked against `var_delimiter` and
//! `make_radical`.
//!
//! Test names follow the obligations in spec/mathdelim.allium.

use prelum_box::Node;
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist, var_delimiter, Class, Delimiter, Families, Formula, Item, MathChar, Nucleus,
    Parameters, Size, Style, RADICAL,
};

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// A font with five characters, 0x70..=0x74, and one extensible recipe.
///
/// Every character is half an em wide.  The heights and depths are quarter
/// ems, by index: 0 is nothing, 1 a quarter, 2 a half and 3 three quarters.
/// `entries` sets the char_info words; a character not named has none.
fn font(entries: &[(u8, [u8; 4])], ext: &[[u8; 4]], params: &[(usize, u32)]) -> Tfm {
    // lf = 6 + lh + chars + nw + nh + nd + ni + nl + nk + ne + np.
    let chars = 20;
    let (nw, nh, nd, ni, ne, np) = (2, 4, 4, 2, ext.len(), 22);
    let lf = 6 + 18 + chars + nw + nh + nd + ni + ne + np;
    let mut b = vec![0u8; lf * 4];
    for (i, v) in [
        lf as u16, 18, 0x61, 0x74, nw as u16, nh as u16, nd as u16, ni as u16, 0, 0, ne as u16,
        np as u16,
    ]
    .iter()
    .enumerate()
    {
        put16(&mut b, i * 2, *v);
    }
    put32(&mut b, 28, 10 << 20);

    let char_at = 24 + 18 * 4;
    for (code, word) in entries {
        put32(
            &mut b,
            char_at + usize::from(*code - 0x61) * 4,
            u32::from_be_bytes(*word),
        );
    }
    let width_at = char_at + chars * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    let height_at = width_at + nw * 4;
    put32(&mut b, height_at + 4, 0x0004_0000); // 0.25em
    put32(&mut b, height_at + 8, 0x0008_0000); // 0.5em
    put32(&mut b, height_at + 12, 0x000C_0000); // 0.75em
    let depth_at = height_at + nh * 4;
    put32(&mut b, depth_at + 4, 0x0004_0000);
    put32(&mut b, depth_at + 8, 0x0008_0000);
    put32(&mut b, depth_at + 12, 0x000C_0000);
    let italic_at = depth_at + nd * 4;
    put32(&mut b, italic_at + 4, 0x0002_0000); // 0.125em
    let ext_at = italic_at + ni * 4;
    for (i, recipe) in ext.iter().enumerate() {
        put32(&mut b, ext_at + i * 4, u32::from_be_bytes(*recipe));
    }
    let param_at = ext_at + ne * 4;
    for (index, value) in params {
        put32(&mut b, param_at + index * 4, *value);
    }
    Tfm::parse(&b).expect("the font is valid")
}

/// A char_info word: width index, height and depth indices, tag, remainder.
fn word(width: u8, height: u8, depth: u8, tag: u8, remainder: u8) -> [u8; 4] {
    [width, (height << 4) | depth, tag, remainder]
}

/// The font the delimiter tests use: an extensible radical sign in family
/// three, built from a top, a bottom and a repeatable module.
fn extensible() -> Tfm {
    font(
        &[
            (0x61, word(1, 1, 1, 0, 0)), // `a`: half an em, a quarter each way
            (0x70, word(1, 0, 0, 3, 0)), // the sign: extensible, recipe 0
            (0x71, word(1, 3, 0, 0, 0)), // top: three quarters high
            (0x72, word(1, 0, 3, 0, 0)), // bottom: three quarters deep
            (0x73, word(1, 1, 1, 0, 0)), // module: a quarter each way
        ],
        &[[0x71, 0, 0x72, 0x73]],
        &[
            (7, 0x0000_8000),  // rule thickness: 0.03125em
            (11, 0x0006_0000), // null delimiter space: 0.375em
            (21, 0x0004_0000), // axis height: 0.25em
        ],
    )
}

fn families(tfm: &Tfm) -> Families<'_> {
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        fonts.set(size, 1, id, tfm);
        fonts.set(size, 2, id, tfm);
        fonts.set(size, 3, id, tfm);
    }
    fonts
}

#[test]
fn rule_success_a_delimiter_is_built_from_its_recipe() {
    let tfm = extensible();
    let fonts = families(&tfm);
    // Two ems is more than the top and bottom give, so one module is added.
    let boxed = var_delimiter(
        RADICAL,
        Style::Text,
        2 * 655_360,
        &fonts,
        &Parameters::PLAIN,
    );
    let Node::VList(v) = &boxed else {
        panic!("the sign is a vlist");
    };
    assert_eq!(v.list.len(), 3, "a top, one module and a bottom");
    assert_eq!(v.dims.width, 327_680);
    assert_eq!(v.dims.height, 491_520, "the top is three quarters high");
    assert_eq!(v.dims.depth, 819_200, "and the whole is two ems");
}

#[test]
fn rule_success_the_delimiter_is_centered_on_the_axis() {
    let tfm = extensible();
    let fonts = families(&tfm);
    let boxed = var_delimiter(
        RADICAL,
        Style::Text,
        2 * 655_360,
        &fonts,
        &Parameters::PLAIN,
    );
    // (height - depth) / 2 - axis height.
    assert_eq!(boxed.shift(), -327_680);
}

#[test]
fn rule_success_a_taller_variant_is_tried_when_the_size_runs_out() {
    // The small variant is a quarter em tall in family three; the large one
    // is three quarters high and a half deep in family two.
    let small = font(&[(0x70, word(1, 1, 0, 0, 0))], &[], &[(21, 0x0004_0000)]);
    let large = font(&[(0x70, word(1, 3, 2, 0, 0))], &[], &[(21, 0x0004_0000)]);
    let mut fonts = Families::new();
    fonts.set(Size::Text, 3, 3, &small);
    fonts.set(Size::Text, 2, 4, &large);

    let delimiter = Delimiter::new(MathChar::new(3, 0x70), MathChar::new(2, 0x70));
    let boxed = var_delimiter(delimiter, Style::Text, 655_360, &fonts, &Parameters::PLAIN);
    let glyph = glyph_of(&boxed).expect("the large variant is a character");
    assert_eq!(glyph.font, 4, "the large variant came from family two");
    assert_eq!(boxed.dims().height, 491_520);
    assert_eq!(boxed.dims().depth, 327_680);
}

#[test]
fn rule_success_a_list_tag_walks_to_the_next_variant() {
    // 0x70 has no height of its own and points at 0x71, which is three
    // quarters of an em tall and so the best this family offers.
    let tfm = font(
        &[(0x70, word(1, 0, 0, 2, 0x71)), (0x71, word(1, 2, 1, 0, 0))],
        &[],
        &[(21, 0x0004_0000)],
    );
    let mut fonts = Families::new();
    fonts.set(Size::Text, 3, 3, &tfm);
    let delimiter = Delimiter::new(MathChar::new(3, 0x70), MathChar::new(0, 0));
    let boxed = var_delimiter(delimiter, Style::Text, 655_360, &fonts, &Parameters::PLAIN);
    let glyph = glyph_of(&boxed).expect("a character was found");
    assert_eq!(glyph.ch, 0x71);
}

#[test]
fn rule_success_a_missing_delimiter_is_a_null_box() {
    let tfm = extensible();
    let fonts = families(&tfm);
    let delimiter = Delimiter::new(MathChar::new(9, 0x70), MathChar::new(9, 0x70));
    let boxed = var_delimiter(delimiter, Style::Text, 655_360, &fonts, &Parameters::PLAIN);
    let Node::HList(null) = &boxed else {
        panic!("the null delimiter is an hbox");
    };
    assert!(null.list.is_empty());
    assert_eq!(boxed.dims().width, 78_643, "the null delimiter space");
}

/// The glyph a delimiter box holds, if it is a plain character.
fn glyph_of(boxed: &Node) -> Option<&prelum_box::Glyph> {
    let list = match boxed {
        Node::HList(h) => &h.list,
        Node::VList(v) => &v.list,
        _ => return None,
    };
    list.iter().find_map(|node| match node {
        Node::Glyph(glyph) => Some(glyph),
        Node::HList(inner) => inner.list.iter().find_map(|node| match node {
            Node::Glyph(glyph) => Some(glyph),
            _ => None,
        }),
        _ => None,
    })
}

/// The items of `list` set in `style`, with the extensible font.
fn set(list: &[Item], style: Style) -> Vec<Node> {
    let tfm = extensible();
    mlist_to_hlist(list, style, &families(&tfm), &Parameters::PLAIN).list
}

#[test]
fn rule_success_a_radical_puts_the_body_under_a_rule() {
    let items = Formula::parse(r"\sqrt{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = set(&items, Style::Text);
    let Some(Node::HList(radical)) = nodes.last() else {
        panic!("the radical is a box");
    };
    assert_eq!(radical.list.len(), 2, "the sign and the body");
    let Node::VList(over) = &radical.list[1] else {
        panic!("the body is under a vlist");
    };
    assert!(over.list.iter().any(|node| matches!(node, Node::Rule(_))));
    // The clearance in text style is three quarters of a rule thickness.
    assert_eq!(over.dims.width, 327_680);
}

#[test]
fn rule_success_a_radical_is_read_as_a_nucleus() {
    let items = Formula::parse(r"\sqrt{a+b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Radical(radical) = &atom.nucleus else {
        panic!("the nucleus is a radical");
    };
    assert_eq!(radical.body.len(), 3);
    assert_eq!(atom.class, Class::Ord);
}

#[test]
fn rule_failure_a_delimiter_is_built_from_its_recipe_1() {
    // A character without a recipe is used as it is: the box is one glyph.
    let plain = font(&[(0x70, word(1, 3, 2, 0, 0))], &[], &[(21, 0x0004_0000)]);
    let mut fonts = Families::new();
    fonts.set(Size::Text, 2, 4, &plain);
    let delimiter = Delimiter::new(MathChar::new(0, 0), MathChar::new(2, 0x70));
    let boxed = var_delimiter(delimiter, Style::Text, 655_360, &fonts, &Parameters::PLAIN);
    let Node::HList(plain) = &boxed else {
        panic!("a plain character is an hbox");
    };
    let Some(Node::Glyph(glyph)) = plain.list.first() else {
        panic!("a plain character is a glyph, not a vlist");
    };
    assert_eq!(glyph.font, 4);
}

#[test]
fn rule_failure_a_taller_variant_is_tried_when_the_size_runs_out_1() {
    // The small variant is already tall enough, so the large one is never
    // looked at.
    let small = font(&[(0x70, word(1, 3, 0, 0, 0))], &[], &[(21, 0x0004_0000)]);
    let large = font(&[(0x70, word(1, 3, 3, 0, 0))], &[], &[(21, 0x0004_0000)]);
    let mut fonts = Families::new();
    fonts.set(Size::Text, 3, 3, &small);
    fonts.set(Size::Text, 2, 4, &large);
    let delimiter = Delimiter::new(MathChar::new(3, 0x70), MathChar::new(2, 0x70));
    let boxed = var_delimiter(
        delimiter,
        Style::Text,
        655_360 / 2,
        &fonts,
        &Parameters::PLAIN,
    );
    assert_eq!(glyph_of(&boxed).expect("a character").font, 3);
}

#[test]
fn rule_failure_a_list_tag_walks_to_the_next_variant_1() {
    // Without a list tag the walk stops at the character it started with.
    let tfm = font(
        &[(0x70, word(1, 1, 1, 0, 0x71)), (0x71, word(1, 3, 3, 0, 0))],
        &[],
        &[(21, 0x0004_0000)],
    );
    let mut fonts = Families::new();
    fonts.set(Size::Text, 3, 3, &tfm);
    let delimiter = Delimiter::new(MathChar::new(3, 0x70), MathChar::new(0, 0));
    let boxed = var_delimiter(delimiter, Style::Text, 655_360, &fonts, &Parameters::PLAIN);
    assert_eq!(glyph_of(&boxed).expect("a character").ch, 0x70);
}

#[test]
fn rule_failure_a_missing_delimiter_is_a_null_box_1() {
    // A variant exists, so the box holds it and is not the null box.
    let tfm = extensible();
    let fonts = families(&tfm);
    let boxed = var_delimiter(RADICAL, Style::Text, 655_360, &fonts, &Parameters::PLAIN);
    assert!(matches!(boxed, Node::VList(_)), "{boxed:?}");
}
