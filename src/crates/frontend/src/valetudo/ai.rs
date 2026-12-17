//! The "AI Assistant" page (`valetudo/ValetudoAI.tsx`), a joke: a chat with
//! an ELIZA-style responder (see [`super::eliza`]).
//!
//! Not ported: the hidden extras of the original page (the "movienight"
//! bouncing logo, "aprilfools", the woodcock drawing).

use super::eliza::{filter, Eliza};
use crate::components::{DetailPageHeaderRow, IconView, PaperContainer, Spinner};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;
use std::time::Duration;

#[derive(Clone, PartialEq)]
struct Message {
    from_user: bool,
    text: String,
}

/// A pause of `base` to `base + spread` milliseconds, so answers do not
/// appear instantly.
fn thinking_time(base: f64, spread: f64) -> Duration {
    Duration::from_millis((base + js_sys::Math::random() * spread) as u64)
}

#[component]
pub fn ValetudoAi() -> impl IntoView {
    let messages = RwSignal::new(Vec::<Message>::new());
    let input = RwSignal::new(String::new());
    let loading = RwSignal::new(true);
    let finished = RwSignal::new(false);
    let eliza = StoredValue::new(Eliza::new());
    let list = NodeRef::<leptos::html::Div>::new();
    let input_element = NodeRef::<leptos::html::Textarea>::new();

    let focus_input = move || {
        if let Some(element) = input_element.get_untracked() {
            let _ = element.focus();
        }
    };
    let greet = move |delay: u64| {
        set_timeout(
            move || {
                let Some(text) = eliza.try_update_value(Eliza::initial) else {
                    return;
                };
                messages.try_set(vec![Message {
                    from_user: false,
                    text,
                }]);
                loading.try_set(false);
                focus_input();
            },
            Duration::from_millis(delay),
        );
    };
    greet(800);

    // Keep the newest message in view.
    Effect::new(move |_| {
        messages.track();
        loading.track();
        if let Some(element) = list.get() {
            element.set_scroll_top(element.scroll_height());
        }
    });

    let send = move || {
        let text = filter(&input.get_untracked()).trim().to_owned();
        if text.is_empty() || loading.get_untracked() || finished.get_untracked() {
            return;
        }
        focus_input();
        messages.update(|m| {
            m.push(Message {
                from_user: true,
                text: text.clone(),
            });
        });
        input.set(String::new());
        loading.set(true);
        set_timeout(
            move || {
                let Some(reply) =
                    eliza.try_update_value(|eliza| eliza.respond(&text.replace('\n', " ")))
                else {
                    return;
                };
                messages.try_update(|m| {
                    m.push(Message {
                        from_user: false,
                        text: filter(&reply.text),
                    });
                });
                loading.try_set(false);
                if reply.is_final {
                    finished.try_set(true);
                } else {
                    focus_input();
                }
            },
            thinking_time(400.0, 800.0),
        );
    };
    let reset = move || {
        messages.set(Vec::new());
        loading.set(true);
        finished.set(false);
        input.set(String::new());
        eliza.update_value(Eliza::reset);
        greet(1000);
    };

    view! {
        <PaperContainer>
            <div class="ai-chat">
                <DetailPageHeaderRow title=tr("AI Assistant") icon=Icon::Ai/>
                <div class="ai-messages" node_ref=list>
                    <For
                        each=move || messages.get().into_iter().enumerate()
                        key=|(index, _)| *index
                        let:entry
                    >
                        <div class="ai-row" class:user=entry.1.from_user>
                            {(!entry.1.from_user)
                                .then(|| {
                                    view! {
                                        <span class="ai-avatar bot">
                                            <IconView icon=Icon::Ai/>
                                        </span>
                                    }
                                })}
                            <p class="ai-bubble">{entry.1.text.clone()}</p>
                            {entry
                                .1
                                .from_user
                                .then(|| {
                                    view! {
                                        <span class="ai-avatar">
                                            <IconView icon=Icon::Person/>
                                        </span>
                                    }
                                })}
                        </div>
                    </For>
                    <Show when=move || loading.get()>
                        <div class="ai-row">
                            <span class="ai-avatar bot">
                                <IconView icon=Icon::Ai/>
                            </span>
                            <p class="ai-bubble ai-thinking">
                                {move || {
                                    if messages.with(Vec::is_empty) {
                                        tr("Initializing...")
                                    } else {
                                        tr("Thinking...")
                                    }
                                }}
                                <Spinner/>
                            </p>
                        </div>
                    </Show>
                </div>
                <div class="ai-input">
                    <textarea
                        node_ref=input_element
                        rows="1"
                        placeholder=move || {
                            if finished.get() {
                                tr("Session ended. Start a new one?")
                            } else {
                                tr("Tell me about your problems...")
                            }
                        }
                        disabled=move || finished.get()
                        prop:value=move || input.get()
                        on:input=move |ev| input.set(event_target_value(&ev))
                        on:keydown=move |ev| {
                            if ev.key() == "Enter" && !ev.shift_key() && !finished.get_untracked() {
                                ev.prevent_default();
                                send();
                            }
                        }
                    ></textarea>
                    <button
                        class="icon-button ai-send"
                        class:finished=move || finished.get()
                        title=move || if finished.get() { tr("Start over") } else { tr("Send") }
                        disabled=move || {
                            !finished.get() && (loading.get() || input.with(|i| i.trim().is_empty()))
                        }
                        on:click=move |_| if finished.get_untracked() { reset() } else { send() }
                    >
                        {move || {
                            let icon = if finished.get() { Icon::Restore } else { Icon::Send };
                            view! { <IconView icon=icon/> }
                        }}
                    </button>
                </div>
            </div>
        </PaperContainer>
    }
}
