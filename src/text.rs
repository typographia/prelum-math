//! Paragraphs in a formula: the optional `text-mode` feature.
//!
//! `\text` and `\hbox` set one unbreakable line, which needs only
//! `prelum-box` and `prelum-font-tfm`.  A paragraph needs line breaking,
//! which is `prelum-par`; that is the whole extra dependency.  Nothing here
//! needs `prelum-expand`: the eqtb, the token stream and macro expansion
//! belong to the caller, and `prelum-par` breaks a list that is already
//! built.
//!
//! The feature is off by default.  A Markdown renderer that only sets
//! `\text{...}` does not pay for a line breaker it never calls.

use prelum_box::{Glue, HList, Node, Order, Scaled, Target};
use prelum_font::{Metrics, Piece};
use prelum_par::{break_lines, Hyphenator, Params, Shape};

/// The paragraph parameters plain.tex starts with, at `width`.
///
/// `\parfillskip` is `0pt plus 1fil`, so the last line may be short;
/// `\pretolerance` 100, `\tolerance` 200 and `\linepenalty` 10 are
/// plain.tex's, and the three demerit values are TeX's defaults.
#[must_use]
pub fn plain_params(width: Scaled) -> Params {
    Params {
        width,
        par_fillskip: Glue {
            width: 0,
            stretch: 65_536,
            shrink: 0,
            stretch_order: Order::Fil,
            shrink_order: Order::Normal,
            name: Some(b"parfillskip"),
        },
        left_skip: Glue::default(),
        right_skip: Glue::default(),
        pretolerance: 100,
        tolerance: 200,
        line_penalty: 10,
        hyphen_penalty: 50,
        ex_hyphen_penalty: 50,
        adj_demerits: 10_000,
        double_hyphen_demerits: 10_000,
        final_hyphen_demerits: 5_000,
        emergency_stretch: 0,
        last_line_fit: 0,
        text_direction: false,
    }
}

/// Set `text` as one horizontal list: words through the font's lig/kern
/// program, spaces as the font's interword glue.
///
/// This is the same work `\text{...}` does, for a caller that has a string
/// rather than a parsed list.  A word is a run of non-space characters, and
/// `set_word` may turn `fi` into one ligature glyph.
#[must_use]
pub fn set_text(text: &str, font: (u16, &dyn Metrics)) -> Vec<Node> {
    let (id, metrics) = font;
    let mut list = Vec::new();
    let mut word: Vec<u32> = Vec::new();
    let space = Glue::new(
        metrics.param(1).unwrap_or(0),
        metrics.param(2).unwrap_or(0),
        metrics.param(3).unwrap_or(0),
    );
    for ch in text.chars() {
        if ch.is_whitespace() {
            set_word_into(&mut list, &mut word, metrics, id);
            // A run of spaces is one space, as in TeX's text mode.
            if !matches!(list.last(), Some(Node::Glue(_))) {
                list.push(Node::Glue(space));
            }
        } else {
            word.push(u32::from(ch));
        }
    }
    set_word_into(&mut list, &mut word, metrics, id);
    // A trailing space is not glue.
    if matches!(list.last(), Some(Node::Glue(_))) {
        list.pop();
    }
    list
}

/// Set one word with the font's lig/kern program and append its pieces.
fn set_word_into(list: &mut Vec<Node>, word: &mut Vec<u32>, metrics: &dyn Metrics, id: u16) {
    if word.is_empty() {
        return;
    }
    for piece in metrics.set_word(word, true) {
        match piece {
            Piece::Glyph { ch, info } | Piece::Ligature { ch, info, .. } => {
                let dims = prelum_box::Dimensions::new(info.width, info.height, info.depth);
                list.push(Node::Glyph(prelum_box::Glyph::new(id, ch, dims)));
            }
            Piece::Kern(width) => list.push(Node::Kern(width)),
            Piece::Missing(_) => {}
        }
    }
    word.clear();
}

/// Break `text` into lines `params.width` wide and pack each one.
///
/// The lines are `hpack`ed to the width as `post_line_break` does, so a
/// short last line is set with `\parfillskip`'s fil glue and an overfull
/// one keeps its excess.
#[must_use]
pub fn layout_text(
    text: &str,
    font: (u16, &dyn Metrics),
    params: &Params,
    hyphenator: Option<&Hyphenator<'_>>,
) -> Vec<HList> {
    let nodes = set_text(text, font);
    break_lines(&nodes, params, Shape::default(), hyphenator)
        .into_iter()
        .map(|line| HList::packed(line.nodes, Target::To(params.width)))
        .collect()
}
