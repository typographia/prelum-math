//! `var_delimiter`: the smallest variant of a delimiter that is tall enough.
//!
//! Reference: `var_delimiter` (tex.web:13906), the character lists
//! (tex.web:13952) and the extensible recipe (tex.web:14022).
//!
//! A delimiter code names two variants: a small one, which is looked up in
//! the size tables from the current size down to text size, and a large one,
//! tried only when no small variant is tall enough.  A character with an
//! extensible recipe is built from its parts instead of being used as it is.

use prelum_box::{
    setting, Dimensions, Glue, GlueSetting, Glyph, HList, Node, Scaled, Target, VList, MAX_DIMEN,
};
use prelum_font::{MathAssembly, MathDirection, Metrics};
use prelum_font_tfm::{CharInfo, Tag};

use crate::atom::MathChar;
use crate::convert::{half, symbol_param, Parameters, AXIS_HEIGHT};
use crate::fonts::MathFonts;
use crate::style::{Size, Style};

/// A delimiter: the small variant and the large one (tex.web:13505).
///
/// The two are what a 27-bit delimiter code holds: a family and a character
/// for each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Delimiter {
    /// The variant to try first.
    pub small: MathChar,
    /// The variant to try when no size of the small one is tall enough.
    pub large: MathChar,
}

impl Delimiter {
    /// A delimiter of the given variants.
    #[must_use]
    pub const fn new(small: MathChar, large: MathChar) -> Delimiter {
        Delimiter { small, large }
    }

    /// The null delimiter, which draws nothing and takes the width of
    /// `\nulldelimiterspace` (tex.web:13917).
    pub const NULL: Delimiter = Delimiter::new(MathChar::new(0, 0), MathChar::new(0, 0));
}

impl Default for Delimiter {
    fn default() -> Delimiter {
        Delimiter::NULL
    }
}

/// The radical sign: `\radical"270370`, which is what plain TeX's `\sqrt`
/// expands to.  The small variant is the symbol font's character 0x70 (cmsy10
/// in plain), the large one the extension font's (cmex10), as the 27-bit
/// code's two families say.
pub const RADICAL: Delimiter = Delimiter::new(MathChar::new(2, 0x70), MathChar::new(3, 0x70));

/// A candidate the delimiter search settled on.
enum Found {
    /// A legacy TFM character code.
    Tfm {
        id: u16,
        size: Size,
        family: u8,
        code: u16,
    },
    /// An OpenType glyph id chosen from the MATH variants table or the
    /// character's own metrics.
    OtfGlyph {
        id: u16,
        size: Size,
        family: u8,
        glyph: u16,
    },
    /// An OpenType glyph whose MATH assembly is built to the requested size.
    OtfAssembly {
        id: u16,
        size: Size,
        family: u8,
        base: u16,
    },
}

/// One font unit count of `tfm` as scaled points.
pub(crate) fn scaled_units(tfm: &dyn Metrics, units: i32) -> Scaled {
    prelum_font::scale_units(units, tfm.size(), tfm.units_per_em())
}

/// One OpenType MATH constant of `family` at `size`, when the family's font
/// has a MATH table.
pub(crate) fn math_constant(
    fonts: &impl MathFonts,
    size: Size,
    family: u8,
    index: usize,
) -> Option<Scaled> {
    fonts
        .font(size, family)
        .and_then(|(_, tfm)| tfm.math_constant(index))
}

