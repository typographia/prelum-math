//! Paragraphs in a formula: the `text-mode` feature.

#![cfg(feature = "text-mode")]

mod common;

use prelum_box::{Node, Order};
use prelum_font_tfm::Tfm;
use prelum_math::text::{layout_text, plain_params, set_text};

fn font() -> Tfm {
    // `a` is half an em wide; the interword space is 3/8 em.
    common::metrics(7, &[(1, 0x0006_0000), (2, 0x0002_0000), (3, 0x0001_0000)])
}

/// A font whose `f` ligates with `i` into 0x0B.
fn ligature_font() -> Tfm {
    let chars = 128;
    let (nw, nh, nd, ni, nl, nk, ne, np) = (2, 2, 1, 1, 1, 0, 0, 7);
    let lf = 6 + 18 + chars + nw + nh + nd + ni + nl + nk + ne + np;
    let mut b = vec![0u8; lf * 4];
    let put16 = |b: &mut [u8], at: usize, v: u16| b[at..at + 2].copy_from_slice(&v.to_be_bytes());
    let put32 = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_be_bytes());
    for (i, v) in [
        lf as u16, 18, 0, 127, nw as u16, nh as u16, nd as u16, ni as u16, nl as u16, nk as u16,
        ne as u16, np as u16,
    ]
    .iter()
    .enumerate()
    {
        put16(&mut b, i * 2, *v);
    }
    put32(&mut b, 28, 10 << 20);
    put32(&mut b, 96 + 0x0B * 4, 0x0110_0000);
    put32(&mut b, 96 + 0x66 * 4, 0x0110_0100); // `f`, program 0
    put32(&mut b, 96 + 0x69 * 4, 0x0110_0000); // `i`
    let width_at = 96 + chars * 4;
    put32(&mut b, width_at + 4, 0x0008_0000); // 0.5em
    let height_at = width_at + nw * 4;
    put32(&mut b, height_at + 4, 0x000C_0000); // 0.75em
    let lig_at = height_at + nh * 4 + nd * 4 + ni * 4;
    put32(&mut b, lig_at, 0x8069_000B);
    let param_at = lig_at + nl * 4 + nk * 4 + ne * 4;
    put32(&mut b, param_at + 4, 0x0006_0000); // space: 0.375em
    Tfm::parse(&b).expect("the font is valid")
}

#[test]
fn rule_success_set_text_makes_words_and_one_space_between_them() {
    let tfm = font();
    let nodes = set_text("a a", (7, &tfm));
    assert_eq!(nodes.len(), 3, "glyph, glue, glyph");
    assert!(matches!(nodes[0], Node::Glyph(_)));
    assert!(matches!(nodes[1], Node::Glue(_)));
    assert!(matches!(nodes[2], Node::Glyph(_)));
}

#[test]
fn rule_success_a_run_of_spaces_is_one_space() {
    let tfm = font();
    let nodes = set_text("a   a", (7, &tfm));
    assert_eq!(nodes.len(), 3);
}

#[test]
fn rule_success_set_text_runs_the_ligature_program() {
    let tfm = ligature_font();
    let nodes = set_text("fi", (7, &tfm));
    assert_eq!(nodes.len(), 1);
    let Node::Glyph(glyph) = &nodes[0] else {
        panic!("one glyph");
    };
    assert_eq!(glyph.ch, 0x0B);
}

#[test]
fn rule_success_a_paragraph_is_broken_into_lines() {
    let tfm = font();
    // One em wide: `aa aa` is two ems plus a space, so it takes two lines.
    let params = plain_params(655_360);
    let lines = layout_text("aa aa", (7, &tfm), &params, None);
    assert_eq!(lines.len(), 2);
    for line in &lines {
        assert_eq!(line.dims.width, 655_360, "each line is packed to hsize");
    }
}

#[test]
fn rule_success_plain_params_closes_the_last_line_with_fil_glue() {
    let params = plain_params(655_360);
    assert_eq!(params.par_fillskip.stretch_order, Order::Fil);
    assert_eq!(params.width, 655_360);
    assert_eq!(params.tolerance, 200);
}

#[test]
fn rule_failure_a_run_of_spaces_is_one_space_1() {
    // A single space is still one glue, not two.
    let tfm = font();
    let nodes = set_text("a a", (7, &tfm));
    let glues = nodes
        .iter()
        .filter(|node| matches!(node, Node::Glue(_)))
        .count();
    assert_eq!(glues, 1);
}

#[test]
fn rule_failure_set_text_runs_the_ligature_program_1() {
    // With no lig/kern program the two characters stay two glyphs.
    let tfm = font();
    let nodes = set_text("fi", (7, &tfm));
    assert_eq!(nodes.len(), 2);
}
