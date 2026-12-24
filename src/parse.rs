//! A formula string to a math list: the standalone front door.
//!
//! KaTeX and MathJax take an expression and return something drawable; a
//! Markdown renderer hands them the text between `$...$` and gets a result.
//! This is the same door for Prelum: [`Formula::parse`] reads the expression,
//! [`Formula::layout`] sets it, and [`render`] does both in one call.
//!
//! The parser is small on purpose.  It reads what a formula is made of --
//! characters, the commands plain TeX gives a math code to, braced groups,
//! scripts, the class and family commands, the spacing commands, the four
//! style commands, fractions and their bars, radicals and the
//! `\left...\right` pair -- and refuses the rest with [`Error::Unsupported`]
//! rather than guessing.  Text in math is the next slice; a caller that meets
//! it gets an error with its position, not a wrong picture.
//!
//! # Example
//!
//! ```no_run
//! use prelum_math::{render, Families};
//!
//! # fn fonts() -> Families<'static> { unimplemented!() }
//! let formula = render(r"\alpha + \beta", false, &fonts()).unwrap();
//! ```
//!
//! The output is an [`HList`](prelum_box::HList): the caller decides where it
//! goes, which is what lets the same formula be a paragraph, an SVG element
//! or a test fixture.

use core::fmt;

use prelum_box::{Glue, HList, Scaled};

use crate::atom::{
    ArrayKind, ArrowAccent, Atom, Bar, BoxKind, CancelKind, Class, Fraction, FractionAlign, Item,
    LeftRight, Limits, MathArray, MathBox, MathChar, Nucleus, Phantom, Radical, Script, TextPiece,
    WideAccentKind,
};
use crate::convert::{mlist_to_hlist, Parameters};
use crate::delim::Delimiter;
use crate::fonts::MathFonts;
use crate::style::Style;
use crate::symbols;

/// A formula, read and ready to be set.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Formula {
    items: Vec<Item>,
}

/// Why a formula could not be read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Error {
    /// A control sequence the crate does not know.
    UnknownCommand {
        /// The name, with its backslash.
        name: String,
        /// The byte offset of the backslash.
        at: usize,
    },
    /// A construct the crate does not implement yet.
    Unsupported {
        /// What it is, in the words a message uses.
        what: &'static str,
        /// The byte offset where it starts.
        at: usize,
    },
    /// A command that needs an argument and has none.
    MissingArgument {
        /// What was being read.
        what: &'static str,
        /// The byte offset where the argument should be.
        at: usize,
    },
    /// A `{` without its `}`.
    Unbalanced {
        /// The byte offset where the input ended.
        at: usize,
    },
    /// A second `^` or `_` on the same atom.
    DoubleScript {
        /// `"superscript"` or `"subscript"`.
        which: &'static str,
        /// The byte offset of the second marker.
        at: usize,
    },
    /// A `\right` with no `\left` in front of it.
    UnmatchedRight {
        /// The byte offset of the backslash.
        at: usize,
    },
    /// A `\left` that the input ended before its `\right`.
    MissingRight {
        /// The byte offset where the input ended.
        at: usize,
    },
    /// Something that is not a delimiter where one was needed.
    BadDelimiter {
        /// The byte offset where it starts.
        at: usize,
    },
    /// A `\of` with no `\root` in front of it.
    UnmatchedOf {
        /// The byte offset of the backslash.
        at: usize,
    },
    /// A list that the input ended before its terminator.
    Unclosed {
        /// What was left open, in the words a message uses.
        what: &'static str,
        /// The byte offset where the input ended.
        at: usize,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::UnknownCommand { name, at } => {
                write!(f, "unknown math command {name} at byte {at}")
            }
            Error::Unsupported { what, at } => {
                write!(f, "{what} is not implemented in math (at byte {at})")
            }
            Error::MissingArgument { what, at } => {
                write!(f, "{what} needs an argument (at byte {at})")
            }
            Error::Unbalanced { at } => write!(f, "unbalanced brace (at byte {at})"),
            Error::DoubleScript { which, at } => {
                write!(f, "double {which} (at byte {at})")
            }
            Error::UnmatchedRight { at } => write!(f, "\\right has no \\left (at byte {at})"),
            Error::MissingRight { at } => write!(f, "unmatched \\left (at byte {at})"),
            Error::BadDelimiter { at } => write!(f, "not a delimiter (at byte {at})"),
            Error::UnmatchedOf { at } => write!(f, "\\of has no \\root (at byte {at})"),
            Error::Unclosed { what, at } => write!(f, "{what} was not closed (at byte {at})"),
        }
    }
}

impl std::error::Error for Error {}

impl Formula {
    /// Read a formula.
    ///
    /// # Errors
    ///
    /// Fails on a command the crate does not know, on a construct it does not
    /// implement, or on a brace that does not balance.
    pub fn parse(tex: &str) -> Result<Formula, Error> {
        let mut parser = Parser {
            source: tex.as_bytes(),
            at: 0,
            family: None,
            env_stop: EnvStop::Cell,
        };
        Ok(Formula {
            items: parser.list(Terminator::End)?,
        })
    }

    /// The items the formula was read into.
    #[must_use]
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Set the formula in `style`, with plain TeX's parameters.
    #[must_use]
    pub fn layout(&self, style: Style, fonts: &impl MathFonts) -> HList {
        self.layout_with(style, fonts, &Parameters::PLAIN)
    }

    /// The same, with the parameters the caller supplies.
    #[must_use]
    pub fn layout_with(&self, style: Style, fonts: &impl MathFonts, params: &Parameters) -> HList {
        // No paragraph is being built here, so no line-breaking penalties.
        mlist_to_hlist(&self.items, style, fonts, params)
    }
}

/// Read and set a formula in one call.
///
/// `display` selects display style (a formula on its own line) rather than
/// text style, the same distinction KaTeX's `displayMode` makes.
///
/// # Errors
///
/// As [`Formula::parse`].
pub fn render(tex: &str, display: bool, fonts: &impl MathFonts) -> Result<HList, Error> {
    let style = if display { Style::Display } else { Style::Text };
    Ok(Formula::parse(tex)?.layout(style, fonts))
}

/// A formula being read.
struct Parser<'a> {
    source: &'a [u8],
    at: usize,
    /// The family a variable character is set in, when a family switch said.
    /// `None` means the math code's own family.
    family: Option<u8>,
    /// Why the last list inside an environment stopped.
    env_stop: EnvStop,
}

/// What an infix fraction command says: its line and its two delimiters.
struct BarSpec {
    /// The line between the halves.
    bar: Bar,
    /// The delimiter on the left.
    left: Delimiter,
    /// The delimiter on the right.
    right: Delimiter,
}

/// What ends a math list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Terminator {
    /// The end of the input.
    End,
    /// The `}` that closes a group.
    Brace,
    /// The `\right` that closes a `\left`.
    Right,
    /// The `]` that closes a root index.
    Bracket,
    /// The `]` that closes an optional label.
    Label,
    /// The `\of` that closes a `\root`'s index.
    Of,
    /// A `\\` that ends one line of a `\substack`, or its closing brace.
    Row,
    /// A cell, row or `\end` inside an environment.
    Env,
}

/// Why a list inside an environment stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EnvStop {
    /// `&`: the next cell.
    Cell,
    /// `\\`: the next row.
    Row,
    /// `\end`: the environment is done.
    End,
}

