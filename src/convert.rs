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
use prelum_font::{Metrics, Piece};
use prelum_font_tfm::Tag;

use crate::atom::{
    Atom, Bar, BoxKind, CancelKind, Class, ColumnAlign, Fraction, Item, LeftRight, Limits,
    MathArray, MathBox, MathChar, Nucleus, Phantom, Radical, Script, TextPiece,
};
use crate::delim::{char_box, var_delimiter, Delimiter};
use crate::fonts::{Lost, LostChar, MathFonts};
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
    /// `\relpenalty`: the penalty after a relation in a paragraph
    /// (tex.web:15092).
    pub rel_penalty: i32,
    /// `\binoppenalty`: the same after a binary operator.
    pub bin_op_penalty: i32,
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
        rel_penalty: 500,
        bin_op_penalty: 700,
    };
}

/// `inf_penalty` (tex.web:4969): a penalty this large is not appended.
const INF_PENALTY: i32 = 10_000;

/// The spacing table (tex.web:15062): eight rows of eight digits.
///
/// `0` is no space, `1` a thin space in display and text style only, `2` a
/// thin space in every style, `3` a medium space and `4` a thick space,
/// both display and text only.  `*` is a pair that cannot occur: the first
/// pass has already rewritten the binary operator.
const SPACING: &[u8; 64] = b"0234000122*4000133**3**344*0400400*000000234000111*1111112341011";

/// The field `fetch` would complain about.
fn lost_char(ch: MathChar, style: Style) -> LostChar {
    LostChar {
        size: style.size(),
        family: ch.family,
        ch: ch.ch as u8,
    }
}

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
    mlist_to_hlist_with(items, style, fonts, params, false)
}

/// The same, saying whether relation and binary-operator penalties belong in
/// the list.  A paragraph's inline formula gets them (`mlist_penalties` is
/// `mode>0` in `Finish math in text`, tex.web:22463); a formula in a box and
/// a nested conversion do not.
#[must_use]
pub fn mlist_to_hlist_with(
    items: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
    penalties: bool,
) -> HList {
    mlist_to_hlist_measured(items, style, fonts, params, penalties).0
}

/// A nested conversion: an operator's limits, a fraction, a script, an
/// array cell.  TeX clears `mlist_penalties` before each recursive call
/// (tex.web:14849), so none of these carries a line-breaking penalty.
fn nested(items: &[Item], style: Style, fonts: &impl MathFonts, params: &Parameters) -> HList {
    mlist_to_hlist_measured(items, style, fonts, params, false).0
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
    penalties: bool,
) -> (HList, Scaled, Scaled) {
    // A ligature can merge two atoms or put one between them, so the list is
    // rewritten before anything is measured or placed (tex.web:14759).
    let mut items = items.to_vec();
    expand_choices(&mut items, style);
    ligate(&mut items, style, fonts);
    let items = items.as_slice();

    let classes = effective_classes(items);
    let mut list = Vec::new();
    let mut previous: Option<Class> = None;
    let mut next_atom = 0;
    // A style node changes `style` for the atoms after it, but the delta of
    // a `\left`/`\right` pair is computed from the style the list started
    // in (tex.web:15017).
    let list_style = style;
    let mut style = style;
    let mut max_h = 0;
    let mut max_d = 0;
    // A `\middle` is not a noad, so it does not contribute to max_h/max_d;
    // its position in the list is recorded and the delimiter is put there
    // once the size is known.
    let mut middles: Vec<(usize, Delimiter)> = Vec::new();
    // `\nonscript` suppresses the glue or kern immediately after it in
    // script styles (tex.web:14391).
    let mut suppress_next = false;

    for (index, item) in items.iter().enumerate() {
        if suppress_next {
            suppress_next = false;
            if matches!(
                item,
                Item::MuGlue(_) | Item::MuKern(_) | Item::Kern(_) | Item::Glue(_)
            ) {
                continue;
            }
        }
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
                let delta;
                let mut scripts = atom.has_scripts();
                if atom.class == Class::Op {
                    let op = make_op(atom, style, fonts, params);
                    list.extend(op.nodes);
                    delta = op.delta;
                    // With the limits above and below, the scripts are
                    // already in the box and `make_scripts` must not touch
                    // them (tex.web:14416).
                    scripts &= !op.limits;
                } else if matches!(atom.nucleus, Nucleus::Accent { .. }) {
                    let (nodes, consumed) = make_accent(atom, style, fonts, params);
                    list.extend(nodes);
                    delta = 0;
                    // An accent over a single character takes the scripts
                    // into its own box (tex.web:14568).
                    scripts &= !consumed;
                } else {
                    delta = append_nucleus(
                        &mut list,
                        atom,
                        style,
                        fonts,
                        params,
                        is_math_text_char(items, index),
                    );
                }
                if scripts {
                    make_scripts(&mut list, start, atom, delta, style, fonts, params);
                }
                let dims = HList::natural(&list[start..]);
                max_h = max_h.max(dims.height);
                max_d = max_d.max(dims.depth);
                previous = Some(class);
                // `Append any new_hlist entries for q, and any appropriate
                // penalties` (tex.web:15092): a relation or a binary
                // operator is followed by its penalty, unless the item
                // after it is a penalty or another relation.  The penalty
                // comes before the next pair's spacing, which is why it is
                // appended here and not with the nucleus.
                if penalties {
                    let pen = match class {
                        Class::Rel => params.rel_penalty,
                        Class::Bin => params.bin_op_penalty,
                        _ => INF_PENALTY,
                    };
                    let next_is_relation = items.get(index + 1).is_some_and(|next| {
                        matches!(next, Item::Atom(_)) && classes[next_atom] == Class::Rel
                    });
                    let blocked = items.get(index + 1).is_none()
                        || matches!(items.get(index + 1), Some(Item::Penalty(_)))
                        || next_is_relation;
                    if pen < INF_PENALTY && !blocked {
                        list.push(Node::Penalty(pen));
                    }
                }
            }
            // Anything that is not an atom is copied through and does not
            // change the class of the previous atom (tex.web:14950).
            Item::MuGlue(glue) => list.push(Node::Glue(math_glue(*glue, cur_mu(style, fonts)))),
            Item::Glue(glue) => list.push(Node::Glue(*glue)),
            Item::Leaders(leaders) => list.push(Node::Leaders(leaders.clone())),
            Item::MuKern(kern) => list.push(Node::Kern(mu_mult(*kern, cur_mu(style, fonts)))),
            Item::Kern(kern) => list.push(Node::Kern(*kern)),
            Item::NonScript => {
                // The node itself is zero-width; only its effect on the
                // following glue or kern matters (tex.web:14405).
                suppress_next = style.is_script_or_smaller();
            }
            // A choice was expanded into its chosen branch before the loop.
            Item::Choice { .. } => unreachable!("choices are expanded first"),
            // e-TeX makes `\middle` a right noad with the middle subtype
            // (etex.ch:2612), so it spaces like a Close atom and takes no
            // part in the measurement the delimiter size comes from.  The
            // delimiter goes in now as a placeholder and is replaced once
            // that size is known.
            Item::Middle(delimiter) => {
                if let Some(left) = previous {
                    if let Some(glue) = space_between(left, Class::Close, style, fonts, params) {
                        list.push(Node::Glue(glue));
                    }
                }
                middles.push((list.len(), *delimiter));
                list.push(Node::HList(HList::packed(Vec::new(), Target::Natural)));
                previous = Some(Class::Close);
            }
            Item::Penalty(value) => list.push(Node::Penalty(*value)),
            // A rule node is copied through; its dimensions count towards
            // max_h/max_d just as a noad's do (tex.web:14360), and it leaves
            // the class of the preceding atom alone (tex.web:14950).
            Item::Node(node) => {
                list.push(node.clone());
                let dims = node.dims();
                max_h = max_h.max(dims.height);
                max_d = max_d.max(dims.depth);
            }
        }
    }

    if !middles.is_empty() {
        // The `\middle` delimiter is sized by the same `make_left_right`
        // delta as the pair around it, and replaces the placeholder the loop
        // left in the list so the spacing around it stays where it was.
        let delta = delimiter_delta(max_h, max_d, list_style, fonts, params);
        for (at, delimiter) in middles {
            list[at] = var_delimiter(delimiter, style, delta, fonts, params);
        }
    }

    (HList::packed(list, Target::Natural), max_h, max_d)
}

