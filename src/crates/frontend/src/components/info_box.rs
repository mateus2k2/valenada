//! A highlighted note (`components/InfoBox.tsx`).

use super::IconView;
use crate::icons::Icon;
use leptos::prelude::*;

/// A box with an announcement icon next to its content.
#[component]
pub fn InfoBox(children: Children) -> impl IntoView {
    view! {
        <div class="info-box">
            <IconView icon=Icon::Announcement/>
            <div class="info-box-content">{children()}</div>
        </div>
    }
}