impl Parser<'_> {
    /// The items up to `terminator`, which is consumed when it is there.
    fn list(&mut self, terminator: Terminator) -> Result<Vec<Item>, Error> {
        // A family switch lasts to the end of its group, so the list saves
        // the one it inherited and puts it back before it returns.
        let family = self.family;
        let mut items = Vec::new();
        loop {
            self.space();
            let Some(byte) = self.peek() else {
                return match terminator {
                    Terminator::End => Ok(items),
                    Terminator::Brace => Err(Error::Unbalanced { at: self.at }),
                    Terminator::Right => Err(Error::MissingRight { at: self.at }),
                    Terminator::Bracket => Err(Error::Unclosed {
                        what: "the index of a radical",
                        at: self.at,
                    }),
                    Terminator::Label => Err(Error::Unclosed {
                        what: "an optional label",
                        at: self.at,
                    }),
                    Terminator::Of => Err(Error::Unclosed {
                        what: "\\root",
                        at: self.at,
                    }),
                    Terminator::Row => Err(Error::Unclosed {
                        what: "\\substack",
                        at: self.at,
                    }),
                    Terminator::Env => Err(Error::Unclosed {
                        what: "an environment",
                        at: self.at,
                    }),
                };
            };
            if terminator == Terminator::Brace && byte == b'}' {
                self.at += 1;
                self.family = family;
                return Ok(items);
            }
            if matches!(terminator, Terminator::Bracket | Terminator::Label) && byte == b']' {
                self.at += 1;
                self.family = family;
                return Ok(items);
            }
            if terminator == Terminator::Right && self.at_command("right") {
                // `\right` ends the group `\left` opened; its delimiter is
                // what the caller reads next (tex.web:22369).
                self.at += 1 + "right".len();
                self.family = family;
                return Ok(items);
            }
            if terminator == Terminator::Env {
                if byte == b'&' {
                    self.at += 1;
                    self.env_stop = EnvStop::Cell;
                    self.family = family;
                    return Ok(items);
                }
                if self.at_double_backslash() {
                    self.at += 2;
                    self.env_stop = EnvStop::Row;
                    self.family = family;
                    return Ok(items);
                }
                if self.at_command("end") {
                    self.at += 1 + "end".len();
                    self.env_stop = EnvStop::End;
                    self.family = family;
                    return Ok(items);
                }
            }
            if terminator == Terminator::Row && self.at_double_backslash() {
                // `\\` ends one line of a `\substack`.
                self.at += 2;
                self.family = family;
                return Ok(items);
            }
            if terminator == Terminator::Of && self.at_command("of") {
                // `\of` belongs to `\root`; the caller consumes it.
                self.family = family;
                return Ok(items);
            }
            match byte {
                b'{' => {
                    self.at += 1;
                    let inner = self.list(Terminator::Brace)?;
                    items.push(Item::Atom(Atom::new(Class::Ord, Nucleus::List(inner))));
                    self.scripts(&mut items)?;
                }
                b'}' => {
                    if terminator == Terminator::Env {
                        return Err(Error::Unclosed {
                            what: "an environment",
                            at: self.at,
                        });
                    }
                    if terminator == Terminator::Row {
                        self.at += 1;
                        self.family = family;
                        return Ok(items);
                    }
                    return Err(Error::Unbalanced { at: self.at });
                }
                // A script with nothing in front of it gets a dummy atom, as
                // `{}^2` does (tex.web:22197).
                b'^' | b'_' => {
                    items.push(Item::Atom(Atom::new(Class::Ord, Nucleus::Empty)));
                    self.scripts(&mut items)?;
                }
                // An apostrophe is a superscript prime, as `\prime` is; a
                // run of them makes a run of prime atoms.
                b'\'' => {
                    let start = self.at;
                    let mut primes = Vec::new();
                    while self.peek() == Some(b'\'') {
                        self.at += 1;
                        primes.push(Item::Atom(Atom::new(
                            Class::Ord,
                            Nucleus::Char(MathChar::new(2, 0x30)),
                        )));
                    }
                    if !matches!(items.last(), Some(Item::Atom(_))) {
                        items.push(Item::Atom(Atom::new(Class::Ord, Nucleus::Empty)));
                    }
                    let Some(Item::Atom(atom)) = items.last_mut() else {
                        unreachable!("the last item was made an atom");
                    };
                    if atom.sup.is_some() {
                        return Err(Error::DoubleScript {
                            which: "superscript",
                            at: start,
                        });
                    }
                    atom.sup = Some(Script::List(primes));
                }
                b'&' => {
                    return Err(Error::Unsupported {
                        what: "an alignment tab outside an environment",
                        at: self.at,
                    });
                }
                b'$' => {
                    return Err(Error::Unsupported {
                        what: "math shift",
                        at: self.at,
                    });
                }
                b'%' => self.comment(),
                b'\\' => {
                    if let Some(spec) = self.bar()? {
                        // The bar takes the list so far as its numerator and
                        // the rest of the group as its denominator
                        // (tex.web:22210).
                        let numerator = core::mem::take(&mut items);
                        let denominator = self.list(terminator)?;
                        self.family = family;
                        return Ok(vec![Item::Atom(Atom::new(
                            Class::Inner,
                            Nucleus::Fraction(Box::new(Fraction {
                                numerator,
                                denominator,
                                bar: spec.bar,
                                left: spec.left,
                                right: spec.right,
                                align: FractionAlign::Center,
                            })),
                        ))]);
                    }
                    if let Some((limits, len)) = self.limit_switch() {
                        // `\limits` and `\nolimits` describe the operator in
                        // front of them, not an item of their own
                        // (tex.web:22024).
                        let at = self.at;
                        self.at += len;
                        let Some(Item::Atom(atom)) = items.last_mut() else {
                            return Err(Error::Unsupported {
                                what: "a limit control with no operator in front of it",
                                at,
                            });
                        };
                        if atom.class != Class::Op {
                            return Err(Error::Unsupported {
                                what: "a limit control after something that is not an operator",
                                at,
                            });
                        }
                        atom.limits = limits;
                        // The scripts that follow belong to the operator,
                        // not to a dummy atom.
                        self.scripts(&mut items)?;
                        continue;
                    }
                    if let Some(item) = self.command()? {
                        items.push(item);
                        self.scripts(&mut items)?;
                    }
                }
                _ => {
                    items.push(self.character()?);
                    self.scripts(&mut items)?;
                }
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    /// Whether the cursor is at a `\\` pair.
    fn at_double_backslash(&self) -> bool {
        self.peek() == Some(b'\\') && self.source.get(self.at + 1) == Some(&b'\\')
    }

    /// Whether the cursor is at the control word `name`, and not at a longer
    /// word that begins with it.
    fn at_command(&self, name: &str) -> bool {
        if self.peek() != Some(b'\\') {
            return false;
        }
        let after = self.at + 1 + name.len();
        self.source[self.at + 1..].starts_with(name.as_bytes())
            && !matches!(self.source.get(after), Some(byte) if byte.is_ascii_alphabetic())
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn comment(&mut self) {
        while let Some(byte) = self.peek() {
            self.at += 1;
            if byte == b'\n' {
                break;
            }
        }
    }

    /// An infix fraction command, if the next control word is one.
    ///
    /// `\over`, `\atop` and `\above` stand between a fraction's halves;
    /// `\above` reads its thickness first, and the `*withdelims` forms read
    /// two delimiters before it (tex.web:22210).
    fn bar(&mut self) -> Result<Option<BarSpec>, Error> {
        let Some(name) = self.peek_word() else {
            return Ok(None);
        };
        let delimited = name.ends_with("withdelims");
        let bar = match name {
            "over" | "overwithdelims" => Some(Bar::Default),
            "atop" | "atopwithdelims" | "choose" => Some(Bar::None),
            "above" | "abovewithdelims" => None,
            _ => return Ok(None),
        };
        self.at += 1 + name.len();
        let (left, right) = if name == "choose" {
            // `\choose` is `\atopwithdelims()`.
            (
                delimiter_char(b'(').expect("the parenthesis is a delimiter"),
                delimiter_char(b')').expect("the parenthesis is a delimiter"),
            )
        } else if delimited {
            (
                self.delimiter("a delimiter after a fraction command")?,
                self.delimiter("a delimiter after a fraction command")?,
            )
        } else {
            (Delimiter::NULL, Delimiter::NULL)
        };
        let bar = match bar {
            Some(bar) => bar,
            None => Bar::Thickness(self.dimension("a thickness")?),
        };
        Ok(Some(BarSpec { bar, left, right }))
    }

    /// The infix fraction command at the cursor, if the control word is one
    /// of the seven.  The name is returned so that the caller knows how far
    /// to advance without holding a borrow of the source.
    fn peek_word(&self) -> Option<&'static str> {
        if self.peek() != Some(b'\\') {
            return None;
        }
        let start = self.at + 1;
        let mut end = start;
        while matches!(self.source.get(end), Some(byte) if byte.is_ascii_alphabetic()) {
            end += 1;
        }
        match &self.source[start..end] {
            b"over" => Some("over"),
            b"atop" => Some("atop"),
            b"above" => Some("above"),
            b"choose" => Some("choose"),
            b"overwithdelims" => Some("overwithdelims"),
            b"atopwithdelims" => Some("atopwithdelims"),
            b"abovewithdelims" => Some("abovewithdelims"),
            _ => None,
        }
    }

    /// A number with an optional decimal part: the numerator, its scale,
    /// and whether it was negated.
    fn number(&mut self, what: &'static str) -> Result<(i128, i128, bool), Error> {
        self.space();
        let at = self.at;
        let negative = match self.peek() {
            Some(b'-') => {
                self.at += 1;
                true
            }
            Some(b'+') => {
                self.at += 1;
                false
            }
            _ => false,
        };
        let mut whole: i128 = 0;
        let mut digits = false;
        while let Some(byte) = self.peek() {
            if !byte.is_ascii_digit() {
                break;
            }
            whole = whole * 10 + i128::from(byte - b'0');
            self.at += 1;
            digits = true;
        }
        let mut fraction: i128 = 0;
        let mut scale: i128 = 1;
        if self.peek() == Some(b'.') {
            self.at += 1;
            while let Some(byte) = self.peek() {
                if !byte.is_ascii_digit() {
                    break;
                }
                fraction = fraction * 10 + i128::from(byte - b'0');
                scale *= 10;
                self.at += 1;
                digits = true;
            }
        }
        if !digits {
            return Err(Error::MissingArgument { what, at });
        }
        Ok((whole * scale + fraction, scale, negative))
    }

    /// A dimension: a number, an optional fraction, and a unit.
    ///
    /// The units are the ones TeX knows; `em` and `ex` need a font, which
    /// this crate does not have at parse time.
    fn dimension(&mut self, what: &'static str) -> Result<Scaled, Error> {
        let at = self.at;
        let (numerator, scale, negative) = self.number(what)?;
        self.space();
        let start = self.at;
        while matches!(self.peek(), Some(byte) if byte.is_ascii_alphabetic()) {
            self.at += 1;
        }
        let unit = core::str::from_utf8(&self.source[start..self.at]).expect("ASCII");
        // The unit as a fraction of a point.
        let (num, den): (i128, i128) = match unit {
            "pt" => (1, 1),
            "pc" => (12, 1),
            "in" => (7227, 100),
            "bp" => (7227, 7200),
            "cm" => (7227, 254),
            "mm" => (7227, 2540),
            "dd" => (1238, 1157),
            "cc" => (14856, 1157),
            "sp" => (1, 65536),
            "em" | "ex" => {
                return Err(Error::Unsupported {
                    what: "a font-relative unit",
                    at: start,
                });
            }
            _ => {
                return Err(Error::Unsupported {
                    what: "a unit",
                    at: start,
                });
            }
        };
        // A point is 65536 scaled points, so the value is the number times
        // the unit, rounded to the nearest scaled point.
        let product = numerator * num * 65536;
        let divisor = scale * den;
        let mut value = (product + divisor / 2) / divisor;
        if negative {
            value = -value;
        }
        Scaled::try_from(value).map_err(|_| Error::Unsupported {
            what: "a dimension this large",
            at,
        })
    }

    /// A dimension in math units: a number followed by `mu`.
    ///
    /// The result is in the "mu-scaled" units `Item::MuGlue` and
    /// `Item::MuKern` use, where 65536 is one mu; `mu_mult` turns it into
    /// scaled points at layout time (tex.web:14091).
    fn mu_dimension(&mut self, what: &'static str) -> Result<Scaled, Error> {
        let at = self.at;
        let (numerator, scale, negative) = self.number(what)?;
        self.space();
        if !self.source[self.at..].starts_with(b"mu") {
            return Err(Error::Unsupported {
                what: "a unit other than mu",
                at: self.at,
            });
        }
        self.at += 2;
        let mut value = (numerator * 65536 + scale / 2) / scale;
        if negative {
            value = -value;
        }
        Scaled::try_from(value).map_err(|_| Error::Unsupported {
            what: "a dimension this large",
            at,
        })
    }

    /// The glue of `\mskip`: a width in mu, with optional finite `plus` and
    /// `minus` components.  Infinite stretch needs an order the crate does
    /// not model here.
    fn mu_glue(&mut self) -> Result<Glue, Error> {
        let width = self.mu_dimension("a mu skip")?;
        let mut stretch = 0;
        let mut shrink = 0;
        if self.eat_word(b"plus") {
            stretch = self.mu_dimension("a stretch")?;
        }
        if self.eat_word(b"minus") {
            shrink = self.mu_dimension("a shrink")?;
        }
        Ok(Glue::new(width, stretch, shrink))
    }

    /// Consume the plain word `word` if it stands at the cursor and is not
    /// the start of a longer word.
    fn eat_word(&mut self, word: &[u8]) -> bool {
        self.space();
        if self.source[self.at..].starts_with(word)
            && !matches!(self.source.get(self.at + word.len()), Some(byte) if byte.is_ascii_alphabetic())
        {
            self.at += word.len();
            true
        } else {
            false
        }
    }

    /// Attach the `^` and `_` fields that follow the last item.
    ///
    /// TeX attaches a script to the noad at the tail of the list, and makes a
    /// dummy one when the tail is not a noad (tex.web:22183).  A second
    /// marker for the same slot is "Double superscript" there and an error
    /// here.
    fn scripts(&mut self, items: &mut Vec<Item>) -> Result<(), Error> {
        loop {
            self.space();
            let Some(marker) = self.peek() else {
                return Ok(());
            };
            let superscript = match marker {
                b'^' => true,
                b'_' => false,
                _ => return Ok(()),
            };
            let at = self.at;
            self.at += 1;
            let which = if superscript {
                "superscript"
            } else {
                "subscript"
            };
            let field = self.script_field(which)?;
            if !matches!(items.last(), Some(Item::Atom(_))) {
                items.push(Item::Atom(Atom::new(Class::Ord, Nucleus::Empty)));
            }
            let Some(Item::Atom(atom)) = items.last_mut() else {
                unreachable!("the last item was made an atom");
            };
            let slot = if superscript {
                &mut atom.sup
            } else {
                &mut atom.sub
            };
            if slot.is_some() {
                return Err(Error::DoubleScript { which, at });
            }
            *slot = Some(field);
        }
    }

    /// One script field: a braced group, a character, or a command that is a
    /// character (tex.web:21884, `scan_math`).
    fn script_field(&mut self, what: &'static str) -> Result<Script, Error> {
        self.space();
        let at = self.at;
        match self.peek() {
            None => Err(Error::MissingArgument { what, at }),
            Some(b'{') => {
                self.at += 1;
                Ok(Script::List(self.list(Terminator::Brace)?))
            }
            Some(b'^' | b'_' | b'}') => Err(Error::MissingArgument { what, at }),
            Some(b'\\') => {
                let item = self.command()?.ok_or(Error::MissingArgument { what, at })?;
                field_of(item, at)
            }
            Some(_) => {
                let item = self.character()?;
                field_of(item, at)
            }
        }
    }

    /// One character, which is a math char through its code.
    fn character(&mut self) -> Result<Item, Error> {
        let at = self.at;
        let byte = self.peek().ok_or(Error::MissingArgument {
            what: "a character",
            at,
        })?;
        if byte >= 0x80 {
            return self.unicode(at);
        }
        self.at += 1;
        let (class, family, ch) = self.math_code(byte, at)?;
        Ok(Item::Atom(Atom::new(
            class,
            Nucleus::Char(MathChar::new(family, ch)),
        )))
    }

    /// The class, family and character a byte has.
    ///
    /// A letter and a digit are variable atoms: their family is the one a
    /// switch chose, or the one the math code gives.  Every other character
    /// keeps its code's family.
    fn math_code(&self, byte: u8, at: usize) -> Result<(Class, u8, u32), Error> {
        if let Some((_, raw)) = symbols::ASCII.iter().find(|(ch, _)| *ch == byte) {
            return decode(*raw, at);
        }
        if byte.is_ascii_alphabetic() {
            return Ok((Class::Ord, self.family.unwrap_or(1), u32::from(byte)));
        }
        if byte.is_ascii_digit() {
            return Ok((Class::Ord, self.family.unwrap_or(0), u32::from(byte)));
        }
        if (0x21..=0x7E).contains(&byte) {
            return Ok((Class::Ord, 0, u32::from(byte)));
        }
        Err(Error::Unsupported {
            what: "character",
            at,
        })
    }

    /// One Unicode character, through the command it stands for.
    fn unicode(&mut self, at: usize) -> Result<Item, Error> {
        let text = core::str::from_utf8(&self.source[self.at..])
            .map_err(|_| Error::Unsupported { what: "UTF-8", at })?;
        let ch = text.chars().next().ok_or(Error::Unsupported {
            what: "character",
            at,
        })?;
        self.at += ch.len_utf8();
        let name = UNICODE
            .iter()
            .find(|(known, _)| *known == ch)
            .map(|(_, name)| *name)
            .ok_or(Error::Unsupported {
                what: "Unicode character",
                at,
            })?;
        let (class, family, ch) = if name.len() == 1 {
            self.math_code(name.as_bytes()[0], at)?
        } else {
            let raw = command_code(name).ok_or(Error::Unsupported {
                what: "Unicode character",
                at,
            })?;
            decode(raw, at)?
        };
        Ok(Item::Atom(Atom::new(
            class,
            Nucleus::Char(MathChar::new(family, ch)),
        )))
    }

    /// A control sequence: a name or a single symbol.
    fn command(&mut self) -> Result<Option<Item>, Error> {
        let at = self.at;
        self.at += 1;
        let start = self.at;
        while matches!(self.peek(), Some(byte) if byte.is_ascii_alphabetic()) {
            self.at += 1;
        }
        if self.at == start {
            let symbol = self.peek().ok_or(Error::MissingArgument {
                what: "a command",
                at,
            })?;
            self.at += 1;
            return self.control_symbol(symbol, at);
        }
        let name = core::str::from_utf8(&self.source[start..self.at]).expect("ASCII");
        match name {
            "displaystyle" => Ok(Some(Item::Style(Style::Display))),
            "textstyle" => Ok(Some(Item::Style(Style::Text))),
            "scriptstyle" => Ok(Some(Item::Style(Style::Script))),
            "scriptscriptstyle" => Ok(Some(Item::Style(Style::ScriptScript))),
            "mathchoice" => self.mathchoice().map(Some),
            "mathord" => self.with_class(Class::Ord, at).map(Some),
            "mathop" => self.with_class(Class::Op, at).map(Some),
            "mathbin" => self.with_class(Class::Bin, at).map(Some),
            "mathrel" => self.with_class(Class::Rel, at).map(Some),
            "mathopen" => self.with_class(Class::Open, at).map(Some),
            "mathclose" => self.with_class(Class::Close, at).map(Some),
            "mathpunct" => self.with_class(Class::Punct, at).map(Some),
            "mathinner" => self.with_class(Class::Inner, at).map(Some),
            "mathrm" => self.with_family(0).map(Some),
            "mathit" => self.with_family(1).map(Some),
            "mathcal" => self.with_family(2).map(Some),
            "mathsf" => self.with_family(5).map(Some),
            "mathbf" => self.with_family(6).map(Some),
            "mathtt" => self.with_family(7).map(Some),
            "rm" => self.switch_family(0),
            "mit" => self.switch_family(1),
            "cal" => self.switch_family(2),
            "it" => self.switch_family(4),
            "sf" => self.switch_family(5),
            "bf" => self.switch_family(6),
            "tt" => self.switch_family(7),
            "quad" => Ok(Some(Item::MuGlue(Glue::new(18 * 65536, 0, 0)))),
            "qquad" => Ok(Some(Item::MuGlue(Glue::new(36 * 65536, 0, 0)))),
            "thinspace" => Ok(Some(Item::MuGlue(Glue::new(3 * 65536, 0, 0)))),
            "medspace" => Ok(Some(Item::MuGlue(Glue::new(
                4 * 65536,
                2 * 65536,
                4 * 65536,
            )))),
            "thickspace" => Ok(Some(Item::MuGlue(Glue::new(5 * 65536, 5 * 65536, 0)))),
            "mskip" => self.mu_glue().map(Item::MuGlue).map(Some),
            "mkern" => self.mu_dimension("a mu kern").map(Item::MuKern).map(Some),
            "kern" => self.dimension("a kern").map(Item::ExplicitKern).map(Some),
            "nonscript" => Ok(Some(Item::NonScript)),
            "frac" => self
                .fraction(Bar::Default, None, FractionAlign::Center)
                .map(Some),
            "dfrac" => self
                .fraction(Bar::Default, Some(Style::Display), FractionAlign::Center)
                .map(Some),
            "tfrac" => self
                .fraction(Bar::Default, Some(Style::Text), FractionAlign::Center)
                .map(Some),
            "cfrac" => self.cfrac().map(Some),
            "xrightarrow" | "xleftarrow" => {
                let arrow = if name == "xrightarrow" {
                    ArrowAccent::Right
                } else {
                    ArrowAccent::Left
                };
                self.xarrow(arrow).map(Some)
            }
            "sideset" => self.sideset().map(Some),
            "operatorname" => {
                // `\operatorname{sin}` is an op whose body is text;
                // `\operatorname*` stacks its scripts like a limit
                // (KaTeX's `\operatornamewithlimits`).
                self.space();
                let limits = if self.peek() == Some(b'*') {
                    self.at += 1;
                    Limits::Always
                } else {
                    Limits::Normal
                };
                let mut item = self.text(0)?;
                if let Item::Atom(atom) = &mut item {
                    atom.class = Class::Op;
                    atom.limits = limits;
                }
                Ok(Some(item))
            }
            "overset" | "underset" | "stackrel" => {
                // KaTeX and LaTeX define these on top of `\mathop`:
                // `\overset{a}{b}` is `\mathop{b}\limits^{a}` and
                // `\stackrel{a}{b}` is `\mathrel{b}^{a}`.
                let top = self.fraction_field("the top")?;
                let base = self.fraction_field("the base")?;
                let (class, limits, over) = match name {
                    "underset" => (Class::Op, Limits::Always, false),
                    "stackrel" => (Class::Rel, Limits::Never, true),
                    _ => (Class::Op, Limits::Always, true),
                };
                let mut atom = Atom::new(class, Nucleus::List(base));
                atom.limits = limits;
                let field = Some(Script::List(top));
                if over {
                    atom.sup = field;
                } else {
                    atom.sub = field;
                }
                Ok(Some(Item::Atom(atom)))
            }
            "boxed" | "fbox" => {
                let body = self.fraction_field("the body of a box")?;
                Ok(Some(Item::Atom(Atom::new(
                    Class::Ord,
                    Nucleus::Boxed(body),
                ))))
            }
            "cancel" | "bcancel" | "xcancel" | "sout" => {
                let body = self.fraction_field("the body of a strike")?;
                let kind = match name {
                    "bcancel" => CancelKind::Backslash,
                    "xcancel" => CancelKind::Cross,
                    "sout" => CancelKind::Strike,
                    _ => CancelKind::Slash,
                };
                Ok(Some(Item::Atom(Atom::new(
                    Class::Ord,
                    Nucleus::Cancel { body, kind },
                ))))
            }
            "begin" => self.environment().map(Some),
            "end" => Err(Error::Unsupported {
                what: "an \\end outside an environment",
                at,
            }),
            "substack" => self.substack().map(Some),
            "binom" => self.binomial().map(Some),
            "genfrac" => self.genfrac().map(Some),
            // These are infix: the list loop has already handled them.
            "choose" | "overwithdelims" | "atopwithdelims" | "abovewithdelims" => {
                Err(Error::Unsupported {
                    what: "a fraction command away from its list",
                    at,
                })
            }
            "sqrt" => {
                self.space();
                let index = if self.peek() == Some(b'[') {
                    self.at += 1;
                    Some(self.list(Terminator::Bracket)?)
                } else {
                    None
                };
                let body = self.fraction_field("the body of a radical")?;
                Ok(Some(Item::Atom(Atom::new(
                    Class::Ord,
                    Nucleus::Radical(Radical {
                        body,
                        index,
                        sign: crate::delim::RADICAL,
                    }),
                ))))
            }
            "root" => {
                // `\root n \of` is plain.tex's macro (plain.tex:1018): the
                // index is everything up to `\of`, and the body follows.
                let index = self.list(Terminator::Of)?;
                self.at += 1 + "of".len();
                let body = self.fraction_field("the body of a radical")?;
                Ok(Some(Item::Atom(Atom::new(
                    Class::Ord,
                    Nucleus::Radical(Radical {
                        body,
                        index: Some(index),
                        sign: crate::delim::RADICAL,
                    }),
                ))))
            }
            "of" => Err(Error::UnmatchedOf { at }),
            "radical" => Err(Error::Unsupported {
                what: "a radical primitive",
                at,
            }),
            "left" => {
                let left = self.delimiter("a delimiter after \\left")?;
                let body = self.list(Terminator::Right)?;
                let right = self.delimiter("a delimiter after \\right")?;
                Ok(Some(Item::Atom(Atom::new(
                    Class::Inner,
                    Nucleus::LeftRight(Box::new(LeftRight { left, right, body })),
                ))))
            }
            // `\right` is consumed by the list `\left` opened, so one here
            // has nothing to close.
            "right" => Err(Error::UnmatchedRight { at }),
            "middle" => {
                // e-TeX's `middle_noad`; the list loop sizes it with the
                // same delta as the pair it stands in.
                let delimiter = self.delimiter("a delimiter after \\middle")?;
                Ok(Some(Item::Middle(delimiter)))
            }
            name @ ("big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "bigm" | "Bigl"
            | "Bigr" | "Bigm" | "biggl" | "biggr" | "biggm" | "Biggl" | "Biggr"
            | "Biggm") => self.big(name).map(Some),
            "hbox" | "vbox" | "vcenter" => self.math_box(name).map(Some),
            "phantom" | "hphantom" | "vphantom" | "smash" => self.phantom(name).map(Some),
            // `\mathstrut` is `\vphantom(` (plain.tex:1034).
            "mathstrut" => Ok(Some(Item::Atom(Atom::new(
                Class::Ord,
                Nucleus::Phantom(Phantom {
                    body: vec![Item::Atom(Atom::new(
                        Class::Ord,
                        Nucleus::Char(MathChar::new(0, u32::from(b'('))),
                    ))],
                    width: false,
                    height: true,
                    visible: false,
                }),
            )))),
            // The text variants differ only in the family they set:
            // `\textbf` is family six, `\texttt` seven, and so on, which
            // is the same convention plain.tex's `\bf` and `\tt` use.
            "text" | "mbox" | "textrm" | "textnormal" => self.text(0).map(Some),
            "textbf" => self.text(6).map(Some),
            "textit" => self.text(1).map(Some),
            "textsf" => self.text(5).map(Some),
            "texttt" => self.text(7).map(Some),
            // The small caps and slanted faces need a text font table this
            // crate does not have; they stay unsupported rather than being
            // set in the wrong face.
            "textup" | "textsl" | "textsc" | "textmd" | "emph" => Err(Error::Unsupported {
                what: "a text font variant",
                at,
            }),
            "overline" | "underline" => {
                let body = self.fraction_field("the body of an accent")?;
                let nucleus = if name == "overline" {
                    Nucleus::Over(body)
                } else {
                    Nucleus::Under(body)
                };
                Ok(Some(Item::Atom(Atom::new(Class::Ord, nucleus))))
            }
            "hat" | "bar" | "vec" | "dot" | "ddot" | "tilde" | "acute" | "grave" | "breve"
            | "check" | "widehat" | "widetilde" => {
                let accent = accent_char(name).expect("the match above lists the accents");
                // A braced group stays a group here: `\hat x` takes the
                // scripts into the accent's box, `\hat{x}` does not.
                let body = vec![self.argument("the body of an accent")?];
                Ok(Some(Item::Atom(Atom::new(
                    Class::Ord,
                    Nucleus::Accent {
                        accent,
                        body,
                        bottom: false,
                        fixed: false,
                    },
                ))))
            }
            "overbrace" | "underbrace" => {
                let body = vec![self.argument("the body of a brace")?];
                let nucleus = if name == "overbrace" {
                    Nucleus::OverBrace(body)
                } else {
                    Nucleus::UnderBrace(body)
                };
                let mut atom = Atom::new(Class::Op, nucleus);
                atom.limits = Limits::Always;
                Ok(Some(Item::Atom(atom)))
            }
            "overrightarrow"
            | "overleftarrow"
            | "overleftrightarrow"
            | "underrightarrow"
            | "underleftarrow"
            | "underleftrightarrow" => {
                let item = self.non_empty_argument("the body of an arrow")?;
                let (arrow, under) = match name {
                    "overrightarrow" => (ArrowAccent::Right, false),
                    "overleftarrow" => (ArrowAccent::Left, false),
                    "overleftrightarrow" => (ArrowAccent::LeftRight, false),
                    "underrightarrow" => (ArrowAccent::Right, true),
                    "underleftarrow" => (ArrowAccent::Left, true),
                    "underleftrightarrow" => (ArrowAccent::LeftRight, true),
                    _ => unreachable!("the match arm lists the arrows"),
                };
                let body = vec![item];
                let nucleus = if under {
                    Nucleus::UnderArrow { arrow, body }
                } else {
                    Nucleus::OverArrow { arrow, body }
                };
                Ok(Some(Item::Atom(Atom::new(Class::Ord, nucleus))))
            }
            "widecheck" | "widebreve" | "wideoverbar" | "widebar" | "overbar" => {
                let item = self.non_empty_argument("the body of a wide accent")?;
                let accent = match name {
                    "widecheck" => WideAccentKind::Check,
                    "widebreve" => WideAccentKind::Breve,
                    "wideoverbar" | "widebar" | "overbar" => WideAccentKind::Overbar,
                    _ => unreachable!("the match arm lists the wide accents"),
                };
                Ok(Some(Item::Atom(Atom::new(
                    Class::Ord,
                    Nucleus::WideAccent {
                        accent,
                        body: vec![item],
                    },
                ))))
            }
            // A limit control only means something after an operator, which
            // the list loop has already handled; here it is out of place.
            "limits" | "nolimits" => Err(Error::Unsupported {
                what: "a limit control away from its operator",
                at,
            }),
            _ => {
                let raw = command_code(name).ok_or_else(|| Error::UnknownCommand {
                    name: format!("\\{name}"),
                    at,
                })?;
                let (class, family, ch) = decode(raw, at)?;
                Ok(Some(Item::Atom(Atom::new(
                    class,
                    Nucleus::Char(MathChar::new(family, ch)),
                ))))
            }
        }
    }

    /// A control symbol: a spacing command, or one of the characters whose
    /// math code stands for itself.
    fn control_symbol(&mut self, symbol: u8, at: usize) -> Result<Option<Item>, Error> {
        match symbol {
            b'{' | b'}' | b'|' => {
                let (class, family, ch) = self.math_code(symbol, at)?;
                Ok(Some(Item::Atom(Atom::new(
                    class,
                    Nucleus::Char(MathChar::new(family, ch)),
                ))))
            }
            b',' => Ok(Some(Item::MuGlue(Glue::new(3 * 65536, 0, 0)))),
            b':' | b'>' => Ok(Some(Item::MuGlue(Glue::new(
                4 * 65536,
                2 * 65536,
                4 * 65536,
            )))),
            b';' => Ok(Some(Item::MuGlue(Glue::new(5 * 65536, 5 * 65536, 0)))),
            b'!' => Ok(Some(Item::MuKern(-3 * 65536))),
            b' ' => Err(Error::Unsupported {
                what: "control space",
                at,
            }),
            b'\\' => Err(Error::Unsupported {
                what: "line break",
                at,
            }),
            _ => Err(Error::UnknownCommand {
                name: format!("\\{}", char::from(symbol)),
                at,
            }),
        }
    }

    /// One argument, a group or a single token.
    fn argument(&mut self, what: &'static str) -> Result<Item, Error> {
        self.space();
        let at = self.at;
        match self.peek() {
            None => Err(Error::MissingArgument { what, at }),
            Some(b'{') => {
                self.at += 1;
                let items = self.list(Terminator::Brace)?;
                Ok(Item::Atom(Atom::new(Class::Ord, Nucleus::List(items))))
            }
            Some(b'\\') => self.command()?.ok_or(Error::MissingArgument { what, at }),
            Some(_) => self.character(),
        }
    }

    /// Like [`Self::argument`], but an empty braced group is rejected.
    fn non_empty_argument(&mut self, what: &'static str) -> Result<Item, Error> {
        let at = self.at;
        let item = self.argument(what)?;
        let empty = match &item {
            Item::Atom(atom) => match &atom.nucleus {
                Nucleus::List(items) => items.is_empty(),
                Nucleus::Empty => true,
                _ => false,
            },
            _ => false,
        };
        if empty {
            Err(Error::MissingArgument { what, at })
        } else {
            Ok(item)
        }
    }

    /// `\frac`, `\dfrac` and `\tfrac`: two fields and a default bar.
    ///
    /// LaTeX defines `\frac` as `{\begingroup#1\endgroup\over#2}`, so the
    /// result is a group holding an inner fraction.  That is why `\frac`
    /// takes no space beside its neighbours, and why `\dfrac` can set the
    /// group's style.
    fn fraction(
        &mut self,
        bar: Bar,
        style: Option<Style>,
        align: FractionAlign,
    ) -> Result<Item, Error> {
        let numerator = self.fraction_field("a numerator")?;
        let denominator = self.fraction_field("a denominator")?;
        let mut fraction = Fraction::new(numerator, denominator, bar);
        fraction.align = align;
        let fraction = Item::Atom(Atom::new(
            Class::Inner,
            Nucleus::Fraction(Box::new(fraction)),
        ));
        let mut items = Vec::new();
        if let Some(style) = style {
            items.push(Item::Style(style));
        }
        items.push(fraction);
        Ok(Item::Atom(Atom::new(Class::Ord, Nucleus::List(items))))
    }

    /// `\cfrac[l|c|r]{num}{den}`: a display-style fraction whose numerator
    /// and denominator may be aligned.
    fn cfrac(&mut self) -> Result<Item, Error> {
        self.space();
        let align = if self.peek() == Some(b'[') {
            self.at += 1;
            self.space();
            let at = self.at;
            let align = match self.peek() {
                Some(b'l') => FractionAlign::Left,
                Some(b'c') => FractionAlign::Center,
                Some(b'r') => FractionAlign::Right,
                Some(b']') => {
                    self.at += 1;
                    return self.fraction(
                        Bar::Default,
                        Some(Style::Display),
                        FractionAlign::Center,
                    );
                }
                _ => {
                    return Err(Error::Unsupported {
                        what: "an alignment for \\cfrac",
                        at,
                    });
                }
            };
            self.at += 1;
            self.space();
            if self.peek() != Some(b']') {
                return Err(Error::Unclosed {
                    what: "the alignment of \\cfrac",
                    at: self.at,
                });
            }
            self.at += 1;
            align
        } else {
            FractionAlign::Center
        };
        self.fraction(Bar::Default, Some(Style::Display), align)
    }

    /// `\xrightarrow[below]{above}` / `\xleftarrow[below]{above}`.
    fn xarrow(&mut self, arrow: ArrowAccent) -> Result<Item, Error> {
        let below = self.optional_label()?.unwrap_or_default();
        let above = self.fraction_field("the above label of an x-arrow")?;
        Ok(Item::Atom(Atom::new(
            Class::Rel,
            Nucleus::XArrow {
                arrow,
                above,
                below,
            },
        )))
    }

    /// An optional `[...]` label after a command.
    fn optional_label(&mut self) -> Result<Option<Vec<Item>>, Error> {
        self.space();
        if self.peek() != Some(b'[') {
            return Ok(None);
        }
        self.at += 1;
        Ok(Some(self.list(Terminator::Label)?))
    }

    /// `\sideset{pre}{post}{op}`: pre- and post-scripts beside an operator.
    fn sideset(&mut self) -> Result<Item, Error> {
        let pre = self.braced_field("the pre-scripts of \\sideset")?;
        let post = self.braced_field("the post-scripts of \\sideset")?;
        let base = self.fraction_field("the base of \\sideset")?;
        Ok(Item::Atom(Atom::new(
            Class::Op,
            Nucleus::SideSet { pre, post, base },
        )))
    }

    /// A required braced math list argument.
    fn braced_field(&mut self, what: &'static str) -> Result<Vec<Item>, Error> {
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument { what, at });
        }
        self.at += 1;
        self.list(Terminator::Brace)
    }

    /// `\binom{n}{k}`: `\genfrac()(){0pt}{}` (LaTeX's definition).
    fn binomial(&mut self) -> Result<Item, Error> {
        let numerator = self.fraction_field("a numerator")?;
        let denominator = self.fraction_field("a denominator")?;
        let mut fraction = Fraction::new(numerator, denominator, Bar::None);
        fraction.left = delimiter_char(b'(').expect("the parenthesis is a delimiter");
        fraction.right = delimiter_char(b')').expect("the parenthesis is a delimiter");
        Ok(Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::List(vec![Item::Atom(Atom::new(
                Class::Inner,
                Nucleus::Fraction(Box::new(fraction)),
            ))]),
        )))
    }

    /// `\genfrac{left}{right}{thickness}{style}{num}{den}`.
    ///
    /// Each of the first four arguments is a braced field; an empty one
    /// means "the default": no delimiter, the default rule, and the style
    /// the formula is already in.
    fn genfrac(&mut self) -> Result<Item, Error> {
        let left = self.genfrac_delimiter()?;
        let right = self.genfrac_delimiter()?;
        let bar = self.genfrac_bar()?;
        let style = self.genfrac_style()?;
        let numerator = self.fraction_field("a numerator")?;
        let denominator = self.fraction_field("a denominator")?;
        let fraction = Fraction {
            numerator,
            denominator,
            bar,
            left,
            right,
            align: FractionAlign::Center,
        };
        let mut items = Vec::new();
        if let Some(style) = style {
            items.push(Item::Style(style));
        }
        items.push(Item::Atom(Atom::new(
            Class::Inner,
            Nucleus::Fraction(Box::new(fraction)),
        )));
        Ok(Item::Atom(Atom::new(Class::Ord, Nucleus::List(items))))
    }

    /// The braced delimiter of a `\genfrac`, or none when it is empty.
    fn genfrac_delimiter(&mut self) -> Result<Delimiter, Error> {
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument {
                what: "a delimiter in \\genfrac",
                at,
            });
        }
        self.at += 1;
        self.space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Delimiter::NULL);
        }
        let delimiter = self.delimiter("a delimiter in \\genfrac")?;
        self.close_brace()?;
        Ok(delimiter)
    }

    /// The braced thickness of a `\genfrac`: empty for the default rule.
    fn genfrac_bar(&mut self) -> Result<Bar, Error> {
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument {
                what: "a thickness in \\genfrac",
                at,
            });
        }
        self.at += 1;
        self.space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Bar::Default);
        }
        let thickness = self.dimension("a thickness in \\genfrac")?;
        self.close_brace()?;
        Ok(Bar::Thickness(thickness))
    }

    /// The braced style number of a `\genfrac`: empty keeps the current one.
    fn genfrac_style(&mut self) -> Result<Option<Style>, Error> {
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument {
                what: "a style in \\genfrac",
                at,
            });
        }
        self.at += 1;
        self.space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(None);
        }
        let style = match self.peek() {
            Some(b'0') => Style::Display,
            Some(b'1') => Style::Text,
            Some(b'2') => Style::Script,
            Some(b'3') => Style::ScriptScript,
            _ => {
                return Err(Error::Unsupported {
                    what: "a style other than 0 to 3",
                    at: self.at,
                });
            }
        };
        self.at += 1;
        self.close_brace()?;
        Ok(Some(style))
    }

    /// The `}` that ends a `\genfrac` argument.
    fn close_brace(&mut self) -> Result<(), Error> {
        self.space();
        if self.peek() != Some(b'}') {
            return Err(Error::Unbalanced { at: self.at });
        }
        self.at += 1;
        Ok(())
    }

    /// One field of `\frac`: a braced group or a single token.
    fn fraction_field(&mut self, what: &'static str) -> Result<Vec<Item>, Error> {
        self.space();
        let at = self.at;
        match self.peek() {
            None | Some(b'}') => Err(Error::MissingArgument { what, at }),
            Some(b'{') => {
                self.at += 1;
                self.list(Terminator::Brace)
            }
            Some(b'\\') => {
                let item = self.command()?.ok_or(Error::MissingArgument { what, at })?;
                Ok(vec![item])
            }
            Some(_) => Ok(vec![self.character()?]),
        }
    }

    /// `\limits` or `\nolimits`, if the cursor is at one of them, with the
    /// number of bytes it takes.
    fn limit_switch(&self) -> Option<(Limits, usize)> {
        if self.at_command("nolimits") {
            Some((Limits::Never, 1 + "nolimits".len()))
        } else if self.at_command("limits") {
            Some((Limits::Always, 1 + "limits".len()))
        } else {
            None
        }
    }

    /// A delimiter after `\left` or `\right` (tex.web:22040).
    ///
    /// The forms TeX accepts are a character with a `\delcode`, a control
    /// symbol such as `\{`, a command such as `\langle`, and `.` for the
    /// null delimiter.
    fn delimiter(&mut self, what: &'static str) -> Result<Delimiter, Error> {
        self.space();
        let at = self.at;
        let Some(byte) = self.peek() else {
            return Err(Error::MissingArgument { what, at });
        };
        if byte == b'.' {
            self.at += 1;
            return Ok(NULL_DELIMITER);
        }
        if byte != b'\\' {
            self.at += 1;
            return delimiter_char(byte).ok_or(Error::BadDelimiter { at });
        }
        self.at += 1;
        let start = self.at;
        while matches!(self.peek(), Some(byte) if byte.is_ascii_alphabetic()) {
            self.at += 1;
        }
        if self.at == start {
            let symbol = self.peek().ok_or(Error::MissingArgument { what, at })?;
            self.at += 1;
            return delimiter_symbol(symbol).ok_or(Error::BadDelimiter { at });
        }
        let name = core::str::from_utf8(&self.source[start..self.at]).expect("ASCII");
        delimiter_command(name).ok_or(Error::BadDelimiter { at })
    }

    /// A class command: its argument's class becomes `class`.
    fn with_class(&mut self, class: Class, at: usize) -> Result<Item, Error> {
        let mut item = self.argument("a class command")?;
        match &mut item {
            Item::Atom(atom) => atom.class = class,
            _ => {
                return Err(Error::Unsupported {
                    what: "the class of a spacing item",
                    at,
                });
            }
        }
        Ok(item)
    }

    /// A family command: its argument is read in `family`.
    fn with_family(&mut self, family: u8) -> Result<Item, Error> {
        let saved = self.family;
        self.family = Some(family);
        let item = self.argument("a family command");
        self.family = saved;
        item
    }

    /// A family switch: the rest of the group is read in `family`.
    fn switch_family(&mut self, family: u8) -> Result<Option<Item>, Error> {
        self.family = Some(family);
        Ok(None)
    }

    /// `\mathchoice{D}{T}{S}{SS}`: four braced mlists, one per size
    /// (tex.web:22146).
    fn mathchoice(&mut self) -> Result<Item, Error> {
        let display = self.choice_field()?;
        let text = self.choice_field()?;
        let script = self.choice_field()?;
        let script_script = self.choice_field()?;
        Ok(Item::Choice {
            display,
            text,
            script,
            script_script,
        })
    }

    /// One braced field of a `\mathchoice`.
    fn choice_field(&mut self) -> Result<Vec<Item>, Error> {
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument {
                what: "a choice",
                at,
            });
        }
        self.at += 1;
        self.list(Terminator::Brace)
    }

    /// LaTeX's `\big` family: a delimiter around an empty box of a fixed
    /// height, with the `l`/`r`/`m` suffix choosing the atom's class.
    fn big(&mut self, name: &str) -> Result<Item, Error> {
        let (size, class) = if let Some(base) = name.strip_suffix('l') {
            (base, Class::Open)
        } else if let Some(base) = name.strip_suffix('r') {
            (base, Class::Close)
        } else if let Some(base) = name.strip_suffix('m') {
            (base, Class::Rel)
        } else {
            (name, Class::Ord)
        };
        let height = match size {
            "big" => 557_056,    // 8.5pt
            "Big" => 753_664,    // 11.5pt
            "bigg" => 950_272,   // 14.5pt
            "Bigg" => 1_146_880, // 17.5pt
            _ => unreachable!("the match above lists the sizes"),
        };
        let delimiter = self.delimiter("a delimiter after a size command")?;
        Ok(Item::Atom(Atom::new(
            class,
            Nucleus::BigDelimiter { delimiter, height },
        )))
    }

    /// `\hbox`, `\vbox` and `\vcenter`: a box whose body is a math list.
    ///
    /// TeX accepts `to <dimen>` and `spread <dimen>` before the brace.  Only
    /// `to` is modelled; `spread` needs the natural size, which the parser
    /// has no fonts for.
    fn math_box(&mut self, name: &str) -> Result<Item, Error> {
        let kind = match name {
            "hbox" => BoxKind::Horizontal,
            "vbox" => BoxKind::Vertical,
            _ => BoxKind::Centered,
        };
        self.space();
        let to = if self.eat_word(b"to") {
            Some(self.dimension("a box dimension")?)
        } else if self.eat_word(b"spread") {
            return Err(Error::Unsupported {
                what: "a spread box",
                at: self.at,
            });
        } else {
            None
        };
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument {
                what: "the body of a box",
                at,
            });
        }
        self.at += 1;
        let body = self.list(Terminator::Brace)?;
        Ok(Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Box(MathBox { body, kind, to }),
        )))
    }

    /// `\phantom{...}` and friends: a box whose dimensions come from the
    /// body but whose contents are dropped (\smash keeps them).
    fn phantom(&mut self, name: &str) -> Result<Item, Error> {
        let body = vec![self.argument("the body of a phantom")?];
        let (width, height, visible) = match name {
            "phantom" => (true, true, false),
            "hphantom" => (true, false, false),
            "vphantom" => (false, true, false),
            _ => (true, false, true), // `\smash`
        };
        Ok(Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Phantom(Phantom {
                body,
                width,
                height,
                visible,
            }),
        )))
    }

    /// `\begin{name}...\end{name}`: a matrix, `cases` or `align`.
    fn environment(&mut self) -> Result<Item, Error> {
        self.space();
        let at = self.at;
        let name = self.environment_name("\\begin")?;
        let kind = array_kind(&name).ok_or(Error::Unsupported {
            what: "an environment",
            at,
        })?;
        let rows = self.array_body(&name)?;
        Ok(Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Array(Box::new(MathArray { rows, kind })),
        )))
    }

    /// The braced name that follows `\begin` or `\end`.
    fn environment_name(&mut self, what: &'static str) -> Result<String, Error> {
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument { what, at });
        }
        self.at += 1;
        let mut name = Vec::new();
        loop {
            let Some(byte) = self.peek() else {
                return Err(Error::Unclosed { what, at: self.at });
            };
            self.at += 1;
            if byte == b'}' {
                break;
            }
            name.push(byte);
        }
        String::from_utf8(name).map_err(|_| Error::Unsupported {
            what: "an environment name",
            at,
        })
    }

    /// The cells of an environment, row by row, up to its `\end`.
    fn array_body(&mut self, name: &str) -> Result<Vec<Vec<Vec<Item>>>, Error> {
        let mut rows = vec![Vec::new()];
        loop {
            let cell = self.list(Terminator::Env)?;
            rows.last_mut().expect("a row").push(cell);
            match self.env_stop {
                EnvStop::Cell => continue,
                EnvStop::Row => rows.push(Vec::new()),
                EnvStop::End => break,
            }
        }
        let at = self.at;
        let end = self.environment_name("the name after \\end")?;
        if end != name {
            return Err(Error::Unsupported {
                what: "a mismatched environment end",
                at,
            });
        }
        Ok(rows)
    }

    /// `\substack{a\\b}`: the lines between the braces, split at `\\`
    /// (amsmath's `subarray`; KaTeX and ratex expand `\substack` to it).
    fn substack(&mut self) -> Result<Item, Error> {
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument {
                what: "the body of \\substack",
                at,
            });
        }
        self.at += 1;
        let mut lines = Vec::new();
        loop {
            let line = self.list(Terminator::Row)?;
            lines.push(line);
            // The list stopped at `}` or at `\\`; the byte just consumed
            // says which.
            if self.source.get(self.at.wrapping_sub(1)) == Some(&b'}') {
                break;
            }
        }
        Ok(Item::Atom(Atom::new(Class::Ord, Nucleus::Stack(lines))))
    }

    /// `\text{...}`: the raw characters between the braces, with spaces
    /// kept and nothing read as math.
    ///
    /// The pieces are characters, not a list, because text has no classes
    /// and no math spacing.  A run of spaces is one space, braces inside are
    /// grouping, and the usual escaped characters stand for themselves.
    fn text(&mut self, family: u8) -> Result<Item, Error> {
        self.space();
        let at = self.at;
        if self.peek() != Some(b'{') {
            return Err(Error::MissingArgument {
                what: "the text",
                at,
            });
        }
        self.at += 1;
        let mut pieces = Vec::new();
        let mut depth = 1usize;
        loop {
            let Some(byte) = self.peek() else {
                return Err(Error::Unclosed {
                    what: "\\text",
                    at: self.at,
                });
            };
            let at = self.at;
            self.at += 1;
            match byte {
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'{' => depth += 1,
                b'%' => self.comment(),
                b'\\' => {
                    let Some(symbol) = self.peek() else {
                        return Err(Error::MissingArgument {
                            what: "a control symbol in text",
                            at,
                        });
                    };
                    self.at += 1;
                    match symbol {
                        b'{' | b'}' | b'%' | b'$' | b'&' | b'#' | b'_' => {
                            pieces.push(TextPiece::Char(symbol));
                        }
                        b' ' => pieces.push(TextPiece::Space),
                        _ => {
                            return Err(Error::Unsupported {
                                what: "a command in text",
                                at,
                            });
                        }
                    }
                }
                b' ' | b'\t' | b'\r' | b'\n' => {
                    if !matches!(pieces.last(), Some(TextPiece::Space)) {
                        pieces.push(TextPiece::Space);
                    }
                }
                _ if byte >= 0x80 => {
                    return Err(Error::Unsupported {
                        what: "a non-ASCII character in text",
                        at,
                    });
                }
                _ => pieces.push(TextPiece::Char(byte)),
            }
        }
        Ok(Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Text { pieces, family },
        )))
    }
}

