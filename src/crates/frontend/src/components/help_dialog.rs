//! Rendered Markdown and the help dialog built on it
//! (`components/HelpDialog.tsx`).

use crate::i18n::tr;
use crate::util::markdown;
use leptos::prelude::*;

/// Markdown rendered as HTML (see [`crate::util::markdown`] for the subset).
#[component]
pub fn Markdown(#[prop(into)] text: String) -> impl IntoView {
    view! { <div class="markdown" inner_html=markdown::to_html(&text)></div> }
}

/// A dialog showing a Markdown help text with an OK button. Closes on OK and
/// on a click next to it.
#[component]
pub fn HelpDialog(open: RwSignal<bool>, #[prop(into)] help_text: String) -> impl IntoView {
    let html = StoredValue::new(markdown::to_html(&help_text));
    view! {
        <Show when=move || open.get()>
            <div class="dialog-backdrop" on:click=move |_| open.set(false)>
                <div
                    class="dialog help-dialog"
                    role="dialog"
                    aria-modal="true"
                    on:click=|e| e.stop_propagation()
                >
                    <div class="markdown help-dialog-text" inner_html=html.get_value()></div>
                    <div class="dialog-actions">
                        <button class="btn text" on:click=move |_| open.set(false)>
                            {tr("OK")}
                        </button>
                    </div>
                </div>
            </div>
        </Show>
    }
}

/// The round "?" button that opens a [`HelpDialog`], with the dialog.
#[component]
pub fn HelpButton(#[prop(into)] help_text: String) -> impl IntoView {
    let open = RwSignal::new(false);
    view! {
        <button class="icon-button" title=tr("Help") on:click=move |_| open.set(true)>
            <super::IconView icon=crate::icons::Icon::Help/>
        </button>
        <HelpDialog open=open help_text=help_text/>
    }
}
