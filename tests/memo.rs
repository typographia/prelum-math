//! Digest-keyed math-layout memoisation: key completeness, fonts context,
//! fallback, bounded eviction and disabled-cache/cold parity.

mod common;

use common::atom;
use prelum_box::{Glue, Scaled};
use prelum_font::Metrics;
use prelum_font_tfm::Tfm;
use prelum_input::Digest;
use prelum_math::{
    formula_digest, math_list_digest, mlist_to_hlist, mlist_to_hlist_with, ArrayKind, Atom, Bar,
    BoxKind, Class, Delimiter, Families, Fraction, Item, Limits, MathArray, MathBox, MathChar,
    MathFonts, MathMemo, Nucleus, Parameters, Phantom, Radical, Script, Size, Style, TextPiece,
    WideAccentKind,
};

const PT: Scaled = 65_536;

fn context() -> Digest {
    Digest::of(b"prelum-math-test:fonts-v1")
}

struct Fixture {
    tfm: Tfm,
    ext: Tfm,
}

impl Fixture {
    fn new() -> Self {
        Self {
            tfm: common::font(),
            ext: common::rule_font(),
        }
    }

    fn families(&self) -> Families<'_> {
        let mut fonts = Families::new();
        for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
            fonts.set(size, 0, id, &self.tfm);
            fonts.set(size, 2, id, &self.tfm);
            fonts.set(size, 3, id, &self.ext);
        }
        fonts
    }
}

struct Keyed<'a, 'b> {
    inner: &'a Families<'b>,
    key: Option<Digest>,
}

impl MathFonts for Keyed<'_, '_> {
    fn font(&self, size: Size, family: u8) -> Option<(u16, &dyn Metrics)> {
        self.inner.font(size, family)
    }

    fn skew_char(&self, size: Size, family: u8) -> i32 {
        self.inner.skew_char(size, family)
    }

    fn cache_key(&self) -> Option<Digest> {
        self.key
    }
}

fn items() -> Vec<Item> {
    vec![
        atom(Class::Ord, b'a'),
        Item::Atom(Atom::new(
            Class::Bin,
            Nucleus::Char(MathChar::new(0, u32::from(b'+'))),
        )),
        atom(Class::Ord, b'b'),
    ]
}

fn item_list(ch: u8) -> Vec<Item> {
    vec![
        atom(Class::Ord, ch),
        Item::Atom(Atom::new(
            Class::Bin,
            Nucleus::Char(MathChar::new(0, u32::from(b'+'))),
        )),
        atom(Class::Ord, b'x'),
    ]
}

fn assert_digest_changes(label: &str, base: Digest, changed: Digest) {
    assert_ne!(changed, base, "{label} must change the math layout key");
}

#[test]
fn cache_hit_matches_cold_layout_and_stats() {
    let fixture = Fixture::new();
    let fonts = fixture.families();
    let items = items();
    let params = Parameters::PLAIN;
    let ctx = context();
    let cold = mlist_to_hlist_with(&items, Style::Text, &fonts, &params, true);
    let mut cache = MathMemo::new(4);
    let first = cache.layout_with_context(&items, Style::Text, &fonts, &params, true, ctx);
    assert_eq!(first, cold);
    let stats = cache.stats();
    assert_eq!(
        (
            stats.hits,
            stats.misses,
            stats.evictions,
            stats.insertions,
            stats.len,
            stats.capacity
        ),
        (0, 1, 0, 1, 1, 4)
    );
    assert_eq!(stats.hit_rate(), 0.0);
    assert_eq!(cache.fallbacks(), 0);

    let second = cache.layout_with_context(&items, Style::Text, &fonts, &params, true, ctx);
    assert_eq!(second, cold, "warm hit must be byte-identical to cold");
    let stats = cache.stats();
    assert_eq!(
        (
            stats.hits,
            stats.misses,
            stats.evictions,
            stats.insertions,
            stats.len,
            stats.capacity
        ),
        (1, 1, 0, 1, 1, 4)
    );
    assert_eq!(stats.hit_rate(), 0.5);
}

