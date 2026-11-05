//! `mlist_to_hlist`: a math list becomes a horizontal box.
//!
//! Reference: the two passes of `mlist_to_hlist` (tex.web:14256), the
//! bin-to-ord rewrite (tex.web:14356), the spacing string (tex.web:15062),
//! @<Append inter-element spacing@> (tex.web:15073), `math_glue`
//! (tex.web:14098) and @<Create a character node@> (tex.web:14855).
//!
//! The first pass classifies the atoms — a binary operator where none can
//! stand becomes ordinary — and the second walks the list, inserting the
//! space the table asks for and turning every nucleus into nodes.

use prelum_box::{Dimensions, Glue, Glyph, HList, Node, Order, Scaled, Target};

use crate::atom::{Atom, Class, Item, Nucleus};
use crate::fonts::MathFonts;
use crate::style::Style;

/// The three math spacing parameters, in math units.
///
/// They are `\thinmuskip`, `\medmuskip` and `\thickmuskip`; the crate
/// takes them as an argument because they live in the interpreter's eqtb.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Spacing {
    /// `\thinmuskip`.
    pub thin: Glue,
    /// `\medmuskip`.
    pub med: Glue,
    /// `\thickmuskip`.
    pub thick: Glue,
}

impl Spacing {
    /// Plain TeX's values: 3mu, 4mu plus 2mu minus 4mu, 5mu plus 5mu.
    pub const PLAIN: Spacing = Spacing {
        thin: Glue::new(3 * 65536, 0, 0),
        med: Glue::new(4 * 65536, 2 * 65536, 4 * 65536),
        thick: Glue::new(5 * 65536, 5 * 65536, 0),
    };
}

/// The spacing table (tex.web:15062): eight rows of eight digits.
///
/// `0` is no space, `1` a thin space in display and text style only, `2` a
/// thin space in every style, `3` a medium space and `4` a thick space,
/// both display and text only.  `*` is a pair that cannot occur: the first
/// pass has already rewritten the binary operator.
const SPACING: &[u8; 64] = b"0234000122*4000133**3**344*0400400*000000234000111*1111112341011";

/// The digit for the pair of classes `left` and `right`.
fn digit(left: Class, right: Class) -> u8 {
    SPACING[usize::from(left as u8) * 8 + usize::from(right as u8)]
}

/// Turn a math list into a horizontal box in `style`.
///
/// The box is packed naturally: the glue is left as the list wrote it and the
/// caller decides how to set it, exactly as `\hbox{$...$}` does.
#[must_use]
pub fn mlist_to_hlist(
    items: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    spacing: &Spacing,
) -> HList {
    let classes = effective_classes(items);
    let mut list = Vec::new();
    let mut previous: Option<Class> = None;
    let mut next_atom = 0;
    let mut style = style;

    for item in items {
        match item {
            // A style node changes the style and is not put in the list; the
            // class of the atom before it still counts (tex.web:14943).
            Item::Style(new_style) => style = *new_style,
            Item::Atom(atom) => {
                let class = classes[next_atom];
                next_atom += 1;
                if let Some(left) = previous {
                    if let Some(glue) = space_between(left, class, style, fonts, spacing) {
                        list.push(Node::Glue(glue));
                    }
                }
                append_nucleus(&mut list, atom, style, fonts);
                previous = Some(class);
            }
            // Anything that is not an atom is copied through and does not
            // change the class of the previous atom (tex.web:14950).
            Item::MuGlue(glue) => list.push(Node::Glue(math_glue(*glue, cur_mu(style, fonts)))),
            Item::MuKern(kern) => list.push(Node::Kern(mu_mult(*kern, cur_mu(style, fonts)))),
            Item::Kern(kern) => list.push(Node::Kern(*kern)),
            Item::Penalty(value) => list.push(Node::Penalty(*value)),
            Item::Group { items, .. } => {
                let class = classes[next_atom];
                next_atom += 1;
                if let Some(left) = previous {
                    if let Some(glue) = space_between(left, class, style, fonts, spacing) {
                        list.push(Node::Glue(glue));
                    }
                }
                list.push(Node::HList(mlist_to_hlist(items, style, fonts, spacing)));
                previous = Some(class);
            }
        }
    }

    HList::packed(list, Target::Natural)
}