/// `choice_node` in the first pass (tex.web:14371): replace a `\mathchoice`
/// with the branch of the current style, and leave the other three out.
///
/// TeX also turns the node into a style node whose subtype is the current
/// style, which changes nothing for the list that follows.  The chosen
/// branch is spliced in place, so a style command inside it applies to the
/// rest of the list.
fn expand_choices(items: &mut Vec<Item>, style: Style) {
    let mut style = style;
    let mut at = 0;
    // A choice whose chosen branch is itself would never finish.
    let mut guard = 0;
    while at < items.len() {
        guard += 1;
        if guard > 4096 {
            return;
        }
        match &items[at] {
            Item::Style(new_style) => {
                style = *new_style;
                at += 1;
            }
            Item::Choice {
                display,
                text,
                script,
                script_script,
            } => {
                let chosen = match style.code() / 2 {
                    0 => display,
                    1 => text,
                    2 => script,
                    _ => script_script,
                }
                .clone();
                items.splice(at..at + 1, chosen);
                // Stay here: the inserted items may hold styles or choices.
            }
            _ => at += 1,
        }
    }
}

/// `make_ord` for every ordinary atom of the list (tex.web:14759).
///
/// Two adjacent characters of one family can become a ligature or take a
/// kern, which the font's ligature program decides.  The rewrite happens
/// before anything is measured, because a ligature merges two atoms into
/// one or puts a third between them, and the spacing table must see the
/// list that results.
fn ligate(items: &mut Vec<Item>, style: Style, fonts: &impl MathFonts) {
    let mut style = style;
    let mut classes = effective_classes(items);
    let mut at = 0;
    let mut atom = 0;
    // A program that maps a character to itself asks for the pair to be
    // looked at again for ever; TeX allows an interrupt there, this stops.
    let mut guard = 0;
    while at < items.len() {
        guard += 1;
        if guard > 4096 {
            return;
        }
        match &items[at] {
            Item::Style(new_style) => {
                style = *new_style;
                at += 1;
            }
            Item::Atom(_) if classes.get(atom) == Some(&Class::Ord) => {
                if make_ord(items, at, style, fonts) {
                    classes = effective_classes(items);
                    atom = items[..at]
                        .iter()
                        .filter(|item| matches!(item, Item::Atom(_)))
                        .count();
                    continue;
                }
                at += 1;
                atom += 1;
            }
            Item::Atom(_) => {
                at += 1;
                atom += 1;
            }
            _ => at += 1,
        }
    }
}

/// `make_ord` turns a character into `math_text_char` when the atom after it
/// is an ord..punct noad of the same family (tex.web:14766).  A text font
/// then drops the character's italic correction, because the character is
/// mid-word (tex.web:14866).  A math font has no interword space and keeps
/// it.
fn is_math_text_char(items: &[Item], index: usize) -> bool {
    let Some(Item::Atom(atom)) = items.get(index) else {
        return false;
    };
    if atom.sub.is_some() || atom.sup.is_some() {
        return false;
    }
    let Nucleus::Char(here) = &atom.nucleus else {
        return false;
    };
    let Some(Item::Atom(next)) = items.get(index + 1) else {
        return false;
    };
    if !matches!(
        next.class,
        Class::Ord
            | Class::Op
            | Class::Bin
            | Class::Rel
            | Class::Open
            | Class::Close
            | Class::Punct
    ) {
        return false;
    }
    matches!(&next.nucleus, Nucleus::Char(other) if other.family == here.family)
}

/// `make_ord` (tex.web:14759): one ligature or kern between the atom at `at`
/// and the one after it.
///
/// The font's ligature program is a byte code: the first byte says how many
/// entries to skip, the second names the character the entry applies to, and
/// the last two are either a kern index or a ligature operation.  Returns
/// true when the instruction asks for the pair to be looked at again.
fn make_ord(items: &mut Vec<Item>, at: usize, style: Style, fonts: &impl MathFonts) -> bool {
    let (family, q_code) = match items.get(at) {
        Some(Item::Atom(atom)) if atom.sub.is_none() && atom.sup.is_none() => match atom.nucleus {
            Nucleus::Char(ch) => (ch.family, ch.ch),
            _ => return false,
        },
        _ => return false,
    };
    // The second atom must be one of the six ordinary kinds, and its nucleus
    // a character of the same family (tex.web:14767).
    let (p_family, p_code, p_class) = match items.get(at + 1) {
        Some(Item::Atom(atom)) => match atom.nucleus {
            Nucleus::Char(ch) => (ch.family, ch.ch, atom.class),
            _ => return false,
        },
        _ => return false,
    };
    if p_family != family
        || !matches!(
            p_class,
            Class::Ord
                | Class::Op
                | Class::Bin
                | Class::Rel
                | Class::Open
                | Class::Close
                | Class::Punct
        )
    {
        return false;
    }
    let Ok(q_code) = u16::try_from(q_code) else {
        return false;
    };
    let Ok(p_code) = u8::try_from(p_code) else {
        return false;
    };
    let field = LostChar {
        size: style.size(),
        family,
        ch: q_code as u8,
    };
    let Some((_, tfm)) = fonts.font(style.size(), family) else {
        // The first pass's `fetch` is the one that meets a missing family
        // (tex.web:14771), and it forgets the character too: the second pass
        // must not report it again, so the nucleus becomes empty.
        fonts.lost(Lost::Family(field));
        if let Some(Item::Atom(atom)) = items.get_mut(at) {
            atom.nucleus = Nucleus::Empty;
        }
        return false;
    };
    let Some(info) = tfm.char_info(q_code) else {
        // The same for a character the font does not have (tex.web:14229).
        fonts.lost(Lost::Char(field));
        if let Some(Item::Atom(atom)) = items.get_mut(at) {
            atom.nucleus = Nucleus::Empty;
        }
        return false;
    };
    if info.tag != Tag::Ligature {
        return false;
    }
    let Some(mut a) = tfm.lig_kern_start(q_code) else {
        return false;
    };
    let mut instruction = match tfm.lig_kern().get(a) {
        Some(instruction) => *instruction,
        None => return false,
    };
    // A program longer than 256 entries starts with a restart instruction
    // that gives the address of the real first entry (tex.web:10873).
    if instruction.0[0] > 128 {
        a = usize::from(instruction.0[2]) * 256 + usize::from(instruction.0[3]);
        instruction = match tfm.lig_kern().get(a) {
            Some(instruction) => *instruction,
            None => return false,
        };
    }
    for _ in 0..=tfm.lig_kern().len() {
        let skip = instruction.0[0];
        if instruction.next() == p_code && skip <= 128 {
            if instruction.is_kern() {
                let value = tfm.kern(usize::from(instruction.remainder())).unwrap_or(0);
                items.insert(at + 1, Item::Kern(value));
                return false;
            }
            let op = instruction.0[2];
            let code = u32::from(instruction.0[3]);
            match op {
                1 | 5 => set_char(items, at, family, code),
                2 | 6 => set_char(items, at + 1, family, code),
                3 | 7 | 11 => {
                    let new = Atom::new(Class::Ord, Nucleus::Char(MathChar::new(family, code)));
                    items.insert(at + 1, Item::Atom(new));
                }
                _ => {
                    // The two atoms become one: the first takes the
                    // character and the scripts of the second, which leaves
                    // the list (tex.web:14778).
                    let Some(Item::Atom(p)) = items.get(at + 1).cloned() else {
                        return false;
                    };
                    let Some(Item::Atom(q)) = items.get_mut(at) else {
                        return false;
                    };
                    q.nucleus = Nucleus::Char(MathChar::new(family, code));
                    q.sub = p.sub;
                    q.sup = p.sup;
                    items.remove(at + 1);
                }
            }
            return op <= 3;
        }
        // A skip of 128 stops the program; a restart instruction only counts
        // as the first entry.
        if skip >= 128 {
            return false;
        }
        a += usize::from(skip) + 1;
        instruction = match tfm.lig_kern().get(a) {
            Some(instruction) => *instruction,
            None => return false,
        };
    }
    false
}