#[test]
fn disabled_cache_recomputes_cold_without_storing() {
    let fixture = Fixture::new();
    let fonts = fixture.families();
    let items = items();
    let params = Parameters::PLAIN;
    let ctx = context();
    let cold = mlist_to_hlist_with(&items, Style::Text, &fonts, &params, true);
    let mut cache = MathMemo::new(0);
    for _ in 0..3 {
        assert_eq!(
            cache.layout_with_context(&items, Style::Text, &fonts, &params, true, ctx),
            cold
        );
    }
    let stats = cache.stats();
    assert_eq!(
        (
            stats.hits,
            stats.misses,
            stats.evictions,
            stats.insertions,
            stats.len,
            stats.capacity
        ),
        (0, 3, 0, 0, 0, 0)
    );
    assert!(cache.is_empty());
    assert_eq!(cache.capacity(), 0);
    assert_eq!(cache.fallbacks(), 0);
}

#[test]
fn font_cache_key_enables_hits_and_missing_key_falls_back_cold() {
    let fixture = Fixture::new();
    let fonts = fixture.families();
    let items = items();
    let params = Parameters::PLAIN;
    let cold = mlist_to_hlist_with(&items, Style::Text, &fonts, &params, false);
    let mut cache = MathMemo::new(4);

    assert_eq!(cache.layout(&items, Style::Text, &fonts, &params), cold);
    assert_eq!(cache.layout(&items, Style::Text, &fonts, &params), cold);
    let stats = cache.stats();
    assert_eq!((stats.hits, stats.misses, stats.len), (0, 0, 0));
    assert_eq!(cache.fallbacks(), 2);

    let keyed = Keyed {
        inner: &fonts,
        key: Some(Digest::of(b"key-one")),
    };
    assert_eq!(cache.layout(&items, Style::Text, &keyed, &params), cold);
    assert_eq!(cache.layout(&items, Style::Text, &keyed, &params), cold);
    let stats = cache.stats();
    assert_eq!((stats.hits, stats.misses, stats.len), (1, 1, 1));
    assert_eq!(cache.fallbacks(), 2);

    let other_key = Keyed {
        inner: &fonts,
        key: Some(Digest::of(b"key-two")),
    };
    assert_eq!(cache.layout(&items, Style::Text, &other_key, &params), cold);
    let stats = cache.stats();
    assert_eq!((stats.hits, stats.misses, stats.len), (1, 2, 2));

    let no_key = Keyed {
        inner: &fonts,
        key: None,
    };
    assert_eq!(cache.layout(&items, Style::Text, &no_key, &params), cold);
    let stats = cache.stats();
    assert_eq!((stats.hits, stats.misses, stats.len), (1, 2, 2));
    assert_eq!(cache.fallbacks(), 3);
}

#[test]
fn every_semantic_math_field_changes_the_key() {
    let items = items();
    let params = Parameters::PLAIN;
    let ctx = context();
    let base = math_list_digest(&items, Style::Text, &params, false, ctx);
    assert_eq!(
        base,
        math_list_digest(&items, Style::Text, &params, false, ctx)
    );
    assert_eq!(
        base,
        formula_digest(&items, Style::Text, &params, ctx),
        "formula_digest is the no-penalties case"
    );
    assert_digest_changes(
        "context",
        base,
        math_list_digest(&items, Style::Text, &params, false, Digest::of(b"other")),
    );
    assert_digest_changes(
        "style",
        base,
        math_list_digest(&items, Style::Display, &params, false, ctx),
    );
    assert_digest_changes(
        "penalties",
        base,
        math_list_digest(&items, Style::Text, &params, true, ctx),
    );
    let mut changed_items = items.clone();
    changed_items[0] = atom(Class::Ord, b'z');
    assert_digest_changes(
        "items",
        base,
        math_list_digest(&changed_items, Style::Text, &params, false, ctx),
    );

    let digest = |p: &Parameters| math_list_digest(&items, Style::Text, p, false, ctx);
    let mut p = params;
    p.thin.width += 1;
    assert_digest_changes("params.thin.width", base, digest(&p));
    let mut p = params;
    p.med.stretch += 1;
    assert_digest_changes("params.med.stretch", base, digest(&p));
    let mut p = params;
    p.thick.shrink += 1;
    assert_digest_changes("params.thick.shrink", base, digest(&p));
    let mut p = params;
    p.thin = p.thin.with_stretch_order(prelum_box::Order::Fill);
    assert_digest_changes("params.thin.stretch_order", base, digest(&p));
    let mut p = params;
    p.med = p.med.with_shrink_order(prelum_box::Order::Fil);
    assert_digest_changes("params.med.shrink_order", base, digest(&p));
    let mut p = params;
    p.thin = p.thin.named(b"thinmuskip");
    assert_digest_changes("params.thin.name", base, digest(&p));
    let mut p = params;
    p.script_space += 1;
    assert_digest_changes("params.script_space", base, digest(&p));
    let mut p = params;
    p.null_delimiter_space += 1;
    assert_digest_changes("params.null_delimiter_space", base, digest(&p));
    let mut p = params;
    p.delimiter_factor += 1;
    assert_digest_changes("params.delimiter_factor", base, digest(&p));
    let mut p = params;
    p.delimiter_shortfall += 1;
    assert_digest_changes("params.delimiter_shortfall", base, digest(&p));
    let mut p = params;
    p.rel_penalty += 1;
    assert_digest_changes("params.rel_penalty", base, digest(&p));
    let mut p = params;
    p.bin_op_penalty += 1;
    assert_digest_changes("params.bin_op_penalty", base, digest(&p));
}

