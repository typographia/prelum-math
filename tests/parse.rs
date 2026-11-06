//! The formula parser, and the one-call interface a Markdown renderer uses.
//!
//! Test names follow the obligations in spec/mathparse.allium.

use prelum_box::Node;
use prelum_font_tfm::Tfm;
use prelum_math::{render, Class, Error, Formula, Item, MathChar, Nucleus, Script, Style};

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// A ten-point font of 128 characters, where `a` is half an em wide.
fn font() -> Tfm {
    let mut b = vec![0u8; 167 * 4];
    for (i, v) in [167u16, 18, 0, 127, 2, 2, 2, 2, 0, 0, 0, 7]
        .iter()
        .enumerate()
    {
        put16(&mut b, i * 2, *v);
    }
    put32(&mut b, 28, 10 << 20);
    let char_at = 96;
    put32(&mut b, char_at + 97 * 4, 0x0111_0400);
    let width_at = char_at + 128 * 4;
    put32(&mut b, width_at + 4, 0x0008_0000);
    let height_at = width_at + 2 * 4;
    put32(&mut b, height_at + 4, 0x000C_0000);
    let depth_at = height_at + 2 * 4;
    put32(&mut b, depth_at + 4, 0x0004_0000);
    let italic_at = depth_at + 2 * 4;
    put32(&mut b, italic_at + 4, 0x0002_0000);
    let param_at = italic_at + 2 * 4;
    put32(&mut b, param_at + 5 * 4, 0x0010_0000);
    Tfm::parse(&b).expect("the font is valid")
}

/// The math fonts of the test: the same metrics in every slot.
fn fonts() -> prelum_math::Families<'static> {
    let tfm: &'static Tfm = Box::leak(Box::new(font()));
    let mut fonts = prelum_math::Families::new();
    for size in [
        prelum_math::Size::Text,
        prelum_math::Size::Script,
        prelum_math::Size::ScriptScript,
    ] {
        for family in 0..8 {
            fonts.set(size, family, 7, tfm);
        }
    }
    fonts
}

fn parse(tex: &str) -> Vec<Item> {
    Formula::parse(tex)
        .expect("the formula parses")
        .items()
        .to_vec()
}

fn atom(item: &Item) -> (Class, MathChar) {
    match item {
        Item::Atom(atom) => match atom.nucleus {
            Nucleus::Char(ch) => (atom.class, ch),
            _ => panic!("not a character atom"),
        },
        _ => panic!("not an atom"),
    }
}

// ---------------------------------------------------------------- characters

#[test]
fn rule_success_a_character_is_read_by_its_math_code() {
    let items = parse("A+1");
    // A letter is family 1, the math italic font, whatever plain.tex says.
    assert_eq!(
        atom(&items[0]),
        (Class::Ord, MathChar::new(1, u32::from(b'A')))
    );
    // `+` is a binary operator in family 0 (`\mathcode`\+="202B`).
    assert_eq!(
        atom(&items[1]),
        (Class::Bin, MathChar::new(0, u32::from(b'+')))
    );
    // A digit is family 0.
    assert_eq!(
        atom(&items[2]),
        (Class::Ord, MathChar::new(0, u32::from(b'1')))
    );
}

#[test]
fn rule_success_a_command_is_read_by_its_math_code() {
    let items = parse(r"\alpha\pm\sum\le");
    assert_eq!(atom(&items[0]), (Class::Ord, MathChar::new(1, 0x0B)));
    assert_eq!(atom(&items[1]), (Class::Bin, MathChar::new(2, 6)));
    assert_eq!(atom(&items[2]), (Class::Op, MathChar::new(3, 0x50)));
    assert_eq!(atom(&items[3]), (Class::Rel, MathChar::new(2, 0x14)));
}