/// Give the atom at `at` a new character code.
fn set_char(items: &mut [Item], at: usize, family: u8, code: u32) {
    if let Some(Item::Atom(atom)) = items.get_mut(at) {
        atom.nucleus = Nucleus::Char(MathChar::new(family, code));
    }
}

/// The class each atom ends up with after the first pass.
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
    text_char: bool,
) -> Scaled {
    match &atom.nucleus {
        Nucleus::Empty => 0,
        Nucleus::Node(node) => {
            list.push(node.clone());
            0
        }
        // `make_vcenter` (tex.web:14455): the box keeps its height plus
        // depth and is put back around the axis.
        Nucleus::VCenter(node) => {
            let node = match node {
                Node::VList(v) => {
                    let mut v = v.clone();
                    let delta = v.dims.height + v.dims.depth;
                    let axis = symbol_param(fonts, style.size(), AXIS_HEIGHT);
                    // `half`, not a division: TeX rounds an odd height plus
                    // depth up (tex.web:14462).
                    v.dims.height = axis + half(delta);
                    v.dims.depth = delta - v.dims.height;
                    Node::VList(v)
                }
                other => other.clone(),
            };
            list.push(node);
            0
        }
        Nucleus::List(items) => {
            list.push(Node::HList(nested(items, style, fonts, params)));
            0
        }
        Nucleus::Fraction(fraction) => {
            list.push(make_fraction(fraction, style, fonts, params));
            0
        }
        Nucleus::Radical(radical) => {
            list.push(make_radical(radical, style, fonts, params));
            0
        }
        Nucleus::LeftRight(pair) => {
            list.push(make_left_right(pair, style, fonts, params));
            0
        }
        Nucleus::Over(body) => {
            list.push(make_over(body, style, fonts, params));
            0
        }
        Nucleus::Under(body) => {
            list.push(make_under(body, style, fonts, params));
            0
        }
        // Only reached when an accent atom is an operator's nucleus; the
        // ordinary path takes it before it gets here.
        Nucleus::Accent { .. } => {
            let (nodes, _) = make_accent(atom, style, fonts, params);
            list.extend(nodes);
            0
        }
        Nucleus::Boxed(body) => {
            list.push(make_fbox(body, style, fonts, params));
            0
        }
        Nucleus::Cancel { body, kind } => {
            list.push(make_cancel(body, *kind, style, fonts, params));
            0
        }
        Nucleus::Array(array) => {
            list.push(make_array(array, style, fonts, params));
            0
        }
        Nucleus::Stack(lines) => {
            list.push(make_stack(lines, style, fonts, params));
            0
        }
        Nucleus::Text { pieces, family } => {
            list.push(make_text(pieces, *family, style, fonts));
            0
        }
        Nucleus::Phantom(phantom) => {
            list.push(make_phantom(phantom, style, fonts, params));
            0
        }
        Nucleus::BigDelimiter { delimiter, height } => {
            list.push(make_big_delimiter(*delimiter, *height, fonts, params));
            0
        }
        Nucleus::Box(boxed) => {
            list.push(make_box(boxed, style, fonts, params));
            0
        }
        Nucleus::Char(ch) => {
            let Some((id, tfm)) = fonts.font(style.size(), ch.family) else {
                // `fetch` meets the null font: it complains and sets
                // `math_type:=empty`, so no character node is made
                // (tex.web:14227, 14865).
                fonts.lost(Lost::Family(lost_char(*ch, style)));
                return 0;
            };
            let Ok(code) = u16::try_from(ch.ch) else {
                return 0;
            };
            if !tfm.char_exists(code) {
                // The font is there but not the character (tex.web:14229).
                fonts.lost(Lost::Char(lost_char(*ch, style)));
                return 0;
            }
            let Some(info) = tfm.char_info(code) else {
                return 0;
            };
            list.push(Node::Glyph(Glyph::new(
                id,
                ch.ch,
                Dimensions::new(info.width, info.height, info.depth),
            )));
            // `(math_type=math_text_char) and (space(cur_f)<>0)`: a
            // character that is mid-word in a text font takes no italic
            // correction (tex.web:14866); a math font has no interword
            // space and keeps it.
            let italic = if text_char && tfm.param(1).unwrap_or(0) != 0 {
                0
            } else {
                info.italic
            };
            if atom.sub.is_none() && italic != 0 {
                list.push(Node::Kern(italic));
                0
            } else {
                italic
            }
        }
    }
}

/// What an operator's nucleus became.
struct Operator {
    /// The nodes that stand for the atom: one box, or the vlist of a
    /// displayed operator and its limits.
    nodes: Vec<Node>,
    /// The offset between a subscript and a superscript, as `make_op`
    /// returns it.
    delta: Scaled,
    /// Whether the scripts were set above and below, in which case they are
    /// already in `nodes`.
    limits: bool,
}

/// `make_op` (tex.web:14679): center an operator on the axis, enlarge it in
/// display style, and put its scripts above and below when the limits are
/// displayed.
///
/// A single-character nucleus is set as a box of its own so that it can be
/// centered: the box carries a shift of half its height minus depth, less
/// the axis, which is what puts the operator on the axis.  In display style
/// the character is first replaced by the next one in its font's list, which
/// is how cmex10 offers a larger `\sum`.
fn make_op(atom: &Atom, style: Style, fonts: &impl MathFonts, params: &Parameters) -> Operator {
    // `normal` means display style decides (tex.web:14684).
    let limits = match atom.limits {
        Limits::Always => true,
        Limits::Never => false,
        Limits::Normal => style.code() < Style::Text.code(),
    };

    let (body, delta) = match &atom.nucleus {
        Nucleus::Char(ch) => {
            let ch = enlarge(*ch, style, fonts);
            let delta = italic(ch, style, fonts);
            let mut boxed = clean_box(&Script::Char(ch), style, fonts, params);
            if atom.sub.is_some() && !limits {
                // The correction becomes the superscript's offset instead of
                // standing after the character (tex.web:14696).
                boxed.dims.width -= delta;
            }
            boxed.shift = half(boxed.dims.height - boxed.dims.depth)
                - symbol_param(fonts, style.size(), AXIS_HEIGHT);
            (boxed, delta)
        }
        // Any other nucleus is not a character and is not centered; when
        // the limits are beside it, the ordinary path still applies.
        _ if !limits => {
            let mut nodes = Vec::new();
            let delta = append_nucleus(&mut nodes, atom, style, fonts, params, false);
            return Operator {
                nodes,
                delta,
                limits: false,
            };
        }
        _ => (nucleus_box(atom, style, fonts, params), 0),
    };

    if !limits {
        return Operator {
            nodes: vec![Node::HList(body)],
            delta,
            limits: false,
        };
    }
    Operator {
        nodes: vec![limit_box(atom, body, delta, style, fonts, params)],
        delta,
        limits: true,
    }
}