#[test]
fn nested_item_fields_change_the_key() {
    let params = Parameters::PLAIN;
    let ctx = context();
    let key = |item: Item| math_list_digest(&[item], Style::Text, &params, false, ctx);

    let mut a = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(0, u32::from(b'a'))));
    let ord = key(Item::Atom(a.clone()));
    a.sub = Some(Script::Char(MathChar::new(0, u32::from(b'1'))));
    assert_digest_changes("atom sub", ord, key(Item::Atom(a.clone())));
    a.sup = Some(Script::List(vec![atom(Class::Ord, b'b')]));
    assert_digest_changes("atom sup", ord, key(Item::Atom(a.clone())));
    a.limits = Limits::Always;
    assert_digest_changes("atom limits", ord, key(Item::Atom(a.clone())));
    a.class = Class::Bin;
    assert_digest_changes("atom class", ord, key(Item::Atom(a)));

    let frac = |bar: Bar| {
        Item::Atom(Atom::new(
            Class::Inner,
            Nucleus::Fraction(Box::new(Fraction::new(
                vec![atom(Class::Ord, b'a')],
                vec![atom(Class::Ord, b'b')],
                bar,
            ))),
        ))
    };
    assert_digest_changes(
        "fraction bar",
        key(frac(Bar::Default)),
        key(frac(Bar::None)),
    );
    assert_digest_changes(
        "nucleus variant",
        key(Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Char(MathChar::new(0, u32::from(b'a'))),
        ))),
        key(Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::List(vec![atom(Class::Ord, b'a')]),
        ))),
    );

    let radical = |index: Option<Vec<Item>>| {
        Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Radical(Radical {
                body: vec![atom(Class::Ord, b'a')],
                index,
                sign: prelum_math::RADICAL,
            }),
        ))
    };
    assert_digest_changes(
        "radical index",
        key(radical(None)),
        key(radical(Some(vec![atom(Class::Ord, b'2')]))),
    );

    let array = |kind: ArrayKind| {
        Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Array(Box::new(MathArray {
                rows: vec![vec![vec![atom(Class::Ord, b'a')]]],
                kind,
            })),
        ))
    };
    assert_digest_changes(
        "array kind",
        key(array(ArrayKind::Matrix)),
        key(array(ArrayKind::Pmatrix)),
    );

    let box_item = |kind: BoxKind, to: Option<Scaled>| {
        Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Box(MathBox {
                body: vec![atom(Class::Ord, b'a')],
                kind,
                to,
            }),
        ))
    };
    assert_digest_changes(
        "box kind",
        key(box_item(BoxKind::Horizontal, None)),
        key(box_item(BoxKind::Vertical, None)),
    );
    assert_digest_changes(
        "box to",
        key(box_item(BoxKind::Horizontal, None)),
        key(box_item(BoxKind::Horizontal, Some(PT))),
    );

    let phantom = |visible: bool| {
        Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Phantom(Phantom {
                body: vec![atom(Class::Ord, b'a')],
                width: true,
                height: true,
                visible,
            }),
        ))
    };
    assert_digest_changes("phantom visible", key(phantom(false)), key(phantom(true)));

    let text = |family: u8| {
        Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Text {
                pieces: vec![TextPiece::Char(b'a'), TextPiece::Space],
                family,
            },
        ))
    };
    assert_digest_changes("text family", key(text(0)), key(text(6)));

    let accent = |fixed: bool| {
        Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Accent {
                accent: MathChar::new(0, 0x5e),
                body: vec![atom(Class::Ord, b'a')],
                bottom: false,
                fixed,
            },
        ))
    };
    assert_digest_changes("accent fixed", key(accent(false)), key(accent(true)));

    let choice = |display: Vec<Item>| Item::Choice {
        display,
        text: Vec::new(),
        script: Vec::new(),
        script_script: Vec::new(),
    };
    assert_digest_changes(
        "choice display",
        key(choice(vec![atom(Class::Ord, b'a')])),
        key(choice(vec![atom(Class::Ord, b'b')])),
    );

    let lhs = key(Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Text {
            pieces: vec![TextPiece::Char(b'a')],
            family: 0,
        },
    )));
    let rhs = key(Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Text {
            pieces: vec![TextPiece::Char(b'b')],
            family: 0,
        },
    )));
    assert_digest_changes("text pieces", lhs, rhs);

    let mut glue = Glue::new(PT, 0, 0);
    let glue_item = |glue: Glue| Item::Glue(glue);
    assert_digest_changes(
        "item glue width",
        key(glue_item(glue)),
        key(glue_item(Glue::new(PT + 1, 0, 0))),
    );
    glue.width += 1;
    assert_digest_changes(
        "item glue width again",
        key(glue_item(Glue::new(PT, 0, 0))),
        key(glue_item(glue)),
    );

    let delimiter = Delimiter::new(MathChar::new(0, 0x28), MathChar::new(3, 0x00));
    assert_digest_changes(
        "middle delimiter",
        key(Item::Middle(delimiter)),
        key(Item::Middle(Delimiter::NULL)),
    );

    let wide = |accent: WideAccentKind| {
        Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::WideAccent {
                accent,
                body: vec![atom(Class::Ord, b'a')],
            },
        ))
    };
    assert_digest_changes(
        "wide accent kind",
        key(wide(WideAccentKind::Check)),
        key(wide(WideAccentKind::Breve)),
    );

    assert_digest_changes("kern item", key(Item::Kern(1)), key(Item::Kern(2)));
    assert_digest_changes("mu kern item", key(Item::MuKern(1)), key(Item::MuKern(2)));
    assert_digest_changes(
        "style item",
        key(Item::Style(Style::Text)),
        key(Item::Style(Style::Script)),
    );
    assert_digest_changes(
        "node item",
        key(Item::Node(prelum_box::Node::kern(1))),
        key(Item::Node(prelum_box::Node::kern(2))),
    );
}

