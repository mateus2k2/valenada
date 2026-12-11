//! The "General Help" page (`valetudo/Help.tsx`).

use super::texts::HELP_TEXT;
use crate::components::{DetailPageHeaderRow, Markdown, PaperContainer};
use crate::icons::Icon;
use leptos::prelude::*;

#[component]
pub fn Help() -> impl IntoView {
    view! {
        <PaperContainer>
            <DetailPageHeaderRow title="General Help" icon=Icon::Help/>
            <div class="valetudo-text">
                <Markdown text=HELP_TEXT/>
            </div>
        </PaperContainer>
    }
}
