//! The math list, checked against the spacing table and a hand-built font.
//!
//! Test names follow the obligations in spec/mathlist.allium.

use prelum_box::{Glue, Node, Order};
use prelum_font_tfm::Tfm;
use prelum_math::{mlist_to_hlist, Atom, Class, Families, Item, MathChar, Nucleus, Spacing, Style};

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// A ten-point font of 128 characters.
///
/// Character 97 (`a`) is 0.5em wide, 0.75em high, 0.25em deep and carries a
/// 0.125em italic correction; every other character has no metrics at all.
/// The quad — fontdimen 7, parameter 6 — is one em, so at ten points one math
/// unit is 36408 scaled points.
fn font() -> Tfm {
    // lf=167, lh=18, bc=0, ec=127, nw=2, nh=2, nd=2, ni=2, nl=0, nk=0,
    // ne=0, np=7.  Every metric array starts with a zero entry.
    let mut b = vec![0u8; 167 * 4];
    for (i, v) in [167u16, 18, 0, 127, 2, 2, 2, 2, 0, 0, 0, 7]
        .iter()
        .enumerate()
    {
        put16(&mut b, i * 2, *v);
    }
    // Design size 10pt.
    put32(&mut b, 28, 10 << 20);
    // char_info starts at 24 + 18*4 = 96.
    let char_at = 96;
    // Character 97: width 1, height 1, depth 1, italic 1, no tag.
    put32(&mut b, char_at + 97 * 4, 0x0111_0400);
    let width_at = char_at + 128 * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    let height_at = width_at + 2 * 4;
    put32(&mut b, height_at + 4, 0x000C_0000); // 0.75em
    let depth_at = height_at + 2 * 4;
    put32(&mut b, depth_at + 4, 0x0004_0000); // 0.25em
    let italic_at = depth_at + 2 * 4;
    put32(&mut b, italic_at + 4, 0x0002_0000); // 0.125em
    let param_at = italic_at + 2 * 4;
    put32(&mut b, param_at + 6 * 4, 0x0010_0000); // quad: one em
    Tfm::parse(&b).expect("the font is valid")
}

/// An atom whose nucleus is character `ch` of family zero.
fn atom(class: Class, ch: u8) -> Item {
    Item::Atom(Atom::new(
        class,
        Nucleus::Char(MathChar::new(0, u32::from(ch))),
    ))
}

/// The items of `list` set in `style`, with the font loaded in all three
/// sizes.
fn set(list: &[Item], style: Style) -> Vec<Node> {
    let tfm = font();
    let mut fonts = Families::new();
    for size in [
        prelum_math::Size::Text,
        prelum_math::Size::Script,
        prelum_math::Size::ScriptScript,
    ] {
        // Family zero holds the characters; family two is the symbol font,
        // which supplies the quad that sets the size of a math unit.
        fonts.set(size, 0, 7, &tfm);
        fonts.set(size, 2, 7, &tfm);
    }
    mlist_to_hlist(list, style, &fonts, &Spacing::PLAIN).list
}

/// The glue nodes of a list.
fn glues(list: &[Node]) -> Vec<Glue> {
    list.iter()
        .filter_map(|node| match node {
            Node::Glue(glue) => Some(*glue),
            _ => None,
        })
        .collect()
}

/// The glyph nodes of a list.
fn glyphs(list: &[Node]) -> Vec<&prelum_box::Glyph> {
    list.iter()
        .filter_map(|node| match node {
            Node::Glyph(glyph) => Some(glyph),
            _ => None,
        })
        .collect()
}

#[test]
fn rule_success_a_group_is_laid_out_on_its_own() {
    let items = [
        atom(Class::Ord, b'a'),
        Item::Group {
            items: vec![atom(Class::Ord, b'a')],
            class: Class::Bin,
        },
        atom(Class::Ord, b'a'),
    ];
    let nodes = set(&items, Style::Text);
    let at = nodes
        .iter()
        .position(|node| matches!(node, Node::HList(_)))
        .expect("the group is an hlist");
    // It takes the space of a binary operator: medium before, thick after.
    assert!(matches!(nodes[at - 1], Node::Glue(_)));
    assert!(matches!(nodes[at + 1], Node::Glue(_)));
    let Node::HList(inner) = &nodes[at] else {
        unreachable!("the node was found as an hlist");
    };
    assert!(inner.list.iter().any(|node| matches!(node, Node::Glyph(_))));
}