/// @<Construct a box with limits above and below it@> (tex.web:14710).
///
/// The three parts are made equally wide, and the limits are skewed by half
/// the italic correction so that they follow the slant of the operator.  The
/// spaces are the five `big_op_spacing` parameters, measured from the
/// operator's own height and depth.
fn limit_box(
    atom: &Atom,
    body: HList,
    delta: Scaled,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    // `make_op` centered the operator with a `shift_amount`, and the limits
    // construct asks `clean_box` for the nucleus a second time: a box with a
    // shift is packed again, which bakes the vertical shift into the box's
    // contents and clears the field (tex.web:14192-14195).  Without this the
    // shift would apply horizontally in the vlist, moving the operator off
    // the axis.
    let body = if body.shift != 0 {
        HList::packed(vec![Node::HList(body)], Target::Natural)
    } else {
        body
    };
    let mut sup = atom
        .sup
        .as_ref()
        .map(|field| clean_box(field, style.sup(), fonts, params));
    let mut sub = atom
        .sub
        .as_ref()
        .map(|field| clean_box(field, style.sub(), fonts, params));

    let mut width = body.dims.width;
    if let Some(boxed) = &sup {
        width = width.max(boxed.dims.width);
    }
    if let Some(boxed) = &sub {
        width = width.max(boxed.dims.width);
    }
    let body = rebox(body, width);
    let mut height = body.dims.height;
    let mut depth = body.dims.depth;

    if let Some(boxed) = &mut sup {
        *boxed = rebox(boxed.clone(), width);
        boxed.shift = half(delta);
    }
    if let Some(boxed) = &mut sub {
        *boxed = rebox(boxed.clone(), width);
        boxed.shift = -half(delta);
    }

    let spacing5 = extension_param(fonts, style.size(), BIG_OP_SPACING5);
    let mut list = Vec::new();
    if let Some(boxed) = sup {
        let spacing1 = extension_param(fonts, style.size(), BIG_OP_SPACING1);
        let spacing3 = extension_param(fonts, style.size(), BIG_OP_SPACING3);
        let shift_up = (spacing3 - boxed.dims.depth).max(spacing1);
        height += spacing5 + boxed.dims.height + boxed.dims.depth + shift_up;
        list.push(Node::Kern(spacing5));
        list.push(Node::HList(boxed));
        list.push(Node::Kern(shift_up));
    }
    list.push(Node::HList(body));
    if let Some(boxed) = sub {
        let spacing2 = extension_param(fonts, style.size(), BIG_OP_SPACING2);
        let spacing4 = extension_param(fonts, style.size(), BIG_OP_SPACING4);
        let shift_down = (spacing4 - boxed.dims.height).max(spacing2);
        depth += spacing5 + boxed.dims.height + boxed.dims.depth + shift_down;
        list.push(Node::Kern(shift_down));
        list.push(Node::HList(boxed));
        list.push(Node::Kern(spacing5));
    }

    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    v.dims = Dimensions::new(width, height, depth);
    Node::VList(v)
}

/// The operator's nucleus as a clean box at `style`.
fn nucleus_box(atom: &Atom, style: Style, fonts: &impl MathFonts, params: &Parameters) -> HList {
    match &atom.nucleus {
        Nucleus::Char(ch) => clean_box(&Script::Char(*ch), style, fonts, params),
        Nucleus::List(items) => nested(items, style, fonts, params),
        Nucleus::Node(node) => HList::packed(vec![node.clone()], Target::Natural),
        Nucleus::VCenter(node) => HList::packed(vec![node.clone()], Target::Natural),
        Nucleus::Empty => HList::packed(Vec::new(), Target::Natural),
        // A fraction or a radical already lays out as one box.
        _ => {
            let mut nodes = Vec::new();
            append_nucleus(&mut nodes, atom, style, fonts, params, false);
            HList::packed(nodes, Target::Natural)
        }
    }
}

/// In display style a character with a list tag is replaced by the next
/// character in the list, when the font has it (tex.web:14688).
fn enlarge(ch: MathChar, style: Style, fonts: &impl MathFonts) -> MathChar {
    if style.code() >= Style::Text.code() {
        return ch;
    }
    let Some((_, tfm)) = fonts.font(style.size(), ch.family) else {
        return ch;
    };
    let Ok(code) = u16::try_from(ch.ch) else {
        return ch;
    };
    let Some(info) = tfm.char_info(code) else {
        return ch;
    };
    if info.tag != Tag::List {
        return ch;
    }
    let next = u32::from(info.remainder);
    match u16::try_from(next) {
        Ok(code) if tfm.char_info(code).is_some() => MathChar::new(ch.family, next),
        _ => ch,
    }
}

