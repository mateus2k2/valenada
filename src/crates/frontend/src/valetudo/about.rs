//! The "About Valetudo" page (`valetudo/About.tsx`).

use super::texts::{ABOUT_PORT_NOTE, ABOUT_TEXT};
use crate::components::{DetailPageHeaderRow, Logo, Markdown, PaperContainer};
use crate::icons::Icon;
use leptos::prelude::*;

#[component]
pub fn About() -> impl IntoView {
    view! {
        <PaperContainer>
            <DetailPageHeaderRow title="About Valetudo" icon=Icon::Info/>
            <div class="about-logo">
                <Logo/>
            </div>
            <div class="valetudo-text">
                <div class="secondary-text about-port-note">
                    <Markdown text=ABOUT_PORT_NOTE/>
                </div>
                <Markdown text=ABOUT_TEXT/>
            </div>
        </PaperContainer>
    }
}
