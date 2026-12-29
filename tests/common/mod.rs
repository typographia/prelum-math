//! The font fixture the math tests share.
//!
//! One ten-point font of 128 characters, where `a` is half an em wide, three
//! quarters high and a quarter deep with a 0.125em italic correction, and
//! every other character has no metrics.  The parameters are plain TeX's
//! shapes at the sizes the conversion reads them.

#![allow(dead_code)]

use prelum_box::{Glue, Node};
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist_with, Atom, Class, Families, Item, MathChar, Nucleus, Parameters, Size, Style,
};

pub fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

pub fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// A font with `np` parameters, the ones in `params` set.
///
/// lf counts the twelve header halfwords, the header, the 128 characters and
/// the four metric arrays -- three widths, two heights, depths and italics --
/// plus the parameters.
pub fn metrics(np: usize, params: &[(usize, u32)]) -> Tfm {
    let lf = 6 + 18 + 128 + 9 + np;
    let mut b = vec![0u8; lf * 4];
    for (i, v) in [lf as u16, 18, 0, 127, 3, 2, 2, 2, 0, 0, 0, np as u16]
        .iter()
        .enumerate()
    {
        put16(&mut b, i * 2, *v);
    }
    // Design size 10pt.
    put32(&mut b, 28, 10 << 20);
    // char_info starts at 24 + 18*4 = 96.
    let char_at = 96;
    // Every character exists -- `char_exists` wants a nonzero width index
    // (tex.web:10837) -- with width[2], height[0], depth[0] and italic[0],
    // all of which are zero, so a character nobody sets a metric for is
    // zero-sized rather than absent.
    for code in 0..128 {
        put32(&mut b, char_at + code * 4, 0x0200_0000);
    }
    // Character 97: width 1, height 1, depth 1, italic 1, no tag.
    put32(&mut b, char_at + 97 * 4, 0x0111_0400);
    let width_at = char_at + 128 * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    let height_at = width_at + 3 * 4;
    put32(&mut b, height_at + 4, 0x000C_0000); // 0.75em
    let depth_at = height_at + 2 * 4;
    put32(&mut b, depth_at + 4, 0x0004_0000); // 0.25em
    let italic_at = depth_at + 2 * 4;
    put32(&mut b, italic_at + 4, 0x0002_0000); // 0.125em
    let param_at = italic_at + 2 * 4;
    for (index, value) in params {
        put32(&mut b, param_at + index * 4, *value);
    }
    Tfm::parse(&b).expect("the font is valid")
}

/// The same font with an interword space (fontdimen 2), which is what makes
/// it a text font: `make_ord` drops a mid-word character's italic correction
/// in one (tex.web:14866).
pub fn text_font() -> Tfm {
    metrics(
        22,
        &[
            (1, 0x0005_5555),  // interword space: a third of an em
            (4, 0x0008_0000),  // x-height: 0.5em
            (5, 0x0010_0000),  // quad: one em
            (7, 0x000A_0000),  // num1: 0.625em
            (8, 0x0009_0000),  // num2: 0.5625em
            (9, 0x0008_0000),  // num3: 0.5em
            (10, 0x000A_0000), // denom1: 0.625em
            (11, 0x0009_0000), // denom2: 0.5625em
            (12, 0x0004_0000), // sup1: 0.25em
            (13, 0x0005_0000), // sup2: 0.3125em
            (14, 0x0003_0000), // sup3: 0.1875em
            (15, 0x0002_0000), // sub1: 0.125em
            (16, 0x0004_0000), // sub2: 0.25em
            (17, 0x0002_0000), // sup_drop: 0.125em
            (18, 0x0001_0000), // sub_drop: 0.0625em
            (21, 0x0004_0000), // axis height: 0.25em
        ],
    )
}