#[test]
fn rule_success_a_letter_takes_the_current_family() {
    let items = parse(r"\bf x");
    assert_eq!(
        atom(&items[0]),
        (Class::Ord, MathChar::new(6, u32::from(b'x')))
    );

    // The switch ends with the group.
    let items = parse(r"{\bf x}y");
    let inner = group(&items[0]);
    assert_eq!(
        atom(&inner[0]),
        (Class::Ord, MathChar::new(6, u32::from(b'x')))
    );
    assert_eq!(
        atom(&items[1]),
        (Class::Ord, MathChar::new(1, u32::from(b'y')))
    );

    // The argument form sets the family of what it reads.
    assert_eq!(
        first_atom(r"\mathrm{x}"),
        (Class::Ord, MathChar::new(0, u32::from(b'x')))
    );
    assert_eq!(
        first_atom(r"\mathbf{x}"),
        (Class::Ord, MathChar::new(6, u32::from(b'x')))
    );
}

/// The items inside a group atom.
fn group(item: &Item) -> &[Item] {
    match item {
        Item::Atom(atom) => match &atom.nucleus {
            Nucleus::List(items) => items,
            _ => panic!("not a group"),
        },
        _ => panic!("not an atom"),
    }
}

/// The first atom of a formula, looking through a group.
fn first_atom(tex: &str) -> (Class, MathChar) {
    let items = parse(tex);
    match &items[0] {
        Item::Atom(nucleus) if matches!(nucleus.nucleus, Nucleus::List(_)) => {
            atom(&group(&items[0])[0])
        }
        other => atom(other),
    }
}

// ---------------------------------------------------------------- structure

#[test]
fn rule_success_a_group_is_a_list_of_its_own() {
    let items = parse("a{+}b");
    assert_eq!(items.len(), 3);
    assert_eq!(group(&items[1]).len(), 1);
}

#[test]
fn rule_success_a_class_command_changes_the_class() {
    let items = parse(r"\mathbin{+}\mathord-");
    match &items[0] {
        Item::Atom(atom) => assert_eq!(atom.class, Class::Bin),
        _ => panic!("an atom"),
    }
    assert_eq!(atom(&items[1]).0, Class::Ord);
}

#[test]
fn rule_success_a_spacing_command_inserts_its_glue() {
    let items = parse(r"\,a\!b\quad c");
    assert!(matches!(items[0], Item::MuGlue(glue) if glue.width == 3 * 65536));
    assert!(matches!(items[2], Item::MuKern(kern) if kern == -3 * 65536));
    assert!(matches!(items[4], Item::MuGlue(glue) if glue.width == 18 * 65536));
}

#[test]
fn rule_success_a_style_command_changes_the_style() {
    let items = parse(r"\displaystyle\textstyle a");
    assert_eq!(items[0], Item::Style(Style::Display));
    assert_eq!(items[1], Item::Style(Style::Text));
    assert!(matches!(items[2], Item::Atom(_)));
}

#[test]
fn rule_success_a_comment_is_not_part_of_the_formula() {
    let items = parse("a % this is ignored\nb");
    assert_eq!(items.len(), 2);
    assert_eq!(atom(&items[1]).1.ch, u32::from(b'b'));
}

#[test]
fn a_unicode_character_is_read_as_the_command_it_stands_for() {
    let command = parse(r"\alpha");
    let unicode = parse("α");
    assert_eq!(unicode, command);
    let times = parse("×");
    assert_eq!(atom(&times[0]), (Class::Bin, MathChar::new(2, 2)));
}

// ---------------------------------------------------------------- scripts

#[test]
fn a_script_group_is_a_list_of_its_own() {
    let items = parse("x^{a+b}");
    let [Item::Atom(scripted)] = items.as_slice() else {
        panic!("one atom carries the script");
    };
    let Some(Script::List(inner)) = &scripted.sup else {
        panic!("the script is a group");
    };
    assert_eq!(inner.len(), 3);
    assert_eq!(atom(&inner[0]).1.ch, u32::from(b'a'));
}

#[test]
fn a_script_without_a_field_is_an_error() {
    assert!(matches!(
        Formula::parse("x^"),
        Err(Error::MissingArgument {
            what: "superscript",
            ..
        })
    ));
}