/// The class each atom ends up with after the first pass.
///
/// Two rewrites: a binary operator that cannot stand where it is becomes
/// ordinary (tex.web:14357), and one that is followed by a relation, a
/// closing delimiter or punctuation becomes ordinary too (tex.web:14374).
fn effective_classes(items: &[Item]) -> Vec<Class> {
    let mut classes: Vec<Class> = items
        .iter()
        .filter_map(|item| match item {
            Item::Atom(atom) => Some(atom.class),
            Item::Group { class, .. } => Some(*class),
            _ => None,
        })
        .collect();

    // r_type starts as op_noad, so a formula that begins with a binary
    // operator treats it as ordinary.
    let mut previous = Class::Op;
    for i in 0..classes.len() {
        let mut class = classes[i];
        if class == Class::Bin
            && matches!(
                previous,
                Class::Bin | Class::Op | Class::Rel | Class::Open | Class::Punct
            )
        {
            class = Class::Ord;
            classes[i] = class;
        }
        if matches!(class, Class::Rel | Class::Close | Class::Punct)
            && previous == Class::Bin
            && i > 0
        {
            classes[i - 1] = Class::Ord;
        }
        previous = class;
    }
    classes
}

/// The glue between two atoms, if the table asks for one.
fn space_between(
    left: Class,
    right: Class,
    style: Style,
    fonts: &impl MathFonts,
    spacing: &Spacing,
) -> Option<Glue> {
    let conditional = !style.is_script_or_smaller();
    let glue = match digit(left, right) {
        b'1' if conditional => spacing.thin.named(b"thinmuskip"),
        b'2' => spacing.thin.named(b"thinmuskip"),
        b'3' if conditional => spacing.med.named(b"medmuskip"),
        b'4' if conditional => spacing.thick.named(b"thickmuskip"),
        _ => return None,
    };
    Some(math_glue(glue, cur_mu(style, fonts)))
}

/// Append the nodes of an atom's nucleus.
fn append_nucleus(list: &mut Vec<Node>, atom: &Atom, style: Style, fonts: &impl MathFonts) {
    match &atom.nucleus {
        Nucleus::Empty => {}
        Nucleus::Node(node) => list.push(node.clone()),
        Nucleus::Char(ch) => {
            let Some((id, tfm)) = fonts.font(style.size(), ch.family) else {
                return;
            };
            let Ok(code) = u16::try_from(ch.ch) else {
                return;
            };
            let Some(info) = tfm.char_info(code) else {
                return;
            };
            list.push(Node::Glyph(Glyph::new(
                id,
                ch.ch,
                Dimensions::new(info.width, info.height, info.depth),
            )));
            // The italic correction is a kern after the character.  TeX also
            // uses it to move a subscript, which this slice does not have.
            if info.italic != 0 {
                list.push(Node::Kern(info.italic));
            }
        }
    }
}

/// `cur_mu` (tex.web:13864): one math unit, in scaled points.
///
/// `x_over_n(math_quad(cur_size),18)`, where the quad is fontdimen 7 of the
/// symbol font — family 2 — at the current size.  A slot that holds the null
/// font has no parameters, so the unit is zero, as it is in TeX.
fn cur_mu(style: Style, fonts: &impl MathFonts) -> Scaled {
    let quad = fonts
        .font(style.size(), 2)
        .and_then(|(_, tfm)| tfm.param(6))
        .unwrap_or(0);
    quad / 18
}

/// `math_glue` (tex.web:14098): a glue in math units becomes scaled points.
fn math_glue(glue: Glue, mu: Scaled) -> Glue {
    let mut out = Glue {
        width: mu_mult(glue.width, mu),
        ..glue
    };
    if glue.stretch_order == Order::Normal {
        out.stretch = mu_mult(glue.stretch, mu);
    }
    if glue.shrink_order == Order::Normal {
        out.shrink = mu_mult(glue.shrink, mu);
    }
    out
}

/// `mu_mult(#)==nx_plus_y(n,#,xn_over_d(#,f,@'200000))` (tex.web:14091).
///
/// The multiplication is split into a whole part and a fraction of 65536 so
/// that WEB stays inside 32 bits; i64 makes the split unnecessary but not the
/// rounding.
fn mu_mult(value: Scaled, mu: Scaled) -> Scaled {
    let mut whole = mu / 65536;
    let mut fraction = mu % 65536;
    if fraction < 0 {
        whole -= 1;
        fraction += 65536;
    }
    let scaled = i64::from(whole) * i64::from(value) + xn_over_d(value, fraction, 65536);
    i32::try_from(scaled).unwrap_or(Scaled::MAX)
}

/// `xn_over_d` (tex.web:2299): `x*n/d`, rounded to the nearest integer.
///
/// WEB rounds a positive product down on an exact half and a negative one
/// away from zero, which is the same rule for both signs: round half toward
/// minus infinity.
fn xn_over_d(x: Scaled, n: Scaled, d: Scaled) -> i64 {
    let product = i64::from(x) * i64::from(n);
    let divisor = i64::from(d);
    let magnitude = product.abs();
    let mut quotient = magnitude / divisor;
    if 2 * (magnitude % divisor) > divisor || (product < 0 && 2 * (magnitude % divisor) == divisor)
    {
        quotient += 1;
    }
    if product < 0 {
        -quotient
    } else {
        quotient
    }
}