/// The script field an item makes, or why it cannot be one.
///
/// A script has no class of its own: `\mathbin` and the rest describe how an
/// atom sits in the list, and a field is not in the list.
fn field_of(item: Item, at: usize) -> Result<Script, Error> {
    let Item::Atom(atom) = item else {
        return Err(Error::Unsupported {
            what: "a spacing command in a script",
            at,
        });
    };
    if atom.class != Class::Ord || atom.has_scripts() {
        return Err(Error::Unsupported {
            what: "a class command in a script",
            at,
        });
    }
    match atom.nucleus {
        Nucleus::Char(ch) => Ok(Script::Char(ch)),
        Nucleus::List(items) => Ok(Script::List(items)),
        Nucleus::Empty => Ok(Script::List(Vec::new())),
        Nucleus::Radical(radical) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Radical(radical),
        ))])),
        // `x^\overline{y}` is one field whose only item is the accented body.
        Nucleus::Over(body) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Over(body),
        ))])),
        Nucleus::Under(body) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Under(body),
        ))])),
        Nucleus::OverBrace(body) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::OverBrace(body),
        ))])),
        Nucleus::UnderBrace(body) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::UnderBrace(body),
        ))])),
        Nucleus::OverArrow { arrow, body } => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::OverArrow { arrow, body },
        ))])),
        Nucleus::UnderArrow { arrow, body } => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::UnderArrow { arrow, body },
        ))])),
        Nucleus::WideAccent { accent, body } => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::WideAccent { accent, body },
        ))])),
        Nucleus::XArrow {
            arrow,
            above,
            below,
        } => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::XArrow {
                arrow,
                above,
                below,
            },
        ))])),
        Nucleus::SideSet { pre, post, base } => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Op,
            Nucleus::SideSet { pre, post, base },
        ))])),
        // `x^\hat{y}` is one field whose only item is the accented body.
        Nucleus::Accent {
            accent,
            body,
            bottom,
            fixed,
        } => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Accent {
                accent,
                body,
                bottom,
                fixed,
            },
        ))])),
        // `x^\frac{1}{2}` is one field whose only item is the fraction.
        Nucleus::Fraction(fraction) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Inner,
            Nucleus::Fraction(fraction),
        ))])),
        // `x^\left(...\right)` is not TeX, which wants braces, but the field
        // is the pair either way.
        Nucleus::LeftRight(pair) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Inner,
            Nucleus::LeftRight(pair),
        ))])),
        Nucleus::Boxed(body) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Boxed(body),
        ))])),
        Nucleus::Cancel { body, kind } => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Cancel { body, kind },
        ))])),
        Nucleus::Array(array) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Array(array),
        ))])),
        Nucleus::Stack(lines) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Stack(lines),
        ))])),
        Nucleus::Text { pieces, family } => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Text { pieces, family },
        ))])),
        Nucleus::Phantom(phantom) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Phantom(phantom),
        ))])),
        Nucleus::BigDelimiter { delimiter, height } => Ok(Script::List(vec![Item::Atom(
            Atom::new(Class::Ord, Nucleus::BigDelimiter { delimiter, height }),
        )])),
        Nucleus::Box(boxed) => Ok(Script::List(vec![Item::Atom(Atom::new(
            Class::Ord,
            Nucleus::Box(boxed),
        ))])),
        Nucleus::Node(_) | Nucleus::VCenter(_) => Err(Error::Unsupported {
            what: "a node in a script",
            at,
        }),
    }
}

