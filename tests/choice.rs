//! `\mathchoice`, checked against the first pass of `mlist_to_hlist`.
//!
//! Test names follow the obligations in spec/mathchoice.allium.

mod common;

use prelum_box::Node;
use prelum_math::{Formula, Item, Style};

fn glyph_codes(tex: &str, style: Style) -> Vec<u32> {
    let items = Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec();
    let mut codes = Vec::new();
    collect(&common::set(&items, style), &mut codes);
    codes
}

/// Glyphs anywhere in the box tree, including script boxes.
fn collect(nodes: &[Node], out: &mut Vec<u32>) {
    for node in nodes {
        match node {
            Node::Glyph(glyph) => out.push(glyph.ch),
            Node::HList(boxed) => collect(&boxed.list, out),
            Node::VList(boxed) => collect(&boxed.list, out),
            _ => {}
        }
    }
}

#[test]
fn rule_success_a_choice_takes_the_branch_of_the_current_style() {
    assert_eq!(
        glyph_codes(r"\mathchoice{1}{2}{3}{4}", Style::Display),
        vec![u32::from(b'1')]
    );
    assert_eq!(
        glyph_codes(r"\mathchoice{1}{2}{3}{4}", Style::Text),
        vec![u32::from(b'2')]
    );
    assert_eq!(
        glyph_codes(r"\mathchoice{1}{2}{3}{4}", Style::Script),
        vec![u32::from(b'3')]
    );
    assert_eq!(
        glyph_codes(r"\mathchoice{1}{2}{3}{4}", Style::ScriptScript),
        vec![u32::from(b'4')]
    );
}

#[test]
fn rule_success_a_choice_leaves_the_other_branches_out() {
    // Only one glyph survives, and it is the one the style asked for.
    let items = Formula::parse(r"\mathchoice{1}{2}{3}{4}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let nodes = common::set(&items, Style::Text);
    assert_eq!(nodes.len(), 1, "one glyph and nothing from the other three");
}

#[test]
fn rule_success_a_choice_in_a_script_uses_the_script_style() {
    // A superscript is set at script style, so the third branch is taken.
    let codes = glyph_codes(r"1^{\mathchoice{2}{3}{4}{5}}", Style::Text);
    assert!(codes.contains(&u32::from(b'1')));
    assert!(codes.contains(&u32::from(b'4')));
    assert!(!codes.contains(&u32::from(b'3')));
}

#[test]
fn rule_success_a_style_command_inside_a_branch_applies() {
    // The chosen branch is spliced into the list, so a style command in it
    // changes the branch a later choice takes: the inner choice sees text
    // style, not the display style the formula started in.
    let codes = glyph_codes(
        r"\mathchoice{\textstyle \mathchoice{1}{2}{3}{4}}{5}{6}{7}",
        Style::Display,
    );
    assert_eq!(codes, vec![u32::from(b'2')]);
}

#[test]
fn rule_success_a_choice_is_read_as_four_lists() {
    let items = Formula::parse(r"\mathchoice{1}{2}{3}{4}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Choice {
        display,
        text,
        script,
        script_script,
    }] = items.as_slice()
    else {
        panic!("one choice");
    };
    assert_eq!(
        (display.len(), text.len(), script.len(), script_script.len()),
        (1, 1, 1, 1)
    );

    assert!(matches!(
        Formula::parse(r"\mathchoice{1}{2}{3}"),
        Err(prelum_math::Error::MissingArgument { .. })
    ));
}