/// `var_delimiter` (tex.web:13906): a box holding the smallest variant of
/// `delimiter` whose height plus depth is at least `height`.
///
/// The box is shifted so that it is centered on the axis of `style`.
#[must_use]
pub fn var_delimiter(
    delimiter: Delimiter,
    style: Style,
    height: Scaled,
    fonts: &impl MathFonts,
    params: &Parameters,
) -> Node {
    let mut found: Option<Found> = None;
    let mut tallest = 0;

    // The small variant is tried first, then the large one; each is looked
    // up from the current size down to text size (tex.web:13968).
    'search: for large in [false, true] {
        let (family, ch) = if large {
            (delimiter.large.family, delimiter.large.ch)
        } else {
            (delimiter.small.family, delimiter.small.ch)
        };
        // The null delimiter has no character to look at.
        if family == 0 && ch == 0 {
            continue;
        }
        for size in sizes_from(style.size()) {
            let Some((id, tfm)) = fonts.font(*size, family) else {
                continue;
            };
            if let Some(base) = tfm.math_glyph(ch) {
                let mut local_best = base;
                let mut local_height = 0;
                let mut reached = false;
                if let Some(variants) = tfm.math_variants(base, MathDirection::Vertical) {
                    for variant in variants {
                        let advance = scaled_units(tfm, variant.advance);
                        if advance > local_height {
                            local_height = advance;
                            local_best = variant.glyph;
                            if advance >= height {
                                reached = true;
                                break;
                            }
                        }
                    }
                }
                if reached {
                    found = Some(Found::OtfGlyph {
                        id,
                        size: *size,
                        family,
                        glyph: local_best,
                    });
                    break 'search;
                }
                if let Some(assembly) = tfm.math_assembly(base, MathDirection::Vertical) {
                    if !assembly.parts.is_empty() {
                        found = Some(Found::OtfAssembly {
                            id,
                            size: *size,
                            family,
                            base,
                        });
                        break 'search;
                    }
                }
                if local_height > 0 {
                    if local_height > tallest {
                        tallest = local_height;
                        found = Some(Found::OtfGlyph {
                            id,
                            size: *size,
                            family,
                            glyph: local_best,
                        });
                    }
                } else if let Some(info) = tfm.char_info(base) {
                    let size_of = info.height + info.depth;
                    if size_of > tallest {
                        tallest = size_of;
                        found = Some(Found::OtfGlyph {
                            id,
                            size: *size,
                            family,
                            glyph: base,
                        });
                    }
                    if size_of >= height {
                        break 'search;
                    }
                }
                continue;
            }

            let mut code = u16::try_from(ch).unwrap_or(0);
            // A character code is a byte, so a list can name at most 256
            // variants; the bound keeps a font that points at itself from
            // spinning.
            for _ in 0..=u8::MAX {
                let Some(info) = tfm.char_info(code) else {
                    break;
                };
                // An extensible character is always good enough: it can be
                // built as tall as the caller asks.
                if info.tag == Tag::Extensible {
                    found = Some(Found::Tfm {
                        id,
                        size: *size,
                        family,
                        code,
                    });
                    break 'search;
                }
                let size_of = info.height + info.depth;
                if size_of > tallest {
                    tallest = size_of;
                    found = Some(Found::Tfm {
                        id,
                        size: *size,
                        family,
                        code,
                    });
                }
                if size_of >= height {
                    break 'search;
                }
                // A list tag walks to the next variant in the same family.
                if info.tag == Tag::List {
                    code = u16::from(info.remainder);
                    continue;
                }
                break;
            }
        }
    }

    let mut boxed = match found {
        Some(Found::Tfm {
            id,
            size,
            family,
            code,
        }) => {
            let Some((_, tfm)) = fonts.font(size, family) else {
                return Node::HList(null_delimiter(params));
            };
            let Some(info) = tfm.char_info(code) else {
                return Node::HList(null_delimiter(params));
            };
            if info.tag == Tag::Extensible {
                extensible_box(tfm, id, info.remainder, height)
            } else {
                Node::HList(char_box(id, code, info))
            }
        }
        Some(Found::OtfGlyph {
            id,
            size,
            family,
            glyph,
        }) => {
            let Some((_, tfm)) = fonts.font(size, family) else {
                return Node::HList(null_delimiter(params));
            };
            let Some(info) = tfm.char_info(glyph) else {
                return Node::HList(null_delimiter(params));
            };
            // A native glyph box takes its width from the advance, not from
            // the advance plus the italic correction: `var_delimiter` builds
            // the box from the glyph node's own metrics (xetex.web:17178).
            let dims = Dimensions::new(info.width, info.height, info.depth);
            Node::HList(HList {
                list: vec![Node::Glyph(Glyph::new(id, u32::from(glyph), dims))],
                dims,
                shift: 0,
                setting: GlueSetting::NORMAL,
            })
        }
        Some(Found::OtfAssembly {
            id,
            size,
            family,
            base,
        }) => {
            let Some((_, tfm)) = fonts.font(size, family) else {
                return Node::HList(null_delimiter(params));
            };
            let Some(assembly) = tfm.math_assembly(base, MathDirection::Vertical) else {
                return Node::HList(null_delimiter(params));
            };
            match otf_assembly_box(id, tfm, assembly, height, MathDirection::Vertical) {
                Some(node) => node,
                None => return Node::HList(null_delimiter(params)),
            }
        }
        None => Node::HList(null_delimiter(params)),
    };

    // TeX centers the delimiter on the axis, whatever size it found.
    let axis = symbol_param(fonts, style.size(), AXIS_HEIGHT);
    let dims = boxed.dims();
    boxed.set_shift(half(dims.height - dims.depth) - axis);
    boxed
}

