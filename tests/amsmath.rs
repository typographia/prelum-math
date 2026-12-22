//! Bounded amsmath commands: `\cfrac`, `\xrightarrow`/`\xleftarrow` and
//! `\sideset`.

mod common;

use prelum_box::Node;
use prelum_math::{
    mlist_to_hlist_with, to_mathml, Class, Error, Families, Formula, FractionAlign, Item, Nucleus,
    Parameters, Size, Style,
};

fn parsed(tex: &str) -> Vec<Item> {
    Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec()
}

fn mathml(tex: &str) -> String {
    to_mathml(&parsed(tex), false)
}

fn fraction_align(item: &Item) -> FractionAlign {
    let Item::Atom(atom) = item else {
        panic!("not an atom");
    };
    let Nucleus::List(items) = &atom.nucleus else {
        panic!("a fraction command is wrapped in a group");
    };
    assert!(matches!(items.first(), Some(Item::Style(Style::Display))));
    let Item::Atom(fraction) = &items[1] else {
        panic!("the fraction follows the display style");
    };
    let Nucleus::Fraction(fraction) = &fraction.nucleus else {
        panic!("not a fraction");
    };
    fraction.align
}

fn find_rule(node: &Node) -> Option<i32> {
    match node {
        Node::Rule(rule) => Some(rule.dims.height),
        Node::HList(h) => h.list.iter().find_map(find_rule),
        Node::VList(v) => v.list.iter().find_map(find_rule),
        _ => None,
    }
}

fn find_vlist(node: &Node) -> Option<&prelum_box::VList> {
    match node {
        Node::VList(v) => Some(v),
        Node::HList(h) => h.list.iter().find_map(find_vlist),
        _ => None,
    }
}

