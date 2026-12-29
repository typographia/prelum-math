//! Digest-keyed memoisation for pure math-list layout.
//!
//! [`mlist_to_hlist_with`] is a pure function of the math list, style,
//! parameters, penalties flag and the [`MathFonts`] snapshot it reads.  The
//! key built here covers every field of the list and parameters plus a
//! caller-supplied context digest for the fonts/metrics identity.  A font
//! provider may instead implement [`MathFonts::cache_key`]; when no key and no
//! context are available the cache falls back to an uncached cold layout.
//! Nothing here uses globals or wall-clock time; storage is
//! [`prelum_input::Memo`]'s bounded logical-clock LRU.

use prelum_box::{Glue, Node};
use prelum_input::{Digest, Memo, MemoStats, Sha256};

use crate::atom::{
    ArrayKind, ArrowAccent, Atom, Bar, BoxKind, CancelKind, Fraction, FractionAlign, Item,
    LeftRight, Limits, MathArray, MathChar, Nucleus, Radical, Script, TextPiece, WideAccentKind,
};
use crate::convert::{mlist_to_hlist_with, Parameters};
use crate::delim::Delimiter;
use crate::fonts::MathFonts;
use crate::style::Style;

/// Domain separator for math-list layout keys.
const MATH_LIST_DOMAIN: &[u8] = b"prelum-math:mlist-to-hlist:v1\0";

struct KeyHasher {
    hasher: Sha256,
}

