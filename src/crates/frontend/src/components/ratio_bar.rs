//! A bar split into coloured partitions (`components/RatioBar.tsx`).

use crate::util::ratio_bar::segments;
pub use crate::util::ratio_bar::RatioBarPartition;
use leptos::prelude::*;

/// Shows `partitions` as parts of `total`, with a legend below.
#[component]
pub fn RatioBar(
    #[prop(into)] total: Signal<f64>,
    #[prop(into)] partitions: Signal<Vec<RatioBarPartition>>,
    /// Tooltip of the whole bar.
    #[prop(optional, into)]
    total_label: Option<String>,
    #[prop(optional)] hide_legend: bool,
    /// Legend entry for the part of the bar no partition covers.
    #[prop(optional, into)]
    none_legend_label: Option<String>,
) -> impl IntoView {
    let placed = Memo::new(move |_| segments(total.get(), &partitions.get()));
    view! {
        <span class="ratio-bar" title=total_label>
            // Later partitions are drawn first so earlier ones cover them.
            {move || {
                placed
                    .get()
                    .into_iter()
                    .rev()
                    .map(|s| {
                        view! {
                            <span
                                class="ratio-bar-content"
                                title=s.value_label
                                style:width=format!("{}%", s.end_percent)
                                style:background-color=s.color
                            ></span>
                        }
                    })
                    .collect_view()
            }}
        </span>
        {(!hide_legend)
            .then(|| {
                view! {
                    <span class="ratio-bar-legend">
                        {move || {
                            placed
                                .get()
                                .into_iter()
                                .map(|s| {
                                    view! {
                                        <span class="ratio-bar-legend-item">
                                            <span style:color=s.color>"\u{25cf}"</span>
                                            " "
                                            {s.label}
                                        </span>
                                    }
                                })
                                .collect_view()
                        }}
                        {none_legend_label
                            .map(|label| {
                                view! {
                                    <span class="ratio-bar-legend-item">
                                        <span class="ratio-bar-none">"\u{25cf}"</span>
                                        " "
                                        {label}
                                    </span>
                                }
                            })}
                    </span>
                }
            })}
    }
}