/// The italic correction of a character at `style`, or zero.
fn italic(ch: MathChar, style: Style, fonts: &impl MathFonts) -> Scaled {
    fonts
        .font(style.size(), ch.family)
        .and_then(|(_, tfm)| {
            u16::try_from(ch.ch)
                .ok()
                .and_then(|code| tfm.char_info(code))
        })
        .map_or(0, |info| info.italic)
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
            // `Construct a superscript box x` (tex.web:14928) runs before
            // the combination and has already raised `shift_up` to the
            // parameters' minimum: the clearance below is measured from it.
            let sup_clearance = if style.is_cramped() {
                symbol_param(fonts, style.size(), SUP3)
            } else if style.code() < Style::Text.code() {
                symbol_param(fonts, style.size(), SUP1)
            } else {
                symbol_param(fonts, style.size(), SUP2)
            };
            shift_up = shift_up.max(sup_clearance);
            let x_height = symbol_param(fonts, style.size(), X_HEIGHT);
            shift_up = shift_up.max(x.dims.depth + x_height.abs() / 4);
            shift_down = shift_down.max(symbol_param(fonts, style.size(), SUB2));
            let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
            let mut clearance =
                4 * rule - ((shift_up - x.dims.depth) - (y.dims.height - shift_down));
            if clearance > 0 {
                shift_down += clearance;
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
        let delta = half(clearance - ((shift_up - x.dims.depth) - (z.dims.height - shift_down)));
        if delta > 0 {
            shift_up += delta;
            shift_down += delta;
        }
    } else {
        // A line of thickness t: the clearance depends on t, and the halves
        // sit half a thickness away from the axis (tex.web:14627).
        let clearance = if display { 3 * thickness } else { thickness };
        let delta = half(thickness);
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
        let above = (shift_up - x.dims.depth) - (axis + half(thickness));
        let below = (axis - half(thickness)) - (z.dims.height - shift_down);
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

    // @<Put the fraction into a box with its delimiters@> (tex.web:14656):
    // the delimiters always take part, and a null one is a box as wide as
    // `\nulldelimiterspace`.
    let delta = if display {
        extension_param(fonts, style.size(), DELIM1)
    } else {
        extension_param(fonts, style.size(), DELIM2)
    };
    let left = var_delimiter(fraction.left, style, delta, fonts, params);
    let right = var_delimiter(fraction.right, style, delta, fonts, params);
    let list = vec![left, Node::VList(v), right];
    Node::HList(HList::packed(list, Target::Natural))
}

/// `make_radical` (tex.web:14476): the body under a radical sign, with the
/// rule across its top.
///
/// The clearance is a rule thickness plus a quarter of the x-height in
/// display style and three quarters of a rule thickness otherwise.  The sign
/// is chosen for the body's height plus that clearance, and the rule is as
/// thick as the sign is tall, which is how the two line up.
fn make_radical(
    radical: &Radical,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
    let mut x = clean_box_items(&radical.body, style.cramped(), fonts, params);
    let x_height = symbol_param(fonts, style.size(), X_HEIGHT);
    // `make_radical` (tex.web:14476): a display gets a quarter of the
    // x-height above the rule, the smaller styles a quarter of the rule.
    let mut clearance = if style.code() < Style::Text.code() {
        rule + x_height.abs() / 4
    } else {
        rule + rule.abs() / 4
    };
    let mut sign = crate::delim::var_delimiter(
        crate::delim::RADICAL,
        style,
        x.dims.height + x.dims.depth + clearance + rule,
        fonts,
        params,
    );
    let delta = sign.dims().depth - (x.dims.height + x.dims.depth + clearance);
    if delta > 0 {
        // `half(delta)` is `(delta+1) div 2` (tex.web:14489).
        clearance += (delta + 1) / 2;
    }
    sign.set_shift(-(x.dims.height + clearance));
    let over = overbar(&mut x, clearance, sign.dims().height);
    let core = HList::packed(vec![sign, over], Target::Natural);
    let Some(index) = &radical.index else {
        return Node::HList(core);
    };

    // plain.tex's `\root` (plain.tex:1018): the index in script_script
    // style, raised by three fifths of the sign's height less its depth,
    // and 5mu before it, 10mu back over it.
    let mut index = clean_box_items(index, Style::ScriptScript, fonts, params);
    let raise = xn_over_d(core.dims.height - core.dims.depth, 6, 10);
    index.shift = -Scaled::try_from(raise).unwrap_or(0);
    let mu = cur_mu(style, fonts);
    let list = vec![
        Node::Kern(5 * mu),
        Node::HList(index),
        Node::Kern(-10 * mu),
        Node::HList(core),
    ];
    Node::HList(HList::packed(list, Target::Natural))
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
    let (body, max_h, max_d) = mlist_to_hlist_measured(&pair.body, style, fonts, params, false);
    let delta = delimiter_delta(max_h, max_d, style, fonts, params);

    let left = var_delimiter(pair.left, style, delta, fonts, params);
    let right = var_delimiter(pair.right, style, delta, fonts, params);
    // TeX puts the delimiters and the body's nodes in the same hlist
    // (left_noad/right_noad are noads, not a box around a subformula), so
    // the body is spliced here rather than nested one level down.
    let mut list = Vec::with_capacity(body.list.len() + 2);
    list.push(left);
    list.extend(body.list);
    list.push(right);
    Node::HList(HList::packed(list, Target::Natural))
}

/// The distance `make_left_right` asks of `var_delimiter` (tex.web:15017).
///
/// A `\middle` in the same list needs the same number, so the two callers
/// share it.  The delimiter must cover `\delimiterfactor` thousandths of the
/// greater distance to an edge, or the whole distance less
/// `\delimitershortfall`, whichever asks for more.
fn delimiter_delta(
    max_h: Scaled,
    max_d: Scaled,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Scaled {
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
    delta
}

/// `make_math_accent` (tex.web:14498): an accent character centered over its
/// body, with the body's height kept.
///
/// The accent is one character box whose width is thrown away -- it is
/// centered over the body by a shift, not by packing -- and the body is set
/// in the cramped style, a `delta` of its height (or the accent font's
/// x-height, whichever is smaller) below it.  When the body is a single
/// character and it carries scripts, the scripts are set into the body box
/// first, so that the accent clears them.
///
/// The second part of the result says whether the scripts were taken into
/// the box, in which case `make_scripts` must not attach them again.
fn make_accent(
    atom: &Atom,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> (Vec<Node>, bool) {
    let Nucleus::Accent { accent, body } = &atom.nucleus else {
        return (Vec::new(), false);
    };
    let (id, tfm) = match fonts.font(style.size(), accent.family) {
        Some(font) => font,
        None => {
            // `make_math_accent`'s first `fetch` (tex.web:14509): with no
            // accent character the whole accent is dropped and only the body
            // is set.
            fonts.lost(Lost::Family(lost_char(*accent, style)));
            return (
                vec![Node::HList(nested(body, style, fonts, params))],
                false,
            );
        }
    };
    let Ok(code) = u16::try_from(accent.ch) else {
        return (
            vec![Node::HList(nested(body, style, fonts, params))],
            false,
        );
    };
    if !tfm.char_exists(code) {
        // The font is there but not the accent character: the same, and
        // `fetch` has already complained about it (tex.web:14230).
        fonts.lost(Lost::Char(lost_char(*accent, style)));
        return (
            vec![Node::HList(nested(body, style, fonts, params))],
            false,
        );
    }
    let Some(info) = tfm.char_info(code) else {
        return (
            vec![Node::HList(nested(body, style, fonts, params))],
            false,
        );
    };

    // The body is fetched next, by @<Compute the amount of skew@>
    // (tex.web:14547), and that fetch is the one that complains -- `clean_box`
    // finds `math_type` empty afterwards.  Saying it here keeps the count, and
    // the body box is left empty, which is what an empty `math_type` sets.
    let empty: &[Item] = &[];
    let body = match bare_char(body) {
        Some(ch) if fonts.font(style.size(), ch.family).is_none() => {
            fonts.lost(Lost::Family(lost_char(ch, style)));
            empty
        }
        _ => body.as_slice(),
    };
    let skew = accent_skew(atom, style, fonts);
    let mut x = nested(body, style.cramped(), fonts, params);
    let width = x.dims.width;
    let mut height = x.dims.height;

    // A larger accent is used when the font offers one no wider than the
    // body (tex.web:14534).
    let Larger { code, info } = larger_accent(tfm, code, info, width);
    let x_height = tfm.mathsy_param(4).unwrap_or(0);
    let mut delta = if height < x_height { height } else { x_height };

    // A single character with scripts is set as one box with them, so that
    // the accent is placed over the scripts too (tex.web:14568).
    let mut consumed = false;
    if atom.has_scripts() {
        if let Some(ch) = bare_char(body) {
            let inner = Atom {
                class: Class::Ord,
                nucleus: Nucleus::Char(ch),
                sub: atom.sub.clone(),
                sup: atom.sup.clone(),
                limits: Limits::Normal,
            };
            x = nested(&[Item::Atom(inner)], style, fonts, params);
            delta += x.dims.height - height;
            height = x.dims.height;
            consumed = true;
        }
    }

    let mut accent_box = char_box(id, code, info);
    accent_box.shift = skew + half(width - accent_box.dims.width);
    accent_box.dims.width = 0;
    let body_width = x.dims.width;
    let list = vec![Node::HList(accent_box), Node::Kern(-delta), Node::HList(x)];
    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    v.dims.width = body_width;
    if v.dims.height < height {
        v.list.insert(0, Node::Kern(height - v.dims.height));
        v.dims.height = height;
    }
    (vec![Node::VList(v)], consumed)
}

/// The accent and its metrics after the list-tag walk.
struct Larger {
    /// The character code that was settled on.
    code: u16,
    /// Its metrics.
    info: prelum_font_tfm::CharInfo,
}

/// @<Switch to a larger accent if available and appropriate@>
/// (tex.web:14534): a list tag names a wider accent; it is used when it is
/// not wider than the body.
fn larger_accent(
    tfm: &dyn Metrics,
    mut code: u16,
    mut info: prelum_font_tfm::CharInfo,
    width: Scaled,
) -> Larger {
    // A font that points at itself would walk for ever; a character code is
    // a byte, so the walk cannot be longer than 256 steps.
    for _ in 0..=u8::MAX {
        if info.tag != Tag::List {
            break;
        }
        let next = u16::from(info.remainder);
        let Some(next_info) = tfm.char_info(next) else {
            break;
        };
        if next_info.width > width {
            break;
        }
        code = next;
        info = next_info;
    }
    Larger { code, info }
}

/// @<Compute the amount of skew@> (tex.web:14544): the kern the body's font
/// gives between the body character and the font's skew character.
///
/// The skew is zero unless the body is a single character whose font has a
/// ligature program and a skew character of its own.
fn accent_skew(atom: &Atom, style: Style, fonts: &impl MathFonts) -> Scaled {
    let Nucleus::Accent { body, .. } = &atom.nucleus else {
        return 0;
    };
    let Some(ch) = bare_char(body) else {
        return 0;
    };
    let skew = fonts.skew_char(style.size(), ch.family);
    let Ok(skew) = u8::try_from(skew) else {
        return 0;
    };
    let Some((_, tfm)) = fonts.font(style.size(), ch.family) else {
        return 0;
    };
    let Ok(code) = u16::try_from(ch.ch) else {
        return 0;
    };
    let Some(info) = tfm.char_info(code) else {
        return 0;
    };
    if info.tag != Tag::Ligature {
        return 0;
    }
    let Some(mut a) = tfm.lig_kern_start(code) else {
        return 0;
    };
    let mut instruction = match tfm.lig_kern().get(a) {
        Some(instruction) => *instruction,
        None => return 0,
    };
    if instruction.0[0] > 128 {
        a = usize::from(instruction.0[2]) * 256 + usize::from(instruction.0[3]);
        instruction = match tfm.lig_kern().get(a) {
            Some(instruction) => *instruction,
            None => return 0,
        };
    }
    for _ in 0..=tfm.lig_kern().len() {
        if instruction.next() == skew {
            if instruction.is_kern() && instruction.0[0] <= 128 {
                return tfm.kern(usize::from(instruction.remainder())).unwrap_or(0);
            }
            return 0;
        }
        if instruction.0[0] >= 128 {
            return 0;
        }
        a += usize::from(instruction.0[0]) + 1;
        instruction = match tfm.lig_kern().get(a) {
            Some(instruction) => *instruction,
            None => return 0,
        };
    }
    0
}

/// The single bare character a body is, if it is one.
fn bare_char(body: &[Item]) -> Option<MathChar> {
    match body {
        [Item::Atom(atom)] if atom.sub.is_none() && atom.sup.is_none() => match atom.nucleus {
            Nucleus::Char(ch) => Some(ch),
            _ => None,
        },
        _ => None,
    }
}

/// A box in a formula (tex.web:13505, `sub_box`): the body is set as a math
/// list at the current style and packed into one node.
///
/// `\hbox` and `\vbox` are horizontal and vertical boxes; `\vcenter` is a
/// vbox whose height and depth are rewritten so that the box is centered
/// on the axis (tex.web:14455).  A `to` dimension reboxes the result, as
/// `\hbox to <dimen>` and `\vbox to <dimen>` do.
fn make_box(boxed: &MathBox, style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    let inner = nested(&boxed.body, style, fonts, params);
    match boxed.kind {
        BoxKind::Horizontal => {
            let out = match boxed.to {
                Some(width) => rebox(inner, width),
                None => inner,
            };
            Node::HList(out)
        }
        BoxKind::Vertical | BoxKind::Centered => {
            let list = vec![Node::HList(inner)];
            let mut v = match boxed.to {
                Some(height) => VList::packed(list, Target::To(height), MAX_DIMEN),
                None => VList::packed(list, Target::Natural, MAX_DIMEN),
            };
            if boxed.kind == BoxKind::Centered {
                let delta = v.dims.height + v.dims.depth;
                let axis = symbol_param(fonts, style.size(), AXIS_HEIGHT);
                v.dims.height = axis + half(delta);
                v.dims.depth = delta - v.dims.height;
            }
            Node::VList(v)
        }
    }
}

/// A `\big`-family delimiter: a `\left` with an empty body of a fixed
/// height, and a `\right.` whose null space LaTeX sets to zero.
///
/// The inner `$...$` starts in text style whatever the outer style, so the
/// size does not follow a superscript (verified against LaTeX).
fn make_big_delimiter(
    delimiter: Delimiter,
    height: Scaled,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let style = Style::Text;
    let delta = delimiter_delta(height, 0, style, fonts, params);
    let boxed = var_delimiter(delimiter, style, delta, fonts, params);
    let mut body = HList::packed(Vec::new(), Target::Natural);
    body.dims.height = height;
    let list = vec![boxed, Node::HList(body)];
    Node::HList(HList::packed(list, Target::Natural))
}

/// `\boxed` and `\fbox`: the body in a frame.
///
/// KaTeX's enclose uses 3pt of padding and a 0.4pt rule; the frame is four
/// rules around the body, with the vertical ones reaching through the
/// padding so the corners meet.
fn make_fbox(body: &[Item], style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    let em = symbol_param(fonts, style.size(), 5);
    let rule = (em * 4 / 100).max(1);
    let pad = em * 3 / 10;
    let inner = nested(body, style, fonts, params);
    let width = inner.dims.width;
    let height = inner.dims.height;
    let depth = inner.dims.depth;
    let total = width + 2 * pad + 2 * rule;
    let row = HList::packed(
        vec![
            Node::Rule(Rule::new(rule, height + pad, depth + pad)),
            Node::Kern(pad),
            Node::HList(inner),
            Node::Kern(pad),
            Node::Rule(Rule::new(rule, height + pad, depth + pad)),
        ],
        Target::Natural,
    );
    let list = vec![
        Node::Rule(Rule::new(total, rule, 0)),
        Node::HList(row),
        Node::Rule(Rule::new(total, rule, 0)),
    ];
    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    // The frame's own height and depth, not vpack's running totals.
    v.dims = Dimensions::new(total, height + pad + rule, depth + pad + rule);
    Node::VList(v)
}

/// `\cancel`, `\bcancel`, `\xcancel` and `\sout`: a line across the body.
///
/// KaTeX draws a path; this crate has only rules, so the diagonal is a
/// staircase of twelve thin rules, each shifted into place.  The result is
/// the same size as the body, so cancelling a symbol does not move the line
/// it sits on.
fn make_cancel(
    body: &[Item],
    kind: CancelKind,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let inner = nested(body, style, fonts, params);
    let width = inner.dims.width.max(1);
    let height = inner.dims.height;
    let depth = inner.dims.depth;
    let em = symbol_param(fonts, style.size(), 5);
    let thick = (em / 20).max(1);
    let single = matches!(
        body,
        [Item::Atom(atom)]
            if atom.sub.is_none() && atom.sup.is_none() && matches!(atom.nucleus, Nucleus::Char(_))
    );
    let pad = if single { em * 2 / 10 } else { 0 };
    let top = -(height + pad);
    let bottom = depth + pad;

    let mut list = Vec::new();
    let mut draw = |rising: bool| {
        list.extend(staircase(width, top, bottom, thick, rising));
        list.push(Node::Kern(-width));
    };
    match kind {
        CancelKind::Slash => draw(false),
        CancelKind::Backslash => draw(true),
        CancelKind::Cross => {
            draw(false);
            draw(true);
        }
        CancelKind::Strike => {
            let x_height = symbol_param(fonts, style.size(), X_HEIGHT);
            let mut seg = HList::packed(
                vec![Node::Rule(Rule::new(width, thick / 2, thick / 2))],
                Target::Natural,
            );
            seg.shift = -(x_height / 2);
            list.push(Node::HList(seg));
        }
    }
    list.push(Node::HList(inner));
    let mut boxed = HList::packed(list, Target::To(width));
    boxed.dims = Dimensions::new(width, height, depth);
    Node::HList(boxed)
}

/// A diagonal as twelve thin rules, from `top` to `bottom` (y grows down).
fn staircase(width: Scaled, top: Scaled, bottom: Scaled, thick: Scaled, rising: bool) -> Vec<Node> {
    const STEPS: i32 = 12;
    let step = ((width + STEPS - 1) / STEPS).max(1);
    let drop = ((bottom - top) / STEPS).max(1);
    let mut list = Vec::new();
    for i in 0..STEPS {
        if i > 0 {
            list.push(Node::Kern(step));
        }
        let y = if rising {
            top + drop / 2 + drop * i
        } else {
            bottom - drop / 2 - drop * i
        };
        let w = if i == STEPS - 1 {
            width - step * (STEPS - 1)
        } else {
            step
        };
        let mut seg = HList::packed(
            vec![Node::Rule(Rule::new(w.max(1), thick / 2, thick / 2))],
            Target::Natural,
        );
        seg.shift = y;
        list.push(Node::HList(seg));
    }
    list
}

/// A matrix-like environment: the cells set, the columns made as wide as
/// their widest cell, and the rows stacked.
///
/// Column spacing is half an em (`\arraycolsep` at ten point) and the
/// baseline distance is `\baselineskip`, as in an `\halign`.  The
/// reference point is moved to the axis so a delimiter around the array
/// centers there.
fn make_array(
    array: &MathArray,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let em = symbol_param(fonts, style.size(), 5);
    let column_sep = em / 2;
    let baselineskip = em * 12 / 10;
    let lineskip = em / 10;
    let axis = symbol_param(fonts, style.size(), AXIS_HEIGHT);

    let cells: Vec<Vec<HList>> = array
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| nested(cell, style, fonts, params))
                .collect()
        })
        .collect();
    let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0; columns];
    for row in &cells {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(cell.dims.width);
        }
    }

    let mut list = Vec::new();
    let mut previous_depth = 0;
    for (row_index, row) in cells.into_iter().enumerate() {
        let mut hlist = Vec::new();
        for (index, cell) in row.into_iter().enumerate() {
            if index > 0 {
                hlist.push(Node::Kern(column_sep));
            }
            hlist.push(Node::HList(align_box(
                cell,
                widths[index],
                array.kind.align(index),
            )));
        }
        let boxed = HList::packed(hlist, Target::Natural);
        if row_index > 0 {
            let gap = (baselineskip - previous_depth - boxed.dims.height).max(lineskip);
            list.push(Node::Kern(gap));
        }
        previous_depth = boxed.dims.depth;
        list.push(Node::HList(boxed));
    }

    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    let height = v.dims.height;
    let depth = v.dims.depth;
    v.shift = half(height - depth) - axis;

    let (left, right) = array.kind.delimiters();
    let mut outer = Vec::new();
    if let Some(delimiter) = left {
        outer.push(var_delimiter(delimiter, style, height + depth, fonts, params));
    }
    outer.push(Node::VList(v));
    if let Some(delimiter) = right {
        outer.push(var_delimiter(delimiter, style, height + depth, fonts, params));
    }
    if outer.len() == 1 {
        outer.pop().expect("one node")
    } else {
        Node::HList(HList::packed(outer, Target::Natural))
    }
}