fn layout(items: &[Item], style: Style) -> Vec<Node> {
    let symbol = common::font();
    let extension = common::rule_font();
    let mut fonts = Families::new();
    for (size, id) in [(Size::Text, 7), (Size::Script, 8), (Size::ScriptScript, 9)] {
        for family in 0..3 {
            fonts.set(size, family, id, &symbol);
        }
        fonts.set(size, 3, id, &extension);
    }
    mlist_to_hlist_with(items, style, &fonts, &Parameters::PLAIN, false).list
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
fn cfrac_parses_alignment_display_style_and_errors() {
    assert_eq!(
        fraction_align(&parsed(r"\cfrac{a}{b}")[0]),
        FractionAlign::Center
    );
    assert_eq!(
        fraction_align(&parsed(r"\cfrac[l]{a}{b}")[0]),
        FractionAlign::Left
    );
    assert_eq!(
        fraction_align(&parsed(r"\cfrac[c]{a}{b}")[0]),
        FractionAlign::Center
    );
    assert_eq!(
        fraction_align(&parsed(r"\cfrac[r]{a}{b}")[0]),
        FractionAlign::Right
    );
    assert_eq!(
        fraction_align(&parsed(r"\cfrac[]{a}{b}")[0]),
        FractionAlign::Center
    );

    assert!(matches!(
        Formula::parse(r"\cfrac[x]{a}{b}"),
        Err(Error::Unsupported { .. })
    ));
    assert!(matches!(
        Formula::parse(r"\cfrac[l]{a}"),
        Err(Error::MissingArgument { .. })
    ));
    assert!(matches!(
        Formula::parse(r"\cfrac[l{a}{b}"),
        Err(Error::Unclosed { .. })
    ));
}

#[test]
fn cfrac_mathml_and_layout_align_both_halves() {
    let plain = mathml(r"\cfrac{a}{b}");
    assert!(plain.contains("<mfrac>"));
    assert!(!plain.contains("numalign"));

    let left = mathml(r"\cfrac[l]{a}{bbb}");
    assert!(left.contains("numalign=\"left\" denomalign=\"left\""));
    let right = mathml(r"\cfrac[r]{a}{bbb}");
    assert!(right.contains("numalign=\"right\" denomalign=\"right\""));

    // The display style the parser inserted keeps the halves at text size
    // even when the surrounding formula is text style.
    let items = parsed(r"\cfrac[l]{a}{aa}");
    let nodes = layout(&items, Style::Text);
    let v = find_vlist(&nodes[0]).expect("the fraction is a vlist");
    let numerator = v
        .list
        .iter()
        .find_map(|node| match node {
            Node::HList(h) => Some(h),
            _ => None,
        })
        .expect("a numerator");
    let denominator = v
        .list
        .iter()
        .filter_map(|node| match node {
            Node::HList(h) => Some(h),
            _ => None,
        })
        .nth(1)
        .expect("a denominator");
    assert_eq!(numerator.dims.width, denominator.dims.width);
    assert!(matches!(numerator.list.first(), Some(Node::Glyph(_))));
    assert!(matches!(numerator.list.last(), Some(Node::Glue(_))));
    let right_nodes = layout(&parsed(r"\cfrac[r]{a}{aa}"), Style::Text);
    let right_v = find_vlist(&right_nodes[0]).expect("the fraction is a vlist");
    let numerator = right_v
        .list
        .iter()
        .find_map(|node| match node {
            Node::HList(h) => Some(h),
            _ => None,
        })
        .expect("a numerator");
    assert!(matches!(numerator.list.first(), Some(Node::Glue(_))));
    assert!(matches!(numerator.list.get(1), Some(Node::Glyph(_))));
}

#[test]
fn xarrows_parse_optional_labels_scripts_and_errors() {
    for (tex, arrow, above_empty, below_empty) in [
        (
            r"\xrightarrow{a}",
            prelum_math::ArrowAccent::Right,
            false,
            true,
        ),
        (
            r"\xrightarrow[below]{above}",
            prelum_math::ArrowAccent::Right,
            false,
            false,
        ),
        (
            r"\xleftarrow[below]{above}",
            prelum_math::ArrowAccent::Left,
            false,
            false,
        ),
        (
            r"\xrightarrow[]{above}",
            prelum_math::ArrowAccent::Right,
            false,
            true,
        ),
        (
            r"\xrightarrow[below]{}",
            prelum_math::ArrowAccent::Right,
            true,
            false,
        ),
        (
            r"\xrightarrow{}",
            prelum_math::ArrowAccent::Right,
            true,
            true,
        ),
    ] {
        let items = parsed(tex);
        let [Item::Atom(atom)] = items.as_slice() else {
            panic!("{tex}: one atom");
        };
        assert_eq!(atom.class, Class::Rel, "{tex}");
        let Nucleus::XArrow {
            arrow: found,
            above,
            below,
        } = &atom.nucleus
        else {
            panic!("{tex}: an x-arrow");
        };
        assert_eq!(*found, arrow, "{tex}");
        assert_eq!(above.is_empty(), above_empty, "{tex}");
        assert_eq!(below.is_empty(), below_empty, "{tex}");
    }

    let scripted = parsed(r"\xrightarrow{a}_b");
    let [Item::Atom(atom)] = scripted.as_slice() else {
        panic!("one atom");
    };
    assert!(atom.sup.is_none());
    assert!(atom.sub.is_some());

    assert!(matches!(
        Formula::parse(r"\xrightarrow"),
        Err(Error::MissingArgument { .. })
    ));
    assert!(matches!(
        Formula::parse(r"\xrightarrow[below]"),
        Err(Error::MissingArgument { .. })
    ));
    assert!(matches!(
        Formula::parse(r"\xrightarrow[below{a}"),
        Err(Error::Unclosed { .. })
    ));
}

#[test]
fn xarrow_mathml_uses_stretchy_base_arrows_and_labels() {
    let above = mathml(r"\xrightarrow{abc}");
    assert!(above.contains("<mover>"));
    assert!(above.contains("<mo stretchy=\"true\">\u{2192}</mo>"));
    assert!(above.contains("<mi>a</mi>"));

    let both = mathml(r"\xleftarrow[xyz]{abc}");
    assert!(both.contains("<munderover>"));
    assert!(both.contains("<mo stretchy=\"true\">\u{2190}</mo>"));
    // In `munderover` the under label precedes the over label.
    let xyz = both.find("<mi>x</mi>").expect("the below label");
    let abc = both.find("<mi>a</mi>").expect("the above label");
    assert!(xyz < abc);

    let below = mathml(r"\xrightarrow[xyz]{}");
    assert!(below.contains("<munder>"));
    assert!(!below.contains("<mover>"));
    assert!(below.contains("<mi>x</mi>"));

    let bare = mathml(r"\xrightarrow{}");
    assert!(!bare.contains("<mover>"));
    assert!(!bare.contains("<munder>"));
    assert!(bare.contains("<mo stretchy=\"true\">\u{2192}</mo>"));
}

#[test]
fn xarrow_tfm_fallback_draws_a_rule_line() {
    let nodes = layout(&parsed(r"\xrightarrow[aa]{bb}"), Style::Text);
    let rule = find_rule(&nodes[0]).expect("the TFM fallback has a rule");
    assert!(rule > 0);
    let glyphs = glyphs_in(&nodes[0]);
    assert!(glyphs.contains(&97), "the label glyphs are kept");
}

#[test]
fn sideset_parses_mathml_and_layouts_scripts_beside_base() {
    let items = parsed(r"\sideset{^a}{_b}{x}");
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Op);
    let Nucleus::SideSet { pre, post, base } = &atom.nucleus else {
        panic!("a sideset");
    };
    assert!(!pre.is_empty());
    assert!(!post.is_empty());
    assert!(!base.is_empty());

    let empty = parsed(r"\sideset{}{}{}");
    let [Item::Atom(atom)] = empty.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::SideSet { pre, post, base } = &atom.nucleus else {
        panic!("a sideset");
    };
    assert!(pre.is_empty() && post.is_empty() && base.is_empty());

    let unbraced = parsed(r"\sideset{^a}{_b}\sum");
    let [Item::Atom(atom)] = unbraced.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::SideSet { base, .. } = &atom.nucleus else {
        panic!("a sideset");
    };
    assert_eq!(base.len(), 1);

    assert!(matches!(
        Formula::parse(r"\sideset{}{}"),
        Err(Error::MissingArgument { .. })
    ));
    assert!(matches!(
        Formula::parse(r"\sideset{}"),
        Err(Error::MissingArgument { .. })
    ));

    let out = mathml(r"\sideset{^a}{_b}{x}");
    assert!(out.contains("<mmultiscripts>"));
    assert!(out.contains("<mprescripts/>"));
    assert!(out.contains("<none/>"));
    let prime = mathml(r"\sideset{}{'}{x}");
    assert!(prime.contains("<mmultiscripts>"));
    assert!(prime.contains("\u{2032}"));
    let double_prime = parsed(r"\sideset{'}{'}{x}");
    let [Item::Atom(atom)] = double_prime.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::SideSet { pre, post, .. } = &atom.nucleus else {
        panic!("a sideset");
    };
    assert_eq!(pre.len(), 1);
    assert_eq!(post.len(), 1);

    let fallback = mathml(r"\sideset{a}{b}{x}");
    assert!(fallback.contains("<mrow>"));
    assert!(!fallback.contains("<mmultiscripts>"));
    let a = fallback.find("<mi>a</mi>").expect("pre");
    let x = fallback.find("<mi>x</mi>").expect("base");
    let b = fallback.find("<mi>b</mi>").expect("post");
    assert!(a < x && x < b);

    let nodes = layout(&items, Style::Text);
    let glyphs = glyphs_in(&nodes[0]);
    assert_eq!(glyphs, vec![97, 120, 98]);
    let display = layout(&items, Style::Display);
    assert!(glyphs_in(&display[0]).contains(&120));
}
