//! The math list, checked against the spacing table and a hand-built font.
//!
//! Test names follow the obligations in spec/mathlist.allium.

use prelum_box::{Glue, Node, Order};
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist, Atom, Class, Families, Item, MathChar, Nucleus, Parameters, Script, Size, Style,
};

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
/// unit is 36408 scaled points.  The script parameters are the ones plain
/// TeX's fonts carry: an x-height of half an em, sup1..sup3 of 0.25, 0.3 and
/// 0.2em, sub1 and sub2 of 0.15 and 0.25em, sup_drop 0.1em and sub_drop
/// 0.05em, and a rule thickness of 0.05em.
fn font() -> Tfm {
    // lf=179, lh=18, bc=0, ec=127, nw=2, nh=2, nd=2, ni=2, nl=0, nk=0,
    // ne=0, np=19.  Every metric array starts with a zero entry.
    let mut b = vec![0u8; 179 * 4];
    for (i, v) in [179u16, 18, 0, 127, 2, 2, 2, 2, 0, 0, 0, 19]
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
    for (index, value) in [
        (4, 0x0008_0000),  // x-height: half an em
        (6, 0x0010_0000),  // quad: one em
        (7, 0x0000_8000),  // rule thickness: 0.05em
        (12, 0x0002_8000), // sup1: 0.25em
        (13, 0x0003_0000), // sup2: 0.3em
        (14, 0x0002_0000), // sup3: 0.2em
        (15, 0x0001_8000), // sub1: 0.15em
        (16, 0x0002_8000), // sub2: 0.25em
        (17, 0x0001_0000), // sup_drop: 0.1em
        (18, 0x0000_8000), // sub_drop: 0.05em
    ] {
        put32(&mut b, param_at + index * 4, value);
    }
    Tfm::parse(&b).expect("the font is valid")
}

/// An atom whose nucleus is character `ch` of family zero.
fn atom(class: Class, ch: u8) -> Item {
    Item::Atom(atom_of(class, ch))
}

/// The same atom, without the item around it.
fn atom_of(class: Class, ch: u8) -> Atom {
    Atom::new(class, Nucleus::Char(MathChar::new(0, u32::from(ch))))
}

/// The items of `list` set in `style`, with the font loaded in all three
/// sizes.
///
/// Each size gets its own identifier -- 7 for text, 8 for script, 9 for
/// script_script -- so that a glyph names the table it was set from.
fn set(list: &[Item], style: Style) -> Vec<Node> {
    let tfm = font();
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        // Family zero holds the characters; family two is the symbol font,
        // which supplies the quad and the script parameters; family three is
        // the extension font, which supplies the rule thickness.
        fonts.set(size, 0, id, &tfm);
        fonts.set(size, 2, id, &tfm);
        fonts.set(size, 3, id, &tfm);
    }
    mlist_to_hlist(list, style, &fonts, &Parameters::PLAIN).list
}

