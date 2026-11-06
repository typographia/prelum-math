//! `mlist_to_hlist`: a math list becomes a horizontal box.
//!
//! Reference: the two passes of `mlist_to_hlist` (tex.web:14256), the
//! bin-to-ord rewrite (tex.web:14356), the spacing string (tex.web:15062),
//! @<Append inter-element spacing@> (tex.web:15073), `math_glue`
//! (tex.web:14098), @<Create a character node@> (tex.web:14855),
//! `make_scripts` (tex.web:14883) and `make_left_right` (tex.web:15017).
//!
//! The first pass classifies the atoms — a binary operator where none can
//! stand becomes ordinary — and the second walks the list, inserting the
//! space the table asks for and turning every nucleus into nodes.

use prelum_box::{
    Dimensions, Glue, Glyph, HList, Node, Order, Rule, Scaled, Target, VList, MAX_DIMEN,
};

use crate::atom::{Atom, Bar, Class, Fraction, Item, LeftRight, Nucleus, Script};
use crate::delim::var_delimiter;
use crate::fonts::MathFonts;
use crate::style::{Size, Style};

/// The parameters a formula reads from the interpreter's eqtb.
///
/// They are the three math skips, `\scriptspace` and the two delimiter
/// parameters; everything else the conversion needs is a font parameter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Parameters {
    /// `\thinmuskip`.
    pub thin: Glue,
    /// `\medmuskip`.
    pub med: Glue,
    /// `\thickmuskip`.
    pub thick: Glue,
    /// `\scriptspace`: the space added after a subscript or superscript.
    pub script_space: Scaled,
    /// `\nulldelimiterspace`: the width a missing delimiter takes.
    pub null_delimiter_space: Scaled,
    /// `\delimiterfactor`: the thousandths of the distance from the axis
    /// that a variable delimiter must span (tex.web:4938).
    pub delimiter_factor: i32,
    /// `\delimitershortfall`: how much of that distance a delimiter may
    /// leave uncovered (tex.web:5312).
    pub delimiter_shortfall: Scaled,
}

