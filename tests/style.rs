//! The style algebra, checked against the macros in tex.web:13855.
//!
//! Test names follow the obligations in spec/mathstyle.allium.

use prelum_math::{Size, Style};

const ALL: [Style; 8] = [
    Style::Display,
    Style::DisplayCramped,
    Style::Text,
    Style::TextCramped,
    Style::Script,
    Style::ScriptCramped,
    Style::ScriptScript,
    Style::ScriptScriptCramped,
];

#[test]
fn rule_success_a_display_style_selects_the_text_size() {
    assert_eq!(Style::Display.size(), Size::Text);
    assert_eq!(Style::DisplayCramped.size(), Size::Text);
    assert_eq!(Style::Text.size(), Size::Text);
    assert_eq!(Style::TextCramped.size(), Size::Text);
}

#[test]
fn rule_failure_a_display_style_selects_the_text_size_1() {
    // A script style is not a text size: the table after text_size is used.
    assert_ne!(Style::Script.size(), Size::Text);
}

#[test]
fn rule_success_a_script_style_selects_the_script_size() {
    assert_eq!(Style::Script.size(), Size::Script);
    assert_eq!(Style::ScriptCramped.size(), Size::Script);
}

#[test]
fn rule_failure_a_script_style_selects_the_script_size_1() {
    assert_ne!(Style::ScriptScript.size(), Size::Script);
}

#[test]
fn rule_success_a_script_script_style_selects_the_script_script_size() {
    assert_eq!(Style::ScriptScript.size(), Size::ScriptScript);
    assert_eq!(Style::ScriptScriptCramped.size(), Size::ScriptScript);
}

#[test]
fn rule_failure_a_script_script_style_selects_the_script_script_size_1() {
    assert_ne!(Style::Text.size(), Size::ScriptScript);
}

#[test]
fn rule_success_a_cramped_style_keeps_its_size() {
    // cramped_style(#)=2*(# div 2)+cramped: only the parity bit changes.
    for style in ALL {
        assert_eq!(style.cramped().size(), style.size(), "{style:?}");
        assert!(style.cramped().is_cramped(), "{style:?}");
    }
}

#[test]
fn rule_success_a_superscript_is_smaller() {
    // sup_style(#)=2*(# div 4)+script_style+(# mod 2).
    assert_eq!(Style::Display.sup(), Style::Script);
    assert_eq!(Style::DisplayCramped.sup(), Style::ScriptCramped);
    assert_eq!(Style::Text.sup(), Style::Script);
    assert_eq!(Style::TextCramped.sup(), Style::ScriptCramped);
    assert_eq!(Style::Script.sup(), Style::ScriptScript);
    assert_eq!(Style::ScriptCramped.sup(), Style::ScriptScriptCramped);
    assert_eq!(Style::ScriptScript.sup(), Style::ScriptScript);
    assert_eq!(Style::ScriptScriptCramped.sup(), Style::ScriptScriptCramped);
}

#[test]
fn rule_success_a_subscript_is_smaller_and_cramped() {
    // sub_style(#)=2*(# div 4)+script_style+cramped.
    assert_eq!(Style::Display.sub(), Style::ScriptCramped);
    assert_eq!(Style::DisplayCramped.sub(), Style::ScriptCramped);
    assert_eq!(Style::Text.sub(), Style::ScriptCramped);
    assert_eq!(Style::TextCramped.sub(), Style::ScriptCramped);
    assert_eq!(Style::Script.sub(), Style::ScriptScriptCramped);
    assert_eq!(Style::ScriptScript.sub(), Style::ScriptScriptCramped);
    for style in ALL {
        assert!(style.sub().is_cramped(), "{style:?}");
    }
}

#[test]
fn rule_success_a_numerator_is_smaller() {
    // num_style(#)=#+2-2*(# div 6): a script_script fraction stays put.
    assert_eq!(Style::Display.num(), Style::Text);
    assert_eq!(Style::DisplayCramped.num(), Style::TextCramped);
    assert_eq!(Style::Text.num(), Style::Script);
    assert_eq!(Style::TextCramped.num(), Style::ScriptCramped);
    assert_eq!(Style::Script.num(), Style::ScriptScript);
    assert_eq!(Style::ScriptScript.num(), Style::ScriptScript);
    assert_eq!(Style::ScriptScriptCramped.num(), Style::ScriptScriptCramped);
    for style in ALL {
        assert_eq!(style.num().is_cramped(), style.is_cramped(), "{style:?}");
    }
}

#[test]
fn rule_success_a_denominator_is_smaller_and_cramped() {
    // denom_style(#)=2*(# div 2)+cramped+2-2*(# div 6).
    assert_eq!(Style::Display.denom(), Style::TextCramped);
    assert_eq!(Style::DisplayCramped.denom(), Style::TextCramped);
    assert_eq!(Style::Text.denom(), Style::ScriptCramped);
    assert_eq!(Style::Script.denom(), Style::ScriptScriptCramped);
    assert_eq!(Style::ScriptScript.denom(), Style::ScriptScriptCramped);
    for style in ALL {
        assert!(style.denom().is_cramped(), "{style:?}");
    }
}

#[test]
fn a_style_round_trips_through_its_number() {
    // TeX's numbering is display=0, text=2, script=4, script_script=6, plus
    // one for cramped.
    assert_eq!(Style::Display.code(), 0);
    assert_eq!(Style::Text.code(), 2);
    assert_eq!(Style::Script.code(), 4);
    assert_eq!(Style::ScriptScript.code(), 6);
    for style in ALL {
        assert_eq!(Style::from_code(style.code()), style, "{style:?}");
    }
}
