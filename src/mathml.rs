//! MathML: the semantic serialisation of a formula.
//!
//! `mlist_to_hlist` answers "what does this look like"; this answers "what
//! does this mean".  The two are different outputs of the same list, and the
//! difference matters for the `enclose` family: the box model has already
//! turned `\boxed` into four rules, but MathML still wants
//! `<menclose notation="box">`, so the serialiser reads the items rather than
//! the boxes.
//!
//! Not modelled: the style commands (MathML decides the style itself), math
//! glue in mu (there is no font here to convert it with), and `\mathchoice`
//! (no current style to choose a branch with).

use core::fmt::Write;

use prelum_box::Node;

use crate::atom::{
    ArrayKind, ArrowAccent, Atom, Bar, CancelKind, Class, Fraction, FractionAlign, Item, Limits,
    MathChar, Nucleus, Phantom, Radical, Script, TextPiece,
};
use crate::delim::Delimiter;
use crate::parse::UNICODE;
use crate::style::Style;
use crate::symbols;

/// A formula as a `<math>` element.
#[must_use]
pub fn to_mathml(items: &[Item], display: bool) -> String {
    let mut out = String::new();
    out.push_str("<math xmlns=\"http://www.w3.org/1998/Math/MathML\"");
    out.push_str(if display {
        " display=\"block\">"
    } else {
        " display=\"inline\">"
    });
    let mut style = if display { Style::Display } else { Style::Text };
    write_row(&mut out, items, &mut style);
    out.push_str("</math>");
    out
}

fn write_row(out: &mut String, items: &[Item], style: &mut Style) {
    out.push_str("<mrow>");
    for item in items {
        write_item(out, item, style);
    }
    out.push_str("</mrow>");
}

fn write_item(out: &mut String, item: &Item, style: &mut Style) {
    match item {
        Item::Atom(atom) => write_atom(out, atom, *style),
        Item::Style(new_style) => *style = *new_style,
        // `\mathchoice` is resolved against the style in hand, which is what
        // MathJax's MathChoice node does when it inherits attributes.
        Item::Choice {
            display,
            text,
            script,
            script_script,
        } => {
            let branch = match style.code() / 2 {
                0 => display,
                1 => text,
                2 => script,
                _ => script_script,
            };
            write_row(out, branch, style);
        }
        // Math glue is in mu, which is 1/18 of an em.
        Item::MuGlue(glue) => write_em_space(out, glue.width),
        Item::Glue(glue) => {
            let _ = write!(
                out,
                "<mspace width=\"{:.4}pt\"/>",
                f64::from(glue.width) / 65536.0
            );
        }
        Item::Leaders(leaders) => {
            let _ = write!(
                out,
                "<mspace width=\"{:.4}pt\"/>",
                f64::from(leaders.glue.width) / 65536.0
            );
        }
        Item::MuKern(kern) => write_em_space(out, *kern),
        Item::Kern(kern) | Item::ExplicitKern(kern) => {
            let _ = write!(
                out,
                "<mspace width=\"{:.4}pt\"/>",
                f64::from(*kern) / 65536.0
            );
        }
        Item::NonScript => {}
        Item::Middle(delimiter) => write_delimiter(out, *delimiter, Class::Open, true),
        Item::Penalty(_) => {}
        // A bare rule has no MathML counterpart; like a penalty it only
        // affects the box the formula is set into, not the notation.
        Item::Node(_) => {}
    }
}

/// A math unit as an `em`: one mu is a eighteenth of an em.
fn write_em_space(out: &mut String, mu: i32) {
    let em = f64::from(mu) / 65536.0 / 18.0;
    let _ = write!(out, "<mspace width=\"{em:.4}em\"/>");
}