/// A cell boxed to the column width and lined up inside it.
fn align_box(boxed: HList, width: Scaled, align: ColumnAlign) -> HList {
    let gap = (width - boxed.dims.width).max(0);
    let (left, right) = match align {
        ColumnAlign::Center => (gap / 2, gap - gap / 2),
        ColumnAlign::Left => (0, gap),
        ColumnAlign::Right => (gap, 0),
    };
    let height = boxed.dims.height;
    let depth = boxed.dims.depth;
    let mut list = Vec::new();
    if left > 0 {
        list.push(Node::Kern(left));
    }
    list.push(Node::HList(boxed));
    if right > 0 {
        list.push(Node::Kern(right));
    }
    let mut out = HList::packed(list, Target::To(width));
    out.dims.height = height;
    out.dims.depth = depth;
    out
}

/// `\substack`: the lines set at script size, centered, one above another.
///
/// amsmath's `subarray` is the model: `arraystretch` is 0.5, so the
/// baseline distance is six tenths of an em and the least gap a tenth,
/// which is what KaTeX and ratex use.
fn make_stack(
    lines: &[Vec<Item>],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let em = symbol_param(fonts, style.size(), 5);
    let baselineskip = em * 6 / 10;
    let lineskip = em / 10;
    let mut boxes: Vec<HList> = lines
        .iter()
        .map(|line| nested(line, Style::Script, fonts, params))
        .collect();
    let width = boxes
        .iter()
        .map(|boxed| boxed.dims.width)
        .max()
        .unwrap_or(0);
    let mut list = Vec::new();
    let mut previous_depth = 0;
    for (index, boxed) in boxes.drain(..).enumerate() {
        let boxed = rebox(boxed, width);
        if index > 0 {
            let gap = (baselineskip - previous_depth - boxed.dims.height).max(lineskip);
            list.push(Node::Kern(gap));
        }
        previous_depth = boxed.dims.depth;
        list.push(Node::HList(boxed));
    }
    Node::VList(VList::packed(list, Target::Natural, MAX_DIMEN))
}

