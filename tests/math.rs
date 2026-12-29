//! The math list, checked against the spacing table and a hand-built font.
//!
//! Test names follow the obligations in spec/mathlist.allium.

mod common;

use common::{atom, glues, glyphs, set, set_in_text_font};
use prelum_box::{Glue, HList, Node, Order, KERN_TAG_ITALIC};
use prelum_math::{Atom, Class, Item, MathChar, Nucleus, Script, Style};

/// An atom of `class` with character `ch` as its nucleus and a script.
fn scripted(class: Class, ch: u8, sub: Option<u8>, sup: Option<u8>) -> Item {
    let mut atom = Atom::new(class, Nucleus::Char(MathChar::new(0, u32::from(ch))));
    atom.sub = sub.map(|ch| Script::Char(MathChar::new(0, u32::from(ch))));
    atom.sup = sup.map(|ch| Script::Char(MathChar::new(0, u32::from(ch))));
    Item::Atom(atom)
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
    let lua = common::set_lua(&[atom(Class::Ord, b'a')], Style::Text);
    assert_eq!(lua.len(), 3);
    assert_eq!(lua[1], Node::Tag(KERN_TAG_ITALIC));
    assert_eq!(lua[2], Node::Kern(81_920));
}

#[test]
fn rule_success_an_italic_correction_is_dropped_mid_word() {
    // Two characters of one family in a text font: the first is mid-word,
    // so its correction is dropped (tex.web:14766, 14866) and only the last
    // character keeps one.
    let nodes = set_in_text_font(&[atom(Class::Ord, b'a'), atom(Class::Ord, b'a')], Style::Text);
    assert_eq!(nodes.len(), 3, "{nodes:?}");
    assert!(matches!(nodes[0], Node::Glyph(_)));
    assert!(matches!(nodes[1], Node::Glyph(_)));
    assert_eq!(nodes[2], Node::Kern(81_920));
}

#[test]
fn rule_failure_an_italic_correction_is_dropped_mid_word_1() {
    // The fixture font has no interword space, which is what a math font
    // looks like, so the correction stays between the characters.
    let nodes = set(&[atom(Class::Ord, b'a'), atom(Class::Ord, b'a')], Style::Text);
    assert_eq!(nodes.len(), 4, "{nodes:?}");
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
    // Op, Bin: the binary operator cannot stand after an operator, so it
    // becomes ordinary and the pair gets the operator-to-ordinary thin space.
    let nodes = set(
        &[atom(Class::Op, b'+'), atom(Class::Bin, b'+')],
        Style::Text,
    );
    let glues = glues(&nodes);
    assert_eq!(glues.len(), 1);
    assert_eq!(glues[0].name, Some(&b"thinmuskip"[..]));
    assert_eq!(glues[0].width, 109_224);
}

#[test]
fn a_final_bin_becomes_ordinary() {
    // Bin, Bin at the end: the first sees r_type=op_noad and becomes
    // ordinary, the second stays binary through the loop and the final
    // rewrite makes it ordinary too (tex.web:14350), so there is no space
    // between two adjacent binary operators (`$++$` is "++").
    let nodes = set(
        &[atom(Class::Bin, b'+'), atom(Class::Bin, b'+')],
        Style::Text,
    );
    assert!(glues(&nodes).is_empty());
}

#[test]
fn rule_failure_a_bin_after_an_operator_is_ordinary_1() {
    // Ord, Bin, Ord: an ordinary atom can precede a binary operator, so the
    // bin stays binary and the table's digit 3 applies on both sides.  The
    // trailing Ord keeps the final-bin rewrite from hiding it.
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
    assert_eq!(glues[0].name, Some(&b"medmuskip"[..]));
    assert_eq!(glues[1].name, Some(&b"medmuskip"[..]));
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
    // `is_char_node(p)` looks at the first node only (tex.web:14890), so a
    // character keeps its scripts at the parameters' distance even though
    // its italic correction follows as a kern: sup2's 0.3125em against the
    // superscript's depth plus a quarter of the x-height, which is 0.375em.
    assert_eq!(script.shift, -245_760);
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
    // and because the first node is still a character the superscript is
    // placed from the parameters alone.
    let nodes = set(&[scripted(Class::Ord, b'a', None, Some(b'a'))], Style::Text);
    assert_eq!(nodes[1], Node::Kern(81_920));
    assert_eq!(script_box(&nodes).shift, -245_760);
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

#[test]
fn rule_success_an_already_clean_script_box_is_reused() {
    // A superscript that is one unshifted box -- \mbox in a formula -- is
    // used as it stands rather than packed again (tex.web:14193).
    let mut inner = HList::default();
    inner.dims.width = 100_000;
    inner.dims.height = 40_000;
    let mut atom = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, u32::from(b'a'))));
    atom.sup = Some(Script::List(vec![Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Node(Node::HList(inner)),
    ))]));
    let nodes = set(&[Item::Atom(atom)], Style::Text);
    let script = script_box(&nodes);
    assert!(
        script.list.is_empty(),
        "the box is used as it stands: {:?}",
        script.list
    );
    // Its width is the box's, plus \scriptspace.
    assert_eq!(script.dims.width, 100_000 + 32_768);
}

#[test]
fn rule_failure_an_already_clean_script_box_is_reused_1() {
    // A shifted box is not clean, so it is packed in an hbox of its own.
    let mut inner = HList::default();
    inner.dims.width = 100_000;
    inner.dims.height = 40_000;
    inner.shift = 65_536;
    let mut atom = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, u32::from(b'a'))));
    atom.sup = Some(Script::List(vec![Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Node(Node::HList(inner)),
    ))]));
    let nodes = set(&[Item::Atom(atom)], Style::Text);
    let script = script_box(&nodes);
    assert_eq!(script.list.len(), 1, "{:?}", script.list);
    assert!(
        matches!(script.list[0], Node::HList(_)),
        "{:?}",
        script.list
    );
}