impl Parameters {
    /// Plain TeX's values: 3mu, 4mu plus 2mu minus 4mu, 5mu plus 5mu, half a
    /// point of script space, a factor of 901 and a shortfall of 5pt.
    pub const PLAIN: Parameters = Parameters {
        thin: Glue::new(3 * 65536, 0, 0),
        med: Glue::new(4 * 65536, 2 * 65536, 4 * 65536),
        thick: Glue::new(5 * 65536, 5 * 65536, 0),
        script_space: 32768,
        null_delimiter_space: 78_643,
        delimiter_factor: 901,
        delimiter_shortfall: 5 * 65536,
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
    params: &Parameters,
) -> HList {
    mlist_to_hlist_measured(items, style, fonts, params).0
}

/// The same, and the tallest height and deepest depth of any atom in the
/// list, which is what a `\left`/`\right` pair is sized from
/// (tex.web:14278, tex.web:15017).
///
/// TeX records `max_h` and `max_d` while the first pass turns each noad into
/// its `new_hlist`, so the numbers cover the atoms of this list and nothing
/// else: the two delimiter noads of a pair are in the body's own list and do
/// not contribute.
fn mlist_to_hlist_measured(
    items: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> (HList, Scaled, Scaled) {
    let classes = effective_classes(items);
    let mut list = Vec::new();
    let mut previous: Option<Class> = None;
    let mut next_atom = 0;
    let mut style = style;
    let mut max_h = 0;
    let mut max_d = 0;

    for item in items {
        match item {
            // A style node changes the style and is not put in the list; the
            // class of the atom before it still counts (tex.web:14943).
            Item::Style(new_style) => style = *new_style,
            Item::Atom(atom) => {
                let class = classes[next_atom];
                next_atom += 1;
                if let Some(left) = previous {
                    if let Some(glue) = space_between(left, class, style, fonts, params) {
                        list.push(Node::Glue(glue));
                    }
                }
                let start = list.len();
                let delta = append_nucleus(&mut list, atom, style, fonts, params);
                if atom.has_scripts() {
                    make_scripts(&mut list, start, atom, delta, style, fonts, params);
                }
                let dims = HList::natural(&list[start..]);
                max_h = max_h.max(dims.height);
                max_d = max_d.max(dims.depth);
                previous = Some(class);
            }
            // Anything that is not an atom is copied through and does not
            // change the class of the previous atom (tex.web:14950).
            Item::MuGlue(glue) => list.push(Node::Glue(math_glue(*glue, cur_mu(style, fonts)))),
            Item::MuKern(kern) => list.push(Node::Kern(mu_mult(*kern, cur_mu(style, fonts)))),
            Item::Kern(kern) => list.push(Node::Kern(*kern)),
            Item::Penalty(value) => list.push(Node::Penalty(*value)),
        }
    }

    (HList::packed(list, Target::Natural), max_h, max_d)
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
    params: &Parameters,
) -> Option<Glue> {
    let conditional = !style.is_script_or_smaller();
    let glue = match digit(left, right) {
        b'1' if conditional => params.thin.named(b"thinmuskip"),
        b'2' => params.thin.named(b"thinmuskip"),
        b'3' if conditional => params.med.named(b"medmuskip"),
        b'4' if conditional => params.thick.named(b"thickmuskip"),
        _ => return None,
    };
    Some(math_glue(glue, cur_mu(style, fonts)))
}

/// Append the nodes of an atom's nucleus and return the italic correction.
///
/// TeX keeps the correction for the scripts when there is a subscript
/// (tex.web:14856): the kern is only put in the list when the subscript is
/// absent, because a superscript must clear the subscript by the correction
/// rather than follow the character by it.
fn append_nucleus(
    list: &mut Vec<Node>,
    atom: &Atom,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Scaled {
    match &atom.nucleus {
        Nucleus::Empty => 0,
        Nucleus::Node(node) => {
            list.push(node.clone());
            0
        }
        Nucleus::List(items) => {
            list.push(Node::HList(mlist_to_hlist(items, style, fonts, params)));
            0
        }
        Nucleus::Fraction(fraction) => {
            list.push(make_fraction(fraction, style, fonts, params));
            0
        }
        Nucleus::Radical(body) => {
            list.push(make_radical(body, style, fonts, params));
            0
        }
        Nucleus::LeftRight(pair) => {
            list.push(make_left_right(pair, style, fonts, params));
            0
        }
        Nucleus::Char(ch) => {
            let Some((id, tfm)) = fonts.font(style.size(), ch.family) else {
                return 0;
            };
            let Ok(code) = u16::try_from(ch.ch) else {
                return 0;
            };
            let Some(info) = tfm.char_info(code) else {
                return 0;
            };
            list.push(Node::Glyph(Glyph::new(
                id,
                ch.ch,
                Dimensions::new(info.width, info.height, info.depth),
            )));
            if atom.sub.is_none() && info.italic != 0 {
                list.push(Node::Kern(info.italic));
                0
            } else {
                info.italic
            }
        }
    }
}

/// `make_scripts` (tex.web:14883): attach the sub- and superscript of `atom`
/// to the nodes it just put in `list`, which start at `start`.
///
/// The script boxes are set at the script styles and shifted so that they
/// clear the nucleus, each other, and the baseline.
fn make_scripts(
    list: &mut Vec<Node>,
    start: usize,
    atom: &Atom,
    delta: Scaled,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) {
    let body = list.split_off(start);

    // The nucleus gives a minimum shift: a large box pushes its scripts out
    // by its own height and depth (tex.web:14892).  A lone character gives
    // none; the parameters decide.
    let (mut shift_up, mut shift_down) = if is_character(&body) {
        (0, 0)
    } else {
        let dims = HList::natural(&body);
        let size = if style.code() < Style::Script.code() {
            Size::Script
        } else {
            Size::ScriptScript
        };
        (
            dims.height - symbol_param(fonts, size, SUP_DROP),
            dims.depth + symbol_param(fonts, size, SUB_DROP),
        )
    };

    let boxed = match (&atom.sub, &atom.sup) {
        (Some(sub), None) => {
            // The top of a subscript must not rise above four fifths of the
            // x-height (tex.web:14919).
            let mut x = clean_box(sub, style.sub(), fonts, params);
            x.dims.width += params.script_space;
            shift_down = shift_down.max(symbol_param(fonts, style.size(), SUB1));
            let clearance =
                x.dims.height - (symbol_param(fonts, style.size(), X_HEIGHT) * 4).abs() / 5;
            shift_down = shift_down.max(clearance);
            x.shift = shift_down;
            Node::HList(x)
        }
        (None, Some(sup)) => {
            // The bottom of a superscript must not fall below a quarter of
            // the x-height (tex.web:14928).
            let mut x = clean_box(sup, style.sup(), fonts, params);
            x.dims.width += params.script_space;
            let clearance = if style.is_cramped() {
                symbol_param(fonts, style.size(), SUP3)
            } else if style.code() < Style::Text.code() {
                symbol_param(fonts, style.size(), SUP1)
            } else {
                symbol_param(fonts, style.size(), SUP2)
            };
            shift_up = shift_up.max(clearance);
            let x_height = symbol_param(fonts, style.size(), X_HEIGHT);
            shift_up = shift_up.max(x.dims.depth + x_height.abs() / 4);
            x.shift = -shift_up;
            Node::HList(x)
        }
        (Some(sub), Some(sup)) => {
            // The two scripts must clear each other by four rule thicknesses;
            // if they do not, the subscript moves down and both move up
            // (tex.web:14945).
            let mut x = clean_box(sup, style.sup(), fonts, params);
            let mut y = clean_box(sub, style.sub(), fonts, params);
            x.dims.width += params.script_space;
            y.dims.width += params.script_space;
            shift_down = shift_down.max(symbol_param(fonts, style.size(), SUB2));
            let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
            let mut clearance =
                4 * rule - ((shift_up - x.dims.depth) - (y.dims.height - shift_down));
            if clearance > 0 {
                shift_down += clearance;
                let x_height = symbol_param(fonts, style.size(), X_HEIGHT);
                clearance = (x_height * 4).abs() / 5 - (shift_up - x.dims.depth);
                if clearance > 0 {
                    shift_up += clearance;
                    shift_down -= clearance;
                }
            }
            // The superscript sits `delta` to the right of the subscript,
            // which is the character's italic correction (tex.web:14956).
            x.shift = delta;
            let gap = (shift_up - x.dims.depth) - (y.dims.height - shift_down);
            let stack = vec![Node::HList(x), Node::Kern(gap), Node::HList(y)];
            let mut v = VList::packed(stack, Target::Natural, MAX_DIMEN);
            v.shift = shift_down;
            Node::VList(v)
        }
        (None, None) => unreachable!("make_scripts is only called with a script"),
    };

    list.extend(body);
    list.push(boxed);
}

/// `make_fraction` (tex.web:14583): the two halves, the rule between them and
/// the shifts that keep them off the axis.
///
/// The result is a vlist the caller places like any other box.  Delimiters
/// around a fraction (`\overwithdelims`) are not here: they need the
/// delimiter slice.
fn make_fraction(
    fraction: &Fraction,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
    let thickness = match fraction.bar {
        Bar::Default => rule,
        Bar::None => 0,
        Bar::Thickness(value) => value,
    };
    let display = style.code() < Style::Text.code();

    // Both halves are set at their own styles and made equally wide, so the
    // rule spans the wider one (tex.web:14600).
    let mut x = clean_box_items(&fraction.numerator, style.num(), fonts, params);
    let mut z = clean_box_items(&fraction.denominator, style.denom(), fonts, params);
    if x.dims.width < z.dims.width {
        x = rebox(x, z.dims.width);
    } else {
        z = rebox(z, x.dims.width);
    }

    let mut shift_up = if display {
        symbol_param(fonts, style.size(), NUM1)
    } else if thickness != 0 {
        symbol_param(fonts, style.size(), NUM2)
    } else {
        symbol_param(fonts, style.size(), NUM3)
    };
    let mut shift_down = if display {
        symbol_param(fonts, style.size(), DENOM1)
    } else {
        symbol_param(fonts, style.size(), DENOM2)
    };

    let axis = symbol_param(fonts, style.size(), AXIS_HEIGHT);
    if thickness == 0 {
        // No line: the halves must clear each other by seven rule
        // thicknesses in display style and three otherwise.
        let clearance = if display { 7 * rule } else { 3 * rule };
        let delta = (clearance - ((shift_up - x.dims.depth) - (z.dims.height - shift_down))) / 2;
        if delta > 0 {
            shift_up += delta;
            shift_down += delta;
        }
    } else {
        // A line of thickness t: the clearance depends on t, and the halves
        // sit half a thickness away from the axis (tex.web:14627).
        let clearance = if display { 3 * thickness } else { thickness };
        let delta = thickness / 2;
        let above = clearance - ((shift_up - x.dims.depth) - (axis + delta));
        let below = clearance - ((axis - delta) - (z.dims.height - shift_down));
        if above > 0 {
            shift_up += above;
        }
        if below > 0 {
            shift_down += below;
        }
    }

    let width = x.dims.width;
    let height = shift_up + x.dims.height;
    let depth = z.dims.depth + shift_down;
    let stack = if thickness == 0 {
        let gap = (shift_up - x.dims.depth) - (z.dims.height - shift_down);
        vec![Node::HList(x), Node::Kern(gap), Node::HList(z)]
    } else {
        let above = (shift_up - x.dims.depth) - (axis + thickness / 2);
        let below = (axis - thickness / 2) - (z.dims.height - shift_down);
        vec![
            Node::HList(x),
            Node::Kern(above),
            Node::Rule(Rule::new(width, thickness, 0)),
            Node::Kern(below),
            Node::HList(z),
        ]
    };
    let mut v = VList::packed(stack, Target::Natural, MAX_DIMEN);
    // The vlist's own dimensions are the ones make_fraction states, not the
    // ones vpack would compute from the stack.
    v.dims = Dimensions::new(width, height, depth);
    Node::VList(v)
}

/// `make_radical` (tex.web:14476): the body under a radical sign, with the
/// rule across its top.
///
/// The clearance is a rule thickness plus a quarter of the x-height in
/// display style and three quarters of a rule thickness otherwise.  The sign
/// is chosen for the body's height plus that clearance, and the rule is as
/// thick as the sign is tall, which is how the two line up.
fn make_radical(body: &[Item], style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
    let mut x = clean_box_items(body, style.cramped(), fonts, params);
    let x_height = symbol_param(fonts, style.size(), X_HEIGHT);
    let mut clearance = if style.code() < Style::Text.code() {
        rule + (x_height * 4).abs() / 4
    } else {
        rule * 3 / 4
    };
    let mut sign = crate::delim::var_delimiter(
        crate::delim::RADICAL,
        style,
        x.dims.height + x.dims.depth + clearance + rule,
        fonts,
        params,
    );
    let delta = sign.dims.depth - (x.dims.height + x.dims.depth + clearance);
    if delta > 0 {
        clearance += delta / 2;
    }
    sign.shift = -(x.dims.height + clearance);
    let over = overbar(&mut x, clearance, sign.dims.height);
    let packed = HList::packed(vec![Node::HList(sign), over], Target::Natural);
    Node::HList(packed)
}

/// `make_left_right` (tex.web:15017): the two delimiters of a
/// `\left...\right` pair, sized to span the body and centered on the axis.
///
/// The body is a math list of its own, so its tallest and deepest atoms are
/// measured first.  The distance from the axis to the farther edge is what
/// both delimiters must cover; `\delimiterfactor` says how many thousandths
/// of it are required and `\delimitershortfall` how much may be left over,
/// whichever asks for more.
fn make_left_right(
    pair: &LeftRight,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let (body, max_h, max_d) = mlist_to_hlist_measured(&pair.body, style, fonts, params);

    let axis = symbol_param(fonts, style.size(), AXIS_HEIGHT);
    let below = max_d + axis;
    let above = max_h - axis;
    let distance = below.max(above);
    let mut delta = (distance / 500).saturating_mul(params.delimiter_factor);
    let least = distance
        .saturating_mul(2)
        .saturating_sub(params.delimiter_shortfall);
    if delta < least {
        delta = least;
    }

    let left = var_delimiter(pair.left, style, delta, fonts, params);
    let right = var_delimiter(pair.right, style, delta, fonts, params);
    let list = vec![Node::HList(left), Node::HList(body), Node::HList(right)];
    Node::HList(HList::packed(list, Target::Natural))
}

/// `overbar` (tex.web:13884): a rule over a box, with a kern of clearance
/// under it and a thickness of space above it.
fn overbar(body: &mut HList, clearance: Scaled, thickness: Scaled) -> Node {
    let width = body.dims.width;
    let list = vec![
        Node::Kern(thickness),
        Node::Rule(Rule::new(width, thickness, 0)),
        Node::Kern(clearance),
        Node::HList(body.clone()),
    ];
    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    v.dims.width = width;
    Node::VList(v)
}

/// `rebox` (tex.web:14072): a box widened or narrowed to `width`.
fn rebox(mut boxed: HList, width: Scaled) -> HList {
    if boxed.dims.width == width {
        return boxed;
    }
    let dims = boxed.dims;
    boxed = HList::packed(boxed.list, Target::To(width));
    boxed.dims.height = dims.height;
    boxed.dims.depth = dims.depth;
    boxed
}

/// `clean_box` for a list, which is what a fraction's halves are.
fn clean_box_items(
    items: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> HList {
    mlist_to_hlist(items, style, fonts, params)
}

/// `clean_box` (tex.web:14173): a script field set at `style`, with no shift.
fn clean_box(field: &Script, style: Style, fonts: &impl MathFonts, params: &Parameters) -> HList {
    match field {
        Script::Char(ch) => {
            let atom = Atom::new(Class::Ord, Nucleus::Char(*ch));
            mlist_to_hlist(&[Item::Atom(atom)], style, fonts, params)
        }
        Script::List(items) => mlist_to_hlist(items, style, fonts, params),
    }
}

/// Whether the nodes of a nucleus are a single character, which is what
/// `is_char_node(p)` asks (tex.web:14887).
fn is_character(nodes: &[Node]) -> bool {
    matches!(nodes, [Node::Glyph(_)])
}

// The symbol font's parameters, by the number tex.web gives them; the
// macro `mathsy(n)` reads fontdimen n, and `Tfm::param` counts from zero.
const X_HEIGHT: usize = 4; // mathsy(5)
const NUM1: usize = 7; // mathsy(8)
const NUM2: usize = 8; // mathsy(9)
const NUM3: usize = 9; // mathsy(10)
const DENOM1: usize = 10; // mathsy(11)
const DENOM2: usize = 11; // mathsy(12)
const SUP1: usize = 12; // mathsy(13)
const SUP2: usize = 13; // mathsy(14)
const SUP3: usize = 14; // mathsy(15)
const SUB1: usize = 15; // mathsy(16)
const SUB2: usize = 16; // mathsy(17)
const SUP_DROP: usize = 17; // mathsy(18)
const SUB_DROP: usize = 18; // mathsy(19)
const RULE_THICKNESS: usize = 7; // mathex(8)
pub(crate) const AXIS_HEIGHT: usize = 21; // mathsy(22)

/// A math-symbol parameter: family two at `size` (tex.web:13816).
pub(crate) fn symbol_param(fonts: &impl MathFonts, size: Size, index: usize) -> Scaled {
    fonts
        .font(size, 2)
        .and_then(|(_, tfm)| tfm.param(index))
        .unwrap_or(0)
}

/// A math-extension parameter: family three at the current size
/// (tex.web:13841).
pub(crate) fn extension_param(fonts: &impl MathFonts, size: Size, index: usize) -> Scaled {
    fonts
        .font(size, 3)
        .and_then(|(_, tfm)| tfm.param(index))
        .unwrap_or(0)
}

/// `cur_mu` (tex.web:13864): one math unit, in scaled points.
///
/// `x_over_n(math_quad(cur_size),18)`, where the quad is fontdimen 7 of the
/// symbol font — family 2 — at the current size.  A slot that holds the null
/// font has no parameters, so the unit is zero, as it is in TeX.
fn cur_mu(style: Style, fonts: &impl MathFonts) -> Scaled {
    symbol_param(fonts, style.size(), 6) / 18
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
