//! OpenType MATH through the `prelum-font` metrics bridge.
//!
//! The mock font carries the same raw-unit MATH tables as a real OpenType
//! font at a size equal to its em, so every value is exact; the TFM test
//! proves the bridge defaults leave legacy behaviour alone.

mod common;

use std::collections::BTreeMap;

use prelum_box::{Glue, Node, Scaled, VList};
use prelum_font::{MathAssembly, MathDirection, MathKernSide, MathPart, MathVariant, Metrics};
use prelum_font_tfm::{CharInfo, Tag};
use prelum_math::{
    mlist_to_hlist, var_delimiter, ArrowAccent, Atom, Bar, Class, Delimiter, Families, Formula,
    Fraction, Item, Limits, MathChar, Nucleus, Parameters, Radical, Script, Size, Style,
    WideAccentKind,
};

#[test]
fn tfm_bridge_defaults_are_none() {
    let tfm = common::font();
    let metrics: &dyn Metrics = &tfm;
    assert!(!metrics.has_math());
    assert_eq!(metrics.math_glyph('(' as u32), None);
    assert_eq!(metrics.math_constant(3), None);
    assert_eq!(metrics.math_variants(0, MathDirection::Vertical), None);
    assert_eq!(metrics.math_assembly(0, MathDirection::Vertical), None);
    assert_eq!(metrics.math_min_connector_overlap(), 0);
    assert_eq!(metrics.math_kerning(0, MathKernSide::TopRight, 0), None);
    assert_eq!(metrics.math_italic_correction(0), None);
    assert_eq!(metrics.math_top_accent(0), None);
}

#[derive(Debug, Default)]
struct MockFont {
    size: Scaled,
    units: i32,
    has_math: bool,
    glyphs: BTreeMap<u16, CharInfo>,
    cmap: BTreeMap<u32, u16>,
    constants: BTreeMap<usize, Scaled>,
    variants: BTreeMap<u16, Vec<MathVariant>>,
    assemblies: BTreeMap<u16, MathAssembly>,
    min_overlap: i32,
    italic: BTreeMap<u16, i32>,
    top_accent: BTreeMap<u16, i32>,
    params: BTreeMap<usize, Scaled>,
    kern: BTreeMap<(u16, u8), i32>,
}

fn info(width: Scaled, height: Scaled, depth: Scaled, italic: Scaled) -> CharInfo {
    CharInfo {
        width,
        height,
        depth,
        italic,
        tag: Tag::None,
        remainder: 0,
    }
}

impl MockFont {
    fn new() -> MockFont {
        MockFont {
            size: 1000,
            units: 1000,
            has_math: true,
            ..MockFont::default()
        }
    }
}

impl Metrics for MockFont {
    fn char_exists(&self, code: u16) -> bool {
        self.glyphs.contains_key(&code)
    }

    fn char_info(&self, code: u16) -> Option<CharInfo> {
        self.glyphs.get(&code).copied()
    }

    fn param(&self, index: usize) -> Option<Scaled> {
        self.params.get(&index).copied()
    }

    fn params(&self) -> Vec<Scaled> {
        Vec::new()
    }

    fn design_size(&self) -> Scaled {
        self.size
    }

    fn size(&self) -> Scaled {
        self.size
    }

    fn units_per_em(&self) -> Scaled {
        self.units
    }

    fn extensible(&self) -> &[[u8; 4]] {
        &[]
    }

    fn lig_kern_start(&self, _code: u16) -> Option<usize> {
        None
    }

    fn lig_kern(&self) -> &[prelum_font::LigKern] {
        &[]
    }

    fn kern(&self, _index: usize) -> Option<Scaled> {
        None
    }

    fn set_word(&self, _chars: &[u32], _start_at_boundary: bool) -> Vec<prelum_font::Piece> {
        Vec::new()
    }

    fn has_math(&self) -> bool {
        self.has_math
    }

    fn math_glyph(&self, scalar: u32) -> Option<u16> {
        self.cmap.get(&scalar).copied()
    }

    fn math_constant(&self, index: usize) -> Option<Scaled> {
        self.constants.get(&index).copied()
    }

    fn math_variants(&self, glyph: u16, _direction: MathDirection) -> Option<&[MathVariant]> {
        self.variants.get(&glyph).map(Vec::as_slice)
    }

    fn math_assembly(&self, glyph: u16, _direction: MathDirection) -> Option<&MathAssembly> {
        self.assemblies.get(&glyph)
    }

    fn math_min_connector_overlap(&self) -> i32 {
        self.min_overlap
    }

    fn math_kerning(&self, glyph: u16, side: MathKernSide, _height: i32) -> Option<i32> {
        let side = match side {
            MathKernSide::TopRight => 0,
            MathKernSide::TopLeft => 1,
            MathKernSide::BottomRight => 2,
            MathKernSide::BottomLeft => 3,
        };
        self.kern.get(&(glyph, side)).copied()
    }

    fn math_italic_correction(&self, glyph: u16) -> Option<i32> {
        self.italic.get(&glyph).copied()
    }

    fn math_top_accent(&self, glyph: u16) -> Option<i32> {
        self.top_accent.get(&glyph).copied()
    }
}

fn families(font: &MockFont) -> Families<'_> {
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..4 {
            fonts.set(size, family, id, font);
        }
    }
    fonts
}

fn first_glyph(node: &Node) -> Option<u32> {
    match node {
        Node::Glyph(glyph) => Some(glyph.ch),
        Node::HList(h) => h.list.iter().find_map(first_glyph),
        Node::VList(v) => v.list.iter().find_map(first_glyph),
        _ => None,
    }
}

fn glyphs_in(node: &Node) -> Vec<u32> {
    let mut out = Vec::new();
    match node {
        Node::Glyph(glyph) => out.push(glyph.ch),
        Node::HList(h) => {
            for child in &h.list {
                out.extend(glyphs_in(child));
            }
        }
        Node::VList(v) => {
            for child in &v.list {
                out.extend(glyphs_in(child));
            }
        }
        _ => {}
    }
    out
}

#[test]
fn an_opentype_delimiter_uses_its_math_variant() {
    let mut font = MockFont::new();
    font.params.insert(21, 100);
    font.cmap.insert(0x28, 10);
    font.glyphs.insert(10, info(400, 300, 200, 0));
    font.glyphs.insert(11, info(420, 500, 200, 0));
    font.glyphs.insert(12, info(440, 900, 200, 0));
    font.variants.insert(
        10,
        vec![
            MathVariant {
                glyph: 10,
                advance: 400,
            },
            MathVariant {
                glyph: 11,
                advance: 800,
            },
            MathVariant {
                glyph: 12,
                advance: 1200,
            },
        ],
    );
    let fonts = families(&font);
    let delimiter = Delimiter::new(MathChar::new(0, 0x28), MathChar::new(0, 0x28));
    let boxed = var_delimiter(delimiter, Style::Text, 700, &fonts, &Parameters::PLAIN);
    assert_eq!(first_glyph(&boxed), Some(11));
    assert_eq!(boxed.dims().width, 420);
    assert_eq!(boxed.dims().height, 500);
    assert_eq!(boxed.dims().depth, 200);
    assert_eq!(boxed.shift(), 50, "centered on the 100-unit axis");
}