/// The environment a `\begin{name}` names, if the crate knows it.
fn array_kind(name: &str) -> Option<ArrayKind> {
    Some(match name {
        "matrix" => ArrayKind::Matrix,
        "pmatrix" => ArrayKind::Pmatrix,
        "bmatrix" => ArrayKind::Bmatrix,
        "Bmatrix" => ArrayKind::Bmatrix2,
        "vmatrix" => ArrayKind::Vmatrix,
        "Vmatrix" => ArrayKind::Vmatrix2,
        "cases" => ArrayKind::Cases,
        "align" | "aligned" | "align*" | "aligned*" => ArrayKind::Align,
        _ => return None,
    })
}

/// The character plain TeX's accent commands put over their body
/// (plain.tex:939).
///
/// The number in `\mathaccent"7013` is a family and a code, the top nibble
/// being part of the family field: `"7013` is family 0, character 0x13.
fn accent_char(name: &str) -> Option<MathChar> {
    let (family, ch) = match name {
        "acute" => (0, 0x13),
        "grave" => (0, 0x12),
        "ddot" => (0, 0x7F),
        "tilde" => (0, 0x7E),
        "bar" => (0, 0x16),
        "breve" => (0, 0x15),
        "check" => (0, 0x14),
        "hat" => (0, 0x5E),
        "vec" => (1, 0x7E),
        "dot" => (0, 0x5F),
        "widetilde" => (3, 0x65),
        "widehat" => (3, 0x62),
        _ => return None,
    };
    Some(MathChar::new(family, ch))
}

