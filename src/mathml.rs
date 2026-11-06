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

use crate::atom::{
    Atom, Bar, CancelKind, Class, Fraction, Item, Limits, MathChar, Nucleus, Phantom, Radical,
    Script, TextPiece,
};
use crate::delim::Delimiter;
use crate::parse::UNICODE;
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
    write_row(&mut out, items);
    out.push_str("</math>");
    out
}

fn write_row(out: &mut String, items: &[Item]) {
    out.push_str("<mrow>");
    for item in items {
        write_item(out, item);
    }
    out.push_str("</mrow>");
}

fn write_item(out: &mut String, item: &Item) {
    match item {
        Item::Atom(atom) => write_atom(out, atom),
        Item::Style(_) => {}
        Item::MuGlue(_) | Item::MuKern(_) | Item::Kern(_) | Item::NonScript => {}
        Item::Middle(delimiter) => write_delimiter(out, *delimiter, Class::Open),
        Item::Penalty(_) | Item::Choice { .. } => {}
    }
}

fn write_atom(out: &mut String, atom: &Atom) {
    let limits = atom.limits == Limits::Always;
    let has_sub = atom.sub.is_some();
    let has_sup = atom.sup.is_some();
    let tag = match (has_sub, has_sup, limits) {
        (false, false, _) => {
            write_nucleus(out, atom);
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
    write_nucleus(out, atom);
    if let Some(sub) = &atom.sub {
        write_script(out, sub);
    }
    if let Some(sup) = &atom.sup {
        write_script(out, sup);
    }
    let _ = write!(out, "</{tag}>");
}

fn write_script(out: &mut String, script: &Script) {
    match script {
        Script::Char(ch) => write_char(out, *ch, Class::Ord),
        Script::List(items) => write_row(out, items),
    }
}

fn write_nucleus(out: &mut String, atom: &Atom) {
    match &atom.nucleus {
        Nucleus::Char(ch) => write_char(out, *ch, atom.class),
        Nucleus::List(items) => write_row(out, items),
        Nucleus::Fraction(fraction) => write_fraction(out, fraction),
        Nucleus::Radical(radical) => write_radical(out, radical),
        Nucleus::LeftRight(pair) => {
            out.push_str("<mrow>");
            write_delimiter(out, pair.left, Class::Open);
            write_row(out, &pair.body);
            write_delimiter(out, pair.right, Class::Close);
            out.push_str("</mrow>");
        }
        Nucleus::Over(body) => {
            out.push_str("<menclose notation=\"top\">");
            write_row(out, body);
            out.push_str("</menclose>");
        }
        Nucleus::Under(body) => {
            out.push_str("<menclose notation=\"bottom\">");
            write_row(out, body);
            out.push_str("</menclose>");
        }
        Nucleus::Accent { accent, body } => {
            out.push_str("<mover accent=\"true\">");
            write_row(out, body);
            write_char(out, *accent, Class::Ord);
            out.push_str("</mover>");
        }
        Nucleus::Boxed(body) => {
            out.push_str("<menclose notation=\"box\">");
            write_row(out, body);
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
            write_row(out, body);
            out.push_str("</menclose>");
        }
        Nucleus::Stack(lines) => {
            out.push_str("<mtable>");
            for line in lines {
                out.push_str("<mtr><mtd>");
                write_row(out, line);
                out.push_str("</mtd></mtr>");
            }
            out.push_str("</mtable>");
        }
        Nucleus::Text { pieces, .. } => {
            out.push_str("<mtext>");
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
            write_row(out, &boxed.body);
        }
        Nucleus::Phantom(phantom) => write_phantom(out, phantom),
        Nucleus::BigDelimiter { delimiter, .. } => {
            write_delimiter(out, *delimiter, Class::Open);
        }
        Nucleus::Node(_) | Nucleus::Empty => out.push_str("<mrow></mrow>"),
    }
}

fn write_fraction(out: &mut String, fraction: &Fraction) {
    let delimited = !is_null(fraction.left) || !is_null(fraction.right);
    if delimited {
        out.push_str("<mrow>");
        write_delimiter(out, fraction.left, Class::Open);
    }
    let _ = write!(
        out,
        "<mfrac{}>",
        if fraction.bar == Bar::None {
            " linethickness=\"0\""
        } else {
            ""
        }
    );
    write_row(out, &fraction.numerator);
    write_row(out, &fraction.denominator);
    out.push_str("</mfrac>");
    if delimited {
        write_delimiter(out, fraction.right, Class::Close);
        out.push_str("</mrow>");
    }
}

fn write_radical(out: &mut String, radical: &Radical) {
    match &radical.index {
        Some(index) => {
            out.push_str("<mroot>");
            write_row(out, &radical.body);
            write_row(out, index);
            out.push_str("</mroot>");
        }
        None => {
            out.push_str("<msqrt>");
            write_row(out, &radical.body);
            out.push_str("</msqrt>");
        }
    }
}

fn write_phantom(out: &mut String, phantom: &Phantom) {
    out.push_str("<mphantom>");
    write_row(out, &phantom.body);
    out.push_str("</mphantom>");
}

fn write_delimiter(out: &mut String, delimiter: Delimiter, class: Class) {
    if is_null(delimiter) {
        return;
    }
    write_char(out, delimiter.small, class);
}

/// A null delimiter draws nothing, so it has no MathML element.
fn is_null(delimiter: Delimiter) -> bool {
    let null = |ch: MathChar| ch.family == 0 && ch.ch == 0;
    null(delimiter.small) && null(delimiter.large)
}

fn write_char(out: &mut String, ch: MathChar, class: Class) {
    let c = char_of(ch);
    let tag = if class == Class::Ord && c.is_alphabetic() {
        "mi"
    } else if class == Class::Ord && c.is_ascii_digit() {
        "mn"
    } else {
        "mo"
    };
    let _ = write!(out, "<{tag}>");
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
