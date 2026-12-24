//! `\mathaccent` accents, checked against `make_math_accent`.
//!
//! Test names follow the obligations in spec/mathaccent.allium.

use prelum_box::{Glyph, HList, Node, Scaled, VList};
use prelum_font_tfm::Tfm;
use prelum_math::{
    mlist_to_hlist, Atom, Class, Families, Formula, Item, Nucleus, Parameters, Size, Style,
};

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

/// A font with `a`, a digit, a hat that has a wider variant, and `x` with a
/// ligature program that kerns against the skew character.
///
/// Every character is a quarter or a half em wide; the heights and depths
/// are quarter ems, by index.
fn font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, nl, nk, ne, np) = (4, 3, 2, 2, 1, 1, 0, 22);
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
        (0x32_u16, word(2, 0, 1, 0, 0, 0)), // `2`: a quarter em each way
        (0x49, word(1, 1, 2, 0, 0, 0)),     // `I`: half an em, italic correction
        (0x5E, word(2, 0, 1, 0, 2, 0x5F)),  // the hat: narrower, then wider
        (0x5F, word(3, 0, 1, 0, 0, 0)),     // the wide hat
        (0x61, word(1, 0, 2, 1, 0, 0)),     // `a`: half an em, a quarter deep
        (0x78, word(1, 0, 2, 1, 1, 0)),     // `x`: a program at entry 0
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
    put32(&mut b, width_at + 12, 0x000C_0000); // 0.75em
    let height_at = width_at + nw * 4;
    put32(&mut b, height_at + 4, 0x0004_0000); // 0.25em
    put32(&mut b, height_at + 8, 0x0008_0000); // 0.5em
    let depth_at = height_at + nh * 4;
    put32(&mut b, depth_at + 4, 0x0004_0000); // 0.25em
    let italic_at = depth_at + nd * 4;
    put32(&mut b, italic_at + 4, 0x0002_0000); // 0.125em italic correction
    let lig_at = italic_at + ni * 4;
    // `x` + skew character -> kern 0, then stop.
    put32(&mut b, lig_at, 0x807F_8000);
    let kern_at = lig_at + nl * 4;
    put32(&mut b, kern_at, 0x0001_0000); // 0.0625em
    let param_at = kern_at + nk * 4 + ne * 4;
    put32(&mut b, param_at + 4 * 4, 0x0004_0000); // x-height: 0.25em
    Tfm::parse(&b).expect("the font is valid")
}

fn families(tfm: &Tfm) -> Families<'_> {
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..4 {
            fonts.set(size, family, id, tfm);
        }
        // The math italic fonts place their accents against 0x7F.
        fonts.set_skew(size, 1, 0x7F);
    }
    fonts
}

/// The nodes of `tex` set in `style`.
fn set(tex: &str, style: Style) -> Vec<Node> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let tfm = font();
    mlist_to_hlist(&items, style, &families(&tfm), &Parameters::PLAIN).list
}

/// The vlist an accent makes.
fn accent(tex: &str) -> VList {
    let nodes = set(tex, Style::Text);
    let Some(Node::VList(v)) = nodes.first() else {
        panic!("the accent is a vlist");
    };
    v.clone()
}

/// The accent character's box: the first node of the vlist.
fn accent_box(v: &VList) -> HList {
    let Some(Node::HList(boxed)) = v.list.first() else {
        panic!("the accent is the first box");
    };
    boxed.clone()
}

fn glyph_of(boxed: &HList) -> &Glyph {
    let Some(Node::Glyph(glyph)) = boxed.list.first() else {
        panic!("the box holds a glyph");
    };
    glyph
}

fn kerns(list: &[Node]) -> Vec<Scaled> {
    list.iter()
        .filter_map(|node| match node {
            Node::Kern(value) => Some(*value),
            _ => None,
        })
        .collect()
}