/// The null delimiter: `.` after `\left` or `\right` (tex.web:22040).
const NULL_DELIMITER: Delimiter = Delimiter::new(MathChar::new(0, 0), MathChar::new(0, 0));

/// The characters plain TeX gives a `\delcode` (plain.tex:122), as the small
/// and large variants of a delimiter code (tex.web:22052).
fn delimiter_char(byte: u8) -> Option<Delimiter> {
    let (small_family, small_char, large_family, large_char) = match byte {
        b'(' => (0, 0x28, 3, 0x00),
        b')' => (0, 0x29, 3, 0x01),
        b'[' => (0, 0x5B, 3, 0x02),
        b']' => (0, 0x5D, 3, 0x03),
        b'<' => (2, 0x68, 3, 0x0A),
        b'>' => (2, 0x69, 3, 0x0B),
        b'/' => (0, 0x2F, 3, 0x0E),
        b'|' => (2, 0x6A, 3, 0x0C),
        b'\\' => (2, 0x6E, 3, 0x0F),
        _ => return None,
    };
    Some(delimiter(
        small_family,
        small_char,
        large_family,
        large_char,
    ))
}

/// The control symbols that stand for a delimiter: `\{`, `\}`, `\|`, `\\`.
fn delimiter_symbol(byte: u8) -> Option<Delimiter> {
    match byte {
        b'{' => Some(delimiter(2, 0x66, 3, 0x08)),
        b'}' => Some(delimiter(2, 0x67, 3, 0x09)),
        b'|' | b'\\' => delimiter_char(byte),
        _ => None,
    }
}

