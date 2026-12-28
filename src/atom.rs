//! The math list: atoms, their classes and the other items between them.
//!
//! Reference: the eight noad types (tex.web:13446), `math_type` and
//! `nucleus` (tex.web:13505) and the nodes that may stand in an mlist
//! (tex.web:14351).

use prelum_box::{Glue, Node, Scaled};

use crate::delim::Delimiter;

/// The eight classes an atom can have (tex.web:13446).
///
/// The order is the order of the rows and columns of the spacing table, so a
/// class is also its index.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Class {
    /// An ordinary symbol: a letter or a digit.
    Ord = 0,
    /// A large operator: `\sum`, `\int`.
    Op = 1,
    /// A binary operator: `+`, `-`.
    Bin = 2,
    /// A relation: `=`, `\le`.
    Rel = 3,
    /// An opening delimiter.
    Open = 4,
    /// A closing delimiter.
    Close = 5,
    /// Punctuation: `,`, `;`.
    Punct = 6,
    /// Inner material: a fraction, a `\left...\right` group.
    Inner = 7,
}

/// A math character: a family and a character code.
///
/// The class is not here.  In TeX it is the `type` of the noad that holds the
/// character, which is why `\mathord`, `\mathbin` and the rest differ only
/// in that field while the character itself is unchanged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MathChar {
    /// The font family, 0..=15.
    pub family: u8,
    /// The character code: a TFM slot or a Unicode scalar before the
    /// style's font maps it to a glyph id.
    pub ch: u32,
    /// A glyph id already resolved by a previous layout step (a MATH
    /// variant or a TFM list-tag enlargement), bypassing the style's cmap.
    pub(crate) glyph: Option<u16>,
}

impl MathChar {
    /// A math character of the given family and code.
    #[must_use]
    pub const fn new(family: u8, ch: u32) -> MathChar {
        MathChar {
            family,
            ch,
            glyph: None,
        }
    }

    /// A math character whose glyph id is already chosen.
    #[must_use]
    pub(crate) const fn with_glyph(family: u8, glyph: u16) -> MathChar {
        MathChar {
            family,
            ch: glyph as u32,
            glyph: Some(glyph),
        }
    }

    /// The Unicode accent glyph candidates for the legacy `\widehat` and
    /// `\widetilde` characters, when this is one of them.
    #[must_use]
    pub(crate) const fn wide_accent_candidates(self) -> Option<&'static [u32]> {
        match (self.family, self.ch) {
            (3, 0x62) => Some(&[0x0302, 0x02C6]),
            (3, 0x65) => Some(&[0x0303, 0x02DC]),
            _ => None,
        }
    }
}

