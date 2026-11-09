//! `\left` and `\right`, checked against `make_left_right`.
//!
//! Test names follow the obligations in spec/mathleftright.allium.

use prelum_box::{HList, Node};
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist, Class, Families, Formula, Item, MathChar, Nucleus, Parameters, Size, Style,
};

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// A char_info word: width index, height and depth indices, tag, remainder.
fn word(width: u8, height: u8, depth: u8, tag: u8, remainder: u8) -> [u8; 4] {
    [width, (height << 4) | depth, tag, remainder]
}

/// A 128-character font: `(` and `)` at half an em high and a quarter deep,
/// `a` the same, and two extensible delimiters built from a top, a bottom and
/// a repeatable module.
///
/// Every character is half an em wide.  The heights and depths are quarter
/// ems: index 1 is a quarter, 2 a half and 3 three quarters.
fn font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, ne, np) = (2, 4, 4, 2, 1, 22);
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
        (0x00_u16, word(1, 0, 0, 3, 0)), // the extensible `(`
        (0x01, word(1, 0, 0, 3, 0)),     // the extensible `)`
        (0x10, word(1, 3, 0, 0, 0)),     // top: three quarters high
        (0x11, word(1, 0, 3, 0, 0)),     // bottom: three quarters deep
        (0x12, word(1, 1, 1, 0, 0)),     // module: a quarter each way
        (0x28, word(1, 2, 1, 0, 0)),     // `(`
        (0x29, word(1, 2, 1, 0, 0)),     // `)`
        (0x61, word(1, 2, 1, 0, 0)),     // `a`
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
    put32(&mut b, depth_at + 4, 0x0004_0000);
    put32(&mut b, depth_at + 8, 0x0008_0000);
    put32(&mut b, depth_at + 12, 0x000C_0000);
    let ext_at = depth_at + nd * 4 + ni * 4;
    put32(&mut b, ext_at, 0x1000_1112); // recipe 0: top 0x10, bottom 0x11, module 0x12
    let param_at = ext_at + ne * 4;
    put32(&mut b, param_at + 21 * 4, 0x0004_0000); // axis height: 0.25em
    Tfm::parse(&b).expect("the font is valid")
}

fn families(tfm: &Tfm) -> Families<'_> {
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        fonts.set(size, 0, id, tfm);
        fonts.set(size, 1, id, tfm);
        fonts.set(size, 2, id, tfm);
        fonts.set(size, 3, id, tfm);
    }
    fonts
}

/// The items of `list` set in `style`, with the delimiter font.
fn set(list: &[Item], style: Style) -> Vec<Node> {
    let tfm = font();
    mlist_to_hlist(list, style, &families(&tfm), &Parameters::PLAIN).list
}

/// The parts of a pair: the left delimiter, the body's nodes and the right
/// delimiter.  The delimiters and the body are siblings in one hlist, as in
/// TeX; the body is not a box of its own.
fn pair_of(boxed: &HList) -> (&Node, &[Node], &Node) {
    let Some(left) = boxed.list.first() else {
        panic!("the pair has a left delimiter");
    };
    let Some(right) = boxed.list.last() else {
        panic!("the pair has a right delimiter");
    };
    (left, &boxed.list[1..boxed.list.len() - 1], right)
}

/// The nodes a delimiter box holds, whether it is a character or a stack.
fn nodes_of(node: &Node) -> &[Node] {
    match node {
        Node::HList(h) => &h.list,
        Node::VList(v) => &v.list,
        _ => &[],
    }
}

/// The `\left...\right` atom a formula holds.
fn parsed(tex: &str) -> prelum_math::LeftRight {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Inner);
    let Nucleus::LeftRight(pair) = &atom.nucleus else {
        panic!("the nucleus is a pair");
    };
    pair.as_ref().clone()
}

#[test]
fn rule_success_the_delimiters_span_the_body() {
    // The body is half an em high and a quarter deep, so the distance from
    // the axis is half an em and the lookup is asked for more than that.
    // The small `(` is only three quarters of an em tall including its
    // depth, so the extensible variant is the one that fits.
    let items = Formula::parse(r"\left(a\right)")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = set(&items, Style::Text);
    let Some(Node::HList(pair)) = nodes.first() else {
        panic!("the pair is a box");
    };
    let (left, _, _) = pair_of(pair);
    assert!(
        matches!(left, Node::VList(_)),
        "the large variant is built from its recipe"
    );
    assert_eq!(left.dims().width, 327_680);
    assert_eq!(left.dims().height, 491_520, "the top is three quarters high");
    assert_eq!(left.dims().depth, 491_520);
    assert_eq!(pair.dims.width, 983_040, "two delimiters and the body");
}