#[test]
fn an_opentype_delimiter_builds_its_assembly() {
    let mut font = MockFont::new();
    font.params.insert(21, 100);
    font.cmap.insert(0x29, 30);
    font.min_overlap = 50;
    font.glyphs.insert(20, info(400, 300, 0, 0));
    font.glyphs.insert(21, info(400, 200, 0, 0));
    font.glyphs.insert(22, info(400, 300, 0, 0));
    font.assemblies.insert(
        30,
        MathAssembly {
            italic_correction: 0,
            parts: vec![
                MathPart {
                    glyph: 20,
                    start_connector: 0,
                    end_connector: 100,
                    full_advance: 300,
                    extender: false,
                },
                MathPart {
                    glyph: 21,
                    start_connector: 100,
                    end_connector: 100,
                    full_advance: 200,
                    extender: true,
                },
                MathPart {
                    glyph: 22,
                    start_connector: 100,
                    end_connector: 0,
                    full_advance: 300,
                    extender: false,
                },
            ],
        },
    );
    let fonts = families(&font);
    let delimiter = Delimiter::new(MathChar::new(0, 0x29), MathChar::new(0, 0x29));
    let boxed = var_delimiter(delimiter, Style::Text, 1000, &fonts, &Parameters::PLAIN);
    let Node::VList(v) = &boxed else {
        panic!("the assembly is a vlist");
    };
    assert_eq!(boxed.dims().width, 400);
    assert_eq!(boxed.dims().height, 1000);
    assert_eq!(boxed.dims().depth, 0);
    assert_eq!(boxed.shift(), 400);
    assert_eq!(
        glyphs_in(&boxed),
        [22, 21, 21, 21, 20],
        "top part first, three extenders, bottom part last"
    );
    let glues: Vec<&Glue> = v
        .list
        .iter()
        .filter_map(|node| match node {
            Node::Glue(glue) => Some(glue),
            _ => None,
        })
        .collect();
    assert_eq!(glues.len(), 4);
    assert!(glues
        .iter()
        .all(|glue| glue.width == -100 && glue.stretch == 50));
}

#[test]
fn an_opentype_delimiter_width_excludes_the_italic_correction() {
    let mut font = MockFont::new();
    font.params.insert(21, 100);
    font.cmap.insert(0x28, 10);
    font.glyphs.insert(10, info(400, 300, 200, 50));
    let fonts = families(&font);
    let delimiter = Delimiter::new(MathChar::new(0, 0x28), MathChar::new(0, 0));
    let boxed = var_delimiter(delimiter, Style::Text, 100, &fonts, &Parameters::PLAIN);
    assert_eq!(
        boxed.dims().width,
        400,
        "native delimiter width is the advance"
    );
}