/// What an atom is made of (tex.web:13505).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Nucleus {
    /// A character, set in the family's font.
    Char(MathChar),
    /// A braced group: a math list of its own, set at the style the atom is
    /// used in (tex.web:13505, `sub_mlist`).
    List(Vec<Item>),
    /// A fraction: two lists and the line between them (tex.web:14583).
    Fraction(Box<Fraction>),
    /// A radical: the body under the sign (tex.web:14476).  The sign is the
    /// one `\radical"270370` names, which is what `\sqrt` expands to.
    Radical(Radical),
    /// A `\left...\right` pair (tex.web:13530).
    LeftRight(Box<LeftRight>),
    /// `\overline`: the body with a rule across its top (tex.web:14434).
    Over(Vec<Item>),
    /// `\underline`: the body with a rule under it (tex.web:14442).
    Under(Vec<Item>),
    /// `\overbrace{...}`: a stretchy horizontal brace over the body.
    OverBrace(Vec<Item>),
    /// `\underbrace{...}`: a stretchy horizontal brace under the body.
    UnderBrace(Vec<Item>),
    /// `\overrightarrow`/`\overleftarrow`/`\overleftrightarrow`.
    OverArrow {
        /// The arrow direction.
        arrow: ArrowAccent,
        /// The body under the arrow.
        body: Vec<Item>,
    },
    /// `\underrightarrow`/`\underleftarrow`/`\underleftrightarrow`.
    UnderArrow {
        /// The arrow direction.
        arrow: ArrowAccent,
        /// The body over the arrow.
        body: Vec<Item>,
    },
    /// `\widecheck` and other stretchy non-arrow top accents.
    WideAccent {
        /// The accent kind.
        accent: WideAccentKind,
        /// The body under the accent.
        body: Vec<Item>,
    },
    /// `\xrightarrow`/`\xleftarrow`: an extensible relation arrow with
    /// optional labels above and below it.
    XArrow {
        /// The arrow direction.
        arrow: ArrowAccent,
        /// The label above the arrow; empty when no label was written.
        above: Vec<Item>,
        /// The label below the arrow; empty when no label was written.
        below: Vec<Item>,
    },
    /// `\sideset{pre}{post}{op}`: pre- and post-scripts kept beside a large
    /// operator instead of above and below it.
    SideSet {
        /// The scripts before the operator.
        pre: Vec<Item>,
        /// The scripts after the operator.
        post: Vec<Item>,
        /// The operator or base expression.
        base: Vec<Item>,
    },
    /// A `\mathaccent` over its body: the accent character and the list it
    /// covers (tex.web:14498).
    Accent {
        /// The accent character, as the family and code `\mathaccent` names.
        accent: MathChar,
        /// The body the accent covers.
        body: Vec<Item>,
        /// Whether the accent is placed below the body (`bottom` in
        /// `\Umathaccent`).
        bottom: bool,
        /// Whether the accent keeps its glyph instead of growing
        /// (`fixed` in `\Umathaccent`).
        fixed: bool,
    },
    /// `\boxed{x}` and `\fbox{x}`: the body inside a frame, with the
    /// padding and border width KaTeX's enclose uses (3pt and 0.4pt).
    Boxed(Vec<Item>),
    /// `\cancel{x}` and its relatives: a line struck across the body.
    Cancel {
        /// What the command wraps.
        body: Vec<Item>,
        /// Which way the line runs.
        kind: CancelKind,
    },
    /// An environment: a matrix, `cases` or `align` (amsmath).
    Array(Box<MathArray>),
    /// `\substack{a\\b}`: several lines set one above another, each at
    /// script size and centered (amsmath's `subarray`, which is what KaTeX
    /// and ratex expand `\substack` to).
    Stack(Vec<Vec<Item>>),
    /// Text in the formula: `\text{...}`, set in a text font rather than
    /// as math atoms.  `family` is the text font's slot: zero for `\text`,
    /// six for `\textbf`, and so on.
    Text {
        /// The characters and spaces.
        pieces: Vec<TextPiece>,
        /// The family the pieces are set in.
        family: u8,
    },
    /// A fixed-size delimiter: `\big(`, `\Bigl[` and the rest of LaTeX's
    /// family.  The height is the empty box that sizes it.
    BigDelimiter {
        /// The delimiter to draw.
        delimiter: Delimiter,
        /// The height of the empty box that sizes it, in scaled points.
        height: Scaled,
    },
    /// A box in a formula: `\hbox`, `\vbox` or `\vcenter`.  The body is set
    /// as a math list and packed into one node (tex.web:13505, `sub_box`).
    Box(MathBox),
    /// A box whose dimensions come from its body but whose contents may be
    /// dropped: `\phantom`, `\hphantom`, `\vphantom` and `\smash`.
    Phantom(Phantom),
    /// A node the caller has already built, such as an `\hbox`.
    Node(Node),
    /// A vertical list centered on the axis: what `\vcenter` makes
    /// (`make_vcenter`, tex.web:14455).
    VCenter(Node),
    /// Nothing: `{}` in a formula.
    Empty,
}

/// The direction of an extensible arrow accent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArrowAccent {
    /// A right-pointing arrow.
    Right,
    /// A left-pointing arrow.
    Left,
    /// A double-headed left-right arrow.
    LeftRight,
}

impl ArrowAccent {
    /// The Unicode scalar the MathML output uses.
    #[must_use]
    pub const fn scalar(self, under: bool) -> u32 {
        match (self, under) {
            (ArrowAccent::Right, false) => 0x20D7,
            (ArrowAccent::Left, false) => 0x20D6,
            (ArrowAccent::LeftRight, false) => 0x20E1,
            (ArrowAccent::Right, true) => 0x2192,
            (ArrowAccent::Left, true) => 0x2190,
            (ArrowAccent::LeftRight, true) => 0x2194,
        }
    }

