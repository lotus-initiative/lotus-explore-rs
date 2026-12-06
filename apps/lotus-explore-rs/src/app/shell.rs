// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use super::bootstrap::{AppBootstrap, bootstrap_app};
use super::routes::{Route, normalize_empty_query};
use crate::app_state::AppState;
use crate::components::layout::footer::Footer;
use crate::components::layout::header_meta::HeaderMetaSection;
use crate::components::layout::notices::{ErrorNotice, LookupNotice, ShareNotice};
use crate::components::layout::page_header::PageHeader;
use crate::components::layout::simple_analytics_badge::SimpleAnalyticsBadge;
use crate::components::layout::structured_data::StructuredDataHead;
use crate::components::results_viewport::ResultsViewport;
use crate::components::welcome::SearchExamples;
use crate::document_head::AppStylesheet;
use crate::features::explore::download_dispatch::{
    use_download_dispatch_effect, use_startup_effect,
};
use crate::features::explore::interactions::ExploreInteractions;
use crate::features::explore::orchestrator::SearchTaskController;
use crate::features::explore::url_state::{build_shareable_url, initial_url_state};
use crate::hooks::locale_provider::LocaleProvider;
use crate::i18n::{Locale, TextKey, t};
use crate::services::app_services::AppServices;
use crate::state::form_context::{FormCriteriaContext, use_form_criteria_context};
use crate::state::{AppStateContext, ResultsContext, use_app_state_context, use_results_context};
use crate::ui::a11y_contract::{MAIN_PANEL_ID, PAGE_TITLE_ID, SKIP_TO_RESULTS_HREF};
use dioxus::prelude::*;
use lotus_explore_core::explore::search_state::ExploreState;
use lotus_explore_core::explore::url_codec::is_true_flag;
use lotus_model::SearchCriteria;
use std::sync::Arc;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::missing_const_for_fn,
        reason = "wasm32 arm reads URL query params"
    )
)]
#[cfg_attr(
    all(test, not(target_arch = "wasm32")),
    expect(
        dead_code,
        reason = "called from AppRoot, whose launch entrypoint runs only on wasm32"
    )
)]
fn resolve_startup_dark_mode(
    startup: &crate::features::explore::url_state::InitialUrlState,
) -> bool {
    if startup.dark_mode {
        return true;
    }

    #[cfg(target_arch = "wasm32")]
    {
        let params = crate::features::explore::url_state::read_url_query_params();
        if let Some(raw) = params.get("dark_mode") {
            return lotus_explore_core::explore::url_codec::is_true_flag(raw);
        }

        // Check localStorage for persisted user preference before falling back to OS media query.
        if let Some(win) = web_sys::window()
            && let Ok(storage) = js_sys::Reflect::get(&win, &"localStorage".into())
            && !storage.is_undefined()
            && let Ok(func) = js_sys::Reflect::get(&storage, &"getItem".into())
            && let Some(get_item) = func.dyn_ref::<js_sys::Function>()
            && let Ok(value) = get_item.call1(&storage, &"dark_mode".into())
            && let Some(value_str) = value.as_string()
        {
            if value_str == "true" {
                return true;
            }
            if value_str == "false" {
                return false;
            }
        }

        if let Some(win) = web_sys::window()
            && let Ok(media) = win.match_media("(prefers-color-scheme: dark)")
            && let Some(media_query) = media
        {
            return media_query.matches();
        }
    }

    false
}

/// Whether the root links the application stylesheet from the component tree.
///
/// True for the native window, which has no `index.html` to link it from, and
/// false for the browser, whose document links the sheet before the wasm module
/// boots. See `AppStylesheet`.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    test,
    expect(
        dead_code,
        reason = "read inside AppRoot, whose launch entrypoint runs only on wasm32"
    )
)]
const LINK_STYLESHEET: bool = true;
#[cfg(target_arch = "wasm32")]
const LINK_STYLESHEET: bool = false;

