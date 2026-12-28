//! Where the math fonts come from.
//!
//! A formula needs three tables of sixteen families each — text, script and
//! script_script — which is what `\textfont`, `\scriptfont` and
//! `\scriptscriptfont` fill in the interpreter (tex.web:4745).  A caller
//! that has no eqtb supplies its own table through [`MathFonts`].

use prelum_box::Scaled;
use prelum_font::Metrics;
use prelum_input::Digest;

use crate::atom::MathChar;
use crate::style::Size;

/// The glyph or TFM code a math character stands for in `tfm`'s style.
///
/// A Unicode OpenType font maps the scalar through its cmap, including the
/// `ssty` feature its font name enabled for the script sizes; a TFM's code is
/// the character slot itself.
pub(crate) fn resolve_glyph(tfm: &dyn Metrics, ch: MathChar) -> Option<u16> {
    if let Some(glyph) = ch.glyph {
        return Some(glyph);
    }
    if let Some(glyph) = tfm.math_glyph(ch.ch) {
        return Some(glyph);
    }
    u16::try_from(ch.ch).ok()
}

/// An atom whose family has no font at the size it is set in.
///
/// `fetch` (tex.web:14219) unpacks a `math_char` field: it takes the family's
/// font for the current size, and when that is the null font it says so and
/// forgets the character (`math_type:=empty`).  The math crate only names what
/// it met; a caller that owns the diagnostics reports them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LostChar {
    /// The size table the family was looked up in.
    pub size: Size,
    /// The family, 0..=15.
    pub family: u8,
    /// The character code, a byte as `character(a)` is (tex.web:14221).
    pub ch: u8,
}

/// What `fetch` could not set.
///
/// `fetch` (tex.web:14219) takes the family's font and then the character's
/// metrics, and either step has its own complaint: no font is `famine`,
/// `\(\scriptfont 0 is undefined (character ?)`; a font without the
/// character is `char_warning`, `Missing character: There is no v in font
/// trip!`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lost {
    /// The family has no font at this size.
    Family(LostChar),
    /// The font has no such character (`char_exists` is false,
    /// tex.web:14229).
    Char(LostChar),
}

/// The fonts a formula is set from.
///
/// A slot holds a font identifier as well as the metrics, because the glyph
/// nodes name the font by identifier and the DVI writer turns that into a
/// font definition.
pub trait MathFonts {
    /// The identifier and metrics of `family` in `size`, if the slot is
    /// filled.
    fn font(&self, size: Size, family: u8) -> Option<(u16, &dyn Metrics)>;

    /// Called where `fetch` finds nothing to set: the family has no font, or
    /// the font has no such character.
    ///
    /// The default does nothing: a caller with no complaints to make loses
    /// nothing, and one with a diagnostic channel records it.  It is called
    /// once per field, because TeX clears `math_type` after complaining and
    /// the field is not looked at again.
    fn lost(&self, _lost: Lost) {}

    /// One font parameter of `family`'s font at `size`, as
    /// `\fontdimen<index+1>` reads it.
    ///
    /// The default reads the metrics, which is right for a TFM nobody has
    /// assigned to.  A caller with an eqtb overrides it: `\fontdimen` writes
    /// the font definition, not the metric file, and TeX takes the axis
    /// height and the extension parameters from that definition
    /// (tex.web:13968, 13834).
    fn param(&self, size: Size, family: u8, index: usize) -> Option<Scaled> {
        self.font(size, family)
            .and_then(|(_, metrics)| metrics.param(index))
    }

    /// Family two's math-symbol parameter.  For an OpenType math font this
    /// maps the TFM parameter index to the MATH table constant, as XeTeX does.
    fn mathsy_param(&self, size: Size, family: u8, index: usize) -> Option<Scaled> {
        self.font(size, family)
            .and_then(|(_, metrics)| metrics.mathsy_param(index))
    }