    /// The glyph candidates in resolution order, preferring combining
    /// arrows and falling back to base arrow glyphs.
    #[must_use]
    pub const fn candidates(self, under: bool) -> &'static [u32] {
        match (self, under) {
            (ArrowAccent::Right, false) => &[0x20D7, 0x2192],
            (ArrowAccent::Left, false) => &[0x20D6, 0x2190],
            (ArrowAccent::LeftRight, false) => &[0x20E1, 0x2194],
            (ArrowAccent::Right, true) => &[0x20EF, 0x2192],
            (ArrowAccent::Left, true) => &[0x20EE, 0x2190],
            (ArrowAccent::LeftRight, true) => &[0x034D, 0x2194],
        }
    }

    /// The base arrow scalar used by a relation arrow such as
    /// `\xrightarrow`.
    #[must_use]
    pub const fn relation_scalar(self) -> u32 {
        match self {
            ArrowAccent::Right => 0x2192,
            ArrowAccent::Left => 0x2190,
            ArrowAccent::LeftRight => 0x2194,
        }
    }

    /// Glyph candidates for a relation arrow, preferring the base arrow face
    /// and falling back to its combining accent glyph.
    #[must_use]
    pub const fn relation_candidates(self) -> &'static [u32] {
        match self {
            ArrowAccent::Right => &[0x2192, 0x20D7],
            ArrowAccent::Left => &[0x2190, 0x20D6],
            ArrowAccent::LeftRight => &[0x2194, 0x20E1],
        }
    }
}

/// The stretchy top accents built from combining caron/breve/macron glyphs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WideAccentKind {
    /// `\widecheck`: combining caron, then spacing caron.
    Check,
    /// `\widebreve`: combining breve, then spacing breve.
    Breve,
    /// `\wideoverbar`: combining overline, then spacing macron.
    Overbar,
}

impl WideAccentKind {
    /// The MathML/primary Unicode scalar.
    #[must_use]
    pub const fn scalar(self) -> u32 {
        match self {
            WideAccentKind::Check => 0x030C,
            WideAccentKind::Breve => 0x0306,
            WideAccentKind::Overbar => 0x0305,
        }
    }

    /// The glyph lexicographic candidates for the font.
    #[must_use]
    pub const fn scalars(self) -> &'static [u32] {
        match self {
            WideAccentKind::Check => &[0x030C, 0x02C7],
            WideAccentKind::Breve => &[0x0306, 0x02D8],
            WideAccentKind::Overbar => &[0x0305, 0x00AF],
        }
    }
}

/// A radical: the body under a sign, and the index of `\root n \of`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Radical {
    /// The list under the sign.
    pub body: Vec<Item>,
    /// The index of `\root`, set at script_script style to the left of the
    /// sign (plain.tex:1018).
    pub index: Option<Vec<Item>>,
    /// The radical sign: the legacy `\radical` delimiter by default, or the
    /// family and scalar `\Uradical` names.
    pub sign: Delimiter,
}

impl Radical {
    /// The square root of `body`, with no index.
    #[must_use]
    pub fn new(body: Vec<Item>) -> Radical {
        Radical {
            body,
            index: None,
            sign: crate::delim::RADICAL,
        }
    }

    /// A radical with an explicit sign delimiter.
    #[must_use]
    pub fn with_sign(body: Vec<Item>, sign: Delimiter) -> Radical {
        Radical {
            body,
            index: None,
            sign,
        }
    }
}

/// One piece of text in a formula: `\text{...}`.
///
/// The pieces are kept as characters rather than as a math list because text
/// has no classes, no styles and no math spacing; they are set in the text
/// font when the formula is laid out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextPiece {
    /// A character, set in the text font.
    Char(u8),
    /// An interword space, which is the font's own space.
    Space,
}

/// A box in a formula: `\hbox`, `\vbox` or `\vcenter`.
///
/// TeX stores these as a `sub_box` nucleus, so the box takes part in the
/// spacing table as an ordinary atom.  The body here is a math list, not
/// text-mode material: a full text box needs `prelum-par`, which this crate
/// deliberately does not depend on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MathBox {
    /// The list inside the box.
    pub body: Vec<Item>,
    /// How the box is packed.
    pub kind: BoxKind,
    /// An explicit `to` dimension: the width of an hbox, the height of a
    /// vbox.
    pub to: Option<Scaled>,
}

/// How the body of a [`MathBox`] is packed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxKind {
    /// `\hbox`: one horizontal list.
    Horizontal,
    /// `\vbox`: a vertical list, with its reference point at the last line.
    Vertical,
    /// `\vcenter`: a vertical list centered on the math axis (tex.web:14455).
    Centered,
}

/// A matrix-like environment: rows of cells.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MathArray {
    /// Row, then cell, then the items of the cell.
    pub rows: Vec<Vec<Vec<Item>>>,
    /// Which environment it was, which decides the delimiters and the
    /// column alignment.
    pub kind: ArrayKind,
}

/// The environment a [`MathArray`] came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArrayKind {
    /// `matrix`: no delimiters, centered columns.
    Matrix,
    /// `pmatrix`: parentheses.
    Pmatrix,
    /// `bmatrix`: brackets.
    Bmatrix,
    /// `Bmatrix`: braces.
    Bmatrix2,
    /// `vmatrix`: vertical bars.
    Vmatrix,
    /// `Vmatrix`: double bars.
    Vmatrix2,
    /// `cases`: a left brace, left-aligned columns.
    Cases,
    /// `align`/`aligned`: right then left, alternating.
    Align,
}

