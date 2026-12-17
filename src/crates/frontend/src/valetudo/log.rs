//! The log page (`valetudo/Log.tsx`) and its viewer
//! (`components/LogViewer.tsx`).

use super::log_logic::{
    append_live, is_scrolled_to_bottom, level_color, matches_filter, parse_log, LogLine,
};
use super::run_setting;
use crate::api::store::{use_store, Query};
use crate::api::types::{LogLevel, SetLogLevelRequest};
use crate::api::{client, sse};
use crate::components::{IconView, PaperContainer, Spinner};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;
use leptos::task::spawn_local;

/// Entries kept while tailing; the oldest are dropped beyond this. (The
/// original keeps everything for as long as the tab is open.)
const MAX_LINES: usize = 5000;

/// A log entry with a number that stays the same while older entries are
/// dropped, so the list only renders what is new.
#[derive(Clone, PartialEq)]
struct Numbered {
    number: usize,
    line: LogLine,
}

/// The scrolling list of log entries. Stays scrolled to the end while it is
/// at the end; scrolling up stops that until the user scrolls back down.
#[component]
fn LogViewer(lines: Signal<Vec<Numbered>>) -> impl IntoView {
    let container = NodeRef::<leptos::html::Div>::new();
    let at_bottom = RwSignal::new(true);

    Effect::new(move |_| {
        lines.track();
        if let (true, Some(element)) = (at_bottom.get(), container.get()) {
            element.set_scroll_top(element.scroll_height());
        }
    });

    view! {
        <div class="log-viewer">
            <div
                class="log-lines"
                node_ref=container
                on:scroll=move |_| {
                    if let Some(element) = container.get_untracked() {
                        at_bottom
                            .set(
                                is_scrolled_to_bottom(
                                    f64::from(element.scroll_height()),
                                    f64::from(element.scroll_top()),
                                    f64::from(element.client_height()),
                                ),
                            );
                    }
                }
            >
                <For
                    each=move || lines.get()
                    // The content grows when continuation lines arrive.
                    key=|entry| (entry.number, entry.line.content.len())
                    let:entry
                >
                    <div class="log-line">
                        // The trailing space matters when copying the text.
                        <div class="log-meta">
                            <span class="log-timestamp">{entry.line.timestamp.clone()} " "</span>
                            <span class="log-level" style:color=level_color(&entry.line.level)>
                                {entry.line.level.clone()}
                            </span>
                        </div>
                        <span class="log-content">{entry.line.content.clone()}</span>
                    </div>
                </For>
            </div>
        </div>
    }
}

#[component]
pub fn Log() -> impl IntoView {
    let store = use_store();
    let filter = RwSignal::new(String::new());
    let lines = RwSignal::new(Vec::<LogLine>::new());
    // How many entries were dropped from the front of `lines` so far.
    let dropped = RwSignal::new(0usize);
    let fetching = RwSignal::new(false);
    let log_error = RwSignal::new(false);
    let level = Query::new(client::fetch_valetudo_log_level);
    let level_pending = RwSignal::new(false);

    let load = move || {
        fetching.try_set(true);
        spawn_local(async move {
            let result = client::fetch_valetudo_log().await;
            fetching.try_set(false);
            match result {
                Ok(text) => {
                    // Numbers start over, so nothing of the old list is reused.
                    dropped.try_update(|d| *d += lines.try_with_untracked(Vec::len).unwrap_or(0));
                    lines.try_set(parse_log(&text));
                    log_error.try_set(false);
                }
                Err(_) => {
                    log_error.try_set(true);
                }
            }
        });
    };
    load();

    // Live tail; closed again when the page is left. Lines logged while the
    // connection was down are not sent again, so after a reconnect the log is
    // loaded anew (the original leaves the gap).
    let connected_before = StoredValue::new(false);
    let subscription = sse::subscribe_to_log_messages(
        move |data| {
            let removed = lines
                .try_update(|lines| append_live(lines, &data, MAX_LINES))
                .unwrap_or(0);
            if removed > 0 {
                dropped.try_update(|d| *d += removed);
            }
        },
        move || {
            if connected_before.try_get_value() == Some(true) {
                load();
            }
            connected_before.try_set_value(true);
        },
    );
    StoredValue::new_local(subscription);

    let shown = Signal::derive(move || {
        let filter = filter.get();
        let first = dropped.get();
        lines.with(|lines| {
            lines
                .iter()
                .enumerate()
                .filter(|(_, line)| matches_filter(line, &filter))
                .map(|(index, line)| Numbered {
                    number: first + index,
                    line: line.clone(),
                })
                .collect::<Vec<_>>()
        })
    });

    let set_level = move |name: String| {
        let Some(new_level) = LogLevel::parse(&name) else {
            return;
        };
        run_setting(
            store,
            level_pending,
            "Log level",
            async move {
                client::send_valetudo_log_level(&SetLogLevelRequest { level: new_level }).await?;
                client::fetch_valetudo_log_level().await
            },
            move |response| level.set(response),
        );
    };

    view! {
        <PaperContainer>
            <Show
                when=move || !(log_error.get() || level.is_error())
                fallback=|| view! { <p class="error-text">{tr("Error loading log")}</p> }
            >
                <div class="log-toolbar">
                    <label class="log-filter">
                        <IconView icon=Icon::Filter/>
                        <input
                            type="text"
                            placeholder=tr("Filter\u{2026}")
                            aria-label="filter"
                            autocomplete="off"
                            spellcheck="false"
                            prop:value=move || filter.get()
                            on:input=move |ev| filter.set(event_target_value(&ev))
                        />
                    </label>
                    <label class="field log-level-select">
                        <span class="field-label">{tr("Current Level")}</span>
                        <select
                            class="select"
                            disabled=move || level_pending.get()
                            on:change=move |ev| set_level(event_target_value(&ev))
                        >
                            {move || {
                                let current = level
                                    .with(|l| l.map(|l| l.current.clone()))
                                    .unwrap_or_else(|| "info".to_owned());
                                level
                                    .with(|l| l.map(|l| l.presets.clone()))
                                    .unwrap_or_default()
                                    .into_iter()
                                    .map(|preset| {
                                        let selected = preset == current;
                                        view! {
                                            <option value=preset.clone() selected=selected>
                                                {preset.clone()}
                                            </option>
                                        }
                                    })
                                    .collect_view()
                            }}
                        </select>
                    </label>
                    <button
                        class="icon-button log-refresh"
                        title=tr("Refresh")
                        disabled=move || fetching.get()
                        on:click=move |_| {
                            level.refetch();
                            load();
                        }
                    >
                        {move || {
                            if fetching.get() {
                                view! { <Spinner/> }.into_any()
                            } else {
                                view! { <IconView icon=Icon::Refresh/> }.into_any()
                            }
                        }}
                    </button>
                </div>
                <LogViewer lines=shown/>
            </Show>
        </PaperContainer>
    }
}
