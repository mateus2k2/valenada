//! The "General Help" page (`valetudo/Help.tsx`).

use super::texts::{HELP_TEXT, HELP_TEXT_PT};
use crate::components::{DetailPageHeaderRow, Markdown, PaperContainer};
use crate::i18n::{tr, tr_or};
use crate::icons::Icon;
use leptos::prelude::*;

#[component]
pub fn Help() -> impl IntoView {
    view! {
        <PaperContainer>
            <DetailPageHeaderRow title=tr("General Help") icon=Icon::Help/>
            <div class="valetudo-text">
                <Markdown text=tr_or(HELP_TEXT, HELP_TEXT_PT)/>
            </div>
        </PaperContainer>
    }
}
