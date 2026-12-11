//! The frame of most pages (`components/PaperContainer.tsx`): a centred
//! column holding one sheet of "paper".

use leptos::prelude::*;

/// A page's content on a sheet; full-bleed on phones.
#[component]
pub fn PaperContainer(children: Children) -> impl IntoView {
    view! {
        <div class="paper-container">
            <div class="paper">{children()}</div>
        </div>
    }
}
