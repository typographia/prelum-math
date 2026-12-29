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
    Dimensions, Glue, Glyph, HList, Node, Order, Rule, Scaled, Target, VList, KERN_TAG_EXPLICIT,
    KERN_TAG_ITALIC,
    MAX_DIMEN, NULL_DIMEN,
};
use prelum_font::{MathDirection, MathKernSide, Metrics, Piece};
use prelum_font_tfm::Tag;

use crate::atom::{
    Atom, Bar, BoxKind, CancelKind, Class, ColumnAlign, Fraction, FractionAlign, Item, LeftRight,
    Limits, MathArray, MathBox, MathChar, Nucleus, Phantom, Radical, Script, TextPiece,
};
use crate::delim::{
    char_box, math_constant, otf_assembly_box, scaled_units, var_delimiter, Delimiter,
};
use crate::fonts::{resolve_glyph, Lost, LostChar, MathFonts};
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
    /// Whether the engine is LuaTeX, whose `math_kern` and math italic
    /// corrections carry the `italic_kern` subtype (`luatexdir/tex/mlist.c`
    /// `math_kern` and `make_scripts`) rather than TeX's explicit and normal
    /// kern subtypes.
    pub lua_kerns: bool,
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
        lua_kerns: false,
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
                Item::MuGlue(_)
                | Item::MuKern(_)
                | Item::Kern(_)
                | Item::ExplicitKern(_)
                | Item::Glue(_)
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
                        atom.math_text_char,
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
            // `math_kern` converts a mu kern to scaled points and sets its
            // subtype to explicit (tex.web:14128), so show_box prints it as
            // `\kern N`.
            Item::MuKern(kern) => {
                // LuaTeX's `math_kern` (mlist.c:1957) sets subtype
                // `italic_kern`, which node dumps show as `(italic)`.
                list.push(Node::Tag(if params.lua_kerns {
                    KERN_TAG_ITALIC
                } else {
                    KERN_TAG_EXPLICIT
                }));
                list.push(Node::Kern(mu_mult(*kern, cur_mu(style, fonts))));
            }
            Item::Kern(kern) => list.push(Node::Kern(*kern)),
            Item::ExplicitKern(kern) => {
                list.push(Node::Tag(KERN_TAG_EXPLICIT));
                list.push(Node::Kern(*kern));
            }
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
                style = list_style;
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
            list[at] = var_delimiter(delimiter, list_style, delta, fonts, params);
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
    let initial_style = style;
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
            // e-TeX's `done_with_noad` (etex.ch:1758) resets the current
            // style to the style the mlist started in after a right noad,
            // and a `\middle` is a right noad with the middle subtype.
            Item::Middle(_) => {
                style = initial_style;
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
    let initial_style = style;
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
            Item::Middle(_) => {
                style = initial_style;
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

/// `make_ord` (tex.web:14759): one ligature or kern between the atom at `at`
/// and the one after it.
///
/// The font's ligature program is a byte code: the first byte says how many
/// entries to skip, the second names the character the entry applies to, and
/// the last two are either a kern index or a ligature operation.  Returns
/// true when the instruction asks for the pair to be looked at again.
fn make_ord(items: &mut Vec<Item>, at: usize, style: Style, fonts: &impl MathFonts) -> bool {
    if let Some(Item::Atom(atom)) = items.get_mut(at) {
        atom.math_text_char = false;
    }
    let (family, q_char) = match items.get(at) {
        Some(Item::Atom(atom)) if atom.sub.is_none() && atom.sup.is_none() => match atom.nucleus {
            Nucleus::Char(ch) => (ch.family, ch),
            _ => return false,
        },
        _ => return false,
    };
    // The second atom must be one of the six ordinary kinds, and its nucleus
    // a character of the same family (tex.web:14767).
    let (p_family, p_char, p_class) = match items.get(at + 1) {
        Some(Item::Atom(atom)) => match atom.nucleus {
            Nucleus::Char(ch) => (ch.family, ch, atom.class),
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
    if let Some(Item::Atom(atom)) = items.get_mut(at) {
        atom.math_text_char = true;
    }
    let field = LostChar {
        size: style.size(),
        family,
        ch: q_char.ch as u8,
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
    // A native OpenType math font has no TeX ligature program; the shaper
    // selects its glyphs and the MATH table its variants.
    if tfm.math_glyph(q_char.ch).is_some() {
        return false;
    }
    let Some(q_code) = resolve_glyph(tfm, q_char) else {
        return false;
    };
    let Some(p_code) = resolve_glyph(tfm, p_char).and_then(|code| u8::try_from(code).ok()) else {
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
    // `@<Convert a final bin_noad to an ord_noad@>` (tex.web:14350): after
    // the loop a binary operator at the end of the list is ordinary.
    if classes.last() == Some(&Class::Bin) {
        let last = classes.len() - 1;
        classes[last] = Class::Ord;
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
        Nucleus::OverBrace(body) => {
            list.push(make_brace(body, style, fonts, params, false));
            0
        }
        Nucleus::UnderBrace(body) => {
            list.push(make_brace(body, style, fonts, params, true));
            0
        }
        Nucleus::OverArrow { arrow, body } => {
            list.push(make_arrow_accent(body, style, fonts, params, *arrow, false));
            0
        }
        Nucleus::UnderArrow { arrow, body } => {
            list.push(make_arrow_accent(body, style, fonts, params, *arrow, true));
            0
        }
        Nucleus::WideAccent { accent, body } => {
            list.push(make_wide_accent(body, style, fonts, params, *accent));
            0
        }
        Nucleus::XArrow {
            arrow,
            above,
            below,
        } => {
            list.push(make_x_arrow(*arrow, above, below, style, fonts, params));
            0
        }
        Nucleus::SideSet { pre, post, base } => {
            list.push(make_sideset(pre, post, base, style, fonts, params));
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
            let Some(glyph) = resolve_glyph(tfm, *ch) else {
                return 0;
            };
            if !tfm.char_exists(glyph) {
                // The font is there but not the character (tex.web:14229).
                fonts.lost(Lost::Char(lost_char(*ch, style)));
                return 0;
            }
            let Some(info) = tfm.char_info(glyph) else {
                return 0;
            };
            list.push(Node::Glyph(Glyph::new(
                id,
                u32::from(glyph),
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
                if params.lua_kerns {
                    list.push(Node::Tag(KERN_TAG_ITALIC));
                }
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
            let (mut boxed, delta) = match ot_large_operator(*ch, style, fonts, params) {
                Some(enlarged) => enlarged,
                None => {
                    let ch = enlarge(*ch, style, fonts);
                    let delta = italic(ch, style, fonts);
                    (clean_box(&Script::Char(ch), style, fonts, params), delta)
                }
            };
            if atom.sub.is_some() && !limits {
                // The correction becomes the superscript's offset instead of
                // standing after the character (tex.web:14696).
                box_dims_mut(&mut boxed).width -= delta;
            }
            let dims = boxed.dims();
            let axis = {
                let ot_tfm = fonts
                    .font(style.size(), ch.family)
                    .map(|(_, tfm)| tfm)
                    .filter(|tfm| tfm.has_math());
                ot_tfm
                    .and_then(|tfm| tfm.math_constant(OT_AXIS_HEIGHT))
                    .unwrap_or_else(|| symbol_param(fonts, style.size(), AXIS_HEIGHT))
            };
            boxed.set_shift(half(dims.height - dims.depth) - axis);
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
            nodes: vec![body],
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
    body: Node,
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
    let body = if body.shift() != 0 {
        Node::HList(HList::packed(vec![body], Target::Natural))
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

    let mut width = body.dims().width;
    if let Some(boxed) = &sup {
        width = width.max(boxed.dims().width);
    }
    if let Some(boxed) = &sub {
        width = width.max(boxed.dims().width);
    }
    let body = rebox(body, width);
    let mut height = body.dims().height;
    let mut depth = body.dims().depth;

    if let Some(boxed) = &mut sup {
        *boxed = rebox(boxed.clone(), width);
        boxed.set_shift(half(delta));
    }
    if let Some(boxed) = &mut sub {
        *boxed = rebox(boxed.clone(), width);
        boxed.set_shift(-half(delta));
    }

    let ot_tfm = fonts
        .font(
            style.size(),
            match &atom.nucleus {
                Nucleus::Char(ch) => ch.family,
                _ => 2,
            },
        )
        .map(|(_, tfm)| tfm)
        .filter(|tfm| tfm.has_math());
    let math_constant =
        |index: usize| -> Scaled { ot_tfm.and_then(|tfm| tfm.math_constant(index)).unwrap_or(0) };
    let (spacing1, spacing2, spacing3, spacing4, spacing5) = if ot_tfm.is_some() {
        (
            math_constant(OT_UPPER_LIMIT_GAP_MIN),
            math_constant(OT_LOWER_LIMIT_GAP_MIN),
            math_constant(OT_UPPER_LIMIT_BASELINE_RISE_MIN),
            math_constant(OT_LOWER_LIMIT_BASELINE_DROP_MIN),
            math_constant(OT_STACK_GAP_MIN),
        )
    } else {
        (
            extension_param(fonts, style.size(), BIG_OP_SPACING1),
            extension_param(fonts, style.size(), BIG_OP_SPACING2),
            extension_param(fonts, style.size(), BIG_OP_SPACING3),
            extension_param(fonts, style.size(), BIG_OP_SPACING4),
            extension_param(fonts, style.size(), BIG_OP_SPACING5),
        )
    };
    let mut list = Vec::new();
    if let Some(boxed) = sup {
        let dims = boxed.dims();
        let shift_up = (spacing3 - dims.depth).max(spacing1);
        height += spacing5 + dims.height + dims.depth + shift_up;
        list.push(Node::Kern(spacing5));
        list.push(boxed);
        list.push(Node::Kern(shift_up));
    }
    list.push(body);
    if let Some(boxed) = sub {
        let dims = boxed.dims();
        let shift_down = (spacing4 - dims.height).max(spacing2);
        depth += spacing5 + dims.height + dims.depth + shift_down;
        list.push(Node::Kern(shift_down));
        list.push(boxed);
        list.push(Node::Kern(spacing5));
    }

    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    v.dims = Dimensions::new(width, height, depth);
    Node::VList(v)
}

/// The operator's nucleus as a clean box at `style`.
fn nucleus_box(atom: &Atom, style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    match &atom.nucleus {
        Nucleus::Char(ch) => clean_box(&Script::Char(*ch), style, fonts, params),
        Nucleus::List(items) => clean_box_items(items, style, fonts, params),
        Nucleus::Node(node) | Nucleus::VCenter(node) => clean_box_node(node.clone()),
        Nucleus::Empty => Node::HList(HList::packed(Vec::new(), Target::Natural)),
        // A fraction or a radical already lays out as one box.
        _ => {
            let mut nodes = Vec::new();
            append_nucleus(&mut nodes, atom, style, fonts, params, false);
            Node::HList(HList::packed(nodes, Target::Natural))
        }
    }
}

/// In display style, replace an OpenType math operator glyph with a larger
/// MATH variant or build its assembly (xetex.web:18120-18155).
fn ot_large_operator(
    ch: MathChar,
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Option<(Node, Scaled)> {
    if style.code() >= Style::Text.code() {
        return None;
    }
    let (id, tfm) = fonts.font(style.size(), ch.family)?;
    let display_min = tfm.math_constant(3)?;
    let glyph = resolve_glyph(tfm, ch)?;
    let info = tfm.char_info(glyph)?;
    let minimum = display_min.max(info.height.saturating_add(info.depth).saturating_mul(5) / 4);
    let mut chosen = glyph;
    let mut reached = false;
    if let Some(variants) = tfm.math_variants(glyph, MathDirection::Vertical) {
        for variant in variants {
            let advance = scaled_units(tfm, variant.advance);
            if advance > 0 {
                chosen = variant.glyph;
                if advance >= minimum {
                    reached = true;
                    break;
                }
            }
        }
    }
    if !reached {
        if let Some(assembly) = tfm.math_assembly(glyph, MathDirection::Vertical) {
            if !assembly.parts.is_empty() {
                if let Some(node) =
                    otf_assembly_box(id, tfm, assembly, minimum, MathDirection::Vertical)
                {
                    return Some((node, 0));
                }
            }
        }
    }
    let delta = tfm
        .math_italic_correction(chosen)
        .map_or(0, |units| scaled_units(tfm, units));
    let boxed = clean_box(
        &Script::Char(MathChar::with_glyph(ch.family, chosen)),
        style,
        fonts,
        params,
    );
    Some((boxed, delta))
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
    let Some(code) = resolve_glyph(tfm, ch) else {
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
        Ok(code) if tfm.char_info(code).is_some() => MathChar::with_glyph(ch.family, code),
        _ => ch,
    }
}

/// The italic correction of a character at `style`, or zero.
fn italic(ch: MathChar, style: Style, fonts: &impl MathFonts) -> Scaled {
    fonts
        .font(style.size(), ch.family)
        .and_then(|(_, tfm)| resolve_glyph(tfm, ch).and_then(|code| tfm.char_info(code)))
        .map_or(0, |info| info.italic)
}

/// A scaled length in the font's raw design units.
fn font_units(tfm: &dyn Metrics, value: Scaled) -> i32 {
    let size = i64::from(tfm.size());
    let em = i64::from(tfm.units_per_em());
    if size == 0 || em == 0 {
        return 0;
    }
    let product = i64::from(value) * em;
    let rounded = if product >= 0 {
        (product + size / 2) / size
    } else {
        (product - size / 2) / size
    };
    i32::try_from(rounded).unwrap_or(if rounded < 0 { i32::MIN } else { i32::MAX })
}

/// The first character-like item of a script field, as XeTeX searches for
/// the OpenType math kern.
fn script_math_char(script: &Script) -> Option<MathChar> {
    match script {
        Script::Char(ch) => Some(*ch),
        Script::List(items) => items.iter().find_map(|item| match item {
            Item::Atom(atom) => match atom.nucleus {
                Nucleus::Char(ch) => Some(ch),
                _ => None,
            },
            _ => None,
        }),
    }
}

/// `get_ot_math_kern` (XeTeXOTMath.cpp:323-449): the sub/superscript kern of
/// a single-character base and script, in scaled points.
fn ot_script_kern(
    atom: &Atom,
    script: &Script,
    style: Style,
    superscript: bool,
    shift: Scaled,
    fonts: &impl MathFonts,
) -> Scaled {
    let Nucleus::Char(base_ch) = atom.nucleus else {
        return 0;
    };
    let Some(script_ch) = script_math_char(script) else {
        return 0;
    };
    let Some((_, base_tfm)) = fonts.font(style.size(), base_ch.family) else {
        return 0;
    };
    if !base_tfm.has_math() {
        return 0;
    }
    let script_style = if superscript {
        style.sup()
    } else {
        style.sub()
    };
    let Some((_, script_tfm)) = fonts.font(script_style.size(), script_ch.family) else {
        return 0;
    };
    let Some(base_glyph) = resolve_glyph(base_tfm, base_ch) else {
        return 0;
    };
    let Some(script_glyph) = resolve_glyph(script_tfm, script_ch) else {
        return 0;
    };
    let Some(base_info) = base_tfm.char_info(base_glyph) else {
        return 0;
    };
    let Some(script_info) = script_tfm.char_info(script_glyph) else {
        return 0;
    };
    let base_size = f64::from(base_tfm.size());
    if base_size == 0.0 {
        return 0;
    }
    let scale_factor = f64::from(script_tfm.size()) / base_size;
    let g_height = font_units(base_tfm, base_info.height);
    let g_depth = font_units(base_tfm, base_info.depth);
    let sg_height = font_units(script_tfm, script_info.height);
    let sg_depth = font_units(script_tfm, script_info.depth);
    let shift_units = font_units(base_tfm, shift);
    let kern_at = |tfm: &dyn Metrics, glyph: u16, height: i32, side: MathKernSide| {
        tfm.math_kerning(glyph, side, height).unwrap_or(0)
    };
    let rval = if superscript {
        let kern = kern_at(
            base_tfm,
            base_glyph,
            (f64::from(shift_units) - scale_factor * f64::from(sg_depth)) as i32,
            MathKernSide::TopRight,
        );
        let skern = kern_at(
            script_tfm,
            script_glyph,
            -sg_depth,
            MathKernSide::BottomLeft,
        );
        let top_kern = (f64::from(kern) + scale_factor * f64::from(skern)) as i32;
        let kern = kern_at(base_tfm, base_glyph, g_height, MathKernSide::TopRight);
        let skern = kern_at(
            script_tfm,
            script_glyph,
            ((f64::from(g_height - shift_units)) / scale_factor) as i32,
            MathKernSide::BottomLeft,
        );
        let bottom_kern = (f64::from(kern) + scale_factor * f64::from(skern)) as i32;
        top_kern.max(bottom_kern)
    } else {
        let kern = kern_at(
            base_tfm,
            base_glyph,
            (scale_factor * f64::from(sg_height) - f64::from(shift_units)) as i32,
            MathKernSide::BottomRight,
        );
        let skern = kern_at(script_tfm, script_glyph, sg_height, MathKernSide::TopLeft);
        let top_kern = (f64::from(kern) + scale_factor * f64::from(skern)) as i32;
        let kern = kern_at(base_tfm, base_glyph, -g_depth, MathKernSide::BottomRight);
        let skern = kern_at(
            script_tfm,
            script_glyph,
            ((f64::from(shift_units - g_depth)) / scale_factor) as i32,
            MathKernSide::TopLeft,
        );
        let bottom_kern = (f64::from(kern) + scale_factor * f64::from(skern)) as i32;
        top_kern.max(bottom_kern)
    };
    prelum_font::scale_units(rval, base_tfm.size(), base_tfm.units_per_em())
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

    // The restores around `clean_box` leave XeTeX's `cur_f` at the base
    // character's font for the OpenType MATH constants below.
    let ot_tfm = {
        let family = match &atom.nucleus {
            Nucleus::Char(ch) => ch.family,
            Nucleus::Accent { accent, .. } => accent.family,
            _ => 2,
        };
        fonts
            .font(style.size(), family)
            .map(|(_, tfm)| tfm)
            .filter(|tfm| tfm.has_math())
    };
    let math_constant =
        |index: usize| -> Scaled { ot_tfm.and_then(|tfm| tfm.math_constant(index)).unwrap_or(0) };

    let (kerns, boxed) = match (&atom.sub, &atom.sup) {
        (Some(sub), None) => {
            // The top of a subscript must not rise above four fifths of the
            // x-height (tex.web:14919), or `subscriptTopMax` in a MATH font.
            let mut x = clean_box(sub, style.sub(), fonts, params);
            box_dims_mut(&mut x).width += params.script_space;
            shift_down = shift_down.max(symbol_param(fonts, style.size(), SUB1));
            let dims = x.dims();
            let clearance = if ot_tfm.is_some() {
                dims.height - math_constant(9) // subscriptTopMax
            } else {
                dims.height - (symbol_param(fonts, style.size(), X_HEIGHT) * 4).abs() / 5
            };
            shift_down = shift_down.max(clearance);
            let kern = ot_script_kern(atom, sub, style, false, shift_down, fonts);
            x.set_shift(shift_down);
            let kerns = if kern == 0 { Vec::new() } else { vec![kern] };
            (kerns, x)
        }
        (None, Some(sup)) => {
            // The bottom of a superscript must not fall below a quarter of
            // the x-height (tex.web:14928), or `superscriptBottomMin` in a
            // MATH font.
            let mut x = clean_box(sup, style.sup(), fonts, params);
            box_dims_mut(&mut x).width += params.script_space;
            let clearance = if style.is_cramped() {
                symbol_param(fonts, style.size(), SUP3)
            } else if style.code() < Style::Text.code() {
                symbol_param(fonts, style.size(), SUP1)
            } else {
                symbol_param(fonts, style.size(), SUP2)
            };
            shift_up = shift_up.max(clearance);
            let dims = x.dims();
            let bottom = if ot_tfm.is_some() {
                dims.depth + math_constant(13) // superscriptBottomMin
            } else {
                let x_height = symbol_param(fonts, style.size(), X_HEIGHT);
                dims.depth + x_height.abs() / 4
            };
            shift_up = shift_up.max(bottom);
            let kern = ot_script_kern(atom, sup, style, true, shift_up, fonts);
            x.set_shift(-shift_up);
            let kerns = if kern == 0 { Vec::new() } else { vec![kern] };
            (kerns, x)
        }
        (Some(sub), Some(sup)) => {
            // The two scripts must clear each other by four rule thicknesses
            // or `subSuperscriptGapMin`; if they do not, the subscript moves
            // down and both move up (tex.web:14945).
            let mut x = clean_box(sup, style.sup(), fonts, params);
            let mut y = clean_box(sub, style.sub(), fonts, params);
            box_dims_mut(&mut x).width += params.script_space;
            box_dims_mut(&mut y).width += params.script_space;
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
            let x_dims = x.dims();
            let bottom = if ot_tfm.is_some() {
                x_dims.depth + math_constant(13) // superscriptBottomMin
            } else {
                x_dims.depth + x_height.abs() / 4
            };
            shift_up = shift_up.max(bottom);
            shift_down = shift_down.max(symbol_param(fonts, style.size(), SUB2));
            let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
            let y_dims = y.dims();
            let mut clearance = if ot_tfm.is_some() {
                math_constant(15) // subSuperscriptGapMin
                    - ((shift_up - x_dims.depth) - (y_dims.height - shift_down))
            } else {
                4 * rule - ((shift_up - x_dims.depth) - (y_dims.height - shift_down))
            };
            if clearance > 0 {
                shift_down += clearance;
                clearance = if ot_tfm.is_some() {
                    math_constant(16) // superscriptBottomMaxWithSubscript
                        - (shift_up - x_dims.depth)
                } else {
                    (x_height * 4).abs() / 5 - (shift_up - x_dims.depth)
                };
                if clearance > 0 {
                    shift_up += clearance;
                    shift_down -= clearance;
                }
            }
            // The superscript sits `delta` to the right of the subscript,
            // offset by the MATH kerns of both scripts (tex.web:14956).
            let sub_kern = ot_script_kern(atom, sub, style, false, shift_down, fonts);
            let sup_kern = ot_script_kern(atom, sup, style, true, shift_up, fonts);
            x.set_shift(delta + sup_kern - sub_kern);
            let gap = (shift_up - x_dims.depth) - (y_dims.height - shift_down);
            let stack = vec![x, Node::Kern(gap), y];
            let mut v = VList::packed(stack, Target::Natural, MAX_DIMEN);
            v.shift = shift_down;
            let mut kerns = Vec::with_capacity(2);
            if sub_kern != 0 {
                kerns.push(sub_kern);
            }
            if sup_kern != 0 {
                kerns.push(sup_kern);
            }
            (kerns, Node::VList(v))
        }
        (None, None) => unreachable!("make_scripts is only called with a script"),
    };

    list.extend(body);
    list.extend(kerns.into_iter().map(Node::Kern));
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
    let ot_tfm = fonts
        .font(style.size(), 2)
        .map(|(_, tfm)| tfm)
        .filter(|tfm| tfm.has_math());
    let math_constant =
        |index: usize| -> Scaled { ot_tfm.and_then(|tfm| tfm.math_constant(index)).unwrap_or(0) };
    let rule = if ot_tfm.is_some() {
        math_constant(OT_FRACTION_RULE_THICKNESS)
    } else {
        extension_param(fonts, style.size(), RULE_THICKNESS)
    };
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
    if x.dims().width < z.dims().width {
        let width = z.dims().width;
        x = rebox_aligned(x, width, fraction.align);
    } else {
        let width = x.dims().width;
        z = rebox_aligned(z, width, fraction.align);
    }

    let mut shift_up = if ot_tfm.is_some() {
        if display {
            math_constant(OT_FRACTION_NUMERATOR_DISPLAY_STYLE_SHIFT_UP)
        } else if thickness != 0 {
            math_constant(OT_FRACTION_NUMERATOR_SHIFT_UP)
        } else {
            math_constant(OT_STACK_TOP_SHIFT_UP)
        }
    } else if display {
        symbol_param(fonts, style.size(), NUM1)
    } else if thickness != 0 {
        symbol_param(fonts, style.size(), NUM2)
    } else {
        symbol_param(fonts, style.size(), NUM3)
    };
    let mut shift_down = if ot_tfm.is_some() {
        if display {
            math_constant(OT_FRACTION_DENOMINATOR_DISPLAY_STYLE_SHIFT_DOWN)
        } else {
            math_constant(OT_FRACTION_DENOMINATOR_SHIFT_DOWN)
        }
    } else if display {
        symbol_param(fonts, style.size(), DENOM1)
    } else {
        symbol_param(fonts, style.size(), DENOM2)
    };

    let axis = if ot_tfm.is_some() {
        math_constant(OT_AXIS_HEIGHT)
    } else {
        symbol_param(fonts, style.size(), AXIS_HEIGHT)
    };
    let x_dims = x.dims();
    let z_dims = z.dims();
    if thickness == 0 {
        // No line: the halves must clear each other by seven rule
        // thicknesses in display style and three otherwise.
        let clearance = if ot_tfm.is_some() {
            if display {
                math_constant(OT_STACK_DISPLAY_STYLE_GAP_MIN)
            } else {
                math_constant(OT_STACK_GAP_MIN)
            }
        } else if display {
            7 * rule
        } else {
            3 * rule
        };
        let delta = half(clearance - ((shift_up - x_dims.depth) - (z_dims.height - shift_down)));
        if delta > 0 {
            shift_up += delta;
            shift_down += delta;
        }
    } else {
        // A line of thickness t: the clearance depends on t, and the halves
        // sit half a thickness away from the axis (tex.web:14627).
        let (above_clearance, below_clearance) = if ot_tfm.is_some() {
            if display {
                (
                    math_constant(OT_FRACTION_NUMERATOR_DISPLAY_STYLE_GAP_MIN),
                    math_constant(OT_FRACTION_DENOMINATOR_DISPLAY_STYLE_GAP_MIN),
                )
            } else {
                (
                    math_constant(OT_FRACTION_NUMERATOR_GAP_MIN),
                    math_constant(OT_FRACTION_DENOMINATOR_GAP_MIN),
                )
            }
        } else {
            let clearance = if display { 3 * thickness } else { thickness };
            (clearance, clearance)
        };
        let delta = half(thickness);
        let above = above_clearance - ((shift_up - x_dims.depth) - (axis + delta));
        let below = below_clearance - ((axis - delta) - (z_dims.height - shift_down));
        if above > 0 {
            shift_up += above;
        }
        if below > 0 {
            shift_down += below;
        }
    }

    let width = x_dims.width;
    let height = shift_up + x_dims.height;
    let depth = z_dims.depth + shift_down;
    let stack = if thickness == 0 {
        let gap = (shift_up - x_dims.depth) - (z_dims.height - shift_down);
        vec![x, Node::Kern(gap), z]
    } else {
        let above = (shift_up - x_dims.depth) - (axis + half(thickness));
        let below = (axis - half(thickness)) - (z_dims.height - shift_down);
        vec![
            x,
            Node::Kern(above),
            Node::Rule(Rule::new(NULL_DIMEN, thickness, 0)),
            Node::Kern(below),
            z,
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
        symbol_param(fonts, style.size(), DELIM1)
    } else {
        symbol_param(fonts, style.size(), DELIM2)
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
    let sign_spec = radical.sign;
    let sign_family = sign_spec.small.family;
    let math_rule = math_constant(fonts, style.size(), sign_family, 51);
    let rule = math_rule.unwrap_or_else(|| extension_param(fonts, style.size(), RULE_THICKNESS));
    let x = clean_box_items(&radical.body, style.cramped(), fonts, params);
    let x_dims = x.dims();
    let x_height = symbol_param(fonts, style.size(), X_HEIGHT);
    // `make_radical` (tex.web:14476): a display gets a quarter of the
    // x-height above the rule, the smaller styles a quarter of the rule, or
    // the OpenType radical gaps from the MATH table.
    let mut clearance = if math_rule.is_some() {
        let index = if style.code() < Style::Text.code() {
            50 // radicalDisplayStyleVerticalGap
        } else {
            49 // radicalVerticalGap
        };
        math_constant(fonts, style.size(), sign_family, index).unwrap_or(0)
    } else if style.code() < Style::Text.code() {
        rule + x_height.abs() / 4
    } else {
        rule + rule.abs() / 4
    };
    let mut sign = crate::delim::var_delimiter(
        sign_spec,
        style,
        x_dims.height + x_dims.depth + clearance + rule,
        fonts,
        params,
    );
    if math_rule.is_some() {
        let dims = sign.dims();
        let total = dims.height.saturating_add(dims.depth);
        if let Some(dims) = any_box_dims_mut(&mut sign) {
            *dims = Dimensions::new(dims.width, rule, total - rule);
        }
    }
    let delta = sign.dims().depth - (x_dims.height + x_dims.depth + clearance);
    if delta > 0 {
        // `half(delta)` is `(delta+1) div 2` (tex.web:14489).
        clearance += (delta + 1) / 2;
    }
    sign.set_shift(-(x_dims.height + clearance));
    let extra_ascender = if math_rule.is_some() {
        math_constant(fonts, style.size(), sign_family, OT_RADICAL_EXTRA_ASCENDER)
            .unwrap_or(sign.dims().height)
    } else {
        sign.dims().height
    };
    let sign_dims = sign.dims();
    let sign_shift = sign.shift();
    let over = overbar(&x, clearance, sign_dims.height, extra_ascender);
    let core = HList::packed(vec![sign, over], Target::Natural);
    let Some(index) = &radical.index else {
        return Node::HList(core);
    };

    let mut index_box = clean_box_items(index, Style::ScriptScript, fonts, params);
    let radical_ot = fonts
        .font(style.size(), sign_family)
        .map(|(_, tfm)| tfm)
        .filter(|tfm| tfm.has_math());
    if radical_ot.is_some() {
        let constant = |index: usize| -> Scaled {
            radical_ot
                .and_then(|tfm| tfm.math_constant(index))
                .unwrap_or(0)
        };
        let before = constant(OT_RADICAL_KERN_BEFORE_DEGREE);
        let mut after = constant(OT_RADICAL_KERN_AFTER_DEGREE);
        let width = index_box.dims().width;
        if -after > width.saturating_add(before) {
            after = -(width.saturating_add(before));
        }
        let raise = xn_over_d(
            sign_dims.height + sign_dims.depth,
            constant(OT_RADICAL_DEGREE_BOTTOM_RAISE_PERCENT),
            100,
        );
        let raise = Scaled::try_from(raise).unwrap_or(0);
        index_box.set_shift(sign_dims.depth + sign_shift - raise);
        let list = vec![
            Node::Kern(before),
            index_box,
            Node::Kern(after),
            Node::HList(core),
        ];
        return Node::HList(HList::packed(list, Target::Natural));
    }

    // plain.tex's `\root` (plain.tex:1018): the index in script_script
    // style, raised by three fifths of the sign's height less its depth,
    // and 5mu before it, 10mu back over it.
    let raise = xn_over_d(core.dims.height - core.dims.depth, 6, 10);
    index_box.set_shift(-Scaled::try_from(raise).unwrap_or(0));
    let mu = cur_mu(style, fonts);
    let list = vec![
        Node::Kern(5 * mu),
        index_box,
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
    let Nucleus::Accent {
        accent,
        body,
        bottom,
        fixed,
    } = &atom.nucleus
    else {
        return (Vec::new(), false);
    };
    let (id, tfm) = match fonts.font(style.size(), accent.family) {
        Some(font) => font,
        None => {
            // `make_math_accent`'s first `fetch` (tex.web:14509): with no
            // accent character the whole accent is dropped and only the body
            // is set.
            fonts.lost(Lost::Family(lost_char(*accent, style)));
            return (vec![Node::HList(nested(body, style, fonts, params))], false);
        }
    };
    let resolved = if tfm.has_math() {
        accent
            .wide_accent_candidates()
            .and_then(|scalars| {
                scalars
                    .iter()
                    .find_map(|&scalar| resolve_math_accent(tfm, scalar))
            })
            .or_else(|| resolve_math_accent(tfm, accent.ch))
    } else {
        None
    };
    let (code, info) = if let Some((glyph, info)) = resolved {
        (glyph, info)
    } else if tfm.has_math() {
        // A native math font keys its glyphs by id through the cmap: a
        // scalar it cannot map is a missing character, not a legacy code.
        fonts.lost(Lost::Char(lost_char(*accent, style)));
        return (vec![Node::HList(nested(body, style, fonts, params))], false);
    } else {
        let Ok(legacy_code) = u16::try_from(accent.ch) else {
            return (vec![Node::HList(nested(body, style, fonts, params))], false);
        };
        if !tfm.char_exists(legacy_code) {
            // The font is there but not the accent character: the same, and
            // `fetch` has already complained about it (tex.web:14230).
            fonts.lost(Lost::Char(lost_char(*accent, style)));
            return (vec![Node::HList(nested(body, style, fonts, params))], false);
        }
        let Some(info) = tfm.char_info(legacy_code) else {
            return (vec![Node::HList(nested(body, style, fonts, params))], false);
        };
        (legacy_code, info)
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
    let mut x = clean_box_from_list(nested(body, style.cramped(), fonts, params));
    let width = x.dims().width;
    let mut height = x.dims().height;

    let math_accent = tfm.has_math() || tfm.math_constant(6).is_some();
    // A larger accent is used when the font offers one no wider than the
    // body (tex.web:14534; xetex.web:17870 for a native math font), unless
    // `fixed` asked for the glyph itself.
    let mut accent_attachment = 0;
    let mut accent_box = if *fixed {
        if math_accent {
            accent_attachment = top_accent_attachment(code, tfm, info);
        }
        Node::HList(char_box(id, code, info))
    } else if math_accent {
        match ot_larger_accent(id, tfm, code, info, width) {
            OtAccent::Glyph { code, info } => {
                accent_attachment = top_accent_attachment(code, tfm, info);
                Node::HList(char_box(id, code, info))
            }
            OtAccent::Assembly { node } => {
                accent_attachment = half(node.dims().width);
                node
            }
        }
    } else {
        let Larger { code, info } = larger_accent(tfm, code, info, width);
        Node::HList(char_box(id, code, info))
    };
    if math_accent {
        if let Some(dims) = any_box_dims_mut(&mut accent_box) {
            if *bottom {
                if dims.height < 0 {
                    dims.height = 0;
                }
            } else if dims.depth < 0 {
                dims.depth = 0;
            }
        }
    }
    let x_height = tfm.mathsy_param(4).unwrap_or(0);
    let mut delta = if *bottom {
        0
    } else if height < x_height {
        height
    } else {
        x_height
    };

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
                math_text_char: false,
            };
            x = clean_box_from_list(nested(&[Item::Atom(inner)], style, fonts, params));
            delta += x.dims().height - height;
            height = x.dims().height;
            consumed = true;
        }
    }

    let shift = if *bottom {
        if math_accent {
            half(width) - accent_attachment
        } else {
            half(width - accent_box.dims().width)
        }
    } else if math_accent {
        let body_attachment = bare_char(body).map_or_else(
            || half(width),
            |base| {
                let Some((_, base_tfm)) = fonts.font(style.size(), base.family) else {
                    return half(width);
                };
                let Some(glyph) = resolve_glyph(base_tfm, base) else {
                    return half(width);
                };
                let Some(info) = base_tfm.char_info(glyph) else {
                    return half(width);
                };
                top_accent_attachment(glyph, base_tfm, info)
            },
        );
        body_attachment - accent_attachment
    } else {
        skew + half(width - accent_box.dims().width)
    };
    accent_box.set_shift(shift);
    if let Some(dims) = any_box_dims_mut(&mut accent_box) {
        dims.width = 0;
    }
    let body_width = x.dims().width;
    let mut v = if *bottom {
        let body_height = x.dims().height;
        let list = vec![x, accent_box];
        let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
        let total = v.dims.height + v.dims.depth;
        v.dims = Dimensions::new(body_width, body_height, total - body_height);
        v
    } else {
        let list = vec![accent_box, Node::Kern(-delta), x];
        let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
        v.dims.width = body_width;
        if v.dims.height < height {
            v.list.insert(0, Node::Kern(height - v.dims.height));
            v.dims.height = height;
        }
        v
    };
    v.dims.width = body_width;
    (vec![Node::VList(v)], consumed)
}

/// Resolve an accent scalar through a native math font's cmap, falling back
/// to the code as a glyph slot when the metrics have no cmap.
fn resolve_math_accent(tfm: &dyn Metrics, scalar: u32) -> Option<(u16, prelum_font_tfm::CharInfo)> {
    match tfm.math_glyph(scalar) {
        Some(glyph) => {
            if glyph == 0 {
                return None;
            }
            tfm.char_info(glyph).map(|info| (glyph, info))
        }
        None => {
            let glyph = u16::try_from(scalar).ok()?;
            if glyph == 0 {
                return None;
            }
            tfm.char_info(glyph).map(|info| (glyph, info))
        }
    }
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

/// The accent box chosen for an OpenType math font.
enum OtAccent {
    /// A glyph, possibly a horizontal variant.
    Glyph {
        /// The glyph id.
        code: u16,
        /// Its metrics.
        info: prelum_font_tfm::CharInfo,
    },
    /// A horizontal assembly stretched to the body width.
    Assembly {
        /// The built assembly box.
        node: Node,
    },
}

/// The top-accent attachment of a glyph, or half its advance if the MATH
/// table has none (xetex.web:17897).
fn top_accent_attachment(glyph: u16, tfm: &dyn Metrics, info: prelum_font_tfm::CharInfo) -> Scaled {
    tfm.math_top_accent(glyph)
        .map(|units| scaled_units(tfm, units))
        .unwrap_or_else(|| half(info.width))
}

/// In an OpenType math font a horizontal MATH variant of the accent is used
/// when it is not wider than the body, and a horizontal assembly is built
/// when the variants are exhausted before reaching the width
/// (xetex.web:17886).
fn ot_larger_accent(
    id: u16,
    tfm: &dyn Metrics,
    glyph: u16,
    info: prelum_font_tfm::CharInfo,
    width: Scaled,
) -> OtAccent {
    let mut code = glyph;
    let mut chosen = info;
    let mut exhausted = true;
    if let Some(variants) = tfm.math_variants(glyph, MathDirection::Horizontal) {
        for variant in variants {
            let advance = scaled_units(tfm, variant.advance);
            if advance > 0 && advance <= width {
                if let Some(next) = tfm.char_info(variant.glyph) {
                    code = variant.glyph;
                    chosen = next;
                }
                if advance >= width {
                    exhausted = false;
                    break;
                }
            } else {
                exhausted = false;
                break;
            }
        }
    }
    if exhausted {
        if let Some(assembly) = tfm.math_assembly(glyph, MathDirection::Horizontal) {
            if !assembly.parts.is_empty() {
                if let Some(node) =
                    otf_assembly_box(id, tfm, assembly, width, MathDirection::Horizontal)
                {
                    return OtAccent::Assembly { node };
                }
            }
        }
    }
    OtAccent::Glyph { code, info: chosen }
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
    let Some(code) = resolve_glyph(tfm, ch) else {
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
        BoxKind::Horizontal => match boxed.to {
            Some(width) => rebox(Node::HList(inner), width),
            None => Node::HList(inner),
        },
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
        outer.push(var_delimiter(
            delimiter,
            style,
            height + depth,
            fonts,
            params,
        ));
    }
    outer.push(Node::VList(v));
    if let Some(delimiter) = right {
        outer.push(var_delimiter(
            delimiter,
            style,
            height + depth,
            fonts,
            params,
        ));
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
        let boxed = rebox(Node::HList(boxed), width);
        let dims = boxed.dims();
        if index > 0 {
            let gap = (baselineskip - previous_depth - dims.height).max(lineskip);
            list.push(Node::Kern(gap));
        }
        previous_depth = dims.depth;
        list.push(boxed);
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
/// The body is set in the cramped style; a native MATH font supplies the
/// gap, rule thickness and extra ascender (OpenType MATH constants 43-45),
/// while a TFM keeps one rule thickness and a clearance of three.
fn make_over(body: &[Item], style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    let ot_tfm = fonts
        .font(style.size(), 2)
        .map(|(_, tfm)| tfm)
        .filter(|tfm| tfm.has_math());
    let math_constant =
        |index: usize| -> Scaled { ot_tfm.and_then(|tfm| tfm.math_constant(index)).unwrap_or(0) };
    let (gap, rule, extra_ascender) = if ot_tfm.is_some() {
        (
            math_constant(OT_OVERBAR_VERTICAL_GAP),
            math_constant(OT_OVERBAR_RULE_THICKNESS),
            math_constant(OT_OVERBAR_EXTRA_ASCENDER),
        )
    } else {
        let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
        (3 * rule, rule, rule)
    };
    let x = clean_box_items(body, style.cramped(), fonts, params);
    overbar(&x, gap, rule, extra_ascender)
}

/// `make_under` (tex.web:14442): a rule under the body.
///
/// The vlist is the body, a kern and the rule; its height stays the body's
/// and its depth is what the rule adds.  A native MATH font supplies the
/// gap, rule thickness and extra descender (OpenType MATH constants 46-48);
/// a TFM keeps one rule thickness and a clearance of three.
fn make_under(body: &[Item], style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    let ot_tfm = fonts
        .font(style.size(), 2)
        .map(|(_, tfm)| tfm)
        .filter(|tfm| tfm.has_math());
    let math_constant =
        |index: usize| -> Scaled { ot_tfm.and_then(|tfm| tfm.math_constant(index)).unwrap_or(0) };
    let (gap, rule, extra_descender) = if ot_tfm.is_some() {
        (
            math_constant(OT_UNDERBAR_VERTICAL_GAP),
            math_constant(OT_UNDERBAR_RULE_THICKNESS),
            math_constant(OT_UNDERBAR_EXTRA_DESCENDER),
        )
    } else {
        let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
        (3 * rule, rule, rule)
    };
    let x = clean_box_items(body, style, fonts, params);
    let dims = x.dims();
    let width = dims.width;
    let height = dims.height;
    let list = vec![
        x,
        Node::Kern(gap),
        Node::Rule(Rule::new(NULL_DIMEN, rule, 0)),
    ];
    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    let depth = v.dims.height + v.dims.depth + extra_descender - height;
    v.dims = Dimensions::new(width, height, depth);
    Node::VList(v)
}

/// `\overbrace`/`\underbrace`: a stretchy horizontal brace over or under
/// its body.
fn make_brace(
    body: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
    under: bool,
) -> Node {
    let scalar = if under { 0x23DF_u32 } else { 0x23DE_u32 };
    make_stretchy_accent(body, style, fonts, params, &[scalar], under)
}

/// `\overrightarrow`/`\overleftarrow`/`\overleftrightarrow` and their
/// under counterparts: a stretchy arrow accent over or under its body.
fn make_arrow_accent(
    body: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
    arrow: crate::atom::ArrowAccent,
    under: bool,
) -> Node {
    make_stretchy_accent(body, style, fonts, params, arrow.candidates(under), under)
}

/// `\xrightarrow`/`\xleftarrow`: an extensible relation arrow with optional
/// labels above and below it.  The labels are laid out through the operator
/// limit machinery so that the arrow and labels share one width.
fn make_x_arrow(
    arrow: crate::atom::ArrowAccent,
    above: &[Item],
    below: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let above_box = (!above.is_empty()).then(|| clean_box_items(above, style.sup(), fonts, params));
    let below_box = (!below.is_empty()).then(|| clean_box_items(below, style.sub(), fonts, params));
    let label_width = above_box
        .iter()
        .chain(below_box.iter())
        .map(|boxed| boxed.dims().width)
        .max()
        .unwrap_or(0);
    let body = make_relation_arrow(arrow, label_width, style, fonts);
    if above.is_empty() && below.is_empty() {
        return body;
    }
    let atom = Atom {
        class: Class::Ord,
        nucleus: Nucleus::Empty,
        sub: (!below.is_empty()).then(|| Script::List(below.to_vec())),
        sup: (!above.is_empty()).then(|| Script::List(above.to_vec())),
        limits: Limits::Always,
        math_text_char: false,
    };
    limit_box(&atom, body, 0, style, fonts, params)
}

/// An extensible relation arrow, falling back to the TFM rule when family
/// two has no MATH arrow glyph.
fn make_relation_arrow(
    arrow: crate::atom::ArrowAccent,
    width: Scaled,
    style: Style,
    fonts: &impl MathFonts,
) -> Node {
    if let Some((id, tfm)) = fonts
        .font(style.size(), 2)
        .filter(|(_, tfm)| tfm.has_math())
    {
        if let Some((glyph, info)) = stretchy_accent_glyph(tfm, arrow.relation_candidates()) {
            return stretchy_accent_node(id, tfm, glyph, info, width);
        }
    }
    let rule = extension_param(fonts, style.size(), RULE_THICKNESS);
    Node::HList(HList::packed(
        vec![Node::Rule(Rule::new(width, rule, 0))],
        Target::Natural,
    ))
}

/// `\sideset{pre}{post}{base}`: the pre- and post-script lists kept beside
/// the base box, which is itself laid out at the current style.
fn make_sideset(
    pre: &[Item],
    post: &[Item],
    base: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let mut list = Vec::new();
    if !pre.is_empty() {
        list.push(Node::HList(nested(pre, style, fonts, params)));
    }
    list.push(Node::HList(nested(base, style, fonts, params)));
    if !post.is_empty() {
        list.push(Node::HList(nested(post, style, fonts, params)));
    }
    Node::HList(HList::packed(list, Target::Natural))
}

/// `\widecheck`/`\widebreve`/`\wideoverbar`: a stretchy non-arrow accent
/// over the body.
fn make_wide_accent(
    body: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
    accent: crate::atom::WideAccentKind,
) -> Node {
    make_stretchy_accent(body, style, fonts, params, accent.scalars(), false)
}

/// Resolve the first glyph of the stretchy accent candidate list that exists
/// in the font.
fn stretchy_accent_glyph(
    tfm: &dyn Metrics,
    scalars: &[u32],
) -> Option<(u16, prelum_font_tfm::CharInfo)> {
    scalars.iter().find_map(|&scalar| {
        tfm.math_glyph(scalar)
            .filter(|&glyph| glyph != 0 && tfm.char_info(glyph).is_some())
            .or_else(|| {
                u16::try_from(scalar)
                    .ok()
                    .filter(|&glyph| glyph != 0 && tfm.char_info(glyph).is_some())
            })
            .and_then(|glyph| tfm.char_info(glyph).map(|info| (glyph, info)))
    })
}

/// The box for a stretchy accent glyph, choosing a MATH horizontal variant
/// or assembly when the font supplies one.
fn stretchy_accent_node(
    id: u16,
    tfm: &dyn Metrics,
    glyph: u16,
    info: prelum_font_tfm::CharInfo,
    width: Scaled,
) -> Node {
    match ot_larger_accent(id, tfm, glyph, info, width) {
        OtAccent::Glyph { code, info } => Node::HList(char_box(id, code, info)),
        OtAccent::Assembly { node } => node,
    }
}

/// A stretchy horizontal accent selected from `scalars` with the MATH glyph
/// variants/assembly, falling back to the TFM over/under rule.
fn make_stretchy_accent(
    body: &[Item],
    style: Style,
    fonts: &impl MathFonts,
    params: &Parameters,
    scalars: &[u32],
    under: bool,
) -> Node {
    let fallback = || {
        if under {
            make_under(body, style, fonts, params)
        } else {
            make_over(body, style, fonts, params)
        }
    };
    let Some((id, tfm)) = fonts
        .font(style.size(), 2)
        .filter(|(_, tfm)| tfm.has_math())
    else {
        return fallback();
    };
    let Some((glyph, info)) = stretchy_accent_glyph(tfm, scalars) else {
        return fallback();
    };
    let body_box = clean_box_items(
        body,
        if under { style } else { style.cramped() },
        fonts,
        params,
    );
    let body_dims = body_box.dims();
    let body_width = body_dims.width;
    let body_height = body_dims.height;
    let mut accent = stretchy_accent_node(id, tfm, glyph, info, body_width);
    let accent_width = accent.dims().width;
    accent.set_shift(half(body_width - accent_width));
    if let Some(dims) = any_box_dims_mut(&mut accent) {
        dims.width = 0;
    }
    if under {
        let list = vec![body_box, accent];
        let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
        let depth = v.dims.height + v.dims.depth - body_height;
        v.dims = Dimensions::new(body_width, body_height, depth);
        Node::VList(v)
    } else {
        let base_height = tfm
            .math_constant(6)
            .or_else(|| tfm.mathsy_param(4))
            .unwrap_or(0);
        let delta = if body_height < base_height {
            body_height
        } else {
            base_height
        };
        let list = vec![accent, Node::Kern(-delta), body_box];
        let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
        v.dims.width = body_width;
        if v.dims.height < body_height {
            v.list.insert(0, Node::Kern(body_height - v.dims.height));
            v.dims.height = body_height;
        }
        Node::VList(v)
    }
}

/// `overbar` (tex.web:13884): a rule over a box, with a kern of clearance
/// under it and `extra_ascender` of space above it.
fn overbar(body: &Node, clearance: Scaled, thickness: Scaled, extra_ascender: Scaled) -> Node {
    let width = body.dims().width;
    let list = vec![
        Node::Kern(extra_ascender),
        Node::Rule(Rule::new(NULL_DIMEN, thickness, 0)),
        Node::Kern(clearance),
        body.clone(),
    ];
    let mut v = VList::packed(list, Target::Natural, MAX_DIMEN);
    v.dims.width = width;
    Node::VList(v)
}

/// `rebox` (tex.web:14072): a box widened or narrowed to `width`.
fn rebox(boxed: Node, width: Scaled) -> Node {
    rebox_aligned(boxed, width, FractionAlign::Center)
}

/// `rebox` with the content flush left, centered or flush right in the new
/// width.
fn rebox_aligned(mut boxed: Node, width: Scaled, align: FractionAlign) -> Node {
    let dims = boxed.dims();
    if dims.width == width {
        return boxed;
    }
    let empty = match &boxed {
        Node::HList(h) => h.list.is_empty(),
        Node::VList(v) => v.list.is_empty(),
        _ => false,
    };
    if empty {
        box_dims_mut(&mut boxed).width = width;
        return boxed;
    }
    if let Node::VList(v) = boxed {
        boxed = Node::HList(HList::packed(vec![Node::VList(v)], Target::Natural));
    }
    let Node::HList(mut h) = boxed else {
        unreachable!("a vlist was already packed into an hlist");
    };
    let dims = h.dims;
    // A lone character box carries its italic correction in its width; make
    // it explicit with a compensating kern before aligning (tex.web:14080).
    if let [Node::Glyph(glyph)] = h.list.as_slice() {
        let character_width = glyph.dims.width;
        if character_width != dims.width {
            h.list.push(Node::Kern(dims.width - character_width));
        }
    }
    let mut list = Vec::with_capacity(h.list.len() + 2);
    if align == FractionAlign::Right {
        list.push(Node::glue(hss_glue()));
    }
    list.extend(h.list);
    if align != FractionAlign::Right {
        list.push(Node::glue(hss_glue()));
    }
    if align == FractionAlign::Center {
        list.insert(0, Node::glue(hss_glue()));
    }
    let mut packed = HList::packed(list, Target::To(width));
    packed.dims.height = dims.height;
    packed.dims.depth = dims.depth;
    Node::HList(packed)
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
) -> Node {
    clean_box_from_list(nested(items, style, fonts, params))
}

/// `clean_box` (tex.web:14173): a script field set at `style`, with no shift.
fn clean_box(field: &Script, style: Style, fonts: &impl MathFonts, params: &Parameters) -> Node {
    let boxed = match field {
        Script::Char(ch) => {
            let atom = Atom::new(Class::Ord, Nucleus::Char(*ch));
            nested(&[Item::Atom(atom)], style, fonts, params)
        }
        Script::List(items) => nested(items, style, fonts, params),
    };
    clean_box_from_list(boxed)
}

/// `clean_box` on a single box node, the `sub_box` branch (tex.web:14180).
fn clean_box_node(node: Node) -> Node {
    match node {
        Node::HList(h) if h.shift == 0 => simplify_clean_box(Node::HList(h)),
        Node::VList(v) if v.shift == 0 => simplify_clean_box(Node::VList(v)),
        other => simplify_clean_box(Node::HList(HList::packed(vec![other], Target::Natural))),
    }
}

fn clean_box_from_list(boxed: HList) -> Node {
    // `(link(q)=null) and (type(q)<=vlist_node) and (shift_amount(q)=0)`:
    // the field is one unshifted box, which is already clean, so TeX uses it
    // rather than packing another hbox around it (tex.web:14193).  A
    // `\mbox` in a superscript therefore stays one box deep.
    if let [node] = boxed.list.as_slice() {
        match node {
            Node::HList(inner) if inner.shift == 0 => {
                return simplify_clean_box(Node::HList(inner.clone()));
            }
            Node::VList(inner) if inner.shift == 0 => {
                return simplify_clean_box(Node::VList(inner.clone()));
            }
            _ => {}
        }
    }
    simplify_clean_box(Node::HList(boxed))
}

/// @<Simplify a trivial box@> (tex.web:14202): the italic correction after
/// a lone character is not needed inside the box; the width it made stays
/// in the dimensions.
fn simplify_clean_box(mut node: Node) -> Node {
    if let Node::HList(h) = &mut node {
        simplify_clean_hlist(h);
    }
    node
}

fn simplify_clean_hlist(h: &mut HList) {
    match h.list.as_slice() {
        [Node::Glyph(_), Node::Kern(_)] => {
            h.list.pop();
        }
        [Node::Glyph(_), Node::Tag(KERN_TAG_ITALIC), Node::Kern(_)] => {
            h.list.truncate(1);
        }
        _ => {}
    }
}

/// The dimensions of a box node as a mutable reference.
fn box_dims_mut(node: &mut Node) -> &mut Dimensions {
    match node {
        Node::HList(h) => &mut h.dims,
        Node::VList(v) => &mut v.dims,
        _ => unreachable!("a clean box is an hlist or vlist"),
    }
}

fn any_box_dims_mut(node: &mut Node) -> Option<&mut Dimensions> {
    match node {
        Node::HList(h) => Some(&mut h.dims),
        Node::VList(v) => Some(&mut v.dims),
        _ => None,
    }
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
const OT_AXIS_HEIGHT: usize = 5; // axisHeight
const OT_UPPER_LIMIT_GAP_MIN: usize = 18; // upperLimitGapMin
const OT_UPPER_LIMIT_BASELINE_RISE_MIN: usize = 19; // upperLimitBaselineRiseMin
const OT_LOWER_LIMIT_GAP_MIN: usize = 20; // lowerLimitGapMin
const OT_LOWER_LIMIT_BASELINE_DROP_MIN: usize = 21; // lowerLimitBaselineDropMin
const OT_STACK_TOP_SHIFT_UP: usize = 22; // stackTopShiftUp
const OT_STACK_GAP_MIN: usize = 26; // stackGapMin
const OT_STACK_DISPLAY_STYLE_GAP_MIN: usize = 27; // stackDisplayStyleGapMin
const OT_FRACTION_NUMERATOR_SHIFT_UP: usize = 32; // fractionNumeratorShiftUp
const OT_FRACTION_NUMERATOR_DISPLAY_STYLE_SHIFT_UP: usize = 33; // fractionNumeratorDisplayStyleShiftUp
const OT_FRACTION_DENOMINATOR_SHIFT_DOWN: usize = 34; // fractionDenominatorShiftDown
const OT_FRACTION_DENOMINATOR_DISPLAY_STYLE_SHIFT_DOWN: usize = 35; // fractionDenominatorDisplayStyleShiftDown
const OT_FRACTION_NUMERATOR_GAP_MIN: usize = 36; // fractionNumeratorGapMin
const OT_FRACTION_NUMERATOR_DISPLAY_STYLE_GAP_MIN: usize = 37; // fractionNumDisplayStyleGapMin
const OT_FRACTION_RULE_THICKNESS: usize = 38; // fractionRuleThickness
const OT_FRACTION_DENOMINATOR_GAP_MIN: usize = 39; // fractionDenominatorGapMin
const OT_FRACTION_DENOMINATOR_DISPLAY_STYLE_GAP_MIN: usize = 40; // fractionDenomDisplayStyleGapMin
const OT_OVERBAR_VERTICAL_GAP: usize = 43; // overbarVerticalGap
const OT_OVERBAR_RULE_THICKNESS: usize = 44; // overbarRuleThickness
const OT_OVERBAR_EXTRA_ASCENDER: usize = 45; // overbarExtraAscender
const OT_UNDERBAR_VERTICAL_GAP: usize = 46; // underbarVerticalGap
const OT_UNDERBAR_RULE_THICKNESS: usize = 47; // underbarRuleThickness
const OT_UNDERBAR_EXTRA_DESCENDER: usize = 48; // underbarExtraDescender
const OT_RADICAL_EXTRA_ASCENDER: usize = 52; // radicalExtraAscender
const OT_RADICAL_KERN_BEFORE_DEGREE: usize = 53; // radicalKernBeforeDegree
const OT_RADICAL_KERN_AFTER_DEGREE: usize = 54; // radicalKernAfterDegree
const OT_RADICAL_DEGREE_BOTTOM_RAISE_PERCENT: usize = 55; // radicalDegreeBottomRaisePercent
const BIG_OP_SPACING1: usize = 8; // mathex(9)
const BIG_OP_SPACING2: usize = 9; // mathex(10)
const BIG_OP_SPACING3: usize = 10; // mathex(11)
const BIG_OP_SPACING4: usize = 11; // mathex(12)
const BIG_OP_SPACING5: usize = 12; // mathex(13)

/// A math-symbol parameter: family two at `size` (tex.web:13816).
pub(crate) fn symbol_param(fonts: &impl MathFonts, size: Size, index: usize) -> Scaled {
    fonts.mathsy_param(size, 2, index).unwrap_or(0)
}

/// A math-extension parameter: family three at the current size
/// (tex.web:13841).
pub(crate) fn extension_param(fonts: &impl MathFonts, size: Size, index: usize) -> Scaled {
    fonts.mathex_param(size, 3, index).unwrap_or(0)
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
