//! The full-page splash shown while the app starts
//! (`components/ValetudoSplash.tsx`) and when starting failed
//! (`SplashErrorFallback` in `components/SplashBoundary.tsx`).
//!
//! Unlike the original, which only offers a reload after a failure, the
//! error view says what went wrong and retries without reloading the page.

use super::Spinner;
use crate::i18n::tr;
use crate::util::splash_hints::{HintDeck, FIRST_HINT_DELAY_MS, HINT_INTERVAL_MS};
use leptos::leptos_dom::helpers::TimeoutHandle;
use leptos::prelude::*;
use std::time::Duration;

/// Shows the next hint, then schedules itself again.
fn rotate_hints(
    hint: RwSignal<Option<&'static str>>,
    deck: StoredValue<HintDeck>,
    timer: StoredValue<Option<TimeoutHandle>>,
    delay_ms: u64,
) {
    let handle = set_timeout_with_handle(
        move || {
            let previous = hint.try_get_untracked().flatten();
            let Some(next) = deck.try_update_value(|d| d.next(previous, js_sys::Math::random))
            else {
                return;
            };
            hint.try_set(Some(next));
            rotate_hints(hint, deck, timer, HINT_INTERVAL_MS);
        },
        Duration::from_millis(delay_ms),
    );
    timer.try_set_value(handle.ok());
}

/// The loading view: logo, spinner and a hint that changes every few
/// seconds, each fading in.
#[component]
fn SplashLoading() -> impl IntoView {
    let hint = RwSignal::new(None::<&'static str>);
    let timer = StoredValue::new(None::<TimeoutHandle>);
    rotate_hints(
        hint,
        StoredValue::new(HintDeck::default()),
        timer,
        FIRST_HINT_DELAY_MS,
    );
    on_cleanup(move || {
        if let Some(handle) = timer.try_get_value().flatten() {
            handle.clear();
        }
    });

    view! {
        <span
            class="splash-logo"
            inner_html=include_str!("../../assets/valetudo_splash.svg")
        ></span>
        <div class="splash-progress">
            <Spinner/>
        </div>
        // A new element per hint, so that the fade-in animation restarts.
        {move || hint.get().map(|hint| view! { <p class="splash-hint">{tr(hint)}</p> })}
    }
}

/// Full-page placeholder shown while the app loads or when loading failed.
#[component]
pub fn Splash(
    #[prop(into)] error: Signal<Option<String>>,
    on_retry: Callback<()>,
) -> impl IntoView {
    // Only switch views when loading turns into failure or back; a changed
    // error message must not restart the loading view.
    let failed = Memo::new(move |_| error.with(Option::is_some));
    view! {
        <div class="splash">
            {move || {
                if failed.get() {
                    view! {
                        <span
                            class="splash-logo"
                            inner_html=include_str!("../../assets/valetudo_sad.svg")
                        ></span>
                        <p class="splash-message secondary-text">
                            {tr("Something went wrong.")}
                        </p>
                        <p class="error-text">{move || error.get()}</p>
                        <button class="btn" on:click=move |_| on_retry.run(())>
                            {tr("Retry")}
                        </button>
                    }
                        .into_any()
                } else {
                    view! { <SplashLoading/> }.into_any()
                }
            }}
        </div>
    }
}