#[test]
fn rule_success_an_accent_is_centered_over_its_body() {
    // `a` is half an em wide and the hat a quarter, so the hat moves right
    // by an eighth, and its bottom sits one quarter em above the baseline,
    // which is `a`'s height.
    let v = accent(r"\hat a");
    assert_eq!(v.list.len(), 3, "the accent, a kern and the body");
    let boxed = accent_box(&v);
    assert_eq!(boxed.shift, 81_920);
    assert_eq!(boxed.dims.width, 0, "the accent takes no width");
    assert_eq!(kerns(&v.list), vec![-163_840]);
    assert_eq!(v.dims.width, 327_680);
    assert_eq!(v.dims.height, 327_680);
    assert_eq!(v.dims.depth, 163_840);
}

#[test]
fn rule_success_a_clean_accent_body_drops_the_italic_correction_kern() {
    let v = accent(r"\hat I");
    let Some(Node::HList(body)) = v.list.last() else {
        panic!("the accent body is an hbox");
    };
    assert_eq!(body.list.len(), 1, "the lone glyph keeps no italic kern");
    assert_eq!(body.dims.width, 409_600, "the kern still widened the box");
}

#[test]
fn rule_success_a_wider_accent_is_used_when_the_font_has_one() {
    // `aa` is a whole em wide, so the three-quarter-em hat is taken.
    let v = accent(r"\hat{aa}");
    assert_eq!(glyph_of(&accent_box(&v)).ch, 0x5F);
}

#[test]
fn rule_failure_a_wider_accent_is_used_when_the_font_has_one_1() {
    // The wider hat is wider than `a`, so the narrow one stays.
    let v = accent(r"\hat a");
    assert_eq!(glyph_of(&accent_box(&v)).ch, 0x5E);
}

#[test]
fn rule_success_the_accent_is_skewed_by_the_skew_character() {
    // `x`'s program kerns a sixteenth of an em against the skew character,
    // and that kern moves the accent right as well.
    let v = accent(r"\hat x");
    assert_eq!(accent_box(&v).shift, 122_880);
}

#[test]
fn rule_success_an_accent_takes_the_scripts_of_a_bare_character() {
    // `\hat x^2` sets the superscript inside the accent's box, so the whole
    // atom is one node; `\hat{x}^2` leaves it outside.
    assert_eq!(set(r"\hat x^2", Style::Text).len(), 1);
    assert_eq!(set(r"\hat{x}^2", Style::Text).len(), 2);
}

#[test]
fn rule_success_an_accent_script_stays_an_unwrapped_vlist() {
    let bare = set(r"\hat a", Style::Text);
    let Some(Node::VList(bare_box)) = bare.first() else {
        panic!("the accent is a vlist");
    };
    let nodes = set(r"x^{\hat a}", Style::Text);
    assert_eq!(nodes.len(), 2, "the x and its superscript: {nodes:?}");
    let Some(Node::VList(script)) = nodes.last() else {
        panic!("clean_box unwraps the single unshifted accent vlist");
    };
    assert_eq!(
        script.dims.width,
        bare_box.dims.width + Parameters::PLAIN.script_space
    );
    assert_eq!(script.dims.height, bare_box.dims.height);
    assert_eq!(script.list.len(), 3, "the accent, a kern and the body");
    assert!(matches!(script.list.first(), Some(Node::HList(_))));
}

#[test]
fn rule_success_an_accent_is_read_as_a_nucleus() {
    let items = Formula::parse(r"\hat{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Ord);
    let Nucleus::Accent { accent, body, .. } = &atom.nucleus else {
        panic!("the nucleus is an accent");
    };
    assert_eq!(*accent, prelum_math::MathChar::new(0, 0x5E));
    assert_eq!(body.len(), 1);

    // `\vec` is the math italic font's tilde.
    let items = Formula::parse(r"\vec{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(Atom {
        nucleus: Nucleus::Accent { accent, .. },
        ..
    })] = items.as_slice()
    else {
        panic!("one accented atom");
    };
    assert_eq!(*accent, prelum_math::MathChar::new(1, 0x7E));
}