#[component]
pub fn AppRoot() -> Element {
    normalize_empty_query();
    let startup_url_state = initial_url_state();
    let startup_dark_mode = resolve_startup_dark_mode(&startup_url_state);
    let AppBootstrap {
        app_state: initial_app_state,
        criteria: initial_criteria,
        criteria_baseline: initial_criteria_baseline,
        locale: initial_locale,
        explore: initial_explore,
    } = bootstrap_app(startup_url_state);

    let app_state: Signal<AppState> = use_signal(move || AppState {
        dark_mode: startup_dark_mode,
        ..initial_app_state
    });
    let criteria: Signal<SearchCriteria> = use_signal(move || initial_criteria);
    let criteria_baseline: Signal<SearchCriteria> = use_signal(move || initial_criteria_baseline);
    let locale: Signal<Locale> = use_signal(move || initial_locale);
    let explore: Signal<ExploreState> = use_signal(move || initial_explore);

    let services = use_context_provider(AppServices::new);
    let repo = services.repository();
    let _app_state_ctx = use_context_provider(move || AppStateContext::new(app_state));
    let form_ctx =
        use_context_provider(move || FormCriteriaContext::new(criteria, criteria_baseline));
    let _results_ctx = use_context_provider(move || ResultsContext::new(explore));
    let search_task_controller = use_context_provider(SearchTaskController::new);
    let _explore_interactions = use_context_provider({
        let tc = search_task_controller;
        move || ExploreInteractions::new(criteria, form_ctx, explore, tc, repo)
    });

    rsx! {
        // A window has no `index.html`, so its stylesheet link has to come from
        // the tree. A browser does, and links the sheet at parse time so the
        // first paint is styled -- so the link is native-only. A `const` rather
        // than `#[cfg]` on the node, which rsx does not accept, and it keeps the
        // two cases greppable.
        if LINK_STYLESHEET {
            AppStylesheet {}
        }
        LocaleProvider { locale,
            Router::<Route> {}
        }
    }
}

#[component]
fn AppRuntimeEffects() -> Element {
    let mut locale = crate::hooks::use_locale::use_locale_signal();
    let mut app_state = use_app_state_context().state;
    let explore = use_results_context().explore;
    let criteria = use_form_criteria_context().criteria;
    let search_task_controller = use_context::<SearchTaskController>();
    let repo = use_context::<AppServices>().repository();

    use_effect(move || {
        normalize_empty_query();
        let route = router().current::<Route>();
        let query = route.query_value();
        if let Some(lang) = query.get("lang") {
            let next_locale = Locale::detect(lang);
            if *locale.read() != next_locale {
                *locale.write() = next_locale;
            }
        }
        if let Some(dark_mode) = query.get("dark_mode") {
            let next_dark_mode = is_true_flag(dark_mode);
            if app_state.read().dark_mode != next_dark_mode {
                app_state.with_mut(|state| state.dark_mode = next_dark_mode);
            }
        }
    });

    // Sync <html lang>, <html data-theme> and the tab icon in a single effect, so
    // the theme lands in one write and the browser does not reflow between the
    // two.
    //
    // `document::eval` rather than `web_sys`: the theme lives on an attribute of
    // the root `<html>` element, which no rsx node in this tree owns, and
    // `eval` is the one way to reach it that works on both renderers. The
    // previous version reached for `web_sys` under `cfg(target_arch = "wasm32")`
    // and did nothing on native, so the toggle moved the state and the window
    // never changed colour.
    //
    // The icon is pinned here because a favicon is its own document and cannot
    // see `data-theme`; `theme_icon_href` explains the rest and resolves
    // through the deployment base, so a subpath deploy asks for the icon
    // where the inline script put every other asset.
    //
    // `theme-color` moves for the same reason and is set here for the same
    // reason: `index.html` can only express "follow the OS", and once the theme
    // is the reader's choice the browser's own chrome has to follow the page.
    use_effect(move || {
        let lang = locale.read().lang_code();
        let dark_mode = app_state.read().dark_mode;
        let theme = if dark_mode { "dark" } else { "light" };
        let icon = crate::features::explore::url_state::theme_icon_href(dark_mode);
        let chrome = crate::features::explore::url_state::theme_chrome_color(dark_mode);
        if let (Ok(lang_js), Ok(theme_js), Ok(icon_js), Ok(chrome_js)) = (
            serde_json::to_string(lang),
            serde_json::to_string(theme),
            serde_json::to_string(&icon),
            serde_json::to_string(chrome),
        ) {
            document::eval(&format!(
                "var el = document.documentElement; \
                 el.setAttribute('lang', {lang_js}); \
                 el.setAttribute('data-theme', {theme_js}); \
                 var icon = document.querySelector('link[rel=\"icon\"][type=\"image/svg+xml\"]'); \
                 if (icon) icon.href = {icon_js}; \
                 var metas = document.querySelectorAll('meta[name=\"theme-color\"]'); \
                 for (var m = 0; m < metas.length; m += 1) {{ \
                   metas[m].setAttribute('content', {chrome_js}); \
                   metas[m].removeAttribute('media'); \
                 }}"
            ));
        }
    });

    use_effect(move || {
        let route = router().current::<Route>();
        let current_locale = *locale.read();
        let title = route.document_title(current_locale);
        if let Ok(title_json) = serde_json::to_string(&title) {
            document::eval(&format!("document.title = {title_json};"));
        }
    });

    #[cfg(target_arch = "wasm32")]
    use_effect(|| {
        if let Some(doc) = web_sys::window().and_then(|window| window.document())
            && let Ok(Some(shell)) = doc.query_selector("[data-boot-shell]")
        {
            shell.remove();
        }
    });

    use_startup_effect(app_state, explore, criteria, search_task_controller, repo);
    use_download_dispatch_effect(app_state, explore);

    rsx! {}
}