#[test]
fn edited_params_miss_and_match_cold() {
    let fixture = Fixture::new();
    let fonts = fixture.families();
    let items = items();
    let ctx = context();
    let mut p = Parameters::PLAIN;
    let cold_one = mlist_to_hlist_with(&items, Style::Text, &fonts, &p, true);
    p.rel_penalty += 1;
    let cold_two = mlist_to_hlist_with(&items, Style::Text, &fonts, &p, true);
    let mut cache = MathMemo::new(4);
    assert_eq!(
        cache.layout_with_context(&items, Style::Text, &fonts, &Parameters::PLAIN, true, ctx),
        cold_one
    );
    assert_eq!(
        cache.layout_with_context(&items, Style::Text, &fonts, &p, true, ctx),
        cold_two
    );
    let stats = cache.stats();
    assert_eq!(
        (stats.hits, stats.misses, stats.evictions, stats.len),
        (0, 2, 0, 2)
    );
}

#[test]
fn eviction_is_deterministic_lru() {
    let fixture = Fixture::new();
    let fonts = fixture.families();
    let params = Parameters::PLAIN;
    let ctx = context();
    let a_items = item_list(b'a');
    let b_items = item_list(b'b');
    let c_items = item_list(b'c');
    let cold_a = mlist_to_hlist_with(&a_items, Style::Text, &fonts, &params, false);
    let cold_b = mlist_to_hlist_with(&b_items, Style::Text, &fonts, &params, false);
    let cold_c = mlist_to_hlist_with(&c_items, Style::Text, &fonts, &params, false);
    let mut cache = MathMemo::new(2);

    assert_eq!(
        cache.layout_with_context(&a_items, Style::Text, &fonts, &params, false, ctx),
        cold_a
    );
    assert_eq!(
        cache.layout_with_context(&b_items, Style::Text, &fonts, &params, false, ctx),
        cold_b
    );
    assert_eq!(
        cache.layout_with_context(&a_items, Style::Text, &fonts, &params, false, ctx),
        cold_a
    );
    assert_eq!(
        cache.layout_with_context(&c_items, Style::Text, &fonts, &params, false, ctx),
        cold_c
    );
    let stats = cache.stats();
    assert_eq!(
        (stats.hits, stats.misses, stats.evictions, stats.len),
        (1, 3, 1, 2)
    );

    // B was evicted by C; inserting B evicts the least recently used A.
    assert_eq!(
        cache.layout_with_context(&b_items, Style::Text, &fonts, &params, false, ctx),
        cold_b
    );
    let stats = cache.stats();
    assert_eq!(
        (stats.hits, stats.misses, stats.evictions, stats.len),
        (1, 4, 2, 2)
    );
    assert_eq!(
        cache.layout_with_context(&c_items, Style::Text, &fonts, &params, false, ctx),
        cold_c
    );
    let stats = cache.stats();
    assert_eq!((stats.hits, stats.misses, stats.evictions), (2, 4, 2));
}