#[test]
fn an_opentype_operator_uses_its_display_variant() {
    let mut font = MockFont::new();
    font.params.insert(21, 100);
    font.constants.insert(3, 700);
    font.glyphs.insert(10, info(500, 300, 100, 0));
    font.glyphs.insert(11, info(500, 700, 200, 0));
    font.italic.insert(11, 40);
    font.variants.insert(
        10,
        vec![
            MathVariant {
                glyph: 10,
                advance: 400,
            },
            MathVariant {
                glyph: 11,
                advance: 900,
            },
        ],
    );
    let fonts = families(&font);
    let mut atom = Atom::new(Class::Op, Nucleus::Char(MathChar::new(0, 10)));
    atom.limits = Limits::Never;
    let display = mlist_to_hlist(
        &[Item::Atom(atom.clone())],
        Style::Display,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    assert_eq!(first_glyph(&display[0]), Some(11));
    let text = mlist_to_hlist(&[Item::Atom(atom)], Style::Text, &fonts, &Parameters::PLAIN).list;
    assert_eq!(first_glyph(&text[0]), Some(10));
}

#[test]
fn an_opentype_radical_uses_the_math_gap_and_rule() {
    let mut font = MockFont::new();
    font.params.insert(21, 100);
    font.constants.insert(51, 40);
    font.constants.insert(49, 100);
    font.constants.insert(50, 150);
    font.constants.insert(52, 70); // RadicalExtraAscender
    font.cmap.insert(0x70, 50);
    font.glyphs.insert(50, info(300, 100, 50, 0));
    font.glyphs.insert(51, info(300, 150, 50, 0));
    font.variants.insert(
        50,
        vec![
            MathVariant {
                glyph: 50,
                advance: 100,
            },
            MathVariant {
                glyph: 51,
                advance: 200,
            },
        ],
    );
    let fonts = families(&font);
    let atom = Atom::new(Class::Ord, Nucleus::Radical(Radical::new(Vec::new())));
    let nodes = mlist_to_hlist(&[Item::Atom(atom)], Style::Text, &fonts, &Parameters::PLAIN).list;
    let Node::HList(radical) = nodes.last().expect("the radical") else {
        panic!("the radical is a box");
    };
    assert_eq!(radical.list.len(), 2);
    let sign = &radical.list[0];
    assert_eq!(first_glyph(sign), Some(51));
    assert_eq!(sign.dims().height, 40, "the sign's height is the rule");
    assert_eq!(sign.dims().depth, 160, "the rest of the 200-unit sign");
    assert_eq!(sign.shift(), -130);
    let Some(Node::VList(over)) = radical.list.get(1) else {
        panic!("the radical has an overbar box");
    };
    assert_eq!(over.list[0], Node::Kern(70), "RadicalExtraAscender");
    assert_eq!(over.list[2], Node::Kern(130), "radical clearance");
}

#[test]
fn an_opentype_accent_uses_the_top_accent_attachments() {
    let mut font = MockFont::new();
    font.params.insert(4, 450);
    font.params.insert(21, 100);
    font.constants.insert(6, 450);
    font.glyphs.insert(10, info(400, 300, 0, 0));
    font.glyphs.insert(20, info(200, 100, 0, 0));
    font.glyphs.insert(21, info(100, 100, 0, 0));
    font.top_accent.insert(10, 300);
    font.top_accent.insert(20, 100);
    font.top_accent.insert(21, 50);
    font.variants.insert(
        20,
        vec![
            MathVariant {
                glyph: 20,
                advance: 100,
            },
            MathVariant {
                glyph: 21,
                advance: 300,
            },
        ],
    );
    let fonts = families(&font);
    let base = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    let accent = Atom::new(
        Class::Ord,
        Nucleus::Accent {
            accent: MathChar::new(0, 20),
            body: vec![Item::Atom(base)],
            bottom: false,
            fixed: false,
        },
    );
    let nodes = mlist_to_hlist(
        &[Item::Atom(accent)],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    let Node::VList(v) = &nodes[0] else {
        panic!("the accent is a vlist");
    };
    let accent_box = v
        .list
        .iter()
        .find_map(|node| match node {
            Node::HList(h) if first_glyph(node).is_some() => Some(h),
            _ => None,
        })
        .expect("the accent node is a box");
    assert_eq!(
        first_glyph(&Node::HList(accent_box.clone())),
        Some(21),
        "the accent takes its larger horizontal variant"
    );
    assert_eq!(
        accent_box.shift, 250,
        "body attachment 300 minus accent attachment 50"
    );
}

#[test]
fn an_opentype_u_math_accent_resolves_scalar_fixed_and_bottom() {
    let mut font = MockFont::new();
    font.params.insert(4, 200);
    font.constants.insert(6, 450);
    font.cmap.insert(0x0302, 20);
    font.glyphs.insert(10, info(400, 300, 0, 0));
    font.top_accent.insert(10, 300);
    font.glyphs.insert(20, info(100, 100, 0, 0));
    font.top_accent.insert(20, 100);
    font.glyphs.insert(21, info(300, 100, 0, 0));
    font.top_accent.insert(21, 50);
    font.variants.insert(
        20,
        vec![
            MathVariant {
                glyph: 20,
                advance: 100,
            },
            MathVariant {
                glyph: 21,
                advance: 300,
            },
        ],
    );
    let fonts = families(&font);
    let base = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    let accent_atom = |fixed, bottom| {
        Atom::new(
            Class::Ord,
            Nucleus::Accent {
                accent: MathChar::new(0, 0x0302),
                body: vec![Item::Atom(base.clone())],
                bottom,
                fixed,
            },
        )
    };

    // A scalar is resolved through the native cmap and grows from its MATH
    // horizontal variants when not fixed.
    let grown = mlist_to_hlist(
        &[Item::Atom(accent_atom(false, false))],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    assert_eq!(first_glyph(&grown[0]), Some(21));

    let fixed = mlist_to_hlist(
        &[Item::Atom(accent_atom(true, false))],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    let Node::VList(v) = &fixed[0] else {
        panic!("the fixed accent is a vlist");
    };
    let accent_box = v
        .list
        .iter()
        .find_map(|node| match node {
            Node::HList(h) if first_glyph(node) == Some(20) => Some(h),
            _ => None,
        })
        .expect("the accent box is in the vlist");
    assert_eq!(first_glyph(&Node::HList(accent_box.clone())), Some(20));
    assert_eq!(accent_box.dims.width, 0);
    assert_eq!(
        accent_box.shift, 200,
        "body attachment 300 minus accent 100"
    );

    let bottom = mlist_to_hlist(
        &[Item::Atom(accent_atom(true, true))],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    let Node::VList(v) = &bottom[0] else {
        panic!("the bottom accent is a vlist");
    };
    assert_eq!(first_glyph(&v.list[0]), Some(10), "body first");
    let accent_box = match v.list.last() {
        Some(Node::HList(h)) => h,
        other => panic!("the accent box is last: {other:?}"),
    };
    assert_eq!(first_glyph(&Node::HList(accent_box.clone())), Some(20));
    assert_eq!(accent_box.shift, 100, "half the 400-wide body minus 100");
    assert_eq!(v.dims.height, 300, "the body keeps its height");
    assert_eq!(v.dims.depth, 100, "the accent adds its height as depth");
    assert_eq!(v.dims.width, 400);

    let mathml = prelum_math::to_mathml(&[Item::Atom(accent_atom(true, true))], false);
    assert!(mathml.contains("<munder accentunder=\"true\">"), "{mathml}");
}

#[test]
fn a_radical_sign_family_selects_its_math_constants_and_glyph() {
    let mut sign_font = MockFont::new();
    sign_font.params.insert(21, 100);
    sign_font.constants.insert(49, 100); // RadicalVerticalGap
    sign_font.constants.insert(50, 150); // RadicalDisplayStyleVerticalGap
    sign_font.constants.insert(51, 40); // RadicalRuleThickness
    sign_font.constants.insert(52, 70); // RadicalExtraAscender
    sign_font.cmap.insert(0x221A, 50);
    sign_font.glyphs.insert(30, info(120, 60, 20, 0));
    sign_font.glyphs.insert(50, info(300, 100, 50, 0));
    sign_font.glyphs.insert(51, info(300, 150, 50, 0));
    sign_font.variants.insert(
        50,
        vec![
            MathVariant {
                glyph: 50,
                advance: 100,
            },
            MathVariant {
                glyph: 51,
                advance: 200,
            },
        ],
    );
    let mut fallback = MockFont::new();
    fallback.params.insert(21, 100);
    fallback.constants.insert(52, 999); // must not be read
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 1), (Size::Script, 2), (Size::ScriptScript, 3)] {
        fonts.set(size, 0, id, &sign_font);
        fonts.set(size, 2, id + 10, &fallback);
    }
    let body = vec![Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Char(MathChar::new(0, 30)),
    ))];
    let atom = Atom::new(
        Class::Ord,
        Nucleus::Radical(Radical {
            body,
            index: None,
            sign: Delimiter::new(MathChar::new(0, 0x221A), MathChar::new(0, 0)),
        }),
    );
    let nodes = mlist_to_hlist(&[Item::Atom(atom)], Style::Text, &fonts, &Parameters::PLAIN).list;
    let Node::HList(radical) = &nodes[0] else {
        panic!("the radical is a box");
    };
    assert_eq!(first_glyph(&radical.list[0]), Some(51));
    let Some(Node::VList(over)) = radical.list.get(1) else {
        panic!("the radical has an overbar box");
    };
    assert_eq!(
        over.list[0],
        Node::Kern(70),
        "RadicalExtraAscender from family 0"
    );
}

#[test]
fn an_opentype_script_gets_its_math_kern() {
    let mut font = MockFont::new();
    font.params.insert(4, 200);
    font.params.insert(13, 100);
    font.params.insert(15, 100);
    font.params.insert(21, 100);
    font.glyphs.insert(10, info(400, 200, 100, 0));
    font.glyphs.insert(20, info(300, 100, 50, 0));
    font.kern.insert((10, 0), 40);
    font.kern.insert((10, 2), 40);
    font.kern.insert((20, 1), 40);
    font.kern.insert((20, 3), 40);
    let fonts = families(&font);

    let mut sup_atom = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    sup_atom.sup = Some(Script::Char(MathChar::new(0, 20)));
    let sup = mlist_to_hlist(
        &[Item::Atom(sup_atom)],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    assert!(
        sup.iter().any(|node| matches!(node, Node::Kern(80))),
        "both correction heights give 40 + 40 = 80: {sup:?}"
    );

    let mut sub_atom = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    sub_atom.sub = Some(Script::Char(MathChar::new(0, 20)));
    let sub = mlist_to_hlist(
        &[Item::Atom(sub_atom)],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    assert!(
        sub.iter().any(|node| matches!(node, Node::Kern(80))),
        "both correction heights give 40 + 40 = 80: {sub:?}"
    );
}

#[test]
fn an_opentype_combined_scripts_use_math_gaps_and_kerns() {
    let mut font = MockFont::new();
    font.params.insert(13, 100); // sup2
    font.params.insert(16, 100); // sub2
    font.constants.insert(13, 60); // superscriptBottomMin
    font.constants.insert(15, 150); // subSuperscriptGapMin
    font.constants.insert(16, 80); // superscriptBottomMaxWithSubscript
    font.glyphs.insert(10, info(400, 300, 100, 0));
    font.glyphs.insert(11, info(200, 100, 50, 0));
    font.glyphs.insert(12, info(200, 100, 50, 0));
    font.kern.insert((10, 2), 5); // base bottom-right
    font.kern.insert((11, 1), 7); // subscript top-left
    font.kern.insert((10, 0), 10); // base top-right
    font.kern.insert((12, 3), 20); // superscript bottom-left
    let fonts = families(&font);

    let mut atom = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    atom.sub = Some(Script::Char(MathChar::new(0, 11)));
    atom.sup = Some(Script::Char(MathChar::new(0, 12)));
    let nodes = mlist_to_hlist(&[Item::Atom(atom)], Style::Text, &fonts, &Parameters::PLAIN).list;

    assert_eq!(nodes[1], Node::Kern(12), "the subscript math kern");
    assert_eq!(nodes[2], Node::Kern(30), "the superscript math kern");
    let Some(Node::VList(stack)) = nodes.last() else {
        panic!("the two scripts make a vlist");
    };
    assert_eq!(stack.shift, 170, "the gap and bottom maxima shift both");
    let Node::HList(sup) = &stack.list[0] else {
        panic!("the superscript comes first");
    };
    assert_eq!(sup.shift, 18, "delta + sup_kern - sub_kern");
    assert_eq!(stack.list[1], Node::Kern(150), "the final sub/sup gap");
}

#[test]
fn opentype_single_scripts_use_the_top_and_bottom_maxima() {
    let mut font = MockFont::new();
    font.params.insert(15, 0); // sub1
    font.params.insert(13, 0); // sup2
    font.params.insert(4, 200); // TFM x-height, not used with MATH
    font.constants.insert(9, 40); // subscriptTopMax
    font.constants.insert(13, 60); // superscriptBottomMin
    font.glyphs.insert(10, info(400, 300, 100, 0));
    font.glyphs.insert(11, info(200, 100, 50, 0));
    font.glyphs.insert(12, info(200, 100, 50, 0));
    let fonts = families(&font);

    let mut sub_atom = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    sub_atom.sub = Some(Script::Char(MathChar::new(0, 11)));
    let sub = mlist_to_hlist(
        &[Item::Atom(sub_atom)],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    let Some(Node::HList(sub_box)) = sub.last() else {
        panic!("the subscript is an hlist");
    };
    assert_eq!(
        sub_box.shift, 60,
        "subscript height 100 minus subscriptTopMax 40"
    );

    let mut sup_atom = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    sup_atom.sup = Some(Script::Char(MathChar::new(0, 12)));
    let sup = mlist_to_hlist(
        &[Item::Atom(sup_atom)],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    let Some(Node::HList(sup_box)) = sup.last() else {
        panic!("the superscript is an hlist");
    };
    assert_eq!(
        sup_box.shift, -110,
        "superscript depth 50 plus superscriptBottomMin 60"
    );
}

#[test]
fn tfm_combined_scripts_keep_the_rule_based_clearance() {
    let mut font = MockFont::new();
    font.has_math = false;
    font.params.insert(13, 100); // sup2
    font.params.insert(16, 100); // sub2
    font.params.insert(4, 200); // x-height
    font.params.insert(7, 40); // rule thickness
    font.glyphs.insert(10, info(400, 300, 100, 0));
    font.glyphs.insert(11, info(200, 100, 50, 0));
    font.glyphs.insert(12, info(200, 100, 50, 0));
    font.kern.insert((10, 2), 5);
    font.kern.insert((11, 1), 7);
    font.kern.insert((10, 0), 10);
    font.kern.insert((12, 3), 20);
    let fonts = families(&font);

    let mut atom = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    atom.sub = Some(Script::Char(MathChar::new(0, 11)));
    atom.sup = Some(Script::Char(MathChar::new(0, 12)));
    let nodes = mlist_to_hlist(&[Item::Atom(atom)], Style::Text, &fonts, &Parameters::PLAIN).list;

    assert_eq!(nodes.len(), 2, "no OpenType math kerns: {nodes:?}");
    let Some(Node::VList(stack)) = nodes.last() else {
        panic!("the two scripts make a vlist");
    };
    assert_eq!(stack.shift, 100);
    let Node::HList(sup) = &stack.list[0] else {
        panic!("the superscript comes first");
    };
    assert_eq!(sup.shift, 0, "no math kern changes the italic offset");
    assert_eq!(stack.list[1], Node::Kern(160));
}

#[test]
fn an_opentype_accent_uses_a_horizontal_assembly_when_variants_end() {
    let mut font = MockFont::new();
    font.params.insert(4, 450);
    font.constants.insert(6, 450); // accentBaseHeight
    font.min_overlap = 50;
    font.glyphs.insert(10, info(400, 300, 0, 0));
    font.top_accent.insert(10, 300);
    font.glyphs.insert(20, info(100, 100, 0, 0));
    font.top_accent.insert(20, 40);
    font.variants.insert(
        20,
        vec![MathVariant {
            glyph: 20,
            advance: 100,
        }],
    );
    font.glyphs.insert(30, info(150, 100, 0, 0));
    font.glyphs.insert(31, info(100, 100, 0, 0));
    font.glyphs.insert(32, info(150, 100, 0, 0));
    font.assemblies.insert(
        20,
        MathAssembly {
            italic_correction: 0,
            parts: vec![
                MathPart {
                    glyph: 30,
                    start_connector: 0,
                    end_connector: 120,
                    full_advance: 150,
                    extender: false,
                },
                MathPart {
                    glyph: 31,
                    start_connector: 120,
                    end_connector: 120,
                    full_advance: 100,
                    extender: true,
                },
                MathPart {
                    glyph: 32,
                    start_connector: 120,
                    end_connector: 0,
                    full_advance: 150,
                    extender: false,
                },
            ],
        },
    );
    let fonts = families(&font);
    let base = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10)));
    let accent = Atom::new(
        Class::Ord,
        Nucleus::Accent {
            accent: MathChar::new(0, 20),
            body: vec![Item::Atom(base)],
            bottom: false,
            fixed: false,
        },
    );
    let nodes = mlist_to_hlist(
        &[Item::Atom(accent)],
        Style::Text,
        &fonts,
        &Parameters::PLAIN,
    )
    .list;
    let Node::VList(v) = &nodes[0] else {
        panic!("the accent is a vlist");
    };
    let assembly = v
        .list
        .iter()
        .find_map(|node| match node {
            Node::HList(h) if h.dims.width == 0 => Some(h),
            _ => None,
        })
        .expect("the accent is a horizontal assembly box");
    assert_eq!(assembly.dims.width, 0);
    assert_eq!(assembly.dims.height, 100);
    assert_eq!(assembly.dims.depth, 0);
    assert_eq!(
        assembly.shift, 100,
        "body attachment 300 minus half the 400-wide assembly"
    );
    assert_eq!(
        glyphs_in(&Node::HList(assembly.clone())),
        [30, 31, 31, 31, 32]
    );
    let glues: Vec<&Glue> = assembly
        .list
        .iter()
        .filter_map(|node| match node {
            Node::Glue(glue) => Some(glue),
            _ => None,
        })
        .collect();
    assert_eq!(glues.len(), 4);
    assert!(glues
        .iter()
        .all(|glue| glue.width == -120 && glue.stretch == 70));
}

fn fraction_vlist(font: &MockFont, bar: Bar, style: Style) -> VList {
    let fonts = families(font);
    let item = Item::Atom(Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, 10))));
    let atom = Atom::new(
        Class::Inner,
        Nucleus::Fraction(Box::new(Fraction::new(vec![item.clone()], vec![item], bar))),
    );
    let nodes = mlist_to_hlist(&[Item::Atom(atom)], style, &fonts, &Parameters::PLAIN).list;
    let Some(Node::HList(fraction)) = nodes.last() else {
        panic!("the fraction is an hlist");
    };
    let Some(Node::VList(v)) = fraction.list.get(1) else {
        panic!("the fraction body is a vlist");
    };
    v.clone()
}