/// An atom of `class` with character `ch` as its nucleus and a script.
fn scripted(class: Class, ch: u8, sub: Option<u8>, sup: Option<u8>) -> Item {
    let mut atom = Atom::new(class, Nucleus::Char(MathChar::new(0, u32::from(ch))));
    atom.sub = sub.map(|ch| Script::Char(MathChar::new(0, u32::from(ch))));
    atom.sup = sup.map(|ch| Script::Char(MathChar::new(0, u32::from(ch))));
    Item::Atom(atom)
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
        Item::Atom(Atom::new(
            Class::Bin,
            Nucleus::List(vec![atom(Class::Ord, b'a')]),
        )),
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
    // Family four has no font, so the character is not set at all.
    let list = [Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Char(MathChar::new(4, u32::from(b'a'))),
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

// ------------------------------------------------------------- the scripts

/// The script box of a list: the last node, which is a shifted box.
fn script_box(nodes: &[Node]) -> &prelum_box::HList {
    match nodes.last() {
        Some(Node::HList(b)) => b,
        other => panic!("the script is an hlist, not {other:?}"),
    }
}

#[test]
fn rule_success_a_superscript_is_set_above_the_nucleus() {
    let nodes = set(&[scripted(Class::Ord, b'a', None, Some(b'a'))], Style::Text);
    let script = script_box(&nodes);
    // The nucleus is a character with an italic correction, so it is packed
    // with its kern first: height 0.75em minus sup_drop 0.0625em, which
    // beats sup2's 0.1875em and the depth plus a quarter of the x-height.
    assert_eq!(script.shift, -450_560);
    // The box is set from the script table, not the text one.
    assert!(script.list.iter().any(|node| matches!(
        node,
        Node::Glyph(glyph) if glyph.font == 8
    )));
}

#[test]
fn rule_success_a_subscript_is_set_below_the_nucleus() {
    let nodes = set(&[scripted(Class::Ord, b'a', Some(b'a'), None)], Style::Text);
    let script = script_box(&nodes);
    // Its own height, 0.75em, minus four fifths of the x-height, 0.4em,
    // leaves 0.35em, which beats sub1's 0.15em.
    assert_eq!(script.shift, 229_376);
    assert!(script.list.iter().any(|node| matches!(
        node,
        Node::Glyph(glyph) if glyph.font == 8
    )));
}

#[test]
fn rule_success_the_scripts_clear_each_other() {
    let nodes = set(
        &[scripted(Class::Ord, b'a', Some(b'a'), Some(b'a'))],
        Style::Text,
    );
    let Some(Node::VList(stack)) = nodes.last() else {
        panic!("both scripts make a vlist");
    };
    // The kern between them is exactly four rule thicknesses: the
    // superscript was low enough to need the whole clearance.
    let gap = stack
        .list
        .iter()
        .find_map(|node| match node {
            Node::Kern(kern) => Some(*kern),
            _ => None,
        })
        .expect("a kern separates the two scripts");
    assert_eq!(gap, 81_920);
    assert_eq!(stack.shift, 311_296);
}

#[test]
fn rule_success_the_italic_correction_offsets_the_superscript() {
    let nodes = set(
        &[scripted(Class::Ord, b'a', Some(b'a'), Some(b'a'))],
        Style::Text,
    );
    let Some(Node::VList(stack)) = nodes.last() else {
        panic!("both scripts make a vlist");
    };
    let Node::HList(sup) = &stack.list[0] else {
        panic!("the superscript comes first");
    };
    // The correction is 0.125em, and it is the superscript's shift to the
    // right of the subscript rather than a kern after the character.
    assert_eq!(sup.shift, 81_920);
}

#[test]
fn rule_failure_the_italic_correction_offsets_the_superscript_1() {
    // Without a subscript the correction stays a kern after the character,
    // and the superscript is placed from the parameters alone.
    let nodes = set(&[scripted(Class::Ord, b'a', None, Some(b'a'))], Style::Text);
    assert_eq!(nodes[1], Node::Kern(81_920));
    assert_eq!(script_box(&nodes).shift, -450_560);
}

#[test]
fn rule_success_a_script_group_is_set_in_the_script_style() {
    let mut nucleus = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, u32::from(b'a'))));
    nucleus.sup = Some(Script::List(vec![atom(Class::Ord, b'a')]));
    let nodes = set(&[Item::Atom(nucleus)], Style::Text);
    let script = script_box(&nodes);
    // Family zero's script table has identifier 8; the text table has 7.
    assert!(script.list.iter().any(|node| matches!(
        node,
        Node::Glyph(glyph) if glyph.font == 8
    )));
}

#[test]
fn rule_success_a_script_box_carries_script_space() {
    let nodes = set(&[scripted(Class::Ord, b'a', None, Some(b'a'))], Style::Text);
    let script = script_box(&nodes);
    // The character is 0.5em and its correction 0.125em; \scriptspace adds
    // half a point, which is 0.05em at ten points.
    assert_eq!(script.dims.width, 442_368);
}

#[test]
fn rule_success_a_script_is_attached_to_its_atom() {
    let items = prelum_math::Formula::parse("a^b_c").expect("the formula parses");
    let [Item::Atom(atom)] = items.items() else {
        panic!("one atom carries both scripts");
    };
    // A letter is a variable: family 1, the math italic font.
    assert_eq!(
        atom.sup,
        Some(Script::Char(MathChar::new(1, u32::from(b'b'))))
    );
    assert_eq!(
        atom.sub,
        Some(Script::Char(MathChar::new(1, u32::from(b'c'))))
    );
}

#[test]
fn rule_success_a_double_script_is_an_error() {
    assert!(matches!(
        prelum_math::Formula::parse("a^b^c"),
        Err(prelum_math::Error::DoubleScript {
            which: "superscript",
            ..
        })
    ));
}

#[test]
fn a_script_at_the_start_gets_a_dummy_atom() {
    let items = prelum_math::Formula::parse("^2").expect("the formula parses");
    let [Item::Atom(atom)] = items.items() else {
        panic!("a dummy atom carries the script");
    };
    assert_eq!(atom.nucleus, Nucleus::Empty);
    assert_eq!(
        atom.sup,
        Some(Script::Char(MathChar::new(0, u32::from(b'2'))))
    );
}