/// Build an OpenType MATH assembly for `tfm`'s glyph assembly in
/// `direction` (xetex.web:17034, `build_opentype_assembly`).
///
/// A vertical assembly's table parts run bottom to top, so the resulting
/// vlist is reversed into visual top-to-bottom order.  A horizontal
/// assembly is an hlist in table order.  Its overlap glues stretch up to
/// the requested size but no farther than the connector limits allow.
pub(crate) fn otf_assembly_box(
    id: u16,
    tfm: &dyn Metrics,
    assembly: &MathAssembly,
    target: Scaled,
    direction: MathDirection,
) -> Option<Node> {
    struct Part {
        glyph: u16,
        start: i64,
        end: i64,
        full: i64,
        extender: bool,
    }
    let parts: Vec<Part> = assembly
        .parts
        .iter()
        .map(|part| Part {
            glyph: part.glyph,
            start: i64::from(scaled_units(tfm, part.start_connector)),
            end: i64::from(scaled_units(tfm, part.end_connector)),
            full: i64::from(scaled_units(tfm, part.full_advance)),
            extender: part.extender,
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    let min_o = i64::from(scaled_units(tfm, tfm.math_min_connector_overlap()));
    let target = i64::from(target);

    let mut n: i32 = -1;
    let mut no_extenders = true;
    let mut previous_s_max: Option<i64> = None;
    loop {
        n += 1;
        let mut s_max: i64 = 0;
        let mut prev_o: i64 = 0;
        for part in &parts {
            if part.extender {
                no_extenders = false;
            }
            let copies = if part.extender { i64::from(n) } else { 1 };
            for _ in 0..copies {
                let mut o = part.start;
                if min_o < o {
                    o = min_o;
                }
                if prev_o < o {
                    o = prev_o;
                }
                s_max += part.full - o;
                prev_o = part.end;
            }
        }
        if s_max >= target || no_extenders {
            break;
        }
        if previous_s_max.is_some_and(|previous| s_max <= previous) || n >= 65_536 {
            break;
        }
        previous_s_max = Some(s_max);
    }

    let mut pushed = Vec::new();
    let mut prev_o: i64 = 0;
    for part in &parts {
        let copies = if part.extender {
            usize::try_from(n.max(0)).unwrap_or(0)
        } else {
            1
        };
        for _ in 0..copies {
            let mut o = part.start;
            if prev_o < o {
                o = prev_o;
            }
            let maximum_overlap = o;
            if min_o < o {
                o = min_o;
            }
            if maximum_overlap > 0 {
                let width = Scaled::try_from(-maximum_overlap).unwrap_or(Scaled::MIN);
                let stretch = Scaled::try_from(maximum_overlap - o).unwrap_or(Scaled::MAX);
                pushed.push(Node::Glue(Glue::new(width, stretch, 0)));
            }
            let info = tfm.char_info(part.glyph)?;
            if direction == MathDirection::Horizontal {
                let dims = Dimensions::new(info.width, info.height, info.depth);
                pushed.push(Node::Glyph(Glyph::new(id, u32::from(part.glyph), dims)));
            } else {
                pushed.push(Node::HList(char_box(id, part.glyph, info)));
            }
            prev_o = part.end;
        }
    }
    let clamp = |value: i64| -> Scaled {
        Scaled::try_from(value).unwrap_or(if value < 0 { Scaled::MIN } else { Scaled::MAX })
    };

    if direction == MathDirection::Horizontal {
        let mut natural: i64 = 0;
        let mut stretch: i64 = 0;
        let mut height: i64 = 0;
        let mut depth: i64 = 0;
        for node in &pushed {
            match node {
                Node::Glyph(glyph) => {
                    natural += i64::from(glyph.dims.width);
                    height = height.max(i64::from(glyph.dims.height));
                    depth = depth.max(i64::from(glyph.dims.depth));
                }
                Node::Glue(glue) => {
                    natural += i64::from(glue.width);
                    stretch += i64::from(glue.stretch);
                }
                _ => {}
            }
        }
        let (width, glue_setting) = if target > natural && stretch > 0 {
            let excess = (target - natural).min(stretch);
            let setting = setting(excess, [stretch, 0, 0, 0], [0; 4]);
            (natural + excess, setting)
        } else {
            (natural, GlueSetting::NORMAL)
        };
        return Some(Node::HList(HList {
            list: pushed,
            dims: Dimensions::new(clamp(width), clamp(height), clamp(depth)),
            shift: 0,
            setting: glue_setting,
        }));
    }

    pushed.reverse();

    let mut natural: i64 = 0;
    let mut stretch: i64 = 0;
    let mut width: Scaled = 0;
    for node in &pushed {
        match node {
            Node::HList(h) => {
                natural += i64::from(h.dims.height) + i64::from(h.dims.depth);
                width = width.max(h.dims.width);
            }
            Node::Glue(glue) => {
                natural += i64::from(glue.width);
                stretch += i64::from(glue.stretch);
            }
            _ => {}
        }
    }
    let (height, glue_setting) = if target > natural && stretch > 0 {
        let excess = (target - natural).min(stretch);
        let setting = setting(excess, [stretch, 0, 0, 0], [0; 4]);
        (natural + excess, setting)
    } else {
        (natural, GlueSetting::NORMAL)
    };
    Some(Node::VList(VList {
        list: pushed,
        dims: Dimensions::new(width, clamp(height), 0),
        shift: 0,
        setting: glue_setting,
    }))
}

/// The sizes to search, from `size` down to text (tex.web:13942).
fn sizes_from(size: Size) -> &'static [Size] {
    match size {
        Size::Text => &[Size::Text],
        Size::Script => &[Size::Script, Size::Text],
        Size::ScriptScript => &[Size::ScriptScript, Size::Script, Size::Text],
    }
}

/// A null box as wide as `\nulldelimiterspace` (tex.web:13917).
fn null_delimiter(params: &Parameters) -> HList {
    let mut boxed = HList::packed(Vec::new(), Target::Natural);
    boxed.dims.width = params.null_delimiter_space;
    boxed
}

/// `char_box` (tex.web:13980): one character, with its italic correction in
/// the width.
pub(crate) fn char_box(id: u16, code: u16, info: CharInfo) -> HList {
    // TeX's `char_box` (tex.web:13981) sets the box dimensions straight from
    // the font metrics: the height or depth is negative if the character's is,
    // unlike `hpack`, which starts its totals at zero.
    let dims = Dimensions::new(info.width, info.height, info.depth);
    HList {
        list: vec![Node::Glyph(Glyph::new(id, u32::from(code), dims))],
        dims: Dimensions::new(info.width + info.italic, info.height, info.depth),
        shift: 0,
        setting: GlueSetting::NORMAL,
    }
}

/// One character of an extensible recipe, in a box of its own.
///
/// `stack_into_box` puts a char box in the list, not a bare character: a
/// vlist counts boxes, and a bare glyph would not be measured.
fn piece(tfm: &dyn Metrics, id: u16, code: u8) -> Node {
    let info = tfm
        .char_info(u16::from(code))
        .expect("the recipe names a character the font has");
    Node::HList(char_box(id, u16::from(code), info))
}

/// The height plus depth of one character (tex.web:14015).
fn height_plus_depth(tfm: &dyn Metrics, code: u8) -> Scaled {
    tfm.char_info(u16::from(code))
        .map_or(0, |info| info.height + info.depth)
}

/// @<Construct an extensible character@> (tex.web:14030): the top, the
/// middle, the bottom and as many copies of the repeatable module as the
/// height asks for.
fn extensible_box(tfm: &dyn Metrics, id: u16, recipe: u8, height: Scaled) -> Node {
    let Some(r) = tfm.extensible().get(usize::from(recipe)) else {
        return Node::HList(HList::packed(Vec::new(), Target::Natural));
    };
    let (top, mid, bottom, repeat) = (r[0], r[1], r[2], r[3]);

    // The width of an extensible character is the width of its repeatable
    // module, italic correction included.
    let mut width = 0;
    if let Some(info) = tfm.char_info(u16::from(repeat)) {
        width = info.width + info.italic;
    }

    // The height the fixed pieces already give, and the number of modules
    // that must be added; a middle piece comes in pairs.
    let mut natural = 0;
    if bottom != 0 {
        natural += height_plus_depth(tfm, bottom);
    }
    if mid != 0 {
        natural += height_plus_depth(tfm, mid);
    }
    if top != 0 {
        natural += height_plus_depth(tfm, top);
    }
    let unit = height_plus_depth(tfm, repeat);
    let mut count = 0;
    if unit > 0 {
        while natural < height {
            natural += unit;
            count += 1;
            if mid != 0 {
                natural += unit;
            }
        }
    }

    let mut list = Vec::new();
    if top != 0 {
        list.push(piece(tfm, id, top));
    }
    for _ in 0..count {
        list.push(piece(tfm, id, repeat));
    }
    if mid != 0 {
        list.push(piece(tfm, id, mid));
        for _ in 0..count {
            list.push(piece(tfm, id, repeat));
        }
    }
    if bottom != 0 {
        list.push(piece(tfm, id, bottom));
    }

    // `stack_into_box` sets the box's height from the piece it puts on top
    // (tex.web:14008), which is the first in the visual list; the depth is
    // what is left of the accumulated height plus depth (tex.web:14039).
    let top_height = match list.first() {
        Some(Node::HList(h)) => h.dims.height,
        _ => 0,
    };
    let mut boxed = VList::packed(list, Target::Natural, MAX_DIMEN);
    boxed.dims.width = width;
    boxed.dims.height = top_height;
    boxed.dims.depth = natural - top_height;
    // `type(b):=vlist_node` (tex.web:14033): the delimiter is a vlist, not
    // an hbox around one, which is one box level shallower in the DVI.
    Node::VList(boxed)
}