fn vlist_kerns(v: &VList) -> Vec<Scaled> {
    v.list
        .iter()
        .filter_map(|node| match node {
            Node::Kern(kern) => Some(*kern),
            _ => None,
        })
        .collect()
}

fn vlist_rule(v: &VList) -> Option<Scaled> {
    v.list.iter().find_map(|node| match node {
        Node::Rule(rule) => Some(rule.dims.height),
        _ => None,
    })
}

#[test]
fn an_opentype_fraction_uses_display_and_text_math_shifts_and_rule() {
    let mut font = MockFont::new();
    font.glyphs.insert(10, info(400, 300, 100, 0));
    font.params.insert(7, 111); // TFM rule thickness / num1
    font.params.insert(8, 222); // TFM num2
    font.params.insert(9, 333); // TFM num3
    font.params.insert(10, 444); // TFM denom1
    font.params.insert(11, 555); // TFM denom2
    font.params.insert(21, 666); // TFM axis height
    font.constants.insert(5, 100); // axisHeight
    font.constants.insert(32, 300); // FractionNumeratorShiftUp
    font.constants.insert(33, 500); // FractionNumeratorDisplayStyleShiftUp
    font.constants.insert(34, 350); // FractionDenominatorShiftDown
    font.constants.insert(35, 600); // FractionDenominatorDisplayStyleShiftDown
    font.constants.insert(38, 40); // FractionRuleThickness

    let display = fraction_vlist(&font, Bar::Default, Style::Display);
    assert_eq!(vlist_rule(&display), Some(40));
    assert_eq!(vlist_kerns(&display), vec![280, 380]);
    assert_eq!(display.dims.height, 800);
    assert_eq!(display.dims.depth, 700);

    let text = fraction_vlist(&font, Bar::Default, Style::Text);
    assert_eq!(vlist_rule(&text), Some(40));
    assert_eq!(vlist_kerns(&text), vec![80, 130]);
    assert_eq!(text.dims.height, 600);
    assert_eq!(text.dims.depth, 450);

    let explicit = fraction_vlist(&font, Bar::Thickness(65), Style::Text);
    assert_eq!(vlist_rule(&explicit), Some(65));
}