// ------------------------------------------------------------- the nucleus

#[test]
fn rule_success_a_math_char_is_set_in_its_family_font() {
    let nodes = set(&[atom(Class::Ord, b'a')], Style::Text);
    let glyphs = glyphs(&nodes);
    assert_eq!(glyphs.len(), 1);
    assert_eq!(glyphs[0].font, 7);
    assert_eq!(glyphs[0].ch, 97);
    assert_eq!(glyphs[0].dims.width, 327_680);
    assert_eq!(glyphs[0].dims.height, 491_520);
    assert_eq!(glyphs[0].dims.depth, 163_840);
}

#[test]
fn rule_failure_a_math_char_is_set_in_its_family_font_1() {
    // Family three has no font, so the character is not set at all.
    let list = [Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Char(MathChar::new(3, u32::from(b'a'))),
    ))];
    assert!(set(&list, Style::Text).is_empty());
}

#[test]
fn rule_success_an_italic_correction_follows_the_character() {
    let nodes = set(&[atom(Class::Ord, b'a')], Style::Text);
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[1], Node::Kern(81_920));
}

#[test]
fn rule_failure_an_italic_correction_follows_the_character_1() {
    // Character 98 has no italic correction, so no kern follows it.
    let nodes = set(&[atom(Class::Ord, b'b')], Style::Text);
    assert_eq!(nodes.len(), 1);
    assert!(nodes.iter().all(|node| !matches!(node, Node::Kern(_))));
}

// ------------------------------------------------------------- the spacing

#[test]
fn rule_success_the_space_between_atoms_is_the_tables_digit() {
    // Ord, Bin, Ord: the table asks for a medium space on both sides.
    let nodes = set(
        &[
            atom(Class::Ord, b'b'),
            atom(Class::Bin, b'+'),
            atom(Class::Ord, b'b'),
        ],
        Style::Text,
    );
    let glues = glues(&nodes);
    assert_eq!(glues.len(), 2);
    for glue in &glues {
        assert_eq!(glue.width, 145_632, "4mu at 36408sp");
        assert_eq!(glue.stretch, 72_816);
        assert_eq!(glue.shrink, 145_632);
    }
}

#[test]
fn rule_failure_the_space_between_atoms_is_the_tables_digit_1() {
    // Ord, Ord: the table's digit is zero, so nothing is inserted.
    let nodes = set(
        &[atom(Class::Ord, b'b'), atom(Class::Ord, b'b')],
        Style::Text,
    );
    assert!(glues(&nodes).is_empty());
}

#[test]
fn rule_success_a_conditional_space_vanishes_in_script_styles() {
    let nodes = set(
        &[
            atom(Class::Ord, b'b'),
            atom(Class::Bin, b'+'),
            atom(Class::Ord, b'b'),
        ],
        Style::Script,
    );
    assert!(glues(&nodes).is_empty());
}

#[test]
fn rule_failure_a_conditional_space_vanishes_in_script_styles_1() {
    // The same list in text style keeps its medium spaces.
    let nodes = set(
        &[
            atom(Class::Ord, b'b'),
            atom(Class::Bin, b'+'),
            atom(Class::Ord, b'b'),
        ],
        Style::Text,
    );
    assert_eq!(glues(&nodes).len(), 2);
}

#[test]
fn rule_success_a_thin_space_is_inserted_in_every_style() {
    // Ord, Op is the table's digit 2: a thin space in every style.
    for style in [Style::Text, Style::Script, Style::ScriptScript] {
        let nodes = set(&[atom(Class::Ord, b'b'), atom(Class::Op, b'+')], style);
        let glues = glues(&nodes);
        assert_eq!(glues.len(), 1, "{style:?}");
        assert_eq!(glues[0].width, 109_224, "3mu at 36408sp");
        assert_eq!(glues[0].stretch, 0);
    }
}

