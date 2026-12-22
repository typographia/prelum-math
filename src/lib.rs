//! L3 — math.  A math list becomes a horizontal box.
//!
//! This crate stands alone on purpose.  KaTeX, katex-rs and MathJax all take
//! an expression and return something drawable, and none of them needs a page
//! builder, a format or an interpreter; the same computation is here, with
//! TeX's rules: a list of atoms with classes, the eight-by-eight spacing
//! table, four styles and three sizes.
//!
//! The input is a [MathList](atom::Item) — the caller's own parse of the
//! formula — and a [MathFonts] table; the output is a [HList], ready to
//! place.  Nothing here reads tokens or the interpreter's eqtb: the math
//! codes of `\mathchar` are the parser's, and the parameters are the
//! caller's.
//!
//! # Example
//!
//! A formula is a list of items; the classes decide the space between them,
//! and the styles decide the sizes:
//!
//! ```
//! use prelum_math::{Class, Style};
//!
//! // A superscript of text style is script size; a numerator is not.
//! assert_eq!(Style::Text.sup(), Style::Script);
//! assert_eq!(Style::Display.num(), Style::Text);
//!
//! // The classes are the rows and columns of the spacing table.
//! assert_eq!(Class::Bin as u8, 2);
//! ```
//!
//! [HList]: prelum_box::HList

pub mod atom;
pub mod convert;
pub mod delim;
pub mod fonts;
pub mod mathml;
pub mod memo;
pub mod parse;
pub mod style;
mod symbols;
#[cfg(feature = "text-mode")]
pub mod text;

pub use atom::{
    ArrayKind, ArrowAccent, Atom, Bar, BoxKind, CancelKind, Class, ColumnAlign, Fraction,
    FractionAlign, Item, LeftRight, Limits, MathArray, MathBox, MathChar, Nucleus, Phantom,
    Radical, Script, TextPiece, WideAccentKind,
};
pub use convert::{mlist_to_hlist, mlist_to_hlist_with, Parameters};
pub use delim::{var_delimiter, Delimiter, RADICAL};
pub use fonts::{Families, Lost, LostChar, MathFonts};
pub use mathml::to_mathml;
pub use memo::{formula_digest, math_list_digest, MathMemo};
pub use parse::{render, Error, Formula};
pub use prelum_input::MemoStats;
pub use style::{Size, Style};
