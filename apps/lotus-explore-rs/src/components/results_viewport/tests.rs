// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Component rendering tests for `results_viewport`.

use super::{QueryDisplay, StaleNotice};
use crate::i18n::{Locale, TextKey, t};
use dioxus::prelude::*;
use std::sync::Arc;

fn render_query_display(query: &str) -> String {
    #[derive(Clone, Props, PartialEq)]
    struct SubjectProps {
        query: Arc<str>,
    }

    #[component]
    fn Subject(props: SubjectProps) -> Element {
        use_context_provider(|| Signal::new(Locale::En));
        rsx! { QueryDisplay { query: props.query } }
    }

    let mut dom = VirtualDom::new_with_props(
        Subject,
        SubjectProps {
            query: Arc::<str>::from(query),
        },
    );
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

#[test]
fn failed_query_renders_collapsed_disclosure_with_warning_summary_and_labelled_pre() {
    let html = render_query_display("SELECT ?compound WHERE { ?compound ?p ?o }");
    assert!(
        html.contains("<details") && !html.contains("<details open"),
        "failed query disclosure must start collapsed:\n{html}"
    );
    assert!(
        !html.contains("<h2"),
        "failed query must not steal the page heading level:\n{html}"
    );
    assert!(
        html.contains(r#"id="failed-query-summary""#)
            && html.contains(&t(Locale::En, TextKey::ShowFailedQuery).to_string())
            && !html.contains(&t(Locale::En, TextKey::SparqlQuery).to_string()),
        "summary must carry warning label instead of neutral SPARQL label:\n{html}"
    );
    assert!(
        html.contains(&t(Locale::En, TextKey::FailedQueryReconstructed).to_string()),
        "disclosure must explain query is reconstructed:\n{html}"
    );
    assert!(
        html.contains("<pre")
            && html.contains(r#"tabindex="0""#)
            && html.contains(r#"aria-labelledby="failed-query-summary""#)
            && html.contains("max-w-[68ch]"),
        "scrollable <pre> must be focusable, labelled, and bounded:\n{html}"
    );
}

#[test]
fn stale_notice_renders_polite_status_message() {
    #[component]
    fn Subject() -> Element {
        use_context_provider(|| Signal::new(Locale::En));
        rsx! { StaleNotice {} }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        html.contains(r#"role="status""#)
            && html.contains(r#"aria-live="polite""#)
            && html.contains(&t(Locale::En, TextKey::StaleResults).to_string()),
        "expected polite stale notice:\n{html}"
    );
}