#[test]
fn rule_success_both_delimiters_get_the_same_size() {
    let items = Formula::parse(r"\left(a\right)")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = set(&items, Style::Text);
    let Some(Node::HList(pair)) = nodes.first() else {
        panic!("the pair is a box");
    };
    let (left, _, right) = pair_of(pair);
    assert_eq!(left.dims(), right.dims());
    assert_eq!(left.shift(), right.shift());
}

#[test]
fn rule_success_the_delimiters_are_centered_on_the_axis() {
    // An empty body leaves only the axis to cover, so the small `(` is tall
    // enough; it is shifted to sit on the axis, which makes the pair as deep
    // as it is high.
    let items = Formula::parse(r"\left(\right)")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = set(&items, Style::Text);
    let Some(Node::HList(pair)) = nodes.first() else {
        panic!("the pair is a box");
    };
    let (left, _, _) = pair_of(pair);
    assert_eq!(left.dims().height, 327_680);
    assert_eq!(left.dims().depth, 163_840);
    assert_eq!(left.shift(), -81_920, "half the height less the axis");
    // The axis is a quarter em above the baseline, so the pair spans from
    // there down to the baseline and up by the same amount.
    assert_eq!(left.dims().height - left.shift(), 409_600);
    assert_eq!(left.dims().depth + left.shift(), 81_920);
    assert_eq!((pair.dims.height - pair.dims.depth) / 2, 163_840);
}

#[test]
fn rule_success_a_left_right_pair_is_an_inner_atom() {
    let pair = parsed(r"\left(a\right)");
    assert_eq!(pair.body.len(), 1);
    assert_eq!(pair.left.small, MathChar::new(0, 0x28));
    assert_eq!(pair.left.large, MathChar::new(3, 0x00));
    assert_eq!(pair.right.small, MathChar::new(0, 0x29));
    assert_eq!(pair.right.large, MathChar::new(3, 0x01));
}

#[test]
fn rule_success_the_body_is_set_in_the_style_of_the_pair() {
    // In script style the body's glyph names the script table, id 8.
    let items = Formula::parse(r"\left(a\right)")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = set(&items, Style::Script);
    let Some(Node::HList(pair)) = nodes.first() else {
        panic!("the pair is a box");
    };
    let (_, body, _) = pair_of(pair);
    let Some(Node::Glyph(glyph)) = body.first() else {
        panic!("the body is a glyph");
    };
    assert_eq!(glyph.font, 8);
}

#[test]
fn rule_success_a_null_delimiter_takes_its_own_space() {
    let items = Formula::parse(r"\left.a\right|")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = set(&items, Style::Text);
    let Some(Node::HList(pair)) = nodes.first() else {
        panic!("the pair is a box");
    };
    let (left, _, _) = pair_of(pair);
    assert!(nodes_of(left).is_empty(), "nothing is drawn");
    assert_eq!(left.dims().width, 78_643, "the null delimiter space");
}

#[test]
fn rule_failure_a_null_delimiter_takes_its_own_space_1() {
    // A delimiter that names a character is drawn, not left as a null box.
    let items = Formula::parse(r"\left(a\right)")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = set(&items, Style::Text);
    let Some(Node::HList(pair)) = nodes.first() else {
        panic!("the pair is a box");
    };
    let (left, _, _) = pair_of(pair);
    assert!(!nodes_of(left).is_empty());
}

#[test]
fn rule_success_a_delimiter_can_be_a_command() {
    let pair = parsed(r"\left\langle a \right\rangle");
    assert_eq!(pair.left.small, MathChar::new(2, 0x68));
    assert_eq!(pair.left.large, MathChar::new(3, 0x0A));
    assert_eq!(pair.right.small, MathChar::new(2, 0x69));
    assert_eq!(pair.right.large, MathChar::new(3, 0x0B));
}

#[test]
fn rule_success_a_right_without_a_left_is_an_error() {
    assert!(matches!(
        Formula::parse(r"a \right)"),
        Err(prelum_math::Error::UnmatchedRight { .. })
    ));
}

#[test]
fn rule_success_a_left_without_a_right_is_an_error() {
    assert!(matches!(
        Formula::parse(r"\left(a"),
        Err(prelum_math::Error::MissingRight { .. })
    ));
}

#[test]
fn a_bad_delimiter_is_an_error() {
    assert!(matches!(
        Formula::parse(r"\left x \right)"),
        Err(prelum_math::Error::BadDelimiter { .. })
    ));
    assert!(matches!(
        Formula::parse(r"\left{a\right}"),
        Err(prelum_math::Error::BadDelimiter { .. })
    ));
}