fn write_atom(out: &mut String, atom: &Atom, style: Style) {
    let limits = atom.limits == Limits::Always;
    let has_sub = atom.sub.is_some();
    let has_sup = atom.sup.is_some();
    let tag = match (has_sub, has_sup, limits) {
        (false, false, _) => {
            write_nucleus(out, atom, style);
            return;
        }
        (true, true, true) => "munderover",
        (false, true, true) => "mover",
        (true, false, true) => "munder",
        (true, true, false) => "msubsup",
        (false, true, false) => "msup",
        (true, false, false) => "msub",
    };
    let _ = write!(out, "<{tag}>");
    write_nucleus(out, atom, style);
    if let Some(sub) = &atom.sub {
        write_script(out, sub, style.sub());
    }
    if let Some(sup) = &atom.sup {
        write_script(out, sup, style.sup());
    }
    let _ = write!(out, "</{tag}>");
}

fn write_script(out: &mut String, script: &Script, style: Style) {
    match script {
        Script::Char(ch) => write_char(out, *ch, Class::Ord),
        Script::List(items) => {
            let mut inner = style;
            write_row(out, items, &mut inner);
        }
    }
}

fn write_nucleus(out: &mut String, atom: &Atom, style: Style) {
    match &atom.nucleus {
        Nucleus::Char(ch) => write_char(out, *ch, atom.class),
        Nucleus::List(items) => {
            let mut inner = style;
            write_row(out, items, &mut inner);
        }
        Nucleus::Fraction(fraction) => write_fraction(out, fraction, style),
        Nucleus::Radical(radical) => write_radical(out, radical, style),
        Nucleus::LeftRight(pair) => {
            out.push_str("<mrow>");
            write_delimiter(out, pair.left, Class::Open, true);
            let mut inner = style;
            write_row(out, &pair.body, &mut inner);
            write_delimiter(out, pair.right, Class::Close, true);
            out.push_str("</mrow>");
        }
        Nucleus::Over(body) => {
            out.push_str("<menclose notation=\"top\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            out.push_str("</menclose>");
        }
        Nucleus::Under(body) => {
            out.push_str("<menclose notation=\"bottom\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            out.push_str("</menclose>");
        }
        Nucleus::OverBrace(body) => {
            out.push_str("<mover accent=\"true\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            write_stretchy(out, 0x23DE);
            out.push_str("</mover>");
        }
        Nucleus::UnderBrace(body) => {
            out.push_str("<munder accentunder=\"true\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            write_stretchy(out, 0x23DF);
            out.push_str("</munder>");
        }
        Nucleus::OverArrow { arrow, body } => {
            out.push_str("<mover accent=\"true\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            write_stretchy(out, arrow.scalar(false));
            out.push_str("</mover>");
        }
        Nucleus::UnderArrow { arrow, body } => {
            out.push_str("<munder accentunder=\"true\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            write_stretchy(out, arrow.scalar(true));
            out.push_str("</munder>");
        }
        Nucleus::WideAccent { accent, body } => {
            out.push_str("<mover accent=\"true\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            write_stretchy(out, accent.scalar());
            out.push_str("</mover>");
        }
        Nucleus::XArrow {
            arrow,
            above,
            below,
        } => {
            write_x_arrow(out, *arrow, above, below, style);
        }
        Nucleus::SideSet { pre, post, base } => {
            write_sideset(out, pre, post, base, style);
        }
        Nucleus::Accent {
            accent,
            body,
            bottom,
            ..
        } => {
            if *bottom {
                out.push_str("<munder accentunder=\"true\">");
            } else {
                out.push_str("<mover accent=\"true\">");
            }
            let mut inner = style;
            write_row(out, body, &mut inner);
            if let Some(scalars) = accent.wide_accent_candidates() {
                write_stretchy(out, scalars[0]);
            } else {
                write_char(out, *accent, Class::Ord);
            }
            out.push_str(if *bottom { "</munder>" } else { "</mover>" });
        }
        Nucleus::Boxed(body) => {
            out.push_str("<menclose notation=\"box\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            out.push_str("</menclose>");
        }
        Nucleus::Cancel { body, kind } => {
            let notation = match kind {
                CancelKind::Slash => "updiagonalstrike",
                CancelKind::Backslash => "downdiagonalstrike",
                CancelKind::Cross => "updiagonalstrike downdiagonalstrike",
                CancelKind::Strike => "horizontalstrike",
            };
            let _ = write!(out, "<menclose notation=\"{notation}\">");
            let mut inner = style;
            write_row(out, body, &mut inner);
            out.push_str("</menclose>");
        }
        Nucleus::Array(array) => {
            let align = match array.kind {
                ArrayKind::Cases => "left".to_string(),
                ArrayKind::Align => {
                    let columns = array.rows.iter().map(Vec::len).max().unwrap_or(0);
                    (0..columns)
                        .map(|i| if i % 2 == 0 { "right" } else { "left" })
                        .collect::<Vec<_>>()
                        .join(" ")
                }
                _ => "center".to_string(),
            };
            let (left, right) = array.kind.delimiters();
            let row = left.is_some() || right.is_some();
            if row {
                out.push_str("<mrow>");
            }
            if let Some(delimiter) = left {
                write_delimiter(out, delimiter, Class::Open, true);
            }
            let _ = write!(out, "<mtable columnalign=\"{align}\">");
            for row in &array.rows {
                out.push_str("<mtr>");
                for cell in row {
                    out.push_str("<mtd>");
                    let mut inner = style;
                    write_row(out, cell, &mut inner);
                    out.push_str("</mtd>");
                }
                out.push_str("</mtr>");
            }
            out.push_str("</mtable>");
            if let Some(delimiter) = right {
                write_delimiter(out, delimiter, Class::Close, true);
            }
            if row {
                out.push_str("</mrow>");
            }
        }
        Nucleus::Stack(lines) => {
            out.push_str("<mtable columnalign=\"center\">");
            for line in lines {
                out.push_str("<mtr><mtd>");
                let mut inner = style;
                write_row(out, line, &mut inner);
                out.push_str("</mtd></mtr>");
            }
            out.push_str("</mtable>");
        }
        Nucleus::Text { pieces, family } => {
            let _ = write!(out, "<mtext mathvariant=\"{}\">", variant(*family));
            for piece in pieces {
                match piece {
                    TextPiece::Char(ch) => push_char(out, char::from(*ch)),
                    TextPiece::Space => out.push(' '),
                }
            }
            out.push_str("</mtext>");
        }
        Nucleus::Box(boxed) => {
            // A box is grouping in MathML; there is no hbox or vbox element.
            let mut inner = style;
            write_row(out, &boxed.body, &mut inner);
        }
        Nucleus::Phantom(phantom) => write_phantom(out, phantom, style),
        Nucleus::BigDelimiter { delimiter, .. } => {
            // A `\big` is a fixed size, so it does not stretch.
            write_delimiter(out, *delimiter, Class::Open, false);
        }
        Nucleus::Node(node) => write_node(out, node),
        // A `\vcenter` is the box it centers; MathML has no baseline of its
        // own to move it against, so the contents are what is written.
        Nucleus::VCenter(node) => write_node(out, node),
        Nucleus::Empty => out.push_str("<mrow></mrow>"),
    }
}

fn write_x_arrow(
    out: &mut String,
    arrow: ArrowAccent,
    above: &[Item],
    below: &[Item],
    style: Style,
) {
    let has_above = !above.is_empty();
    let has_below = !below.is_empty();
    let tag = match (has_above, has_below) {
        (false, false) => {
            write_stretchy(out, arrow.relation_scalar());
            return;
        }
        (true, false) => "mover",
        (false, true) => "munder",
        (true, true) => "munderover",
    };
    let _ = write!(out, "<{tag}>");
    write_stretchy(out, arrow.relation_scalar());
    if has_below {
        let mut inner = style;
        write_row(out, below, &mut inner);
    }
    if has_above {
        let mut inner = style;
        write_row(out, above, &mut inner);
    }
    let _ = write!(out, "</{tag}>");
}

/// The scripts of a sideset argument when it is a single scripted empty atom,
/// as `_a^b` or `^a` parses.
fn side_scripts(items: &[Item]) -> Option<(Option<&Script>, Option<&Script>)> {
    if items.is_empty() {
        return Some((None, None));
    }
    let [Item::Atom(atom)] = items else {
        return None;
    };
    if atom.class != Class::Ord || !matches!(atom.nucleus, Nucleus::Empty) {
        return None;
    }
    Some((atom.sub.as_ref(), atom.sup.as_ref()))
}

fn write_optional_script(out: &mut String, script: Option<&Script>, style: Style) {
    match script {
        Some(script) => write_script(out, script, style),
        None => out.push_str("<none/>"),
    }
}

fn write_sideset(out: &mut String, pre: &[Item], post: &[Item], base: &[Item], style: Style) {
    if let (Some((pre_sub, pre_sup)), Some((post_sub, post_sup))) =
        (side_scripts(pre), side_scripts(post))
    {
        out.push_str("<mmultiscripts>");
        let mut inner = style;
        write_row(out, base, &mut inner);
        write_optional_script(out, post_sub, style);
        write_optional_script(out, post_sup, style);
        out.push_str("<mprescripts/>");
        write_optional_script(out, pre_sub, style);
        write_optional_script(out, pre_sup, style);
        out.push_str("</mmultiscripts>");
        return;
    }
    out.push_str("<mrow>");
    if !pre.is_empty() {
        let mut inner = style;
        write_row(out, pre, &mut inner);
    }
    let mut inner = style;
    write_row(out, base, &mut inner);
    if !post.is_empty() {
        let mut inner = style;
        write_row(out, post, &mut inner);
    }
    out.push_str("</mrow>");
}

fn write_fraction(out: &mut String, fraction: &Fraction, style: Style) {
    let delimited = !is_null(fraction.left) || !is_null(fraction.right);
    if delimited {
        out.push_str("<mrow>");
        write_delimiter(out, fraction.left, Class::Open, true);
    }
    let mut attrs = String::new();
    if fraction.bar == Bar::None {
        attrs.push_str(" linethickness=\"0\"");
    }
    match fraction.align {
        FractionAlign::Left => attrs.push_str(" numalign=\"left\" denomalign=\"left\""),
        FractionAlign::Right => attrs.push_str(" numalign=\"right\" denomalign=\"right\""),
        FractionAlign::Center => {}
    }
    let _ = write!(out, "<mfrac{attrs}>");
    let mut numerator = style.num();
    write_row(out, &fraction.numerator, &mut numerator);
    let mut denominator = style.denom();
    write_row(out, &fraction.denominator, &mut denominator);
    out.push_str("</mfrac>");
    if delimited {
        write_delimiter(out, fraction.right, Class::Close, true);
        out.push_str("</mrow>");
    }
}

fn write_radical(out: &mut String, radical: &Radical, style: Style) {
    match &radical.index {
        Some(index) => {
            out.push_str("<mroot>");
            let mut body = style.cramped();
            write_row(out, &radical.body, &mut body);
            let mut index_style = style.sup();
            write_row(out, index, &mut index_style);
            out.push_str("</mroot>");
        }
        None => {
            out.push_str("<msqrt>");
            let mut body = style.cramped();
            write_row(out, &radical.body, &mut body);
            out.push_str("</msqrt>");
        }
    }
}

fn write_phantom(out: &mut String, phantom: &Phantom, style: Style) {
    out.push_str("<mphantom>");
    let mut inner = style;
    write_row(out, &phantom.body, &mut inner);
    out.push_str("</mphantom>");
}

fn write_delimiter(out: &mut String, delimiter: Delimiter, class: Class, stretchy: bool) {
    if is_null(delimiter) {
        return;
    }
    write_char_with(out, delimiter.small, class, stretchy);
}

/// The `mathvariant` a text family names.
fn variant(family: u8) -> &'static str {
    match family {
        1 => "italic",
        5 => "sans-serif",
        6 => "bold",
        7 => "monospace",
        _ => "normal",
    }
}

/// A null delimiter draws nothing, so it has no MathML element.
fn is_null(delimiter: Delimiter) -> bool {
    let null = |ch: MathChar| ch.family == 0 && ch.ch == 0;
    null(delimiter.small) && null(delimiter.large)
}

fn write_stretchy(out: &mut String, scalar: u32) {
    out.push_str("<mo stretchy=\"true\">");
    push_char(out, char::from_u32(scalar).unwrap_or('?'));
    out.push_str("</mo>");
}

fn write_char(out: &mut String, ch: MathChar, class: Class) {
    write_char_with(out, ch, class, false);
}

fn write_char_with(out: &mut String, ch: MathChar, class: Class, stretchy: bool) {
    let c = char_of(ch);
    let tag = if class == Class::Ord && c.is_alphabetic() {
        "mi"
    } else if class == Class::Ord && c.is_ascii_digit() {
        "mn"
    } else {
        "mo"
    };
    if stretchy {
        let _ = write!(out, "<{tag} stretchy=\"true\">");
    } else {
        let _ = write!(out, "<{tag}>");
    }
    push_char(out, c);
    let _ = write!(out, "</{tag}>");
}

/// The Unicode character a math char stands for.
///
/// The font's code is not a Unicode scalar: `\alpha` is family 1, code 0x0B,
/// which would print a vertical tab.  The command table is the bridge: the
/// packed family-and-code names a command, and that command names a
/// character.
fn char_of(ch: MathChar) -> char {
    let packed = (u16::from(ch.family) << 8) | (u16::try_from(ch.ch).unwrap_or(0) & 0xFF);
    if let Some((name, _)) = symbols::COMMANDS
        .iter()
        .find(|(_, code)| (code & 0x0FFF) == packed)
    {
        if let Some((character, _)) = UNICODE.iter().find(|(_, known)| known == name) {
            return *character;
        }
    }
    char::from_u32(ch.ch).unwrap_or('?')
}

fn push_char(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        _ => out.push(c),
    }
}

/// A box the caller built, written as the material it holds: a horizontal
/// list is one row, a vertical list one row per box, and a glyph its
/// character.
fn write_node(out: &mut String, node: &Node) {
    match node {
        Node::HList(boxed) => {
            out.push_str("<mrow>");
            for child in &boxed.list {
                write_node(out, child);
            }
            out.push_str("</mrow>");
        }
        Node::VList(boxed) => {
            out.push_str("<mtable>");
            for child in &boxed.list {
                if matches!(child, Node::Glue(_) | Node::Kern(_) | Node::Penalty(_)) {
                    continue;
                }
                out.push_str("<mtr><mtd>");
                write_node(out, child);
                out.push_str("</mtd></mtr>");
            }
            out.push_str("</mtable>");
        }
        Node::Glyph(glyph) => write_plain_char(out, glyph.ch),
        Node::Ligature(ligature) => write_plain_char(out, ligature.ch),
        Node::Glue(glue) => write_pt_space(out, glue.width),
        Node::Kern(width) => write_pt_space(out, *width),
        Node::Rule(rule) => {
            let _ = write!(
                out,
                "<mspace width=\"{:.4}pt\" height=\"{:.4}pt\" depth=\"{:.4}pt\"/>",
                f64::from(rule.dims.width) / 65536.0,
                f64::from(rule.dims.height) / 65536.0,
                f64::from(rule.dims.depth) / 65536.0
            );
        }
        // Penalties, marks and whatsits say nothing a reader can see.
        _ => {}
    }
}

/// One character of a box, in the element its shape asks for.
fn write_plain_char(out: &mut String, code: u32) {
    let Some(c) = char::from_u32(code) else {
        return;
    };
    let tag = if c.is_alphabetic() {
        "mi"
    } else if c.is_ascii_digit() {
        "mn"
    } else {
        "mo"
    };
    let _ = write!(out, "<{tag}>");
    push_char(out, c);
    let _ = write!(out, "</{tag}>");
}

fn write_pt_space(out: &mut String, width: i32) {
    let _ = write!(
        out,
        "<mspace width=\"{:.4}pt\"/>",
        f64::from(width) / 65536.0
    );
}