/// The commands plain TeX defines with `\delimiter` (plain.tex:966).
fn delimiter_command(name: &str) -> Option<Delimiter> {
    let (small_family, small_char, large_family, large_char) = match name {
        "lbrace" => (2, 0x66, 3, 0x08),
        "rbrace" => (2, 0x67, 3, 0x09),
        "langle" => (2, 0x68, 3, 0x0A),
        "rangle" => (2, 0x69, 3, 0x0B),
        "lfloor" => (2, 0x62, 3, 0x04),
        "rfloor" => (2, 0x63, 3, 0x05),
        "lceil" => (2, 0x64, 3, 0x06),
        "rceil" => (2, 0x65, 3, 0x07),
        "vert" => (2, 0x6A, 3, 0x0C),
        "Vert" => (2, 0x6B, 3, 0x0D),
        "uparrow" => (2, 0x22, 3, 0x78),
        "downarrow" => (2, 0x23, 3, 0x79),
        "updownarrow" => (2, 0x6C, 3, 0x7F),
        "backslash" => (2, 0x6E, 3, 0x0F),
        "lmoustache" => (3, 0x7A, 3, 0x40),
        "rmoustache" => (3, 0x7B, 3, 0x41),
        "arrowvert" => (2, 0x6A, 3, 0x3C),
        "Arrowvert" => (2, 0x6B, 3, 0x3D),
        "bracevert" => (7, 0x7C, 3, 0x3E),
        _ => return None,
    };
    Some(delimiter(
        small_family,
        small_char,
        large_family,
        large_char,
    ))
}

