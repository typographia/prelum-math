//! MathML output, and the `enclose` notation it keeps.

use prelum_math::{to_mathml, Formula};

fn mathml(tex: &str) -> String {
    let formula = Formula::parse(tex).expect("the formula parses");
    to_mathml(formula.items(), false)
}

#[test]
fn rule_success_a_formula_becomes_a_math_element() {
    let out = mathml("a+b");
    assert!(out.starts_with("<math xmlns=\"http://www.w3.org/1998/Math/MathML\""));
    assert!(out.contains("<mi>a</mi>"));
    assert!(out.contains("<mo>+</mo>"));
    assert!(out.contains("<mi>b</mi>"));
    assert!(out.ends_with("</math>"));
}

#[test]
fn rule_success_an_enclose_keeps_its_notation() {
    assert!(mathml(r"\boxed{x}").contains("<menclose notation=\"box\">"));
    assert!(mathml(r"\cancel{x}").contains("<menclose notation=\"updiagonalstrike\">"));
    assert!(mathml(r"\bcancel{x}").contains("<menclose notation=\"downdiagonalstrike\">"));
    assert!(mathml(r"\xcancel{x}")
        .contains("<menclose notation=\"updiagonalstrike downdiagonalstrike\">"));
    assert!(mathml(r"\sout{x}").contains("<menclose notation=\"horizontalstrike\">"));
}

#[test]
fn rule_success_an_enclose_wraps_its_body() {
    let out = mathml(r"\boxed{x}");
    assert!(out.contains("<menclose notation=\"box\"><mrow><mi>x</mi></mrow></menclose>"));
}

#[test]
fn a_fraction_and_a_radical_keep_their_structure() {
    assert!(mathml(r"\frac{a}{b}").contains("<mfrac><mrow>"));
    assert!(mathml(r"\sqrt{x}").contains("<msqrt>"));
    assert!(mathml(r"\sqrt[3]{x}").contains("<mroot>"));
}

#[test]
fn scripts_become_msup_and_msub() {
    assert!(mathml("x^2").contains("<msup>"));
    assert!(mathml("x_2").contains("<msub>"));
    assert!(mathml("x_2^3").contains("<msubsup>"));
    // `\limits` stacks instead.
    assert!(mathml(r"\sum\limits_2").contains("<munder>"));
}

#[test]
fn a_command_is_written_as_its_character() {
    // The font's code is not a Unicode scalar; the command table bridges it.
    assert!(mathml(r"\alpha").contains("<mi>α</mi>"));
    assert!(mathml(r"\sum").contains("<mo>∑</mo>"));
}

#[test]
fn a_delimiter_pair_and_text_keep_their_shape() {
    let out = mathml(r"\left(x\right)");
    assert!(out.contains("<mo stretchy=\"true\">(</mo>"));
    assert!(out.contains("<mo stretchy=\"true\">)</mo>"));
    assert!(mathml(r"\text{ab}").contains("<mtext mathvariant=\"normal\">ab</mtext>"));
}

#[test]
fn display_is_reported_on_the_math_element() {
    let formula = Formula::parse("a").expect("the formula parses");
    assert!(to_mathml(formula.items(), true).contains("display=\"block\""));
    assert!(to_mathml(formula.items(), false).contains("display=\"inline\""));
}

#[test]
fn rule_success_a_mathchoice_takes_the_branch_of_the_style() {
    let formula = Formula::parse(r"\mathchoice{d}{t}{s}{ss}").expect("the formula parses");
    let display = to_mathml(formula.items(), true);
    assert!(display.contains("<mi>d</mi>"));
    assert!(!display.contains("<mi>t</mi>"));
    let inline = to_mathml(formula.items(), false);
    assert!(inline.contains("<mi>t</mi>"));
    // A superscript is script style, so the third branch is the one.
    assert!(mathml(r"x^{\mathchoice{d}{t}{s}{ss}}").contains("<mi>s</mi>"));
}

#[test]
fn rule_success_a_math_glue_becomes_an_mspace() {
    // `\quad` is 18mu, and a mu is a eighteenth of an em.
    assert!(mathml(r"a\quad b").contains("<mspace width=\"1.0000em\"/>"));
    // `\kern` is an absolute dimension.
    assert!(mathml(r"a\kern 2pt b").contains("<mspace width=\"2.0000pt\"/>"));
}

#[test]
fn rule_success_a_text_variant_becomes_a_mathvariant() {
    assert!(mathml(r"\text{a}").contains("<mtext mathvariant=\"normal\">"));
    assert!(mathml(r"\textbf{a}").contains("<mtext mathvariant=\"bold\">"));
    assert!(mathml(r"\textit{a}").contains("<mtext mathvariant=\"italic\">"));
    assert!(mathml(r"\texttt{a}").contains("<mtext mathvariant=\"monospace\">"));
}

#[test]
fn rule_success_a_display_delimiter_is_stretchy() {
    // A `\left...\right` delimiter stretches to its body; a `\big` is fixed.
    assert!(mathml(r"\left(x\right)").contains("<mo stretchy=\"true\">"));
    assert!(!mathml(r"\big(").contains("stretchy=\"true\""));
}

#[test]
fn rule_success_a_substack_is_a_centered_table() {
    assert!(mathml(r"\substack{a\\b}").contains("<mtable columnalign=\"center\">"));
}

#[test]
fn rule_failure_a_display_delimiter_is_stretchy_1() {
    // `\big` names a size, so the delimiter does not stretch.
    assert!(!mathml(r"\big(").contains("stretchy=\"true\""));
}

#[test]
fn an_environment_is_a_table() {
    assert!(mathml(r"\begin{matrix}a&b\end{matrix}").contains("<mtable columnalign=\"center\">"));
    assert!(mathml(r"\begin{pmatrix}a\end{pmatrix}").contains("<mo stretchy=\"true\">(</mo>"));
    assert!(mathml(r"\begin{cases}a&b\end{cases}").contains("columnalign=\"left\""));
    assert!(mathml(r"\begin{align}a&=b\end{align}").contains("columnalign=\"right left\""));

    // The one-sided pair of `cases` still closes its row element.
    let cases = mathml(r"\begin{cases}a&b\end{cases}");
    assert_eq!(
        cases.matches("<mrow>").count(),
        cases.matches("</mrow>").count()
    );
}

#[test]
fn rule_success_a_box_is_written_as_its_material() {
    use prelum_box::{Dimensions, HList, Node, Target};
    use prelum_math::{Atom, Class, Item, Nucleus};

    // A box the interpreter built has no math structure of its own: the
    // glyphs inside it are what a reader needs.
    let glyph = Node::glyph(7, u32::from(b'x'), Dimensions::new(65_536, 65_536, 0));
    let boxed = HList::packed(vec![glyph], Target::Natural);
    let items = vec![Item::Atom(Atom::new(
        Class::Ord,
        Nucleus::Node(Node::HList(boxed)),
    ))];
    let out = to_mathml(&items, false);
    assert!(out.contains("<mi>x</mi>"), "{out}");
}
