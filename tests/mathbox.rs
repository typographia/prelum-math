//! `\hbox`, `\vbox` and `\vcenter`, checked against `sub_box` and
//! `make_vcenter`.
//!
//! Test names follow the obligations in spec/mathbox.allium.

use prelum_box::{Node, Scaled};
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist, BoxKind, Class, Families, Formula, Item, MathBox, Nucleus, Parameters, Size,
    Style,
};

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// A font where `a` is half an em wide, three quarters high and has no
/// depth, so a vbox and a vcenter of it are measurably different.
fn font() -> Tfm {
    font_with_axis(0x0004_0000)
}

fn font_with_axis(axis: u32) -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, ne, np) = (2, 2, 1, 2, 0, 22);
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
    // width 1, height 1, depth 0, italic 1, no tag.
    put32(&mut b, 96 + 97 * 4, 0x0110_0400);
    let width_at = 96 + chars * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    let height_at = width_at + nw * 4;
    put32(&mut b, height_at + 4, 0x000C_0000); // 0.75em
    let italic_at = height_at + nh * 4 + nd * 4;
    put32(&mut b, italic_at + 4, 0x0002_0000); // 0.125em
    let param_at = italic_at + ni * 4 + ne * 4;
    put32(&mut b, param_at + 21 * 4, axis);
    Tfm::parse(&b).expect("the font is valid")
}

fn set(tex: &str) -> Vec<Node> {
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
    mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list
}

fn first(nodes: &[Node]) -> Node {
    nodes.first().expect("one node").clone()
}

fn parsed(tex: &str) -> (Class, MathBox) {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Box(boxed) = &atom.nucleus else {
        panic!("the nucleus is a box");
    };
    (atom.class, boxed.clone())
}

#[test]
fn rule_success_an_hbox_packs_its_body_horizontally() {
    // `a` is half an em wide plus an eighth of a point of italic correction.
    let Node::HList(boxed) = first(&set(r"\hbox{a}")) else {
        panic!("an hbox is a horizontal list");
    };
    assert!(boxed.list.iter().any(|n| matches!(n, Node::Glyph(_))));
    assert_eq!(boxed.dims.width, 409_600);
    assert_eq!(boxed.dims.height, 491_520);
    assert_eq!(boxed.dims.depth, 0);
}

#[test]
fn rule_success_a_vbox_packs_its_body_vertically() {
    let Node::VList(boxed) = first(&set(r"\vbox{a}")) else {
        panic!("a vbox is a vertical list");
    };
    assert!(matches!(boxed.list.first(), Some(Node::HList(_))));
    // Reference point: the natural height and depth of the single line.
    assert_eq!(boxed.dims.height, 491_520);
    assert_eq!(boxed.dims.depth, 0);
}

#[test]
fn rule_success_a_vcenter_centers_its_box_on_the_axis() {
    // delta is 0.75em; the axis is 0.25em, so the box is 0.5em above and
    // 0.25em below the axis -- different from the vbox above.
    let Node::VList(boxed) = first(&set(r"\vcenter{a}")) else {
        panic!("a vcenter is a vertical list");
    };
    assert_eq!((boxed.dims.height - boxed.dims.depth) / 2, 163_840);
    assert_eq!(boxed.dims.height, 409_600);
    assert_eq!(boxed.dims.depth, 81_920);
}

#[test]
fn rule_success_a_to_dimension_reboxes_the_box() {
    // `\hbox to 100pt` sets the width, keeping the height and depth.
    let Node::HList(boxed) = first(&set(r"\hbox to 100pt{a}")) else {
        panic!("an hbox is a horizontal list");
    };
    assert_eq!(boxed.dims.width, 100 * 65_536);
    assert_eq!(boxed.dims.height, 491_520);
    assert_eq!(parsed(r"\hbox to 100pt{a}").1.to, Some(6_553_600));

    // A `to` on a vbox sets the height instead.
    let Node::VList(boxed) = first(&set(r"\vbox to 100pt{a}")) else {
        panic!("a vbox is a vertical list");
    };
    assert_eq!(boxed.dims.height, 100 * 65_536);
}

