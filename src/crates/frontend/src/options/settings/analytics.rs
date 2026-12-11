//! "Analytics" (`valetudo/Analytics.tsx`): an essay with three diagrams.
//! Valetudo collects nothing; the page explains why.

use crate::components::{DetailPageHeaderRow, PaperContainer};
use crate::icons::Icon;
use leptos::prelude::*;

/// Two overlapping circles drifting apart.
#[component]
fn Venn1() -> impl IntoView {
    view! {
        <svg viewBox="0 0 400 220" class="analytics-figure" style="max-width: 400px; height: 220px">
            <circle cx="150" cy="100" r="80" class="analytics-blue" opacity="0.5"></circle>
            <text x="130" y="105" text-anchor="middle" font-size="16" font-weight="500">
                "Developers"
            </text>
            <circle cx="260" cy="100" r="80" class="analytics-yellow" opacity="0.5"></circle>
            <text x="280" y="105" text-anchor="middle" font-size="16" font-weight="500">
                "Users"
            </text>
            <g
                class="analytics-arrows"
                stroke-width="2"
                fill="none"
                stroke-linecap="round"
                stroke-linejoin="round"
                opacity="0.7"
            >
                <path d="M 140 195 L 90 195"></path>
                <path d="M 100 185 L 90 195 L 100 205"></path>
                <path d="M 270 195 L 320 195"></path>
                <path d="M 310 185 L 320 195 L 310 205"></path>
            </g>
            <text x="205" y="200" text-anchor="middle" font-size="14" class="analytics-subtext">
                "Trend"
            </text>
        </svg>
    }
}

/// One circle: developers and users are the same people.
#[component]
fn Venn2() -> impl IntoView {
    view! {
        <svg viewBox="0 0 200 200" class="analytics-figure" style="max-width: 200px; height: 200px">
            <circle cx="100" cy="100" r="78" class="analytics-green" opacity="0.5"></circle>
            <circle
                cx="100"
                cy="100"
                r="80"
                fill="none"
                class="analytics-blue-stroke"
                stroke-width="3"
                stroke-dasharray="12 12"
                opacity="0.8"
            ></circle>
            <circle
                cx="100"
                cy="100"
                r="80"
                fill="none"
                class="analytics-yellow-stroke"
                stroke-width="3"
                stroke-dasharray="12 12"
                stroke-dashoffset="12"
                opacity="0.8"
            ></circle>
            <text x="100" y="105" text-anchor="middle" font-size="16" font-weight="500">
                "Cool people"
            </text>
        </svg>
    }
}

#[component]
fn LineUp() -> impl IntoView {
    view! {
        <svg viewBox="0 0 300 120" class="analytics-figure" style="max-width: 300px; height: 120px">
            <polyline
                points="20,100 80,80 140,60 200,40 260,20"
                fill="none"
                class="analytics-red-stroke"
                stroke-width="3"
            ></polyline>
            <text x="150" y="110" text-anchor="middle" font-size="12" class="analytics-subtext">
                "line that goes up"
            </text>
        </svg>
    }
}

/// The page.
#[component]
pub fn AnalyticsPage() -> impl IntoView {
    view! {
        <PaperContainer>
            <DetailPageHeaderRow title="Analytics" icon=Icon::Statistics/>
            <div class="analytics">
                <p>
                    "Software analytics allow teams to build better software and focus their resources on what matters, "
                    "when the Venn diagram of the team and the target demographic looks somewhat like this:"
                </p>
                <div class="analytics-figure-row">
                    <Venn1/>
                </div>
                <p>
                    "As a developer, analytics help you to fill in the gap between your own perception and your user's perception "
                    "- a gap that widens the further those two circles have drifted apart."
                </p>
                <p class="analytics-section">
                    "Here's the desired state of that visualization for Valetudo:"
                </p>
                <div class="analytics-figure-row">
                    <Venn2/>
                </div>
                <p>
                    "As you can see, the gap there is zero." <br/>
                    "The industry calls this (among other things) \"eating your own dog food\" - or \"dogfooding\" for short."
                    <br/>
                    "The hackers call this (among other things) \"scratching your own itch\" - or \"spa\u{df} am ger\u{e4}t\" for short."
                    <br/> <br/>
                    "The beauty of that approach is that the \"analytics\" are collected by developers simply feeling the pain themselves, "
                    "which neatly bypasses the need to maintain cloud infrastructure to ingest usage metrics."
                    <br/> <br/>
                    "Another interesting intuitive takeaway of this visualization is that pulling these circles apart "
                    "(e.g. by \"making things more approachable\", or just plain \"growth\") inevitably invites in the need to introduce measures that fill that widening gap."
                </p>
                <p class="analytics-section">
                    "Back in the real world, however, analytics are rarely just implemented purely to fill that knowledge and perception gap. "
                    "Instead, they also often exist to cater to less factual and more emotionally resonant (or financially motivated) desires."
                </p>
                <p>"So for that, here's the final visualization to complete the trifecta:"</p>
                <div class="analytics-figure-row">
                    <LineUp/>
                </div>
            </div>
        </PaperContainer>
    }
}