/// `\phantom` and friends (plain.tex:1024): a box whose dimensions come
/// from the body, with the contents dropped unless `\smash` was asked for.
fn make_phantom(
    phantom: &Phantom,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let mut body = nested(&phantom.body, style, fonts, params);
    if phantom.visible {
        // `\smash` keeps the ink but hides the height and depth.
        body.dims.height = 0;
        body.dims.depth = 0;
        return Node::HList(body);
    }
    let dims = Dimensions::new(
        if phantom.width { body.dims.width } else { 0 },
        if phantom.height { body.dims.height } else { 0 },
        if phantom.height { body.dims.depth } else { 0 },
    );
    let mut boxed = HList::packed(Vec::new(), Target::Natural);
    boxed.dims = dims;
    Node::HList(boxed)
}

/// `\text{...}`: the pieces set in the text font, a word at a time.
///
/// A run of characters is handed to `set_word`, which runs the font's
/// ligature and kern program (tex.web:20230); a space ends the word and
/// becomes the font's interword glue.  There is no math spacing here and no
/// italic correction after a character: text is a run of words, not a math
/// list.  The program lives in `prelum-font-tfm`, shared with the
/// interpreter and the hyphenation pass, so no text-mode crate is needed.
fn make_text(pieces: &[TextPiece], family: u8, style: Style, fonts: &impl MathFonts) -> Node {
    // Family zero is the document's text face, which the caller may supply
    // through `text_font`; a variant such as `\textbf` names a math family.
    let font = if family == 0 {
        fonts.text_font(style.size())
    } else {
        fonts.font(style.size(), family)
    };
    let Some((id, tfm)) = font else {
        return Node::HList(HList::packed(Vec::new(), Target::Natural));
    };
    let mut list = Vec::new();
    let mut word: Vec<u32> = Vec::new();
    for piece in pieces {
        match *piece {
            TextPiece::Char(ch) => word.push(u32::from(ch)),
            TextPiece::Space => {
                set_word_into(&mut list, &mut word, tfm, id);
                // fontdimen 2, 3 and 4 are the interword space.
                let width = tfm.param(1).unwrap_or(0);
                let stretch = tfm.param(2).unwrap_or(0);
                let shrink = tfm.param(3).unwrap_or(0);
                list.push(Node::Glue(Glue::new(width, stretch, shrink)));
            }
        }
    }
    set_word_into(&mut list, &mut word, tfm, id);
    Node::HList(HList::packed(list, Target::Natural))
}