#[test]
fn opentype_fraction_gap_minima_depend_on_style() {
    let mut font = MockFont::new();
    font.glyphs.insert(10, info(400, 300, 100, 0));
    font.constants.insert(5, 100); // axisHeight
    font.constants.insert(38, 40); // FractionRuleThickness
    font.constants.insert(36, 300); // FractionNumeratorGapMin
    font.constants.insert(37, 500); // FractionNumDisplayStyleGapMin
    font.constants.insert(39, 250); // FractionDenominatorGapMin
    font.constants.insert(40, 400); // FractionDenomDisplayStyleGapMin

    let display = fraction_vlist(&font, Bar::Default, Style::Display);
    assert_eq!(vlist_kerns(&display), vec![500, 400]);
    assert_eq!(display.dims.height, 1020);
    assert_eq!(display.dims.depth, 720);

    let text = fraction_vlist(&font, Bar::Default, Style::Text);
    assert_eq!(vlist_kerns(&text), vec![300, 250]);
    assert_eq!(text.dims.height, 820);
    assert_eq!(text.dims.depth, 570);
}

#[test]
fn an_opentype_atop_uses_the_stack_math_constants() {
    let mut font = MockFont::new();
    font.glyphs.insert(10, info(400, 300, 100, 0));
    font.params.insert(9, 111); // TFM num3
    font.params.insert(11, 222); // TFM denom2
    font.constants.insert(22, 300); // StackTopShiftUp
    font.constants.insert(32, 999); // FractionNumeratorShiftUp: not for atop
    font.constants.insert(33, 360); // FractionNumeratorDisplayStyleShiftUp
    font.constants.insert(34, 200); // FractionDenominatorShiftDown
    font.constants.insert(35, 180); // FractionDenominatorDisplayStyleShiftDown
    font.constants.insert(26, 320); // StackGapMin
    font.constants.insert(27, 340); // StackDisplayStyleGapMin

    let text = fraction_vlist(&font, Bar::None, Style::Text);
    assert_eq!(vlist_rule(&text), None);
    assert_eq!(vlist_kerns(&text), vec![320]);
    assert_eq!(text.dims.height, 710);
    assert_eq!(text.dims.depth, 410);

    let display = fraction_vlist(&font, Bar::None, Style::Display);
    assert_eq!(vlist_rule(&display), None);
    assert_eq!(vlist_kerns(&display), vec![340]);
    assert_eq!(display.dims.height, 760);
    assert_eq!(display.dims.depth, 380);
}

fn over_under_vlist(font: &MockFont, under: bool, style: Style) -> VList {
    let fonts = families(font);
    let body = vec![Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Char(MathChar::new(0, 10)),
    ))];
    let nucleus = if under {
        Nucleus::Under(body)
    } else {
        Nucleus::Over(body)
    };
    let atom = Atom::new(Class::Ord, nucleus);
    let nodes = mlist_to_hlist(&[Item::Atom(atom)], style, &fonts, &Parameters::PLAIN).list;
    let Some(Node::VList(v)) = nodes.first() else {
        panic!("the over/under bar is a vlist");
    };
    v.clone()
}

#[test]
fn opentype_over_and_under_bars_use_math_constants() {
    let mut font = MockFont::new();
    font.glyphs.insert(10, info(400, 300, 100, 0));
    font.params.insert(7, 999); // TFM extension rule thickness
    font.constants.insert(43, 110); // OverbarVerticalGap
    font.constants.insert(44, 30); // OverbarRuleThickness
    font.constants.insert(45, 50); // OverbarExtraAscender
    font.constants.insert(46, 160); // UnderbarVerticalGap
    font.constants.insert(47, 25); // UnderbarRuleThickness
    font.constants.insert(48, 45); // UnderbarExtraDescender

    let over = over_under_vlist(&font, false, Style::Text);
    assert_eq!(over.list.len(), 4, "kern, rule, kern and body");
    assert_eq!(over.list[0], Node::Kern(50));
    let Some(Node::Rule(rule)) = over.list.get(1) else {
        panic!("the overbar rule is second");
    };
    assert_eq!(rule.dims.height, 30);
    assert_eq!(over.list[2], Node::Kern(110));
    assert_eq!(over.dims.width, 400);
    assert_eq!(over.dims.height, 490);
    assert_eq!(over.dims.depth, 100);

    let under = over_under_vlist(&font, true, Style::Text);
    assert_eq!(under.list.len(), 3, "body, kern and rule");
    assert_eq!(under.list[1], Node::Kern(160));
    let Some(Node::Rule(rule)) = under.list.get(2) else {
        panic!("the underbar rule is third");
    };
    assert_eq!(rule.dims.height, 25);
    assert_eq!(under.dims.width, 400);
    assert_eq!(under.dims.height, 300);
    assert_eq!(under.dims.depth, 330);
}

fn operator_limits_vlist(font: &MockFont, limits: Limits, style: Style) -> VList {
    let fonts = families(font);
    let mut atom = Atom::new(Class::Op, Nucleus::Char(MathChar::new(0, 10)));
    atom.sub = Some(Script::Char(MathChar::new(0, 21)));
    atom.sup = Some(Script::Char(MathChar::new(0, 20)));
    atom.limits = limits;
    let nodes = mlist_to_hlist(&[Item::Atom(atom)], style, &fonts, &Parameters::PLAIN).list;
    let Some(Node::VList(v)) = nodes.first() else {
        panic!("the operator and its limits are one vlist");
    };
    v.clone()
}

#[test]
fn opentype_operator_limits_use_math_constants() {
    let mut font = MockFont::new();
    font.glyphs.insert(10, info(400, 300, 100, 0));
    font.glyphs.insert(20, info(200, 100, 50, 0));
    font.glyphs.insert(21, info(200, 100, 50, 0));
    font.params.insert(8, 111); // TFM big_op_spacing1
    font.params.insert(9, 222); // TFM big_op_spacing2
    font.params.insert(10, 333); // TFM big_op_spacing3
    font.params.insert(11, 444); // TFM big_op_spacing4
    font.params.insert(12, 555); // TFM big_op_spacing5
    font.params.insert(21, 999); // TFM axis height
    font.constants.insert(5, 100); // axisHeight
    font.constants.insert(18, 200); // UpperLimitGapMin
    font.constants.insert(19, 450); // UpperLimitBaselineRiseMin
    font.constants.insert(20, 250); // LowerLimitGapMin
    font.constants.insert(21, 500); // LowerLimitBaselineDropMin
    font.constants.insert(26, 80); // StackGapMin
    assert_eq!(
        vlist_kerns(&operator_limits_vlist(
            &font,
            Limits::Normal,
            Style::Display
        )),
        vec![80, 400, 400, 80]
    );
    let display = operator_limits_vlist(&font, Limits::Normal, Style::Display);
    assert_eq!(display.dims.width, 400);
    assert_eq!(display.dims.height, 930);
    assert_eq!(display.dims.depth, 730);

    let forced_text = operator_limits_vlist(&font, Limits::Always, Style::Text);
    assert_eq!(vlist_kerns(&forced_text), vec![80, 400, 400, 80]);
    assert_eq!(forced_text.dims.height, 930);
    assert_eq!(forced_text.dims.depth, 730);

    // The gap minima win when the baseline shifts are smaller.
    font.constants.insert(18, 500); // UpperLimitGapMin
    font.constants.insert(19, 100); // UpperLimitBaselineRiseMin
    font.constants.insert(20, 300); // LowerLimitGapMin
    font.constants.insert(21, 100); // LowerLimitBaselineDropMin
    let gaps = operator_limits_vlist(&font, Limits::Normal, Style::Display);
    assert_eq!(vlist_kerns(&gaps), vec![80, 500, 300, 80]);
    assert_eq!(gaps.dims.height, 1030);
    assert_eq!(gaps.dims.depth, 630);
}

fn radical_with_index(font: &MockFont) -> prelum_box::HList {
    let fonts = families(font);
    let index = vec![Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Char(MathChar::new(0, 30)),
    ))];
    let atom = Atom::new(
        Class::Ord,
        Nucleus::Radical(Radical {
            body: Vec::new(),
            index: Some(index),
            sign: prelum_math::RADICAL,
        }),
    );
    let nodes = mlist_to_hlist(&[Item::Atom(atom)], Style::Text, &fonts, &Parameters::PLAIN).list;
    let Some(Node::HList(boxed)) = nodes.first() else {
        panic!("the indexed radical is a box");
    };
    boxed.clone()
}