    /// Family three's math-extension parameter, mapped the same way for an
    /// OpenType math font.
    fn mathex_param(&self, size: Size, family: u8, index: usize) -> Option<Scaled> {
        self.font(size, family)
            .and_then(|(_, metrics)| metrics.mathex_param(index))
    }

    /// The font `\text` sets its characters in, at `size`.
    ///
    /// TeX has no single text font for a formula -- `\text` uses whatever
    /// face the document is in -- so the default is family zero, which is
    /// where plain TeX puts the roman font.  A caller with a separate text
    /// face overrides this.
    fn text_font(&self, size: Size) -> Option<(u16, &dyn Metrics)> {
        self.font(size, 0)
    }

    /// The character whose kerns place an accent, or -1 when the font has
    /// none (tex.web:11210).
    ///
    /// It is not part of the metrics: TeX takes it from `\skewchar` when the
    /// font is loaded, so a caller that never set one gets no skew.
    fn skew_char(&self, _size: Size, _family: u8) -> i32 {
        -1
    }

    /// A digest identifying the complete font/metrics snapshot this provider
    /// answers from, for pure layout memoisation.
    ///
    /// Returning `None` (the default) means the provider is opaque: memoised
    /// layout falls back to an uncached cold run unless the caller supplies a
    /// context digest through [`crate::MathMemo::layout_with_context`].
    fn cache_key(&self) -> Option<Digest> {
        None
    }
}

/// One slot of a size table: a font identifier and its metrics.
type Slot<'a> = Option<(u16, &'a dyn Metrics)>;

/// A plain three-by-sixteen table, for callers that have no font store.
#[derive(Clone, Debug)]
pub struct Families<'a> {
    slots: [[Slot<'a>; 16]; 3],
    skew: [[i32; 16]; 3],
}

impl<'a> Families<'a> {
    /// An empty table: every slot holds the null font.
    #[must_use]
    pub const fn new() -> Families<'a> {
        Families {
            slots: [[None; 16]; 3],
            skew: [[-1; 16]; 3],
        }
    }

    /// Load `tfm` into `family` of `size`, under the identifier `id`.
    ///
    /// A family above fifteen is not a slot: TeX reports "Bad number" and
    /// uses family zero, which the caller does before calling this.
    pub fn set(&mut self, size: Size, family: u8, id: u16, metrics: &'a dyn Metrics) {
        if let Some(slot) = self.slots[size.index()].get_mut(usize::from(family)) {
            *slot = Some((id, metrics));
        }
    }

    /// Give `family` of `size` the skew character `ch` (tex.web:23328).
    pub fn set_skew(&mut self, size: Size, family: u8, ch: i32) {
        if let Some(slot) = self.skew[size.index()].get_mut(usize::from(family)) {
            *slot = ch;
        }
    }
}

impl<'a> Default for Families<'a> {
    fn default() -> Families<'a> {
        Families::new()
    }
}

impl MathFonts for Families<'_> {
    fn font(&self, size: Size, family: u8) -> Option<(u16, &dyn Metrics)> {
        self.slots[size.index()]
            .get(usize::from(family))
            .copied()
            .flatten()
    }

    fn skew_char(&self, size: Size, family: u8) -> i32 {
        self.skew[size.index()]
            .get(usize::from(family))
            .copied()
            .unwrap_or(-1)
    }
}

impl<T: MathFonts + ?Sized> MathFonts for &T {
    fn font(&self, size: Size, family: u8) -> Option<(u16, &dyn Metrics)> {
        (**self).font(size, family)
    }

    fn text_font(&self, size: Size) -> Option<(u16, &dyn Metrics)> {
        (**self).text_font(size)
    }

    fn skew_char(&self, size: Size, family: u8) -> i32 {
        (**self).skew_char(size, family)
    }

    fn lost(&self, lost: Lost) {
        (**self).lost(lost);
    }

    fn cache_key(&self) -> Option<Digest> {
        (**self).cache_key()
    }
}
