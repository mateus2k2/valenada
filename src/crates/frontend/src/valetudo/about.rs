//! The "About Valetudo" page (`valetudo/About.tsx`).

use super::texts::{ABOUT_PORT_NOTE, ABOUT_PORT_NOTE_PT, ABOUT_TEXT, ABOUT_TEXT_PT};
use crate::components::{DetailPageHeaderRow, Logo, Markdown, PaperContainer};
use crate::i18n::{tr, tr_or};
use crate::icons::Icon;
use leptos::prelude::*;

#[component]
pub fn About() -> impl IntoView {
    view! {
        <PaperContainer>
            <DetailPageHeaderRow title=tr("About Valetudo") icon=Icon::Info/>
            <div class="about-logo">
                <Logo/>
            </div>
            <div class="valetudo-text">
                <div class="secondary-text about-port-note">
                    <Markdown text=tr_or(ABOUT_PORT_NOTE, ABOUT_PORT_NOTE_PT)/>
                </div>
                <Markdown text=tr_or(ABOUT_TEXT, ABOUT_TEXT_PT)/>
            </div>
        </PaperContainer>
    }
}