#[test]
fn opentype_radical_degree_uses_math_constants() {
    let mut font = MockFont::new();
    font.params.insert(21, 100);
    font.constants.insert(51, 40); // RadicalRuleThickness
    font.constants.insert(49, 100); // RadicalVerticalGap
    font.constants.insert(50, 150); // RadicalDisplayStyleVerticalGap
    font.constants.insert(52, 70); // RadicalExtraAscender
    font.constants.insert(53, 35); // RadicalKernBeforeDegree
    font.constants.insert(54, -25); // RadicalKernAfterDegree
    font.constants.insert(55, 60); // RadicalDegreeBottomRaisePercent
    font.cmap.insert(0x70, 50);
    font.glyphs.insert(30, info(120, 60, 20, 0));
    font.glyphs.insert(50, info(300, 100, 50, 0));
    font.glyphs.insert(51, info(300, 150, 50, 0));
    font.variants.insert(
        50,
        vec![
            MathVariant {
                glyph: 50,
                advance: 100,
            },
            MathVariant {
                glyph: 51,
                advance: 200,
            },
        ],
    );

    let radical = radical_with_index(&font);
    let [Node::Kern(before), Node::HList(index), Node::Kern(after), Node::HList(_core)] =
        radical.list.as_slice()
    else {
        panic!("a kern, the index, a kern and the radical");
    };
    assert_eq!(*before, 35);
    assert_eq!(*after, -25);
    assert_eq!(
        index.shift, -90,
        "60% of the 200-unit sign less its depth and shift"
    );

    // A very negative after-kern is clamped to the index width plus the
    // before-kern.
    font.constants.insert(54, -500);
    let clamped = radical_with_index(&font);
    let [_, _, Node::Kern(after), _] = clamped.list.as_slice() else {
        panic!("a kern, the index, a kern and the radical");
    };
    assert_eq!(*after, -155);
}

#[test]
fn an_opentype_widehat_uses_a_horizontal_assembly() {
    let mut font = MockFont::new();
    font.params.insert(4, 450);
    font.constants.insert(6, 450);
    font.min_overlap = 50;
    font.glyphs.insert(97, info(400, 300, 0, 0)); // `a`
    font.glyphs.insert(98, info(100, 100, 0, 0)); // `\widehat` accent
    font.glyphs.insert(30, info(150, 100, 0, 0));
    font.glyphs.insert(31, info(100, 100, 0, 0));
    font.glyphs.insert(32, info(150, 100, 0, 0));
    font.assemblies.insert(
        98,
        MathAssembly {
            italic_correction: 0,
            parts: vec![
                MathPart {
                    glyph: 30,
                    start_connector: 0,
                    end_connector: 120,
                    full_advance: 150,
                    extender: false,
                },
                MathPart {
                    glyph: 31,
                    start_connector: 120,
                    end_connector: 120,
                    full_advance: 100,
                    extender: true,
                },
                MathPart {
                    glyph: 32,
                    start_connector: 120,
                    end_connector: 0,
                    full_advance: 150,
                    extender: false,
                },
            ],
        },
    );
    let fonts = families(&font);
    let items = Formula::parse(r"\widehat{aaa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    let Some(Node::VList(v)) = nodes.first() else {
        panic!("the accent is a vlist");
    };
    let assembly = v
        .list
        .iter()
        .find_map(|node| match node {
            Node::HList(h) if h.dims.width == 0 => Some(h),
            _ => None,
        })
        .expect("the widehat is a horizontal assembly");
    let glyphs = glyphs_in(&Node::HList(assembly.clone()));
    assert_eq!(glyphs.first(), Some(&30));
    assert_eq!(glyphs.last(), Some(&32));
    assert!(glyphs[1..glyphs.len() - 1].iter().all(|&glyph| glyph == 31));
    assert_eq!(assembly.shift, 0);
}

fn find_assembly(node: &Node) -> Option<&prelum_box::HList> {
    match node {
        Node::HList(h) => {
            if h.list.iter().any(|node| matches!(node, Node::Glue(_))) {
                return Some(h);
            }
            h.list.iter().find_map(find_assembly)
        }
        Node::VList(v) => v.list.iter().find_map(find_assembly),
        _ => None,
    }
}

fn add_brace_font(font: &mut MockFont) {
    font.params.insert(4, 450);
    font.constants.insert(6, 450);
    font.constants.insert(18, 40);
    font.constants.insert(19, 50);
    font.constants.insert(20, 60);
    font.constants.insert(21, 70);
    font.constants.insert(26, 80);
    font.min_overlap = 50;
    font.glyphs.insert(97, info(400, 300, 100, 0)); // `a`
    font.cmap.insert(0x23DE, 40);
    font.cmap.insert(0x23DF, 41);
    font.glyphs.insert(40, info(100, 100, 0, 0)); // overbrace
    font.glyphs.insert(41, info(100, 100, 0, 0)); // underbrace
    font.glyphs.insert(30, info(150, 100, 0, 0));
    font.glyphs.insert(31, info(100, 100, 0, 0));
    font.glyphs.insert(32, info(150, 100, 0, 0));
    let assembly = MathAssembly {
        italic_correction: 0,
        parts: vec![
            MathPart {
                glyph: 30,
                start_connector: 0,
                end_connector: 120,
                full_advance: 150,
                extender: false,
            },
            MathPart {
                glyph: 31,
                start_connector: 120,
                end_connector: 120,
                full_advance: 100,
                extender: true,
            },
            MathPart {
                glyph: 32,
                start_connector: 120,
                end_connector: 0,
                full_advance: 150,
                extender: false,
            },
        ],
    };
    font.assemblies.insert(40, assembly.clone());
    font.assemblies.insert(41, assembly);
}

