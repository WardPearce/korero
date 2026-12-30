use super::doc::{BlockKind, Marks, RichDoc};
use super::html::parse;

fn doc(text: &str) -> RichDoc {
    RichDoc::from_plain(text)
}

/// The text a browser shows for `html`, with whitespace removed, as the server compares it.
fn visible(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").chars().filter(|c| !c.is_whitespace()).collect()
}

fn stripped(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

#[test]
fn plain_text_is_not_formatted() {
    let doc = doc("hello\nworld");
    assert!(!doc.is_formatted());
    assert_eq!(doc.text(), "hello\nworld");
    assert_eq!(doc.lines().count(), 2);
}

#[test]
fn replace_inserts_with_marks_and_splits_lines() {
    let mut doc = doc("ab");
    doc.replace(1..1, "X\nY", Marks::BOLD);
    assert_eq!(doc.text(), "aX\nYb");
    assert_eq!(doc.marks_at(2), Marks::BOLD);
    assert_eq!(doc.lines().count(), 2);
    assert!(doc.is_formatted());
}

#[test]
fn new_lines_continue_the_block_kind() {
    let mut doc = doc("item");
    doc.toggle_block(0..0, BlockKind::Bullet);
    doc.replace(4..4, "\n", Marks::NONE);
    let kinds: Vec<_> = doc.lines().map(|line| line.kind).collect();
    assert_eq!(kinds, [BlockKind::Bullet, BlockKind::Bullet]);
}

#[test]
fn deleting_a_line_break_merges_into_the_first_line() {
    let mut doc = doc("one\ntwo");
    doc.toggle_block(4..4, BlockKind::Quote);
    doc.replace(3..4, "", Marks::NONE);
    assert_eq!(doc.text(), "onetwo");
    assert_eq!(doc.lines().map(|line| line.kind).collect::<Vec<_>>(), [BlockKind::Paragraph]);
}

#[test]
fn toggle_mark_adds_then_removes() {
    let mut doc = doc("hello world");
    doc.toggle_mark(0..5, Marks::BOLD);
    assert!(doc.has_mark(0..5, Marks::BOLD));
    assert!(!doc.has_mark(0..6, Marks::BOLD));
    doc.toggle_mark(0..5, Marks::BOLD);
    assert!(!doc.is_formatted());
}

#[test]
fn partially_marked_selection_marks_everything() {
    let mut doc = doc("hello");
    doc.toggle_mark(0..2, Marks::ITALIC);
    doc.toggle_mark(0..5, Marks::ITALIC);
    assert!(doc.has_mark(0..5, Marks::ITALIC));
}

#[test]
fn code_excludes_other_marks() {
    let mut doc = doc("hello");
    doc.toggle_mark(0..5, Marks::BOLD);
    doc.toggle_mark(0..5, Marks::CODE);
    assert_eq!(doc.marks_at(3), Marks::CODE);
    doc.toggle_mark(0..5, Marks::ITALIC);
    assert_eq!(doc.marks_at(3), Marks::CODE);
}

#[test]
fn code_blocks_hold_no_marks() {
    let mut doc = doc("let x");
    doc.toggle_mark(0..3, Marks::BOLD);
    doc.toggle_block(0..0, BlockKind::CodeBlock);
    assert_eq!(doc.marks_at(2), Marks::NONE);
    doc.replace(5..5, "y", Marks::BOLD);
    assert_eq!(doc.marks_at(6), Marks::NONE);
}

#[test]
fn toggle_block_covers_every_selected_line_and_toggles_off() {
    let mut doc = doc("a\nb\nc");
    doc.toggle_block(0..3, BlockKind::Ordered);
    let kinds: Vec<_> = doc.lines().map(|line| line.kind).collect();
    assert_eq!(kinds, [BlockKind::Ordered, BlockKind::Ordered, BlockKind::Paragraph]);
    doc.toggle_block(0..3, BlockKind::Ordered);
    assert!(!doc.is_formatted());
}

#[test]
fn marks_at_reads_the_character_before_the_caret() {
    let mut doc = doc("ab\ncd");
    doc.toggle_mark(0..2, Marks::BOLD);
    assert_eq!(doc.marks_at(2), Marks::BOLD);
    // At the start of a line there is nothing before the caret on that line.
    assert_eq!(doc.marks_at(3), Marks::NONE);
    assert_eq!(doc.marks_at(0), Marks::BOLD);
}

#[test]
fn runs_group_equal_marks() {
    let mut doc = doc("abcdef");
    doc.toggle_mark(2..4, Marks::BOLD);
    assert_eq!(doc.runs(0..6), [(0..2, Marks::NONE), (2..4, Marks::BOLD), (4..6, Marks::NONE)]);
}

#[test]
fn html_escapes_and_nests_marks() {
    let mut doc = doc("a<b & c");
    doc.toggle_mark(0..3, Marks::BOLD | Marks::ITALIC);
    assert_eq!(doc.to_html(), "<p><strong><em>a&lt;b</em></strong> &amp; c</p>");
}

#[test]
fn html_groups_lists_quotes_and_code() {
    let mut doc = doc("intro\none\ntwo\nfirst\nsaid\nfn x\n  y");
    doc.toggle_block(6..13, BlockKind::Bullet);
    doc.toggle_block(14..19, BlockKind::Ordered);
    doc.toggle_block(20..24, BlockKind::Quote);
    doc.toggle_block(25..33, BlockKind::CodeBlock);
    assert_eq!(
        doc.to_html(),
        "<p>intro</p><ul><li><p>one</p></li><li><p>two</p></li></ul><ol><li><p>first</p></li></ol>\
         <blockquote><p>said</p></blockquote><pre><code>fn x\n  y</code></pre>"
    );
}

#[test]
fn html_visible_text_matches_plain_text() {
    let mut doc = doc("intro\none\n\ntwo\nfn <x>\nend");
    doc.toggle_mark(0..5, Marks::UNDERLINE);
    doc.toggle_block(6..9, BlockKind::Bullet);
    doc.toggle_block(15..21, BlockKind::CodeBlock);
    assert_eq!(visible(&doc.to_html()), stripped(doc.text()));
}

#[test]
fn html_skips_blank_lines_at_the_edges() {
    let mut doc = doc("\n\nhi\n\n");
    doc.toggle_mark(2..4, Marks::STRIKE);
    assert_eq!(doc.to_html(), "<p><s>hi</s></p>");
}

#[test]
fn parses_tiptap_output() {
    let html = "<p>Hello <strong>bold</strong> and <em>it&amp;alic</em></p><ul><li><p>one</p></li><li><p>two</p></li></ul>\
                <pre><code>let x = 1;\nlet y = 2;</code></pre><blockquote><p>quote</p></blockquote>";
    let parsed = parse(html);
    let doc = &parsed.doc;
    assert_eq!(doc.text(), "Hello bold and it&alic\none\ntwo\nlet x = 1;\nlet y = 2;\nquote");
    let kinds: Vec<_> = doc.lines().map(|line| line.kind).collect();
    assert_eq!(kinds, [
        BlockKind::Paragraph, BlockKind::Bullet, BlockKind::Bullet,
        BlockKind::CodeBlock, BlockKind::CodeBlock, BlockKind::Quote,
    ]);
    assert_eq!(doc.marks_at(9), Marks::BOLD);
    assert_eq!(doc.marks_at(20), Marks::ITALIC);
}

#[test]
fn parse_round_trips_to_html() {
    let mut doc = doc("intro\none\nx");
    doc.toggle_mark(0..3, Marks::BOLD);
    doc.toggle_mark(3..5, Marks::CODE);
    doc.toggle_block(6..9, BlockKind::Ordered);
    doc.toggle_block(10..11, BlockKind::CodeBlock);
    assert_eq!(parse(&doc.to_html()).doc, doc);
}

#[test]
fn parse_handles_breaks_links_mentions_and_entities() {
    let parsed = parse("<p>a<br>b <a href=\"https://x.test\">site</a> <span data-mention=\"account:1\">@Ann</span> &#128077;&#x21;&nbsp;</p>");
    assert_eq!(parsed.doc.text(), "a\nb site @Ann 👍!\u{a0}");
    assert_eq!(parsed.links, [(4..8, "https://x.test".to_owned())]);
}

#[test]
fn parse_ignores_whitespace_between_blocks_and_unknown_tags() {
    let parsed = parse("<p>one</p>\n  <p><font>two</font></p><script>bad()</script>");
    assert_eq!(parsed.doc.text(), "one\ntwo");
}

#[test]
fn parse_of_empty_markup_is_one_empty_line() {
    let parsed = parse("");
    assert_eq!(parsed.doc.text(), "");
    assert_eq!(parsed.doc.lines().count(), 1);
}

#[test]
fn typing_after_inline_code_leaves_it() {
    let mut doc = doc("run cargo");
    doc.toggle_mark(4..9, Marks::CODE);
    assert_eq!(doc.marks_at(9), Marks::NONE);
    assert_eq!(doc.marks_at(6), Marks::CODE);
    assert_eq!(doc.common_marks(4..9), Marks::CODE);
}

const EMOJI_ID: &str = "0f8e2b3c-1a2b-4c3d-8e9f-0a1b2c3d4e5f";

#[test]
fn mentions_and_emojis_round_trip_through_html() {
    use super::doc::{Atom, MentionKind};
    let html = format!("<p>hi <span data-mention=\"account:a1\">@Ann Lee</span> <strong><span data-emoji=\"{EMOJI_ID}\">:wave:</span></strong>!</p>");
    let parsed = parse(&html).doc;
    assert_eq!(parsed.plain_text(), "hi @Ann Lee :wave:!");
    assert_eq!(parsed.atoms().len(), 2);
    assert!(matches!(&parsed.atoms()[0].1, Atom::Mention { kind: MentionKind::Account, target, label } if target == "a1" && label == "Ann Lee"));
    assert!(matches!(&parsed.atoms()[1].1, Atom::Emoji { id, name } if id == EMOJI_ID && name == "wave"));
    let again = parsed.to_html();
    assert_eq!(again, html);
    assert_eq!(visible(&again), stripped(&parsed.plain_text()));
    assert_eq!(parsed.mentions(), (vec!["a1".to_owned()], Vec::new()));
}

#[test]
fn edits_inside_an_atom_remove_it_and_later_atoms_move() {
    use super::doc::{Atom, MentionKind};
    let mut doc = doc("x ");
    doc.insert_atom(2..2, "@Ann", Marks::NONE, Atom::Mention { kind: MentionKind::Account, target: "a1".into(), label: "Ann".into() });
    doc.insert_atom(6..6, super::doc::EMOJI_PLACEHOLDER, Marks::NONE, Atom::Emoji { id: EMOJI_ID.into(), name: "wave".into() });
    assert_eq!(doc.expand_to_atoms(3..4), 2..6);
    doc.replace(0..0, "ab", Marks::NONE);
    assert_eq!(doc.atoms()[0].0, 4..8);
    doc.replace(5..6, "", Marks::NONE);
    assert_eq!(doc.atoms().len(), 1);
    assert_eq!(doc.plain_text(), "abx @nn:wave:");
}

#[test]
fn unknown_spans_and_bad_emoji_ids_stay_text() {
    let parsed = parse("<p><span data-emoji=\"nope\">:x:</span> <span class=\"y\">z</span></p>").doc;
    assert!(parsed.atoms().is_empty());
    assert_eq!(parsed.text(), ":x: z");
}

#[test]
fn timestamps_render_outside_code() {
    let mut doc = parse("<p>at &lt;t:0:d&gt; and <code>&lt;t:0&gt;</code></p>").doc;
    let mut links = vec![(doc.text().len() - 1..doc.text().len(), "https://x.test".to_owned())];
    super::timestamps::render(&mut doc, &mut links, 0, true);
    assert_eq!(doc.atoms().len(), 1);
    assert!(!doc.text().contains("<t:0:d>") && doc.text().ends_with("<t:0>"));
    assert_eq!(links[0].0.end, doc.text().len());
}

#[test]
fn html_joins_lines_in_a_row_with_breaks() {
    let mut doc = doc("one\ntwo\n\nthree\nsaid\nagain");
    doc.toggle_mark(0..3, Marks::BOLD);
    doc.toggle_block(19..30, BlockKind::Quote);
    assert_eq!(doc.to_html(), "<p><strong>one</strong><br>two<br><br>three</p><blockquote><p>said<br>again</p></blockquote>");
    assert_eq!(parse(&doc.to_html()).doc, doc);
}
