//! Math styles and the sizes they select.
//!
//! Reference: the four style values (tex.web:13568), the five style-changing
//! macros (tex.web:13855) and @<Set up the values of `cur_size` and
//! `cur_mu`@> (tex.web:13862).

/// One of the three font tables a formula is set from.
///
/// Display and text style share the text size; there is one table each for
/// script and script_script.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Size {
    /// The size of display and text style.
    Text,
    /// The size of script style.
    Script,
    /// The size of script_script style.
    ScriptScript,
}

impl Size {
    /// The table's index in [`MathFonts`](crate::MathFonts).
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A math style (tex.web:13568).
///
/// TeX stores it as `2*size + cramped`, so display is 0, text 2, script 4 and
/// script_script 6, and adding one cramps.  The eight values are kept here as
/// eight variants rather than a packed number because every macro that
/// changes a style is easier to read as a variant.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Style {
    /// Display style.
    Display = 0,
    /// Display style, cramped.
    DisplayCramped = 1,
    /// Text style.
    #[default]
    Text = 2,
    /// Text style, cramped.
    TextCramped = 3,
    /// Script style.
    Script = 4,
    /// Script style, cramped.
    ScriptCramped = 5,
    /// Script_script style.
    ScriptScript = 6,
    /// Script_script style, cramped.
    ScriptScriptCramped = 7,
}

impl Style {
    /// The style TeX's number names.
    #[must_use]
    pub const fn from_code(code: u8) -> Style {
        match code & 7 {
            0 => Style::Display,
            1 => Style::DisplayCramped,
            2 => Style::Text,
            3 => Style::TextCramped,
            4 => Style::Script,
            5 => Style::ScriptCramped,
            6 => Style::ScriptScript,
            _ => Style::ScriptScriptCramped,
        }
    }

    /// TeX's number for this style.
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// The font table the style selects (tex.web:13863).
    #[must_use]
    pub const fn size(self) -> Size {
        if self.code() < Style::Script.code() {
            Size::Text
        } else if self.code() < Style::ScriptScript.code() {
            Size::Script
        } else {
            Size::ScriptScript
        }
    }

    /// Whether the style is cramped.
    #[must_use]
    pub const fn is_cramped(self) -> bool {
        self.code() % 2 == 1
    }

    /// Whether the style is script or smaller.
    ///
    /// This is the guard on every conditional space in the spacing table.
    #[must_use]
    pub const fn is_script_or_smaller(self) -> bool {
        self.code() >= Style::Script.code()
    }

    /// `cramped_style(#)=2*(# div 2)+cramped` (tex.web:13855).
    #[must_use]
    pub const fn cramped(self) -> Style {
        Style::from_code(2 * (self.code() / 2) + 1)
    }

    /// `sup_style(#)=2*(# div 4)+script_style+(# mod 2)` (tex.web:13857).
    #[must_use]
    pub const fn sup(self) -> Style {
        Style::from_code(2 * (self.code() / 4) + 4 + self.code() % 2)
    }

    /// `sub_style(#)=2*(# div 4)+script_style+cramped` (tex.web:13856).
    #[must_use]
    pub const fn sub(self) -> Style {
        Style::from_code(2 * (self.code() / 4) + 5)
    }

    /// `num_style(#)=#+2-2*(# div 6)` (tex.web:13858).
    #[must_use]
    pub const fn num(self) -> Style {
        Style::from_code(self.code() + 2 - 2 * (self.code() / 6))
    }

    /// `denom_style(#)=2*(# div 2)+cramped+2-2*(# div 6)` (tex.web:13859).
    #[must_use]
    pub const fn denom(self) -> Style {
        Style::from_code(2 * (self.code() / 2) + 1 + 2 - 2 * (self.code() / 6))
    }
}