impl ArrayKind {
    /// How a column lines up.
    #[must_use]
    pub const fn align(self, column: usize) -> ColumnAlign {
        match self {
            // `cases` is two left-aligned columns; `align` alternates right
            // and left at its `&` points.
            ArrayKind::Cases => ColumnAlign::Left,
            ArrayKind::Align => {
                if column % 2 == 0 {
                    ColumnAlign::Right
                } else {
                    ColumnAlign::Left
                }
            }
            _ => ColumnAlign::Center,
        }
    }

    /// The delimiters around the array, if the environment has any.
    #[must_use]
    pub const fn delimiters(self) -> (Option<Delimiter>, Option<Delimiter>) {
        let paren = Delimiter::new(MathChar::new(0, 0x28), MathChar::new(3, 0x00));
        let close_paren = Delimiter::new(MathChar::new(0, 0x29), MathChar::new(3, 0x01));
        let bracket = Delimiter::new(MathChar::new(0, 0x5B), MathChar::new(3, 0x02));
        let close_bracket = Delimiter::new(MathChar::new(0, 0x5D), MathChar::new(3, 0x03));
        let brace = Delimiter::new(MathChar::new(2, 0x66), MathChar::new(3, 0x08));
        let close_brace = Delimiter::new(MathChar::new(2, 0x67), MathChar::new(3, 0x09));
        let bar = Delimiter::new(MathChar::new(2, 0x6A), MathChar::new(3, 0x0C));
        let double_bar = Delimiter::new(MathChar::new(2, 0x6B), MathChar::new(3, 0x0D));
        match self {
            ArrayKind::Matrix | ArrayKind::Align => (None, None),
            ArrayKind::Pmatrix => (Some(paren), Some(close_paren)),
            ArrayKind::Bmatrix => (Some(bracket), Some(close_bracket)),
            ArrayKind::Bmatrix2 => (Some(brace), Some(close_brace)),
            ArrayKind::Vmatrix => (Some(bar), Some(bar)),
            ArrayKind::Vmatrix2 => (Some(double_bar), Some(double_bar)),
            ArrayKind::Cases => (Some(brace), None),
        }
    }
}

/// How one column of an array lines up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColumnAlign {
    /// Centered: `matrix` and its delimited forms.
    Center,
    /// Flush left: the second `align` column and all of `cases`.
    Left,
    /// Flush right: the first `align` column.
    Right,
}

/// The line `\cancel` and its relatives draw across their body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CancelKind {
    /// `\cancel`: bottom left to top right.
    Slash,
    /// `\bcancel`: top left to bottom right.
    Backslash,
    /// `\xcancel`: both.
    Cross,
    /// `\sout`: a horizontal line at half the x-height.
    Strike,
}

/// A box whose dimensions come from its body (plain.tex:1024).
///
/// `finph@nt` builds an empty box and copies over only the dimensions the
/// command asks for; `\smash` instead keeps the body and hides its height.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Phantom {
    /// The list that supplies the dimensions.
    pub body: Vec<Item>,
    /// Keep the width: `\phantom` and `\hphantom`.
    pub width: bool,
    /// Keep the height and depth: `\phantom` and `\vphantom`.
    pub height: bool,
    /// Draw the body with zero height and depth: `\smash`.
    pub visible: bool,
}

/// A `\left...\right` pair: two delimiters around a list of their own.
///
/// `\left` opens a new math list and `\right` closes it, so the body is a
/// list like any other and the delimiters are sized from it alone
/// (tex.web:15017).  Both delimiters are chosen for the same distance from
/// the axis, which is why a pair always matches.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LeftRight {
    /// The delimiter written after `\left`.
    pub left: Delimiter,
    /// The delimiter written after `\right`.
    pub right: Delimiter,
    /// The list between them, set at the style the pair is used in.
    pub body: Vec<Item>,
}

/// How thick the line between a fraction's halves is (tex.web:14590).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bar {
    /// `\over` and `\frac`: `\defaultrulethickness`.
    Default,
    /// `\atop`: no line at all.
    None,
    /// `\above`: the dimension that was written.
    Thickness(Scaled),
}

/// How a fraction's numerator and denominator line up within its width.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum FractionAlign {
    /// Centered, the ordinary fraction layout.
    #[default]
    Center,
    /// Flush left: `\cfrac[l]`.
    Left,
    /// Flush right: `\cfrac[r]`.
    Right,
}

