//! The total statistics page with its achievement medals
//! (`robot/TotalStatistics.tsx`).

use super::statistics_logic::{
    achievement_overview, award_colors, award_title_layout, most_recent_achievement,
    sort_statistics, Achievement,
};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{Capability, ValetudoDataPoint};
use crate::app::use_theme;
use crate::components::{Dialog, IconView, PaperContainer, Skeleton};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::util::format::{stat_name, stat_value};
use leptos::prelude::*;

/// A medal on a ribbon with the achievement's title on it; dull grey while
/// there is nothing to show off.
#[component]
fn StatisticsAward(achievement: Option<Achievement>, achieved: bool) -> impl IntoView {
    let theme = use_theme();
    let achieved = achieved && achievement.is_some();
    let colors = Memo::new(move |_| award_colors(achieved, theme.dark.get()));
    let title = achievement.map_or("", |a| a.title);
    let (font_size, text_y) = award_title_layout(title);
    let ribbon = if achieved {
        "url(#ribbonGradient)"
    } else {
        "url(#ribbonGradientDisabled)"
    };

    view! {
        <div class="award">
            <svg viewBox="0 0 100 120" xmlns="http://www.w3.org/2000/svg">
                <defs>
                    <linearGradient id="ribbonGradient" x1="0%" y1="0%" x2="0%" y2="100%">
                        <stop offset="0%" stop-color="#000934"></stop>
                        <stop offset="80%" stop-color="#000b67"></stop>
                    </linearGradient>
                    <linearGradient id="ribbonGradientDisabled" x1="0%" y1="-50%" x2="0%" y2="100%">
                        <stop offset="0%" stop-color="#111111"></stop>
                        <stop offset="80%" stop-color="#222222"></stop>
                    </linearGradient>
                </defs>
                // Ribbon: two tails below the medal, with a thin inner outline.
                <path d="M21.3 62.4h57.400v57.600L50 105.500 21.300 120z" fill=ribbon></path>
                <path
                    d="M23.300 62.400h53.400v54L50 102.800l-26.700 13.600z"
                    fill="none"
                    stroke=move || colors.get().foreground
                    stroke-width="0.9"
                ></path>
                // Medal: a 16-pointed star with an inner ring.
                <polygon
                    points=star_points(50.0, 49.0, 47.0, 42.0)
                    fill=move || colors.get().background
                    stroke=move || colors.get().foreground
                    stroke-width="2.9"
                    stroke-linejoin="miter"
                ></polygon>
                <polygon
                    points=star_points(50.0, 49.0, 41.5, 37.0)
                    fill="none"
                    stroke=move || colors.get().foreground
                    stroke-width="0.9"
                ></polygon>
                <text
                    x="50"
                    y=text_y.to_string()
                    font-size=font_size.to_string()
                    text-anchor="middle"
                    fill=move || colors.get().text
                >
                    {tr(title)}
                </text>
            </svg>
        </div>
    }
}

/// The corners of a 16-pointed star around `(cx, cy)`, alternating between
/// the outer and the inner radius, as an SVG `points` list.
fn star_points(cx: f64, cy: f64, outer: f64, inner: f64) -> String {
    (0..32)
        .map(|i| {
            let radius = if i % 2 == 0 { outer } else { inner };
            let angle = f64::from(i) * std::f64::consts::PI / 16.0;
            format!(
                "{:.2},{:.2}",
                cx + radius * angle.sin(),
                cy - radius * angle.cos()
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A medal with its description; `footer` goes below.
#[component]
fn AwardCard(
    achievement: Option<Achievement>,
    achieved: bool,
    #[prop(into)] description: String,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="card award-card">
            <StatisticsAward achievement=achievement achieved=achieved/>
            <div class="award-card-content">
                <p class="award-description">{description}</p>
                {children()}
            </div>
        </div>
    }
}

#[component]
fn StatisticsGridItem(data_point: ValetudoDataPoint) -> impl IntoView {
    let overview_open = RwSignal::new(false);
    let most_recent = most_recent_achievement(data_point.type_, data_point.value).copied();
    let name = stat_name(&data_point);
    let description = most_recent.map_or("No achievement yet", |a| a.description);
    let overview = StoredValue::new(achievement_overview(data_point.type_, data_point.value));
    let data_point = StoredValue::new(data_point);

    view! {
        <AwardCard achievement=most_recent achieved=most_recent.is_some() description=tr(description)>
            <div class="statistic-total">
                <div class="statistic">
                    <span class="caption">{format!("{} {}", tr("Total"), tr(name))}</span>
                    <span class="statistic-value">{stat_value(&data_point.get_value())}</span>
                </div>
                <button
                    class="icon-button"
                    title=tr("Achievement Overview")
                    on:click=move |_| overview_open.set(true)
                >
                    <IconView icon=Icon::History/>
                </button>
            </div>
        </AwardCard>
        <Dialog
            open=overview_open
            title=format!("{} {}", tr(name), tr("Achievements"))
            on_close=Callback::new(move |()| overview_open.set(false))
        >
            <div class="dialog-content achievement-overview">
                <div class="statistics-grid">
                    {overview
                        .get_value()
                        .into_iter()
                        .map(|entry| {
                            let achieved_at = entry
                                .achieved
                                .then(|| {
                                    stat_value(
                                        &ValetudoDataPoint {
                                            value: entry.achievement.value,
                                            ..data_point.get_value()
                                        },
                                    )
                                });
                            view! {
                                <AwardCard
                                    achievement=Some(entry.achievement)
                                    achieved=entry.achieved
                                    description=tr(entry.achievement.description)
                                >
                                    {achieved_at
                                        .map(|value| {
                                            view! {
                                                <div class="statistic">
                                                    <span class="caption">{tr("Achieved at")}</span>
                                                    <span>{value}</span>
                                                </div>
                                            }
                                        })}
                                </AwardCard>
                            }
                        })
                        .collect_view()}
                </div>
            </div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| overview_open.set(false)>
                    {tr("Close")}
                </button>
            </div>
        </Dialog>
    }
}

#[component]
fn TotalStatisticsInternal() -> impl IntoView {
    let statistics = Query::new(client::fetch_total_statistics);
    statistics.refetch_every(60_000);
    let sorted = Memo::new(move |_| {
        statistics.data().map(|mut statistics| {
            sort_statistics(&mut statistics);
            statistics
        })
    });

    view! {
        {move || {
            if statistics.is_pending() {
                return view! { <Skeleton height="24rem"/> }.into_any();
            }
            let Some(statistics) = sorted.get() else {
                return view! { <p class="error-text">{tr("Error loading statistics")}</p> }.into_any();
            };
            view! {
                <div class="statistics-grid">
                    {statistics
                        .into_iter()
                        .map(|data_point| view! { <StatisticsGridItem data_point=data_point/> })
                        .collect_view()}
                </div>
            }
                .into_any()
        }}
    }
}

#[component]
pub fn TotalStatistics() -> impl IntoView {
    let store = use_store();
    view! {
        <PaperContainer>
            {move || {
                if store.supports(Capability::TotalStatistics) {
                    view! { <TotalStatisticsInternal/> }.into_any()
                } else {
                    view! {
                        <p class="error-text">{tr("This robot does not support total statistics.")}</p>
                    }
                        .into_any()
                }
            }}
        </PaperContainer>
    }
}