#[test]
fn a_class_command_in_a_script_is_an_error() {
    // A field has no class: the class describes how an atom sits in the
    // list, and a script does not sit in it.
    assert!(matches!(
        Formula::parse(r"x^\mathbin{+}"),
        Err(Error::Unsupported { .. })
    ));
}

// ---------------------------------------------------------------- errors

#[test]
fn rule_success_an_unsupported_construct_is_an_error() {
    assert!(matches!(
        Formula::parse(r"\textup{abc}"),
        Err(Error::Unsupported {
            what: "a text font variant",
            ..
        })
    ));
    assert!(matches!(
        Formula::parse(r"\begin{foo}"),
        Err(Error::Unsupported {
            what: "an environment",
            ..
        })
    ));
    assert!(matches!(
        Formula::parse(r"\nosuchcommand"),
        Err(Error::UnknownCommand { .. })
    ));
    assert!(matches!(
        Formula::parse("{a"),
        Err(Error::Unbalanced { .. })
    ));
}

// ---------------------------------------------------------------- the front door

#[test]
fn render_sets_the_formula_the_way_the_list_does() {
    let fonts = fonts();
    let inline = render("a+a", false, &fonts).expect("the formula sets");
    assert_eq!(
        inline
            .list
            .iter()
            .filter(|node| matches!(node, Node::Glue(_)))
            .count(),
        2,
        "an ordinary atom and a binary operator take a medium space twice"
    );

    // Display style differs from text only in the style it starts in; with
    // no scripts or fractions the nodes are the same shape.
    let display = render("a+a", true, &fonts).expect("the formula sets");
    assert_eq!(inline.list.len(), display.list.len());

    // A formula that does not parse does not set.
    assert!(render(r"\textup{abc}", false, &fonts).is_err());
}

// ---------------------------------------------------------------- mclass

