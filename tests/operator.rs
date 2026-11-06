//! Operators and their limits, checked against `make_op`.
//!
//! Test names follow the obligations in spec/mathoperator.allium.

use prelum_box::{Node, Scaled};
use prelum_font_tfm::Tfm;
use prelum_math::{mlist_to_hlist, Families, Formula, Item, Nucleus, Parameters, Size, Style};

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

/// A 128-character font: `\sum` at half an em high with a list tag pointing
/// at a larger variant, the digits, and `a`.
///
/// Every character is half an em wide.  The heights and depths are quarter
/// ems: index 1 is a quarter, 2 a half and 3 three quarters.  The operator
/// characters carry a 0.125em italic correction.
fn font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, ne, np) = (2, 4, 4, 2, 0, 22);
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
        (0x31_u16, word(1, 0, 1, 0, 0, 0)), // `1`
        (0x32, word(1, 0, 1, 0, 0, 0)),     // `2`
        (0x50, word(1, 1, 2, 1, 2, 0x51)),  // `\sum`, pointing at 0x51
        (0x51, word(1, 1, 3, 1, 0, 0)),     // the displayed `\sum`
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
    put32(&mut b, depth_at + 4, 0x0004_0000);
    put32(&mut b, depth_at + 8, 0x0008_0000);
    put32(&mut b, depth_at + 12, 0x000C_0000);
    let italic_at = depth_at + nd * 4;
    put32(&mut b, italic_at + 4, 0x0002_0000); // 0.125em
    let param_at = italic_at + ni * 4;
    for (index, value) in [
        (8, 0x0001_0000),  // big_op_spacing1: 0.0625em
        (9, 0x0001_8000),  // big_op_spacing2: 0.09375em
        (10, 0x0003_0000), // big_op_spacing3: 0.1875em
        (11, 0x0003_8000), // big_op_spacing4: 0.21875em
        (12, 0x0004_0000), // big_op_spacing5: 0.25em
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

/// The items of `tex` set in `style`.
fn set(tex: &str, style: Style) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = font();
    mlist_to_hlist(&items, style, &families(&tfm), &Parameters::PLAIN).list
}

/// The single box an operator makes, when it has no limits to place.
///
/// In display style the limits are "displayed" even when there are none, so
/// the operator is the only child of a vlist.
fn op_box(tex: &str, style: Style) -> prelum_box::HList {
    let nodes = set(tex, style);
    let body = match nodes.as_slice() {
        [Node::HList(boxed)] => boxed,
        [Node::VList(v)] => match v.list.as_slice() {
            [Node::HList(boxed)] => boxed,
            _ => panic!("the vlist holds the operator alone"),
        },
        _ => panic!("the operator is one box"),
    };
    body.clone()
}

/// The glyph code a box holds.
fn code(boxed: &prelum_box::HList) -> u32 {
    let Some(Node::Glyph(glyph)) = boxed.list.first() else {
        panic!("the box holds a glyph");
    };
    glyph.ch
}

/// The kerns of a list.
fn kerns(list: &[Node]) -> Vec<Scaled> {
    list.iter()
        .filter_map(|node| match node {
            Node::Kern(value) => Some(*value),
            _ => None,
        })
        .collect()
}

#[test]
fn rule_success_an_operator_is_centered_on_the_axis() {
    // The character is half an em high and a quarter deep, so its center is
    // a quarter em above the baseline and the axis is a quarter em up.
    let boxed = op_box(r"\sum", Style::Text);
    assert_eq!(boxed.dims.height, 327_680);
    assert_eq!(boxed.dims.depth, 163_840);
    assert_eq!(boxed.shift, -81_920);
}

#[test]
fn rule_failure_an_operator_is_centered_on_the_axis_1() {
    // A nucleus that is not a character is used as it is, with no shift.
    let nodes = set(r"\mathop{a}", Style::Text);
    let [Node::HList(boxed)] = nodes.as_slice() else {
        panic!("the operator is one box");
    };
    assert_eq!(boxed.shift, 0);
}

#[test]
fn rule_success_a_displayed_operator_is_enlarged() {
    let boxed = op_box(r"\sum", Style::Display);
    assert_eq!(code(&boxed), 0x51, "the list tag names the larger glyph");
    assert_eq!(boxed.dims.height, 491_520);
    assert_eq!(boxed.dims.depth, 163_840);
}