#[test]
fn warm_batch_matches_cold_and_repeats_hit() {
    let fixture = Fixture::new();
    let fonts = fixture.families();
    let params = Parameters::PLAIN;
    let ctx = context();
    let lists: Vec<Vec<Item>> = (0..12).map(|i| item_list(b'a' + i)).collect();
    let cold: Vec<_> = lists
        .iter()
        .map(|list| mlist_to_hlist_with(list, Style::Text, &fonts, &params, false))
        .collect();
    let mut cache = MathMemo::new(16);
    for _ in 0..2 {
        let warm: Vec<_> = lists
            .iter()
            .map(|list| cache.layout_with_context(list, Style::Text, &fonts, &params, false, ctx))
            .collect();
        assert_eq!(warm, cold);
    }
    let stats = cache.stats();
    assert_eq!(
        (stats.hits, stats.misses, stats.evictions, stats.len),
        (12, 12, 0, 12)
    );
    assert_eq!(stats.hit_rate(), 0.5);

    let mut small = MathMemo::new(3);
    for pass in 0..3 {
        let warm: Vec<_> = lists
            .iter()
            .map(|list| small.layout_with_context(list, Style::Text, &fonts, &params, false, ctx))
            .collect();
        assert_eq!(warm, cold, "pass {pass} with evictions");
    }
    let stats = small.stats();
    assert_eq!((stats.misses, stats.len, stats.capacity), (36, 3, 3));
    assert_eq!(stats.evictions, 33);
}

#[test]
fn default_layout_entry_point_unchanged() {
    let fixture = Fixture::new();
    let fonts = fixture.families();
    let items = items();
    assert_eq!(
        mlist_to_hlist(&items, Style::Text, &fonts, &Parameters::PLAIN),
        mlist_to_hlist_with(&items, Style::Text, &fonts, &Parameters::PLAIN, false)
    );
}

#[test]
fn clear_keeps_counters_and_drops_entries() {
    let fixture = Fixture::new();
    let fonts = fixture.families();
    let items = items();
    let params = Parameters::PLAIN;
    let ctx = context();
    let mut cache = MathMemo::new(2);
    cache.layout_with_context(&items, Style::Text, &fonts, &params, false, ctx);
    cache.layout_with_context(&items, Style::Text, &fonts, &params, false, ctx);
    cache.clear();
    assert!(cache.is_empty());
    let before = cache.stats();
    assert_eq!((before.hits, before.misses, before.len), (1, 1, 0));
    cache.layout_with_context(&items, Style::Text, &fonts, &params, false, ctx);
    let after = cache.stats();
    assert_eq!((after.hits, after.misses, after.insertions), (1, 2, 2));
}