#[test]
fn rule_success_an_operator_name_is_an_op_atom() {
    let items = Formula::parse(r"\operatorname{sin}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Op);
    assert!(matches!(atom.nucleus, Nucleus::Text { .. }));
    assert_eq!(atom.limits, prelum_math::Limits::Normal);

    // The starred form stacks its scripts like a limit.
    let items = Formula::parse(r"\operatorname*{lim}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.limits, prelum_math::Limits::Always);
}

#[test]
fn rule_success_an_overset_puts_its_top_above_the_base() {
    let items = Formula::parse(r"\overset{a}{b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Op);
    assert_eq!(atom.limits, prelum_math::Limits::Always);
    assert!(matches!(atom.sup, Some(Script::List(_))));
    assert!(atom.sub.is_none());
}

#[test]
fn rule_success_an_underset_puts_its_top_below_the_base() {
    let items = Formula::parse(r"\underset{a}{b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert!(!atom.has_scripts() || atom.sub.is_some());
    assert!(matches!(atom.sub, Some(Script::List(_))));
    assert!(atom.sup.is_none());
}

#[test]
fn rule_success_a_stackrel_is_a_relation() {
    let items = Formula::parse(r"\stackrel{a}{=}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    assert_eq!(atom.class, Class::Rel);
    assert_eq!(atom.limits, prelum_math::Limits::Never);
    assert!(matches!(atom.sup, Some(Script::List(_))));
}

// ---------------------------------------------------------------- substack

#[test]
fn rule_success_a_substack_splits_its_lines() {
    let items = Formula::parse(r"\substack{a\\b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Stack(lines) = &atom.nucleus else {
        panic!("the nucleus is a stack");
    };
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].len(), 1);
    assert_eq!(lines[1].len(), 1);

    // An empty line is a line of its own.
    let items = Formula::parse(r"\substack{a\\ \\b}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Stack(lines) = &atom.nucleus else {
        panic!("the nucleus is a stack");
    };
    assert_eq!(lines.len(), 3);
}

#[test]
fn rule_success_a_line_break_outside_a_substack_is_an_error() {
    // `\\` only means a line break inside `\substack`; elsewhere it is the
    // line-break command the parser has always refused.
    assert!(matches!(
        Formula::parse(r"a\\b"),
        Err(Error::Unsupported {
            what: "line break",
            ..
        })
    ));
}

#[test]
fn rule_failure_a_line_break_outside_a_substack_is_an_error_1() {
    // Inside `\substack` the same pair is a row break, not an error.
    assert!(Formula::parse(r"\substack{a\\b}").is_ok());
}

// ---------------------------------------------------------------- environments

#[test]
fn rule_success_an_environment_is_a_grid() {
    let items = Formula::parse(r"\begin{matrix}a&b\\c&d\end{matrix}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Array(array) = &atom.nucleus else {
        panic!("the nucleus is an array");
    };
    assert_eq!(array.rows.len(), 2);
    assert_eq!(array.rows[0].len(), 2);
    assert_eq!(array.rows[1].len(), 2);
    assert_eq!(array.kind, prelum_math::ArrayKind::Matrix);
}

#[test]
fn rule_success_a_matrix_has_delimiters() {
    let items = Formula::parse(r"\begin{pmatrix}a\end{pmatrix}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Array(array) = &atom.nucleus else {
        panic!("the nucleus is an array");
    };
    let (left, right) = array.kind.delimiters();
    assert!(left.is_some() && right.is_some());

    // `cases` has a left brace and no right delimiter.
    let items = Formula::parse(r"\begin{cases}a&b\end{cases}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Array(array) = &atom.nucleus else {
        panic!("the nucleus is an array");
    };
    let (left, right) = array.kind.delimiters();
    assert!(left.is_some());
    assert!(right.is_none());
}

#[test]
fn rule_success_an_align_alternates_its_columns() {
    let items = Formula::parse(r"\begin{align}a&=b\\c&=d\end{align}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Array(array) = &atom.nucleus else {
        panic!("the nucleus is an array");
    };
    assert_eq!(array.kind, prelum_math::ArrayKind::Align);
    assert_eq!(array.kind.align(0), prelum_math::ColumnAlign::Right);
    assert_eq!(array.kind.align(1), prelum_math::ColumnAlign::Left);
}

#[test]
fn rule_failure_an_align_alternates_its_columns_1() {
    // A `matrix` is not aligned, so every column is centered rather than
    // alternating.  The alternation belongs to `align` alone.
    let items = Formula::parse(r"\begin{matrix}a&b\\c&d\end{matrix}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Array(array) = &atom.nucleus else {
        panic!("the nucleus is an array");
    };
    assert_eq!(array.kind.align(0), prelum_math::ColumnAlign::Center);
    assert_eq!(array.kind.align(1), prelum_math::ColumnAlign::Center);
}

#[test]
fn rule_success_a_mismatched_end_is_an_error() {
    assert!(matches!(
        Formula::parse(r"\begin{matrix}a\end{pmatrix}"),
        Err(Error::Unsupported {
            what: "a mismatched environment end",
            ..
        })
    ));
}

#[test]
fn rule_failure_a_mismatched_end_is_an_error_1() {
    // A matching name closes the environment; only a different one is refused.
    assert!(Formula::parse(r"\begin{matrix}a\end{matrix}").is_ok());
}

#[test]
fn a_stray_end_is_an_error() {
    assert!(matches!(
        Formula::parse(r"a\end{matrix}"),
        Err(Error::Unsupported {
            what: "an \\end outside an environment",
            ..
        })
    ));
}

#[test]
fn rule_success_an_ampersand_outside_an_environment_is_an_error() {
    assert!(matches!(
        Formula::parse(r"a&b"),
        Err(Error::Unsupported {
            what: "an alignment tab outside an environment",
            ..
        })
    ));
}

#[test]
fn rule_failure_an_ampersand_outside_an_environment_is_an_error_1() {
    // Inside an environment the same byte separates two cells.
    let items = Formula::parse(r"\begin{matrix}a&b\end{matrix}")
        .expect("the formula parses")
        .items()
        .to_vec();
    let [Item::Atom(atom)] = items.as_slice() else {
        panic!("one atom");
    };
    let Nucleus::Array(array) = &atom.nucleus else {
        panic!("the nucleus is an array");
    };
    assert_eq!(array.rows[0].len(), 2);
}
