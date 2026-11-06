//! Where the math fonts come from.
//!
//! A formula needs three tables of sixteen families each — text, script and
//! script_script — which is what `\textfont`, `\scriptfont` and
//! `\scriptscriptfont` fill in the interpreter (tex.web:4745).  A caller
//! that has no eqtb supplies its own table through [`MathFonts`].

use prelum_font_tfm::Tfm;

use crate::style::Size;

/// The fonts a formula is set from.
///
/// A slot holds a font identifier as well as the metrics, because the glyph
/// nodes name the font by identifier and the DVI writer turns that into a
/// font definition.
pub trait MathFonts {
    /// The identifier and metrics of `family` in `size`, if the slot is
    /// filled.
    fn font(&self, size: Size, family: u8) -> Option<(u16, &Tfm)>;

    /// The font `\text` sets its characters in, at `size`.
    ///
    /// TeX has no single text font for a formula -- `\text` uses whatever
    /// face the document is in -- so the default is family zero, which is
    /// where plain TeX puts the roman font.  A caller with a separate text
    /// face overrides this.
    fn text_font(&self, size: Size) -> Option<(u16, &Tfm)> {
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
}

/// A plain three-by-sixteen table, for callers that have no font store.
#[derive(Clone, Debug)]
pub struct Families<'a> {
    slots: [[Option<(u16, &'a Tfm)>; 16]; 3],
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
    pub fn set(&mut self, size: Size, family: u8, id: u16, tfm: &'a Tfm) {
        if let Some(slot) = self.slots[size.index()].get_mut(usize::from(family)) {
            *slot = Some((id, tfm));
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
    fn font(&self, size: Size, family: u8) -> Option<(u16, &Tfm)> {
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
    fn font(&self, size: Size, family: u8) -> Option<(u16, &Tfm)> {
        (**self).font(size, family)
    }

    fn text_font(&self, size: Size) -> Option<(u16, &Tfm)> {
        (**self).text_font(size)
    }

    fn skew_char(&self, size: Size, family: u8) -> i32 {
        (**self).skew_char(size, family)
    }
}
