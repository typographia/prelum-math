//! Math ligatures and kerns, checked against `make_ord`.
//!
//! Test names follow the obligations in spec/mathligature.allium.

use prelum_box::{Glyph, Node, Scaled};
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

/// A font with two ligature programs: `f` followed by `f` makes `ff`, and
/// `A` followed by `V` takes a kern of a minus eighth of an em.
fn font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, nl, nk, ne, np) = (3, 3, 2, 2, 2, 1, 0, 22);
    let lf = 6 + 18 + chars + nw + nh + nd + ni + nl + nk + ne + np;
    let mut b = vec![0u8; lf * 4];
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

    let char_at = 24 + 18 * 4;
    for (code, info) in [
        (0x0B_u16, word(2, 0, 2, 0, 0, 0)), // `ff`: three quarters wide and high
        (0x41, word(1, 0, 1, 0, 1, 1)),     // `A`: a program at entry 1
        (0x56, word(1, 0, 1, 0, 0, 0)),     // `V`
        (0x66, word(1, 0, 2, 0, 1, 0)),     // `f`: a program at entry 0
    ] {
        put32(
            &mut b,
            char_at + usize::from(code) * 4,
            u32::from_be_bytes(info),
        );
    }
    let width_at = char_at + chars * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    put32(&mut b, width_at + 8, 0x000C_0000); // 0.75em
    let height_at = width_at + nw * 4;
    put32(&mut b, height_at + 4, 0x0008_0000); // 0.5em
    put32(&mut b, height_at + 8, 0x000C_0000); // 0.75em
    let depth_at = height_at + nh * 4;
    put32(&mut b, depth_at + 4, 0x0004_0000); // 0.25em
    let lig_at = depth_at + nd * 4 + ni * 4;
    // `f` + `f` -> `ff`, then stop.
    put32(&mut b, lig_at, 0x8066_000B);
    // `A` + `V` -> kern 0, then stop.
    put32(&mut b, lig_at + 4, 0x8056_8000);
    let kern_at = lig_at + nl * 4;
    put32(&mut b, kern_at, 0xFFFE_0000); // -0.125em
    let param_at = kern_at + nk * 4 + ne * 4;
    put32(&mut b, param_at + 4 * 4, 0x0008_0000); // x-height: 0.5em
    put32(&mut b, param_at + 21 * 4, 0x0004_0000); // axis height: 0.25em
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

/// The items of `tex` set in `style`.
fn set(tex: &str, style: Style) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = font();
    mlist_to_hlist(&items, style, &families(&tfm), &Parameters::PLAIN).list
}

/// The glyph nodes of a list.
fn glyphs(list: &[Node]) -> Vec<&Glyph> {
    list.iter()
        .filter_map(|node| match node {
            Node::Glyph(glyph) => Some(glyph),
            _ => None,
        })
        .collect()
}

/// The kern nodes of a list.
fn kerns(list: &[Node]) -> Vec<Scaled> {
    list.iter()
        .filter_map(|node| match node {
            Node::Kern(value) => Some(*value),
            _ => None,
        })
        .collect()
}

#[test]
fn rule_success_a_ligature_merges_two_atoms() {
    // `f` followed by `f` becomes the single character `ff`.
    let nodes = set("ff", Style::Text);
    let glyphs = glyphs(&nodes);
    assert_eq!(glyphs.len(), 1, "two atoms became one");
    assert_eq!(glyphs[0].ch, 0x0B);
    assert_eq!(glyphs[0].dims.width, 491_520, "three quarters of an em");
}

#[test]
fn rule_success_a_kern_goes_between_two_characters() {
    let nodes = set("AV", Style::Text);
    assert_eq!(glyphs(&nodes).len(), 2, "the two characters stay");
    assert_eq!(kerns(&nodes), vec![-81_920]);
}

#[test]
fn rule_success_a_ligature_needs_two_bare_characters() {
    // The first atom has no scripts, so the pair is looked at.
    let nodes = set("ff", Style::Text);
    assert_eq!(glyphs(&nodes).len(), 1);
}

#[test]
fn rule_failure_a_ligature_needs_two_bare_characters_1() {
    // A superscript on the first atom keeps it out of the program.
    let nodes = set("f^2f", Style::Text);
    assert_eq!(glyphs(&nodes).len(), 2);
}

#[test]
fn rule_success_the_second_atoms_scripts_move_to_the_first() {
    // `f f_2` merges into `ff` with the subscript attached.
    let nodes = set("ff_2", Style::Text);
    let glyphs = glyphs(&nodes);
    assert_eq!(glyphs.len(), 1);
    assert_eq!(glyphs[0].ch, 0x0B);
    assert_eq!(nodes.len(), 2, "the glyph and its subscript box");
}

#[test]
fn a_ligature_is_read_at_layout_time() {
    // The formula still holds two atoms: the merge happens when it is set.
    let items = Formula::parse("ff")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert_eq!(items.len(), 2);
    let [Item::Atom(_), Item::Atom(_)] = items.as_slice() else {
        panic!("two atoms");
    };
}