#[component]
pub fn AppShell() -> Element {
    let locale = crate::hooks::use_locale::use_locale();
    rsx! {
        AppRuntimeEffects {}
        a {
            href: SKIP_TO_RESULTS_HREF,
            class: "skip-link",
            "{t(locale, TextKey::SkipToResults)}"
        }
        div {
            class: "app-shell bg-shell-page",
            PageHeader {}
            div {
                class: "app-layout",
                main {
                    id: MAIN_PANEL_ID,
                     class: "main-content min-w-0 min-h-0 w-full max-w-none min-h-[400px]",

                    tabindex: "-1",
                    aria_labelledby: PAGE_TITLE_ID,
                    Outlet::<Route> {}
                }
            }
            footer {
                 class: "flex flex-col shrink-0 w-full bg-shell-chrome min-h-[80px]",

                div {
                    class: "w-full max-w-[1600px] mx-auto px-5 pt-[3px] pb-[6px] box-border lg:px-8",
                    Footer {}
                }
                SimpleAnalyticsBadge { domain: env!("LOTUS_SITE_HOST") }
            }
        }
    }
}

#[component]
pub(crate) fn ExplorePage() -> Element {
    let locale = crate::hooks::use_locale::use_locale();
    let criteria = use_form_criteria_context().criteria;
    let explore = use_results_context().explore;
    let searched_once =
        *crate::features::explore::selectors::use_lifecycle_selector(explore, |lifecycle| {
            lifecycle.searched_once
        })
        .read();
    let shareable_url =
        use_memo(move || build_shareable_url(&criteria.read()).map(Arc::<str>::from));

    rsx! {
        section {
            class: "w-full max-w-none px-4 pt-3 sm:px-6 lg:px-8",
            h2 { class: "sr-only", id: "search-page-heading", "{t(locale, TextKey::Search)}" }
            div { class: "w-full rounded-xl border border-shell-border bg-shell-raised overflow-x-clip",
                div { class: "page-body flex min-h-0 flex-col gap-4 px-4 pb-4 pt-5 sm:px-6 sm:pb-6 sm:pt-6",
                    LookupNotice {}
                    ErrorNotice {}
                    SearchPanelInline {}
                    SearchExamples {}
                    if searched_once {
                        ShareNotice { shareable_url }
                        HeaderMetaSection {}
                    }
                    // Outside the `searched_once` branch: the component renders
                    // nothing without a result set, and gating it here would
                    // also hide it during the first search.
                    StructuredDataHead {}
                    ResultsViewport {}
                }
            }
        }
    }
}

#[component]
fn SearchPanelInline() -> Element {
    crate::components::search_panel::SearchPanel()
}
