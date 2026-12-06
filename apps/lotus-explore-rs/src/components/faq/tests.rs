// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `faq`, in their own file.

use super::category_anchor;
use crate::i18n::{ENTRIES, FaqCategory};
use std::collections::BTreeSet;

/// The page's furniture must not be written inline.
///
/// An explicit list, not a literal scanner: a scanner was tried and false-positived
/// on class lists, on `//` comments, and on the tests' own assertion messages — three
/// false positives in one run, which is how a guard ends up ignored.
#[test]
fn no_user_visible_text_is_hardcoded_in_the_page() {
    let source = include_str!("../faq.rs");
    // Only the rendered component; the test module below is allowed to hold strings.
    let rendered = source.split("#[cfg(test)]").next().unwrap_or_default();

    for literal in [
        "Frequently asked questions",
        "On this page",
        "What this searches",
    ] {
        assert!(
            !rendered.contains(literal),
            "`{literal}` is written inline; the page's own words belong in \
             `faq_chrome`, which is translated. Every answer on this page was \
             translated while the heading above them was not."
        );
    }

    // And positively: the lookup has to be used, or the assertions above would pass
    // against a page that omitted its heading.
    assert!(
        rendered.contains("faq_chrome(locale)"),
        "the page must resolve its furniture through `faq_chrome`"
    );
    for field in [
        "chrome.heading",
        "chrome.intro",
        "chrome.contents_label",
        "chrome.contents_heading",
    ] {
        assert!(
            rendered.contains(field),
            "`{field}` is not rendered, so the lookup is not actually used"
        );
    }
}

/// A `ul` here must not be both flex and bulleted: a marker is painted outside the
/// box it belongs to, so `gap` spaces the items while the dots stay at the padding
/// edge. The pair looks correct wide and collapses narrow — a phone-only failure.
#[test]
fn no_list_combines_a_flex_layout_with_markers() {
    let source = include_str!("../faq.rs");
    let mut checked = 0;

    for (index, line) in source.lines().enumerate() {
        // The `ul` and its class are on one line here, how rsx! formats a
        // single-attribute element. An earlier scanner looked for the class on the
        // next line, matched nothing, and passed only because of `checked > 0`.
        if !line.contains("ul {") {
            continue;
        }
        let Some(class) = line
            .split_once("class: \"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(class, _)| class)
        else {
            continue;
        };
        checked += 1;
        assert!(
            !(class.contains("flex") && class.contains("list-disc")),
            "faq.rs:{}: a flex list with markers puts the dots outside the gap: {class}",
            index + 1
        );
        assert!(
            !class.contains("list-disc") || class.contains("pl-"),
            "faq.rs:{}: a bulleted list needs its indent, or the text sits on the \
             dots: {class}",
            index + 1
        );
    }
    assert!(checked > 0, "the scanner found no lists: it is not looking");
}

#[test]
fn category_anchors_are_unique() {
    let anchors: BTreeSet<&str> = FaqCategory::ALL
        .iter()
        .copied()
        .map(category_anchor)
        .collect();
    assert_eq!(
        anchors.len(),
        FaqCategory::ALL.len(),
        "two categories share an anchor, so one heading is unreachable by link"
    );
}

#[test]
fn no_question_anchor_collides_with_a_category_anchor() {
    for entry in ENTRIES {
        for category in FaqCategory::ALL {
            assert_ne!(
                entry.id,
                category_anchor(category),
                "{} collides with a category anchor",
                entry.id
            );
        }
    }
}

#[test]
fn every_category_actually_has_questions() {
    // An empty category renders a heading with nothing under it: a dead end and a
    // useless contents entry.
    for category in FaqCategory::ALL {
        assert!(
            ENTRIES.iter().any(|e| e.category == category),
            "{category:?} has no questions"
        );
    }
}

#[test]
fn the_anchor_helpers_agree_on_the_same_ids() {
    // Guards the rename that would otherwise only show up as a broken link.
    assert_eq!(category_anchor(FaqCategory::About), "faq-about");
    assert_eq!(category_anchor(FaqCategory::Searching), "faq-searching");
    assert_eq!(category_anchor(FaqCategory::Results), "faq-results");
    assert_eq!(category_anchor(FaqCategory::Export), "faq-export");
}

#[test]
fn faq_tables_are_keyboard_scrollable_with_accessible_labels() {
    use super::FaqPage;
    use crate::app::routes::RouteQuery;
    use crate::i18n::Locale;
    use dioxus::prelude::*;

    #[component]
    fn Subject() -> Element {
        use_context_provider(|| Signal::new(Locale::En));
        rsx! { FaqPage { query: RouteQuery::default(), hash: String::new() } }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        html.contains("overflow-x-auto"),
        "expected FAQ table wrappers:\n{html}"
    );
    assert!(
        html.contains(r#"tabindex="0""#) && html.contains(r#"role="group""#),
        "FAQ table scroll containers must be keyboard focusable:\n{html}"
    );
    assert!(
        html.contains("aria-label=") && html.contains("<caption"),
        "FAQ table wrappers and tables must carry accessible labels and captions:\n{html}"
    );
}

#[test]
fn faq_entries_use_article_and_table_captions_describe_all_headers() {
    use super::FaqPage;
    use crate::app::routes::RouteQuery;
    use crate::i18n::Locale;
    use dioxus::prelude::*;

    #[component]
    fn Subject() -> Element {
        use_context_provider(|| Signal::new(Locale::En));
        rsx! { FaqPage { query: RouteQuery::default(), hash: String::new() } }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        html.contains("<article") && !html.contains("<dt><h4"),
        "FAQ items must use semantic <article> with <h4> instead of <h4> nested in <dt>:\n{html}"
    );
    let has_joined_caption = html
        .split("<caption")
        .skip(1)
        .filter_map(|tail| tail.split_once('>').map(|(_, rest)| rest))
        .filter_map(|body| body.split_once("</caption>").map(|(cap, _)| cap))
        .any(|caption| caption.contains(" — "));
    assert!(
        has_joined_caption,
        "FAQ table captions must summarize all column headers joined with ` — `:\n{html}"
    );
}