#[test]
fn overbrace_and_underbrace_parse_as_limited_operator_accents() {
    let items = Formula::parse(r"\overbrace{a+b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Op);
    assert_eq!(atom.limits, Limits::Always);
    let Nucleus::OverBrace(body) = &atom.nucleus else {
        panic!("an overbrace nucleus");
    };
    assert!(!body.is_empty());

    let items = Formula::parse(r"\underbrace{a+b}_{n}^{m}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Op);
    assert_eq!(atom.limits, Limits::Always);
    assert!(atom.sub.is_some());
    assert!(atom.sup.is_some());
    let Nucleus::UnderBrace(body) = &atom.nucleus else {
        panic!("an underbrace nucleus");
    };
    assert!(!body.is_empty());
}

#[test]
fn opentype_overbrace_and_underbrace_use_horizontal_assemblies() {
    let mut font = MockFont::new();
    add_brace_font(&mut font);
    let fonts = families(&font);
    let items = Formula::parse(r"\overbrace{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let over = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert_eq!(over.len(), 1);
    let glyphs = glyphs_in(&over[0]);
    assert_eq!(glyphs.first(), Some(&30), "the brace assembly comes first");
    assert_eq!(glyphs.last(), Some(&97), "the body follows it");
    let assembly = find_assembly(&over[0]).expect("a stretchy brace assembly");
    let glues: Vec<&Glue> = assembly
        .list
        .iter()
        .filter_map(|node| match node {
            Node::Glue(glue) => Some(glue),
            _ => None,
        })
        .collect();
    assert_eq!(glues.len(), 12);
    assert!(glues
        .iter()
        .all(|glue| glue.width == -120 && glue.stretch == 70));

    let items = Formula::parse(r"\underbrace{aa}_{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let under = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    let Some(Node::VList(v)) = under.first() else {
        panic!("the underbrace and its subscript are a vlist");
    };
    assert_eq!(v.list.len(), 4, "body, kern, subscript and kern");
    let Some(Node::HList(body)) = v.list.first() else {
        panic!("the underbrace body comes first");
    };
    let glyphs = glyphs_in(&Node::HList(body.clone()));
    assert_eq!(glyphs.first(), Some(&97));
    assert_eq!(glyphs.last(), Some(&32));
    assert!(find_assembly(&Node::HList(body.clone())).is_some());
    let Some(Node::HList(sub)) = v.list.get(2) else {
        panic!("the subscript is a box");
    };
    assert_eq!(first_glyph(&Node::HList(sub.clone())), Some(97));

    let items = Formula::parse(r"\overbrace{aa}^{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let over_sup = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    let Some(Node::VList(v)) = over_sup.first() else {
        panic!("the overbrace and its superscript are a vlist");
    };
    assert_eq!(v.list.len(), 4, "kern, superscript, kern and body");
    let Some(Node::HList(sup)) = v.list.get(1) else {
        panic!("the superscript is a box");
    };
    assert_eq!(first_glyph(&Node::HList(sup.clone())), Some(97));
    let Some(Node::HList(body)) = v.list.get(3) else {
        panic!("the overbrace body comes last");
    };
    let glyphs = glyphs_in(&Node::HList(body.clone()));
    assert_eq!(glyphs.first(), Some(&30));
    assert_eq!(glyphs.last(), Some(&97));
}

#[test]
fn tfm_overbrace_falls_back_to_the_overbar_rule() {
    let mut font = MockFont::new();
    font.has_math = false;
    font.params.insert(7, 40);
    font.glyphs.insert(97, info(400, 300, 100, 0));
    let fonts = families(&font);
    let items = Formula::parse(r"\overbrace{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    fn find_rule(node: &Node) -> Option<Scaled> {
        match node {
            Node::Rule(rule) => Some(rule.dims.height),
            Node::HList(h) => h.list.iter().find_map(find_rule),
            Node::VList(v) => v.list.iter().find_map(find_rule),
            _ => None,
        }
    }
    assert_eq!(find_rule(&nodes[0]), Some(40));
}

fn add_arrow_font(font: &mut MockFont) {
    font.params.insert(4, 450);
    font.constants.insert(6, 450);
    font.min_overlap = 50;
    font.glyphs.insert(97, info(400, 300, 100, 0)); // `a`
    font.glyphs.insert(30, info(150, 100, 0, 0));
    font.glyphs.insert(31, info(100, 100, 0, 0));
    font.glyphs.insert(32, info(150, 100, 0, 0));
    let assembly = MathAssembly {
        italic_correction: 0,
        parts: vec![
            MathPart {
                glyph: 30,
                start_connector: 0,
                end_connector: 120,
                full_advance: 150,
                extender: false,
            },
            MathPart {
                glyph: 31,
                start_connector: 120,
                end_connector: 120,
                full_advance: 100,
                extender: true,
            },
            MathPart {
                glyph: 32,
                start_connector: 120,
                end_connector: 0,
                full_advance: 150,
                extender: false,
            },
        ],
    };
    for (scalar, glyph) in [
        (0x20D7_u32, 40_u16),
        (0x20D6, 41),
        (0x20E1, 42),
        (0x2192, 43),
        (0x2190, 44),
        (0x2194, 45),
    ] {
        font.cmap.insert(scalar, glyph);
        font.glyphs.insert(glyph, info(100, 100, 0, 0));
        font.assemblies.insert(glyph, assembly.clone());
    }
}

#[test]
fn arrow_accents_parse_mathml_and_reject_empty_bodies() {
    let cases = [
        ("overrightarrow", ArrowAccent::Right, false),
        ("overleftarrow", ArrowAccent::Left, false),
        ("overleftrightarrow", ArrowAccent::LeftRight, false),
        ("underrightarrow", ArrowAccent::Right, true),
        ("underleftarrow", ArrowAccent::Left, true),
        ("underleftrightarrow", ArrowAccent::LeftRight, true),
    ];
    for (name, arrow, under) in cases {
        let tex = format!("\\{name}{{a+b}}");
        let items = Formula::parse(&tex)
            .expect("the formula parses")
            .items()
            .to_vec();
        let [Item::Atom(atom)] = items.as_slice() else {
            panic!("one atom");
        };
        assert_eq!(atom.class, Class::Ord);
        assert_eq!(atom.limits, Limits::Normal);
        if under {
            let Nucleus::UnderArrow { arrow: found, body } = &atom.nucleus else {
                panic!("an under arrow");
            };
            assert_eq!(*found, arrow);
            assert!(!body.is_empty());
        } else {
            let Nucleus::OverArrow { arrow: found, body } = &atom.nucleus else {
                panic!("an over arrow");
            };
            assert_eq!(*found, arrow);
            assert!(!body.is_empty());
        }
        let empty = format!("\\{name}{{}}");
        assert!(
            matches!(
                Formula::parse(&empty),
                Err(prelum_math::Error::MissingArgument { .. })
            ),
            "{empty} must reject an empty body"
        );
    }

    let items = Formula::parse(r"\overrightarrow{a}^{b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert!(atom.sup.is_some());

    let over = Formula::parse(r"\overrightarrow{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let out = prelum_math::to_mathml(&over, false);
    assert!(out.contains("<mover accent=\"true\">"));
    assert!(out.contains("<mo stretchy=\"true\">\u{20d7}</mo>"));

    let under = Formula::parse(r"\underleftarrow{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let out = prelum_math::to_mathml(&under, false);
    assert!(out.contains("<munder accentunder=\"true\">"));
    assert!(out.contains("<mo stretchy=\"true\">\u{2190}</mo>"));
}

#[test]
fn opentype_arrow_accents_use_horizontal_assemblies_and_scripts() {
    let mut font = MockFont::new();
    add_arrow_font(&mut font);
    let fonts = families(&font);

    let items = Formula::parse(r"\overrightarrow{aa}^{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert!(nodes.len() >= 2, "the arrow body and superscript");
    let glyphs = glyphs_in(&nodes[0]);
    assert_eq!(glyphs.first(), Some(&30), "the arrow assembly comes first");
    assert_eq!(glyphs.last(), Some(&97), "the body follows it");
    assert!(find_assembly(&nodes[0]).is_some());
    assert!(glyphs_in(nodes.last().expect("the superscript")).contains(&97));

    let items = Formula::parse(r"\underleftarrow{aa}_{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert!(nodes.len() >= 2, "the arrow body and subscript");
    let glyphs = glyphs_in(&nodes[0]);
    assert_eq!(glyphs.first(), Some(&97), "the body comes first");
    assert_eq!(glyphs.last(), Some(&32), "the arrow assembly follows it");
    assert!(find_assembly(&nodes[0]).is_some());
    assert!(glyphs_in(nodes.last().expect("the subscript")).contains(&97));
}

#[test]
fn tfm_arrow_accents_fall_back_to_over_under_rules() {
    let mut font = MockFont::new();
    font.has_math = false;
    font.params.insert(7, 40);
    font.glyphs.insert(97, info(400, 300, 100, 0));
    let fonts = families(&font);
    fn find_rule(node: &Node) -> Option<Scaled> {
        match node {
            Node::Rule(rule) => Some(rule.dims.height),
            Node::HList(h) => h.list.iter().find_map(find_rule),
            Node::VList(v) => v.list.iter().find_map(find_rule),
            _ => None,
        }
    }
    for command in [r"\overrightarrow{a}", r"\underleftarrow{a}"] {
        let items = Formula::parse(command)
            .expect("the formula parses")
            .items()
            .to_vec();
        let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
        assert_eq!(find_rule(&nodes[0]), Some(40));
    }
}

fn add_wide_accent_font(font: &mut MockFont, scalar: u32, base: u16, wide: u16) {
    font.params.insert(4, 450);
    font.constants.insert(6, 450);
    font.glyphs.insert(97, info(400, 300, 100, 0));
    font.cmap.insert(scalar, base);
    font.glyphs.insert(base, info(100, 100, 0, 0));
    font.glyphs.insert(wide, info(400, 100, 0, 0));
    font.variants.insert(
        base,
        vec![
            MathVariant {
                glyph: base,
                advance: 100,
            },
            MathVariant {
                glyph: wide,
                advance: 800,
            },
        ],
    );
}

#[test]
fn wide_accents_parse_mathml_and_reject_empty_bodies() {
    let cases = [
        ("widecheck", WideAccentKind::Check, '\u{030c}'),
        ("widebreve", WideAccentKind::Breve, '\u{0306}'),
        ("wideoverbar", WideAccentKind::Overbar, '\u{0305}'),
    ];
    for (name, kind, mark) in cases {
        let tex = format!("\\{name}{{a+b}}");
        let items = Formula::parse(&tex)
            .expect("the formula parses")
            .items()
            .to_vec();
        let [Item::Atom(atom)] = items.as_slice() else {
            panic!("one atom");
        };
        assert_eq!(atom.class, Class::Ord);
        assert_eq!(atom.limits, Limits::Normal);
        let Nucleus::WideAccent { accent, body } = &atom.nucleus else {
            panic!("a wide accent");
        };
        assert_eq!(*accent, kind);
        assert!(!body.is_empty());

        let empty = format!("\\{name}{{}}");
        assert!(matches!(
            Formula::parse(&empty),
            Err(prelum_math::Error::MissingArgument { .. })
        ));

        let out = prelum_math::to_mathml(&items, false);
        assert!(out.contains("<mover accent=\"true\">"));
        assert!(out.contains(&format!("<mo stretchy=\"true\">{mark}</mo>")));
    }

    let items = Formula::parse(r"\widecheck{a}^{b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert!(atom.sup.is_some());
}

#[test]
fn opentype_widecheck_uses_caron_variants_with_fallback() {
    let mut primary = MockFont::new();
    add_wide_accent_font(&mut primary, 0x030C, 40, 41);
    let fonts = families(&primary);
    let items = Formula::parse(r"\widecheck{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    let glyphs = glyphs_in(&nodes[0]);
    assert_eq!(glyphs.first(), Some(&41), "the wide caron variant");
    assert_eq!(glyphs.last(), Some(&97));

    let items = Formula::parse(r"\widecheck{aa}^{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert!(nodes.len() >= 2);
    assert_eq!(glyphs_in(&nodes[0]).first(), Some(&41));
    assert!(glyphs_in(nodes.last().expect("the superscript")).contains(&97));

    let mut fallback = MockFont::new();
    add_wide_accent_font(&mut fallback, 0x02C7, 42, 43);
    let fonts = families(&fallback);
    let plain = Formula::parse(r"\widecheck{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&plain, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert_eq!(glyphs_in(&nodes[0]).first(), Some(&43));
}

#[test]
fn opentype_under_arrow_prefers_combining_below_codepoint() {
    let mut font = MockFont::new();
    font.params.insert(4, 450);
    font.constants.insert(6, 450);
    font.glyphs.insert(97, info(400, 300, 100, 0));
    font.cmap.insert(0x20EF, 46);
    font.glyphs.insert(46, info(100, 100, 0, 0));
    font.glyphs.insert(47, info(400, 100, 0, 0));
    font.variants.insert(
        46,
        vec![
            MathVariant {
                glyph: 46,
                advance: 100,
            },
            MathVariant {
                glyph: 47,
                advance: 800,
            },
        ],
    );
    let fonts = families(&font);
    let items = Formula::parse(r"\underrightarrow{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    let glyphs = glyphs_in(&nodes[0]);
    assert_eq!(glyphs.first(), Some(&97));
    assert_eq!(glyphs.last(), Some(&47));
}

#[test]
fn tfm_widecheck_falls_back_to_the_overbar_rule() {
    let mut font = MockFont::new();
    font.has_math = false;
    font.params.insert(7, 40);
    font.glyphs.insert(97, info(400, 300, 100, 0));
    let fonts = families(&font);
    let items = Formula::parse(r"\widecheck{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    fn find_rule(node: &Node) -> Option<Scaled> {
        match node {
            Node::Rule(rule) => Some(rule.dims.height),
            Node::HList(h) => h.list.iter().find_map(find_rule),
            Node::VList(v) => v.list.iter().find_map(find_rule),
            _ => None,
        }
    }
    assert_eq!(find_rule(&nodes[0]), Some(40));
}

#[test]
fn opentype_widehat_and_widetilde_prefer_unicode_accent_glyphs() {
    let mut hat = MockFont::new();
    add_wide_accent_font(&mut hat, 0x0302, 40, 41);
    let fonts = families(&hat);
    let items = Formula::parse(r"\widehat{aa}^{a}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert_eq!(glyphs_in(&nodes[0]).first(), Some(&41), "U+0302 wide hat");
    assert!(nodes.len() >= 2);
    assert!(glyphs_in(nodes.last().expect("the superscript")).contains(&97));

    let mut hat_fallback = MockFont::new();
    add_wide_accent_font(&mut hat_fallback, 0x02C6, 42, 43);
    let fonts = families(&hat_fallback);
    let plain = Formula::parse(r"\widehat{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&plain, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert_eq!(glyphs_in(&nodes[0]).first(), Some(&43), "U+02C6 fallback");

    let mut tilde = MockFont::new();
    add_wide_accent_font(&mut tilde, 0x0303, 44, 45);
    let fonts = families(&tilde);
    let items = Formula::parse(r"\widetilde{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert_eq!(glyphs_in(&nodes[0]).first(), Some(&45), "U+0303 wide tilde");

    let mut tilde_fallback = MockFont::new();
    add_wide_accent_font(&mut tilde_fallback, 0x02DC, 46, 47);
    let fonts = families(&tilde_fallback);
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert_eq!(glyphs_in(&nodes[0]).first(), Some(&47), "U+02DC fallback");

    let hat_mathml = prelum_math::to_mathml(&plain, false);
    assert!(hat_mathml.contains("<mo stretchy=\"true\">\u{0302}</mo>"));
    let tilde_mathml = prelum_math::to_mathml(&items, false);
    assert!(tilde_mathml.contains("<mo stretchy=\"true\">\u{0303}</mo>"));
}

#[test]
fn tfm_widehat_and_widetilde_keep_legacy_accent_glyphs() {
    let mut font = MockFont::new();
    font.has_math = false;
    font.params.insert(4, 450);
    font.glyphs.insert(97, info(400, 300, 100, 0));
    font.glyphs.insert(98, info(100, 100, 0, 0)); // legacy widehat 0x62
    font.glyphs.insert(101, info(100, 100, 0, 0)); // legacy widetilde 0x65
    let fonts = families(&font);
    for (command, accent_glyph) in [(r"\widehat{a}", 98_u32), (r"\widetilde{a}", 101_u32)] {
        let items = Formula::parse(command)
            .expect("the formula parses")
            .items()
            .to_vec();
        let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
        assert!(glyphs_in(&nodes[0]).contains(&accent_glyph));
        assert!(glyphs_in(&nodes[0]).contains(&97));
    }
}

#[test]
fn opentype_xarrows_use_relation_assemblies_and_labels() {
    let mut font = MockFont::new();
    add_arrow_font(&mut font);
    let fonts = families(&font);

    let items = Formula::parse(r"\xrightarrow[aa]{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert!(
        find_assembly(&nodes[0]).is_some(),
        "a horizontal arrow assembly"
    );
    let glyphs = glyphs_in(&nodes[0]);
    assert!(glyphs.contains(&97), "both labels are kept");

    let items = Formula::parse(r"\xleftarrow{aa}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert!(find_assembly(&nodes[0]).is_some());

    let items = Formula::parse(r"\xrightarrow[aa]{aa}_a")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
    assert!(nodes.len() >= 2, "the outer subscript follows the arrow");
    assert!(glyphs_in(nodes.last().expect("the subscript")).contains(&97));

    for tex in [
        r"\xrightarrow{}",
        r"\xrightarrow[]{a}",
        r"\xrightarrow[aa]{}",
    ] {
        let items = Formula::parse(tex)
            .expect("the empty-label forms parse")
            .items()
            .to_vec();
        let nodes = mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN).list;
        assert!(!nodes.is_empty(), "{tex} lays out");
    }
}