#[test]
fn rule_failure_a_thin_space_is_inserted_in_every_style_1() {
    // Ord, Inner is digit 1: a thin space in text style only.
    let list = [atom(Class::Ord, b'b'), atom(Class::Inner, b'b')];
    assert_eq!(glues(&set(&list, Style::Text)).len(), 1);
    assert!(glues(&set(&list, Style::Script)).is_empty());
}

#[test]
fn rule_success_a_bin_after_an_operator_is_ordinary() {
    // Bin, Bin: the second one cannot stand after a binary operator, so it
    // becomes ordinary and the pair gets a medium space instead of nothing.
    let nodes = set(
        &[atom(Class::Bin, b'+'), atom(Class::Bin, b'+')],
        Style::Text,
    );
    let glues = glues(&nodes);
    assert_eq!(glues.len(), 1);
    assert_eq!(glues[0].width, 145_632);
}

#[test]
fn rule_failure_a_bin_after_an_operator_is_ordinary_1() {
    // Ord, Bin: an ordinary atom can precede a binary operator, so the bin
    // stays binary and the table's digit 3 applies.
    let nodes = set(
        &[atom(Class::Ord, b'b'), atom(Class::Bin, b'+')],
        Style::Text,
    );
    let glues = glues(&nodes);
    assert_eq!(glues.len(), 1);
    assert_eq!(glues[0].name, Some(&b"medmuskip"[..]));
}

#[test]
fn rule_success_a_trailing_bin_becomes_ordinary_before_a_relation() {
    // Ord, Bin, Rel, Ord.  The bin cannot stand before the relation, so it
    // becomes ordinary: the table's "*" for Bin, Rel is never read, and the
    // space before the relation is the thick space an ordinary atom gets.
    let nodes = set(
        &[
            atom(Class::Ord, b'b'),
            atom(Class::Bin, b'+'),
            atom(Class::Rel, b'b'),
            atom(Class::Ord, b'b'),
        ],
        Style::Text,
    );
    let glues = glues(&nodes);
    // The bin's own medium space is gone with its class: only the two sides
    // of the relation are spaced.
    assert_eq!(glues.len(), 2);
    assert_eq!(glues[0].name, Some(&b"thickmuskip"[..]));
    assert_eq!(glues[1].name, Some(&b"thickmuskip"[..]));
    assert_eq!(glues[0].width, 182_040, "5mu at 36408sp");
}

#[test]
fn rule_failure_a_trailing_bin_becomes_ordinary_before_a_relation_1() {
    // A relation after an ordinary atom leaves the ordinary atom alone: the
    // thick space is the table's, not a rewrite's.
    let nodes = set(
        &[atom(Class::Ord, b'b'), atom(Class::Rel, b'b')],
        Style::Text,
    );
    let glues = glues(&nodes);
    assert_eq!(glues.len(), 1);
    assert_eq!(glues[0].name, Some(&b"thickmuskip"[..]));
}

// ------------------------------------------------------------- the math unit

#[test]
fn rule_success_a_mu_glue_is_converted_with_the_math_unit() {
    // One mu is 36408sp, and an infinite component is not scaled: it has no
    // magnitude to convert.
    let finite = Glue::new(65_536, 65_536, 0);
    let infinite = Glue::new(0, 65_536, 0).with_stretch_order(Order::Fil);
    let nodes = set(&[Item::MuGlue(finite), Item::MuGlue(infinite)], Style::Text);
    let glues = glues(&nodes);
    assert_eq!(glues.len(), 2);
    assert_eq!(glues[0].width, 36_408);
    assert_eq!(glues[0].stretch, 36_408);
    assert_eq!(glues[1].stretch, 65_536);
    assert_eq!(glues[1].stretch_order, Order::Fil);
}

#[test]
fn rule_success_the_space_remembers_its_parameter() {
    let nodes = set(
        &[
            atom(Class::Ord, b'b'),
            atom(Class::Bin, b'+'),
            atom(Class::Ord, b'b'),
        ],
        Style::Text,
    );
    assert_eq!(glues(&nodes)[0].name, Some(&b"medmuskip"[..]));
}
