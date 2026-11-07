//! `\middle`, checked against the `make_left_right` delta.
//!
//! Test names follow the obligations in spec/mathmiddle.allium.

use prelum_box::{HList, Node, Target};
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist, Delimiter, Families, Formula, Item, MathChar, Nucleus, Parameters, Size, Style,
};

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

fn word(width: u8, italic: u8, height: u8, depth: u8, tag: u8, remainder: u8) -> [u8; 4] {
    [width, (height << 4) | depth, (italic << 2) | tag, remainder]
}

/// A font with `a` and a vertical bar a whole em tall including its depth.
fn font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, ne, np) = (3, 4, 4, 1, 0, 22);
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
        (0x0C_u16, word(2, 0, 3, 3, 0, 0)), // the large `|`
        (0x61, word(1, 0, 2, 1, 0, 0)),     // `a`: half high, a quarter deep
        (0x6A, word(2, 0, 3, 1, 0, 0)),     // `|`: three quarters high
    ] {
        put32(
            &mut b,
            char_at + usize::from(code) * 4,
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
    put32(&mut b, depth_at + 4, 0x0004_0000); // 0.25em
    put32(&mut b, depth_at + 8, 0x0008_0000); // 0.5em
    put32(&mut b, depth_at + 12, 0x000C_0000); // 0.75em
    let param_at = depth_at + nd * 4 + ni * 4 + ne * 4;
    put32(&mut b, param_at + 21 * 4, 0x0004_0000); // axis height: 0.25em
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

/// The three boxes of a `\left...\right` pair.
fn parts(tex: &str) -> (HList, HList, HList) {
    let nodes = set(tex);
    let Some(Node::HList(pair)) = nodes.last() else {
        panic!("the pair is a box");
    };
    let Some(Node::HList(left)) = pair.list.first() else {
        panic!("the left delimiter is a box");
    };
    let Some(Node::HList(right)) = pair.list.last() else {
        panic!("the right delimiter is a box");
    };
    // The body is spliced between the delimiters; pack it back into a box
    // for the tests that read its nodes by index.
    let body = HList::packed(pair.list[1..pair.list.len() - 1].to_vec(), Target::Natural);
    (left.clone(), body, right.clone())
}

/// The middle delimiter's box inside the body.
fn middle(body: &HList) -> HList {
    let Some(Node::HList(boxed)) = body.list.get(1) else {
        panic!("the middle stands between the two atoms");
    };
    boxed.clone()
}

#[test]
fn rule_success_a_middle_is_sized_like_the_pair() {
    // All three delimiters are `|`, so the middle must be the very same box
    // as the left and right ones: the same delta was passed to each lookup.
    let (left, body, right) = parts(r"\left| a \middle| a \right|");
    let middle = middle(&body);
    assert_eq!(middle.dims, left.dims);
    assert_eq!(middle.dims, right.dims);
    assert_eq!(middle.shift, left.shift);
}

#[test]
fn rule_success_a_middle_stands_where_it_was_written() {
    let (_, body, _) = parts(r"\left| a \middle| a \right|");
    assert_eq!(body.list.len(), 3, "the first atom, the middle, the second");
    assert!(matches!(body.list.first(), Some(Node::Glyph(_))));
    assert!(matches!(body.list.get(1), Some(Node::HList(_))));
    assert!(matches!(body.list.get(2), Some(Node::Glyph(_))));
}

#[test]
fn rule_success_a_middle_is_read_as_a_delimiter() {
    let items = Formula::parse(r"\left| a \middle| a \right|")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::LeftRight(pair) = &atom.nucleus else {
        panic!("the nucleus is a pair");
    };
    let Some(Item::Middle(delimiter)) = pair.body.get(1) else {
        panic!("the middle is the second item of the body");
    };
    assert_eq!(
        *delimiter,
        Delimiter::new(MathChar::new(2, 0x6A), MathChar::new(3, 0x0C))
    );
}

#[test]
fn rule_success_a_null_middle_takes_no_space() {
    let (_, body, _) = parts(r"\left| a \middle. a \right|");
    let boxed = middle(&body);
    assert!(boxed.list.is_empty(), "nothing is drawn");
    assert_eq!(boxed.dims.width, 78_643);
}

#[test]
fn rule_failure_a_null_middle_takes_no_space_1() {
    // A middle that names a character is drawn rather than left null.
    let (_, body, _) = parts(r"\left| a \middle| a \right|");
    assert!(!middle(&body).list.is_empty());
}