/// Set one word with the font's lig/kern program and append its pieces.
fn set_word_into(list: &mut Vec<Node>, word: &mut Vec<u32>, tfm: &dyn Metrics, id: u16) {
    if word.is_empty() {
        return;
    }
    for piece in tfm.set_word(word, true) {
        match piece {
            Piece::Glyph { ch, info } | Piece::Ligature { ch, info, .. } => {
                let dims = Dimensions::new(info.width, info.height, info.depth);
                list.push(Node::Glyph(Glyph::new(id, ch, dims)));
            }
            Piece::Kern(width) => list.push(Node::Kern(width)),
            Piece::Missing(_) => {}
        }
    }
    word.clear();
}

/// `make_over` (tex.web:14434): a rule across the top of the body.
///
/// The body is set in the cramped style, the rule is one thickness thick,
/// and the clearance under it is three thicknesses.
fn make_over(body: &[Item], style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
    let mut x = clean_box_items(body, style.cramped(), fonts, params);
    overbar(&mut x, 3 * rule, rule)
}

/// `make_under` (tex.web:14442): a rule under the body.
///
/// The vlist is the body, a kern of three thicknesses and the rule; its
/// height stays the body's and its depth is what the rule adds.
fn make_under(body: &[Item], style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
    let x = clean_box_items(body, style, fonts, params);
    let width = x.dims.width;
    let height = x.dims.height;
    let list = vec![
        Node::HList(x),
        Node::Kern(3 * rule),
        Node::Rule(Rule::new(width, rule, 0)),
    ];
    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    let depth = v.dims.height + v.dims.depth + rule - height;
    v.dims = Dimensions::new(width, height, depth);
    Node::VList(v)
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
    // `rebox` (tex.web:14072): the narrower half is centered under the bar by
    // putting `\hss` glue on both sides and packing to the common width.
    if boxed.list.is_empty() {
        boxed.dims.width = width;
        return boxed;
    }
    let dims = boxed.dims;
    let mut list = Vec::with_capacity(boxed.list.len() + 2);
    list.push(Node::glue(hss_glue()));
    list.extend(boxed.list);
    list.push(Node::glue(hss_glue()));
    boxed = HList::packed(list, Target::To(width));
    boxed.dims.height = dims.height;
    boxed.dims.depth = dims.depth;
    boxed
}

/// `\hss`: glue with no natural width and one point of stretch and shrink
/// at the first order of infinity.
fn hss_glue() -> Glue {
    Glue {
        width: 0,
        stretch: 65_536,
        shrink: 65_536,
        stretch_order: Order::Fil,
        shrink_order: Order::Fil,
        name: None,
    }
}

/// `clean_box` for a list, which is what a fraction's halves are.
fn clean_box_items(
    items: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> HList {
    nested(items, style, fonts, params)
}

/// `clean_box` (tex.web:14173): a script field set at `style`, with no shift.
fn clean_box(field: &Script, style: Style, fonts: &impl MathFonts, params: &Parameters) -> HList {
    let mut boxed = match field {
        Script::Char(ch) => {
            let atom = Atom::new(Class::Ord, Nucleus::Char(*ch));
            nested(&[Item::Atom(atom)], style, fonts, params)
        }
        Script::List(items) => nested(items, style, fonts, params),
    };
    // @<Simplify a trivial box@> (tex.web:14202): the italic correction
    // after a lone character is not needed inside the box.  The width it
    // made stays in the dimensions.
    if matches!(boxed.list.as_slice(), [Node::Glyph(_), Node::Kern(_)]) {
        boxed.list.pop();
    }
    // `(link(q)=null) and (type(q)<=vlist_node) and (shift_amount(q)=0)`:
    // the field is one unshifted box, which is already clean, so TeX uses it
    // rather than packing another hbox around it (tex.web:14193).  A
    // `\mbox` in a superscript therefore stays one box deep.
    if let [Node::HList(inner)] = boxed.list.as_slice() {
        if inner.shift == 0 {
            return inner.clone();
        }
    }
    boxed
}

/// Whether the nodes of a nucleus are a single character, which is what
/// `is_char_node(p)` asks (tex.web:14887).
/// `is_char_node(p)` (tex.web:14890): the check is on the *first* node, not
/// on the whole list.  A character that carries its italic correction as a
/// kern is therefore still a "character" here, and the scripts take no
/// minimum shift from the nucleus's height and depth.
fn is_character(nodes: &[Node]) -> bool {
    matches!(nodes.first(), Some(Node::Glyph(_)))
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
const DELIM1: usize = 19; // mathsy(20)
const DELIM2: usize = 20; // mathsy(21)
pub(crate) const AXIS_HEIGHT: usize = 21; // mathsy(22)
const RULE_THICKNESS: usize = 7; // mathex(8)
const BIG_OP_SPACING1: usize = 8; // mathex(9)
const BIG_OP_SPACING2: usize = 9; // mathex(10)
const BIG_OP_SPACING3: usize = 10; // mathex(11)
const BIG_OP_SPACING4: usize = 11; // mathex(12)
const BIG_OP_SPACING5: usize = 12; // mathex(13)

/// A math-symbol parameter: family two at `size` (tex.web:13816).
pub(crate) fn symbol_param(fonts: &impl MathFonts, size: Size, index: usize) -> Scaled {
    fonts.param(size, 2, index).unwrap_or(0)
}

/// A math-extension parameter: family three at the current size
/// (tex.web:13841).
pub(crate) fn extension_param(fonts: &impl MathFonts, size: Size, index: usize) -> Scaled {
    fonts.param(size, 3, index).unwrap_or(0)
}

/// `half` (tex.web:14489): `(x+1) div 2`, with TeX's floor division.
pub(crate) fn half(x: Scaled) -> Scaled {
    (x + 1).div_euclid(2)
}

/// `cur_mu` (tex.web:13864): one math unit, in scaled points.
///
/// `x_over_n(math_quad(cur_size),18)`, where the quad is fontdimen 7 of the
/// symbol font — family 2 — at the current size.  A slot that holds the null
/// font has no parameters, so the unit is zero, as it is in TeX.
fn cur_mu(style: Style, fonts: &impl MathFonts) -> Scaled {
    // `cur_mu:=x_over_n(quad,18)`, and `x_over_n` rounds (tex.web:14087):
    // truncating a ten-point quad's eighteenth leaves every `mu` a scaled
    // point short.
    let quad = symbol_param(fonts, style.size(), 5);
    i32::try_from(xn_over_d(quad, 1, 18)).unwrap_or(Scaled::MAX)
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

/// `xn_over_d` (tex.web:2299): `x*n/d`, truncated toward zero.
///
/// WEB negates a negative `x`, divides the magnitude, and negates the
/// quotient, so a negative result truncates toward zero as well.  It is not
/// rounded: `cur_mu` and every mu conversion depend on the truncation, and
/// rounding them leaves the totals a scaled point off the reference.
fn xn_over_d(x: Scaled, n: Scaled, d: Scaled) -> i64 {
    (i64::from(x) * i64::from(n)) / i64::from(d)
}