#[test]
fn rule_failure_a_to_dimension_reboxes_the_box_1() {
    // Without `to` the width is the natural one.
    let Node::HList(boxed) = first(&set(r"\hbox{a}")) else {
        panic!("an hbox is a horizontal list");
    };
    assert_eq!(boxed.dims.width, 409_600);
    assert_eq!(parsed(r"\hbox{a}").1.to, None);
}

#[test]
fn rule_success_a_box_is_read_as_one_ordinary_atom() {
    assert_eq!(parsed(r"\hbox{a}").0, Class::Ord);
    assert_eq!(parsed(r"\hbox{a}").1.kind, BoxKind::Horizontal);
    assert_eq!(parsed(r"\vbox{a}").1.kind, BoxKind::Vertical);
    assert_eq!(parsed(r"\vcenter{a}").1.kind, BoxKind::Centered);
    assert_eq!(parsed(r"\hbox{a}").1.body.len(), 1);

    assert!(matches!(
        Formula::parse(r"\hbox a"),
        Err(prelum_math::Error::MissingArgument { .. })
    ));
    assert!(matches!(
        Formula::parse(r"\hbox spread 1pt{a}"),
        Err(prelum_math::Error::Unsupported {
            what: "a spread box",
            ..
        })
    ));
}

#[test]
fn a_box_in_a_script_is_one_field() {
    // `field_of` wraps a box in a one-element list rather than dropping it.
    let items = Formula::parse(r"x^\hbox{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    assert_eq!(items.len(), 1);
    let Item::Atom(atom) = &items[0] else {
        panic!("one atom");
    };
    let Some(prelum_math::Script::List(field)) = &atom.sup else {
        panic!("a superscript field");
    };
    assert!(matches!(&field[0], Item::Atom(a) if matches!(a.nucleus, Nucleus::Box(_))));
}

/// The height of a vcenter set with `tfm` in every family.
fn vcenter_height(items: &[Item], tfm: &Tfm) -> Scaled {
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..4 {
            fonts.set(size, family, id, tfm);
        }
    }
    let nodes = mlist_to_hlist(items, Style::Text, &fonts, &Parameters::PLAIN).list;
    match nodes.first() {
        Some(Node::VList(v)) => v.dims.height,
        _ => panic!("a vertical box"),
    }
}

#[test]
fn the_axis_of_a_vcenter_is_a_font_parameter() {
    // Doubling the axis raises the box by the same amount: `make_vcenter`
    // reads the parameter from the symbol font, not from a constant.
    let items = Formula::parse(r"\vcenter{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let small = font_with_axis(0x0004_0000);
    let large = font_with_axis(0x0008_0000);
    let low = vcenter_height(&items, &small);
    let high = vcenter_height(&items, &large);
    assert_eq!(high - low, 163_840);
}

#[test]
fn rule_failure_an_hbox_packs_its_body_horizontally_1() {
    // A vbox is not a horizontal list.
    assert!(matches!(first(&set(r"\vbox{a}")), Node::VList(_)));
}

#[test]
fn rule_failure_a_vbox_packs_its_body_vertically_1() {
    // An hbox is not a vertical list.
    assert!(matches!(first(&set(r"\hbox{a}")), Node::HList(_)));
}

#[test]
fn rule_failure_a_vcenter_centers_its_box_on_the_axis_1() {
    // A plain vbox keeps its natural height and depth: with no depth at
    // all, its midpoint is not the axis.
    let Node::VList(boxed) = first(&set(r"\vbox{a}")) else {
        panic!("a vertical list");
    };
    assert_eq!((boxed.dims.height - boxed.dims.depth) / 2, 245_760);
    assert_ne!((boxed.dims.height - boxed.dims.depth) / 2, 163_840);
}

#[test]
fn a_substack_is_one_vertical_list() {
    let nodes = set(r"\substack{a\\a}");
    let Node::VList(v) = first(&nodes) else {
        panic!("a stack is a vertical list");
    };
    // Two lines and the kern between them.
    assert_eq!(v.list.len(), 3);
    assert!(matches!(v.list.first(), Some(Node::HList(_))));
    assert!(matches!(v.list.get(1), Some(Node::Kern(_))));
}