/// The symbol font: the x-height, the quad, the num/denom and script
/// parameters, and the axis height.
pub fn font() -> Tfm {
    metrics(
        22,
        &[
            (4, 0x0008_0000),  // x-height: 0.5em
            (5, 0x0010_0000),  // quad: one em
            (7, 0x000A_0000),  // num1: 0.625em
            (8, 0x0009_0000),  // num2: 0.5625em
            (9, 0x0008_0000),  // num3: 0.5em
            (10, 0x000A_0000), // denom1: 0.625em
            (11, 0x0009_0000), // denom2: 0.5625em
            (12, 0x0004_0000), // sup1: 0.25em
            (13, 0x0005_0000), // sup2: 0.3125em
            (14, 0x0003_0000), // sup3: 0.1875em
            (15, 0x0002_0000), // sub1: 0.125em
            (16, 0x0004_0000), // sub2: 0.25em
            (17, 0x0002_0000), // sup_drop: 0.125em
            (18, 0x0001_0000), // sub_drop: 0.0625em
            (21, 0x0004_0000), // axis height: 0.25em
        ],
    )
}

/// The extension font: only the rule thickness is read.
pub fn rule_font() -> Tfm {
    metrics(8, &[(7, 0x0000_8000)]) // 0.03125em
}

/// The items of `list` set in `style`, with the fonts loaded in all three
/// sizes.
///
/// Each size gets its own identifier -- 7 for text, 8 for script, 9 for
/// script_script -- so that a glyph names the table it was set from.
pub fn set(list: &[Item], style: Style) -> Vec<Node> {
    convert(list, style, false)
}

/// The same, as a paragraph's inline formula: relation and binary-operator
/// penalties are kept.
pub fn set_with_penalties(list: &[Item], style: Style) -> Vec<Node> {
    convert(list, style, true)
}

/// The same, with the characters in a text font -- one that has an interword
/// space, so a mid-word character loses its italic correction.
pub fn set_in_text_font(list: &[Item], style: Style) -> Vec<Node> {
    let tfm = text_font();
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        fonts.set(size, 0, id, &tfm);
        fonts.set(size, 2, id, &tfm);
    }
    mlist_to_hlist_with(list, style, &fonts, &Parameters::PLAIN, false).list
}

/// The same, for an engine whose math kerns carry LuaTeX's italic subtype.
pub fn set_lua(list: &[Item], style: Style) -> Vec<Node> {
    let params = Parameters {
        lua_kerns: true,
        ..Parameters::PLAIN
    };
    convert_with(list, style, false, &params)
}

fn convert(list: &[Item], style: Style, penalties: bool) -> Vec<Node> {
    convert_with(list, style, penalties, &Parameters::PLAIN)
}

fn convert_with(
    list: &[Item],
    style: Style,
    penalties: bool,
    params: &Parameters,
) -> Vec<Node> {
    let tfm = font();
    let extension = rule_font();
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        // Family zero holds the characters; family two is the symbol font;
        // family three is the extension font.
        fonts.set(size, 0, id, &tfm);
        fonts.set(size, 2, id, &tfm);
        fonts.set(size, 3, id, &extension);
    }
    mlist_to_hlist_with(list, style, &fonts, params, penalties).list
}

/// An atom whose nucleus is character `ch` of family zero.
pub fn atom(class: Class, ch: u8) -> Item {
    Item::Atom(atom_of(class, ch))
}

/// The same atom, without the item around it.
pub fn atom_of(class: Class, ch: u8) -> Atom {
    Atom::new(class, Nucleus::Char(MathChar::new(0, u32::from(ch))))
}

/// The glue nodes of a list.
pub fn glues(list: &[Node]) -> Vec<Glue> {
    list.iter()
        .filter_map(|node| match node {
            Node::Glue(glue) => Some(*glue),
            _ => None,
        })
        .collect()
}

/// The glyph nodes of a list.
pub fn glyphs(list: &[Node]) -> Vec<&prelum_box::Glyph> {
    list.iter()
        .filter_map(|node| match node {
            Node::Glyph(glyph) => Some(glyph),
            _ => None,
        })
        .collect()
}