#[test]
fn rule_failure_a_displayed_operator_is_enlarged_1() {
    // In text style the character is used as it is.
    let boxed = op_box(r"\sum", Style::Text);
    assert_eq!(code(&boxed), 0x50);
}

#[test]
fn rule_success_the_limits_are_set_above_and_below() {
    let nodes = set(r"\sum_1^2", Style::Display);
    let [Node::VList(v)] = nodes.as_slice() else {
        panic!("the operator and its limits are one vlist");
    };
    assert_eq!(
        v.list.len(),
        7,
        "a kern, the sup, a kern, the body, and the same below"
    );
    assert_eq!(v.dims.height, 942_080);
    assert_eq!(v.dims.depth, 552_960);
    assert_eq!(v.dims.width, 409_600);
}

#[test]
fn rule_success_the_limit_spaces_come_from_the_extension_font() {
    let nodes = set(r"\sum_1^2", Style::Display);
    let [Node::VList(v)] = nodes.as_slice() else {
        panic!("the operator and its limits are one vlist");
    };
    assert_eq!(
        kerns(&v.list),
        vec![163_840, 122_880, 61_440, 163_840],
        "spacing5, shift_up, shift_down, spacing5"
    );
}

#[test]
fn rule_success_the_limits_are_skewed_by_the_italic_correction() {
    let nodes = set(r"\sum_1^2", Style::Display);
    let [Node::VList(v)] = nodes.as_slice() else {
        panic!("the operator and its limits are one vlist");
    };
    let Some(Node::HList(sup)) = v.list.get(1) else {
        panic!("the superscript comes first");
    };
    let Some(Node::HList(sub)) = v.list.get(5) else {
        panic!("the subscript comes after the body");
    };
    assert_eq!(sup.shift, 40_960, "half the 0.125em correction");
    assert_eq!(sub.shift, -40_960);
}

#[test]
fn rule_failure_the_limits_are_skewed_by_the_italic_correction_1() {
    // A nucleus that is not a character has no italic correction, so both
    // limits are centered over the operator.
    let nodes = set(r"\mathop{a}_1^2", Style::Display);
    let [Node::VList(v)] = nodes.as_slice() else {
        panic!("the operator and its limits are one vlist");
    };
    let Some(Node::HList(sup)) = v.list.get(1) else {
        panic!("the superscript comes first");
    };
    let Some(Node::HList(sub)) = v.list.get(5) else {
        panic!("the subscript comes after the body");
    };
    assert_eq!(sup.shift, 0);
    assert_eq!(sub.shift, 0);
}

#[test]
fn rule_success_the_limits_are_made_equally_wide() {
    let nodes = set(r"\sum_1^2", Style::Display);
    let [Node::VList(v)] = nodes.as_slice() else {
        panic!("the operator and its limits are one vlist");
    };
    for node in [1, 3, 5].map(|i| v.list.get(i).expect("the three parts")) {
        let Node::HList(boxed) = node else {
            panic!("each part is a box");
        };
        assert_eq!(boxed.dims.width, 409_600);
    }
}

#[test]
fn rule_success_the_display_style_decides_where_the_limits_go() {
    // In text style the same formula keeps the scripts beside the operator.
    let nodes = set(r"\sum_1^2", Style::Text);
    assert!(
        !matches!(nodes.as_slice(), [Node::VList(_)]),
        "the limits are not above and below"
    );
    // `\limits` forces them there anyway.
    let forced = set(r"\sum\limits_1", Style::Text);
    assert!(matches!(forced.as_slice(), [Node::VList(_)]));
    // `\nolimits` keeps them beside it even in display style.
    let refused = set(r"\sum\nolimits_1", Style::Display);
    assert!(!matches!(refused.as_slice(), [Node::VList(_)]));
}

#[test]
fn rule_success_a_limit_control_needs_an_operator() {
    assert!(matches!(
        Formula::parse(r"\limits x"),
        Err(prelum_math::Error::Unsupported {
            what: "a limit control with no operator in front of it",
            ..
        })
    ));
    assert!(matches!(
        Formula::parse(r"x\limits"),
        Err(prelum_math::Error::Unsupported {
            what: "a limit control after something that is not an operator",
            ..
        })
    ));
}

#[test]
fn rule_success_the_limit_control_belongs_to_its_operator() {
    let items = Formula::parse(r"\sum\nolimits_1")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.limits, prelum_math::Limits::Never);
    assert!(matches!(atom.nucleus, Nucleus::Char(_)));
}