impl KeyHasher {
    fn new(domain: &[u8]) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(&(domain.len() as u64).to_le_bytes());
        hasher.update(domain);
        Self { hasher }
    }

    fn u8(&mut self, value: u8) {
        self.hasher.update(&[value]);
    }

    fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    fn u32(&mut self, value: u32) {
        self.hasher.update(&value.to_le_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.hasher.update(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.hasher.update(&value.to_le_bytes());
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.u64(bytes.len() as u64);
        self.hasher.update(bytes);
    }

    fn list<T>(&mut self, items: &[T], mut each: impl FnMut(&mut Self, &T)) {
        self.u64(items.len() as u64);
        for item in items {
            each(self, item);
        }
    }

    fn digest(&mut self, digest: Digest) {
        self.hasher.update(digest.as_bytes());
    }

    fn finish(self) -> Digest {
        self.hasher.finish()
    }
}

fn encode_glue(h: &mut KeyHasher, glue: &Glue) {
    h.i32(glue.width);
    h.i32(glue.stretch);
    h.i32(glue.shrink);
    h.u8(glue.stretch_order.index() as u8);
    h.u8(glue.shrink_order.index() as u8);
    match glue.name {
        None => h.u8(0),
        Some(name) => {
            h.u8(1);
            h.bytes(name);
        }
    }
}

fn encode_math_char(h: &mut KeyHasher, ch: MathChar) {
    h.u8(ch.family);
    h.u32(ch.ch);
    match ch.glyph {
        None => h.u8(0),
        Some(glyph) => {
            h.u8(1);
            h.u32(u32::from(glyph));
        }
    }
}

fn encode_delimiter(h: &mut KeyHasher, delimiter: Delimiter) {
    encode_math_char(h, delimiter.small);
    encode_math_char(h, delimiter.large);
}

fn encode_node_debug(h: &mut KeyHasher, node: &Node) {
    let rendered = format!("{node:?}");
    h.bytes(rendered.as_bytes());
}

fn encode_script(h: &mut KeyHasher, script: &Script) {
    match script {
        Script::Char(ch) => {
            h.u8(1);
            encode_math_char(h, *ch);
        }
        Script::List(items) => {
            h.u8(2);
            h.list(items, encode_item);
        }
    }
}

fn encode_parameters(h: &mut KeyHasher, params: &Parameters) {
    encode_glue(h, &params.thin);
    encode_glue(h, &params.med);
    encode_glue(h, &params.thick);
    h.i32(params.script_space);
    h.i32(params.null_delimiter_space);
    h.i32(params.delimiter_factor);
    h.i32(params.delimiter_shortfall);
    h.i32(params.rel_penalty);
    h.i32(params.bin_op_penalty);
    h.bool(params.lua_kerns);
}

fn encode_atom(h: &mut KeyHasher, atom: &Atom) {
    h.u8(atom.class as u8);
    encode_nucleus(h, &atom.nucleus);
    match &atom.sub {
        None => h.u8(0),
        Some(script) => {
            h.u8(1);
            encode_script(h, script);
        }
    }
    match &atom.sup {
        None => h.u8(0),
        Some(script) => {
            h.u8(1);
            encode_script(h, script);
        }
    }
    h.u8(match atom.limits {
        Limits::Normal => 0,
        Limits::Always => 1,
        Limits::Never => 2,
    });
}

fn encode_nucleus(h: &mut KeyHasher, nucleus: &Nucleus) {
    match nucleus {
        Nucleus::Char(ch) => {
            h.u8(1);
            encode_math_char(h, *ch);
        }
        Nucleus::List(items) => {
            h.u8(2);
            h.list(items, encode_item);
        }
        Nucleus::Fraction(fraction) => {
            h.u8(3);
            encode_fraction(h, fraction);
        }
        Nucleus::Radical(radical) => {
            h.u8(4);
            encode_radical(h, radical);
        }
        Nucleus::LeftRight(pair) => {
            h.u8(5);
            encode_left_right(h, pair);
        }
        Nucleus::Over(items) => {
            h.u8(6);
            h.list(items, encode_item);
        }
        Nucleus::Under(items) => {
            h.u8(7);
            h.list(items, encode_item);
        }
        Nucleus::OverBrace(items) => {
            h.u8(8);
            h.list(items, encode_item);
        }
        Nucleus::UnderBrace(items) => {
            h.u8(9);
            h.list(items, encode_item);
        }
        Nucleus::OverArrow { arrow, body } => {
            h.u8(10);
            encode_arrow(h, *arrow);
            h.list(body, encode_item);
        }
        Nucleus::UnderArrow { arrow, body } => {
            h.u8(11);
            encode_arrow(h, *arrow);
            h.list(body, encode_item);
        }
        Nucleus::WideAccent { accent, body } => {
            h.u8(12);
            h.u8(match accent {
                WideAccentKind::Check => 0,
                WideAccentKind::Breve => 1,
                WideAccentKind::Overbar => 2,
            });
            h.list(body, encode_item);
        }
        Nucleus::XArrow {
            arrow,
            above,
            below,
        } => {
            h.u8(13);
            encode_arrow(h, *arrow);
            h.list(above, encode_item);
            h.list(below, encode_item);
        }
        Nucleus::SideSet { pre, post, base } => {
            h.u8(14);
            h.list(pre, encode_item);
            h.list(post, encode_item);
            h.list(base, encode_item);
        }
        Nucleus::Accent {
            accent,
            body,
            bottom,
            fixed,
        } => {
            h.u8(15);
            encode_math_char(h, *accent);
            h.list(body, encode_item);
            h.bool(*bottom);
            h.bool(*fixed);
        }
        Nucleus::Boxed(items) => {
            h.u8(16);
            h.list(items, encode_item);
        }
        Nucleus::Cancel { body, kind } => {
            h.u8(17);
            h.list(body, encode_item);
            h.u8(match kind {
                CancelKind::Slash => 0,
                CancelKind::Backslash => 1,
                CancelKind::Cross => 2,
                CancelKind::Strike => 3,
            });
        }
        Nucleus::Array(array) => {
            h.u8(18);
            encode_array(h, array);
        }
        Nucleus::Stack(rows) => {
            h.u8(19);
            h.list(rows, |h, row| h.list(row, encode_item));
        }
        Nucleus::Text { pieces, family } => {
            h.u8(20);
            h.list(pieces, |h, piece| match piece {
                TextPiece::Char(ch) => {
                    h.u8(1);
                    h.u8(*ch);
                }
                TextPiece::Space => h.u8(2),
            });
            h.u8(*family);
        }
        Nucleus::BigDelimiter { delimiter, height } => {
            h.u8(21);
            encode_delimiter(h, *delimiter);
            h.i32(*height);
        }
        Nucleus::Box(boxed) => {
            h.u8(22);
            h.list(&boxed.body, encode_item);
            h.u8(match boxed.kind {
                BoxKind::Horizontal => 0,
                BoxKind::Vertical => 1,
                BoxKind::Centered => 2,
            });
            match boxed.to {
                None => h.u8(0),
                Some(value) => {
                    h.u8(1);
                    h.i32(value);
                }
            }
        }
        Nucleus::Phantom(phantom) => {
            h.u8(23);
            h.list(&phantom.body, encode_item);
            h.bool(phantom.width);
            h.bool(phantom.height);
            h.bool(phantom.visible);
        }
        Nucleus::Node(node) => {
            h.u8(24);
            encode_node_debug(h, node);
        }
        Nucleus::VCenter(node) => {
            h.u8(25);
            encode_node_debug(h, node);
        }
        Nucleus::Empty => h.u8(26),
    }
}

fn encode_arrow(h: &mut KeyHasher, arrow: ArrowAccent) {
    h.u8(match arrow {
        ArrowAccent::Right => 0,
        ArrowAccent::Left => 1,
        ArrowAccent::LeftRight => 2,
    });
}

fn encode_fraction(h: &mut KeyHasher, fraction: &Fraction) {
    h.list(&fraction.numerator, encode_item);
    h.list(&fraction.denominator, encode_item);
    match fraction.bar {
        Bar::Default => h.u8(0),
        Bar::None => h.u8(1),
        Bar::Thickness(value) => {
            h.u8(2);
            h.i32(value);
        }
    }
    encode_delimiter(h, fraction.left);
    encode_delimiter(h, fraction.right);
    h.u8(match fraction.align {
        FractionAlign::Center => 0,
        FractionAlign::Left => 1,
        FractionAlign::Right => 2,
    });
}

fn encode_radical(h: &mut KeyHasher, radical: &Radical) {
    h.list(&radical.body, encode_item);
    match &radical.index {
        None => h.u8(0),
        Some(index) => {
            h.u8(1);
            h.list(index, encode_item);
        }
    }
    encode_delimiter(h, radical.sign);
}

fn encode_left_right(h: &mut KeyHasher, pair: &LeftRight) {
    encode_delimiter(h, pair.left);
    encode_delimiter(h, pair.right);
    h.list(&pair.body, encode_item);
}

fn encode_array(h: &mut KeyHasher, array: &MathArray) {
    h.list(&array.rows, |h, row| {
        h.list(row, |h, cell| h.list(cell, encode_item));
    });
    h.u8(match array.kind {
        ArrayKind::Matrix => 0,
        ArrayKind::Pmatrix => 1,
        ArrayKind::Bmatrix => 2,
        ArrayKind::Bmatrix2 => 3,
        ArrayKind::Vmatrix => 4,
        ArrayKind::Vmatrix2 => 5,
        ArrayKind::Cases => 6,
        ArrayKind::Align => 7,
    });
}

fn encode_item(h: &mut KeyHasher, item: &Item) {
    match item {
        Item::Atom(atom) => {
            h.u8(1);
            encode_atom(h, atom);
        }
        Item::Style(style) => {
            h.u8(2);
            h.u8(style.code());
        }
        Item::Choice {
            display,
            text,
            script,
            script_script,
        } => {
            h.u8(3);
            h.list(display, encode_item);
            h.list(text, encode_item);
            h.list(script, encode_item);
            h.list(script_script, encode_item);
        }
        Item::MuGlue(glue) => {
            h.u8(4);
            encode_glue(h, glue);
        }
        Item::Glue(glue) => {
            h.u8(5);
            encode_glue(h, glue);
        }
        Item::Leaders(leaders) => {
            h.u8(6);
            h.u8(match leaders.kind {
                prelum_box::LeaderKind::Normal => 0,
                prelum_box::LeaderKind::Centered => 1,
                prelum_box::LeaderKind::Expanded => 2,
                prelum_box::LeaderKind::Global => 3,
            });
            encode_glue(h, &leaders.glue);
            encode_node_debug(h, &leaders.leader);
        }
        Item::MuKern(width) => {
            h.u8(7);
            h.i32(*width);
        }
        Item::Kern(width) => {
            h.u8(8);
            h.i32(*width);
        }
        Item::ExplicitKern(width) => {
            h.u8(13);
            h.i32(*width);
        }
        Item::NonScript => h.u8(9),
        Item::Middle(delimiter) => {
            h.u8(10);
            encode_delimiter(h, *delimiter);
        }
        Item::Penalty(value) => {
            h.u8(11);
            h.i32(*value);
        }
        Item::Node(node) => {
            h.u8(12);
            encode_node_debug(h, node);
        }
    }
}

/// Canonical digest of one `mlist_to_hlist_with` call.
///
/// `context` must identify the [`MathFonts`] snapshot (font identifiers,
/// metric tables and MATH tables) and any engine/schema version the host
/// folds into the cache key.
#[must_use]
pub fn math_list_digest(
    items: &[Item],
    style: Style,
    params: &Parameters,
    penalties: bool,
    context: Digest,
) -> Digest {
    let mut h = KeyHasher::new(MATH_LIST_DOMAIN);
    h.digest(context);
    h.u8(style.code());
    h.bool(penalties);
    encode_parameters(&mut h, params);
    h.list(items, encode_item);
    h.finish()
}

/// A per-run bounded cache of pure math-list layouts.
///
/// [`Self::layout`] and [`Self::layout_with`] use [`MathFonts::cache_key`]
/// when the provider supplies one; otherwise they fall back to an uncached
/// cold layout and bump [`Self::fallbacks`].  [`Self::layout_with_context`]
/// always memoises using the caller's complete context digest.  A
/// zero-capacity cache computes every layout cold without storing.
#[derive(Debug)]
pub struct MathMemo {
    memo: Memo<prelum_box::HList>,
    fallbacks: u64,
}

impl MathMemo {
    /// A cache holding at most `capacity` layouts; zero disables storage.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            memo: Memo::new(capacity),
            fallbacks: 0,
        }
    }

    /// [`crate::mlist_to_hlist`] with memoisation when the font provider
    /// supplies a cache key.
    pub fn layout(
        &mut self,
        items: &[Item],
        style: Style,
        fonts: &impl MathFonts,
        params: &Parameters,
    ) -> prelum_box::HList {
        self.layout_with(items, style, fonts, params, false)
    }

    /// [`crate::mlist_to_hlist_with`] with memoisation when the font provider
    /// supplies a cache key.
    pub fn layout_with(
        &mut self,
        items: &[Item],
        style: Style,
        fonts: &impl MathFonts,
        params: &Parameters,
        penalties: bool,
    ) -> prelum_box::HList {
        match fonts.cache_key() {
            Some(context) => {
                self.layout_with_context(items, style, fonts, params, penalties, context)
            }
            None => {
                self.fallbacks = self.fallbacks.saturating_add(1);
                mlist_to_hlist_with(items, style, fonts, params, penalties)
            }
        }
    }

    /// [`crate::mlist_to_hlist_with`] keyed with an explicit caller context
    /// digest for the font/metrics identity, always cacheable.
    pub fn layout_with_context(
        &mut self,
        items: &[Item],
        style: Style,
        fonts: &impl MathFonts,
        params: &Parameters,
        penalties: bool,
        context: Digest,
    ) -> prelum_box::HList {
        let key = math_list_digest(items, style, params, penalties, context);
        self.memo.get_or_compute(key, || {
            mlist_to_hlist_with(items, style, fonts, params, penalties)
        })
    }

    /// Snapshot of hit, miss, eviction, insertion and occupancy counters.
    #[must_use]
    pub fn stats(&self) -> MemoStats {
        self.memo.stats()
    }

    /// Calls that ran uncached because no font/context key was available.
    #[must_use]
    pub fn fallbacks(&self) -> u64 {
        self.fallbacks
    }

    /// Number of cached layouts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.memo.len()
    }

    /// Whether the cache stores no layouts.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.memo.is_empty()
    }

    /// Configured entry bound.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.memo.capacity()
    }

    /// Drop every cached layout while keeping lifetime counters.
    pub fn clear(&mut self) {
        self.memo.clear();
    }
}

/// Convenience digest for a formula's items, style and parameters with no
/// penalties, matching [`crate::mlist_to_hlist`].
#[must_use]
pub fn formula_digest(
    items: &[Item],
    style: Style,
    params: &Parameters,
    context: Digest,
) -> Digest {
    math_list_digest(items, style, params, false, context)
}