/// A fraction: the numerator, the denominator and the line between them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Fraction {
    /// The list above the line.
    pub numerator: Vec<Item>,
    /// The list below it.
    pub denominator: Vec<Item>,
    /// The line.
    pub bar: Bar,
    /// The delimiter on the left: `(` for `\binom`, nothing for `\over`.
    pub left: Delimiter,
    /// The delimiter on the right.
    pub right: Delimiter,
    /// How the halves line up within the fraction's width.
    pub align: FractionAlign,
}

impl Fraction {
    /// A fraction with no delimiters, the way `\over` makes one.
    #[must_use]
    pub fn new(numerator: Vec<Item>, denominator: Vec<Item>, bar: Bar) -> Fraction {
        Fraction {
            numerator,
            denominator,
            bar,
            left: Delimiter::NULL,
            right: Delimiter::NULL,
            align: FractionAlign::Center,
        }
    }
}

/// A field attached by `^` or `_` (tex.web:13505, `supscr` and `subscr`).
///
/// A script is not a box yet: it is set at the script style of the atom it
/// belongs to, which is only known when the list is converted.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Script {
    /// A single character.
    Char(MathChar),
    /// A braced group, set at the script's style.
    List(Vec<Item>),
}

/// Where an operator puts its scripts (tex.web:13454, `subtype`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Limits {
    /// Above and below in display style, beside it in the others: what a
    /// large operator does unless a command says otherwise.
    #[default]
    Normal,
    /// Above and below in every style (`\limits`).
    Always,
    /// Beside it in every style (`\nolimits`).
    Never,
}

/// An atom: a class, a nucleus and the scripts attached to it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Atom {
    /// The class, which decides the space in front of the atom.
    pub class: Class,
    /// What the atom is made of.
    pub nucleus: Nucleus,
    /// The field attached with `_`, if any.
    pub sub: Option<Script>,
    /// The field attached with `^`, if any.
    pub sup: Option<Script>,
    /// Where an operator puts its scripts.
    pub limits: Limits,
    /// `math_text_char` (tex.web:14770): the atom was seen next to another
    /// character of its family, so a text font drops its italic correction.
    pub math_text_char: bool,
}

impl Atom {
    /// An atom of the given class and nucleus, with no scripts.
    #[must_use]
    pub fn new(class: Class, nucleus: Nucleus) -> Atom {
        Atom {
            class,
            nucleus,
            sub: None,
            sup: None,
            limits: Limits::Normal,
            math_text_char: false,
        }
    }

    /// Whether a subscript or a superscript is attached.
    #[must_use]
    pub fn has_scripts(&self) -> bool {
        self.sub.is_some() || self.sup.is_some()
    }
}

/// One item of a math list.
///
/// The list is what a formula is scanned into; it is not a list of nodes.
/// [`mlist_to_hlist`](crate::mlist_to_hlist) turns it into one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Item {
    /// An atom.
    Atom(Atom),
    /// A style change, such as `\displaystyle`.
    Style(crate::Style),
    /// `\mathchoice`: four mlists, one for each size (tex.web:13581).
    /// The first pass replaces the node with the branch of the current
    /// style, keeping the other three out of the list.
    Choice {
        /// The list for display style.
        display: Vec<Item>,
        /// The list for text style.
        text: Vec<Item>,
        /// The list for script style.
        script: Vec<Item>,
        /// The list for script_script style.
        script_script: Vec<Item>,
    },
    /// Glue in math units.
    MuGlue(Glue),
    /// Glue in scaled points: what `\hskip` and `\hfil` put in an mlist.
    Glue(Glue),
    /// Leaders in an mlist: glue that `\leaders` fills with copies of a box.
    Leaders(Box<prelum_box::Leaders>),
    /// A kern in math units.
    MuKern(Scaled),
    /// A kern in scaled points.
    Kern(Scaled),
    /// An explicit `\kern` in scaled points; it keeps the `explicit` kern
    /// subtype through `mlist_to_hlist` (`\kern` vs ligature kern).
    ExplicitKern(Scaled),
    /// `\nonscript`: a zero-width glue that drops the glue or kern after it
    /// in script styles (tex.web:14391).
    NonScript,
    /// A `\middle` delimiter, sized like the `\left`/`\right` pair it stands
    /// in (e-TeX's `middle_noad`).
    Middle(Delimiter),
    /// A penalty.
    Penalty(i32),
    /// A rule node standing directly in the mlist: `mmode+vrule` appends
    /// `scan_rule_spec` to the formula.  It is not a noad, so no inter-atom
    /// spacing goes around it, but its dimensions take part in the formula's
    /// height and depth.
    Node(Node),
}