/// A delimiter from the four numbers a delimiter code holds.
fn delimiter(small_family: u8, small_char: u32, large_family: u8, large_char: u32) -> Delimiter {
    Delimiter::new(
        MathChar::new(small_family, small_char),
        MathChar::new(large_family, large_char),
    )
}

/// The class, family and character a packed math code names.
fn decode(raw: u16, at: usize) -> Result<(Class, u8, u32), Error> {
    let class = match raw >> 12 {
        0 | 7 => Class::Ord,
        1 => Class::Op,
        2 => Class::Bin,
        3 => Class::Rel,
        4 => Class::Open,
        5 => Class::Close,
        6 => Class::Punct,
        _ => {
            return Err(Error::Unsupported {
                what: "active character",
                at,
            });
        }
    };
    Ok((class, ((raw >> 8) & 0x0F) as u8, u32::from(raw & 0xFF)))
}

/// The math code of a command, if plain TeX gives it one.
fn command_code(name: &str) -> Option<u16> {
    symbols::COMMANDS
        .binary_search_by(|(known, _)| (*known).cmp(name))
        .ok()
        .map(|index| symbols::COMMANDS[index].1)
}

/// The commands the common Unicode math characters stand for.
///
/// A Markdown author may write `α` instead of `\alpha`; the character is read
/// as the command so that both spellings set the same glyph.
pub(crate) const UNICODE: &[(char, &str)] = &[
    ('′', "prime"),
    ('α', "alpha"),
    ('β', "beta"),
    ('γ', "gamma"),
    ('δ', "delta"),
    ('ε', "epsilon"),
    ('ζ', "zeta"),
    ('η', "eta"),
    ('θ', "theta"),
    ('ι', "iota"),
    ('κ', "kappa"),
    ('λ', "lambda"),
    ('μ', "mu"),
    ('ν', "nu"),
    ('ξ', "xi"),
    ('π', "pi"),
    ('ρ', "rho"),
    ('σ', "sigma"),
    ('τ', "tau"),
    ('υ', "upsilon"),
    ('φ', "phi"),
    ('χ', "chi"),
    ('ψ', "psi"),
    ('ω', "omega"),
    ('Γ', "Gamma"),
    ('Δ', "Delta"),
    ('Θ', "Theta"),
    ('Λ', "Lambda"),
    ('Ξ', "Xi"),
    ('Π', "Pi"),
    ('Σ', "Sigma"),
    ('Υ', "Upsilon"),
    ('Φ', "Phi"),
    ('Ψ', "Psi"),
    ('Ω', "Omega"),
    ('±', "pm"),
    ('×', "times"),
    ('·', "cdot"),
    ('÷', "div"),
    ('≤', "le"),
    ('≥', "ge"),
    ('≠', "ne"),
    ('≈', "approx"),
    ('≡', "equiv"),
    ('∞', "infty"),
    ('→', "rightarrow"),
    ('←', "leftarrow"),
    ('↔', "leftrightarrow"),
    ('∈', "in"),
    ('⊂', "subset"),
    ('∪', "cup"),
    ('∩', "cap"),
    ('∑', "sum"),
    ('∏', "prod"),
    ('∫', "int"),
    ('∂', "partial"),
    ('∇', "nabla"),
    ('−', "-"),
    ('⋅', "cdot"),
    ('∘', "circ"),
];
