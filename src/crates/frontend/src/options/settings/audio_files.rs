//! Browse, preview, download and replace the robot's voice-prompt audio files
//! (b108gl custom endpoint). Serves `/data/mi_robot/audio_files` so the format
//! can be inspected and individual clips swapped out.

use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::components::{IconView, PaperContainer, ReloadableCard, Spinner};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;

/// Bytes as a short human-readable string (e.g. `44.8 KB`).
fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[component]
pub fn AudioFiles() -> impl IntoView {
    let store = use_store();
    let files = Query::new(client::fetch_audio_files);
    let total = Memo::new(move |_| {
        files.with(|f| {
            f.map(|f| (f.len(), f.iter().map(|x| x.size).sum::<u64>()))
                .unwrap_or((0, 0))
        })
    });
    // Name of the file currently being uploaded, so its row shows a spinner.
    let uploading = RwSignal::new(None::<String>);

    let replace = move |name: String, file: web_sys::File| {
        uploading.set(Some(name.clone()));
        spawn_local(async move {
            let result = client::upload_audio_file(&name, file).await;
            uploading.set(None);
            match result {
                Ok(()) => {
                    store.toast(format!("Replaced {name}"), false);
                    files.refetch();
                }
                Err(e) => store.toast(format!("Failed to replace {name}: {e}"), true),
            }
        });
    };

    view! {
        <PaperContainer>
            <ReloadableCard title=tr("Voice prompts")>
                <p class="text-information">
                    {tr("The clips the robot speaks, served from ")}
                    <code>"/data/mi_robot/audio_files"</code>
                    {tr(". Preview one in place, download it, or replace it with your own ")}
                    <code>".mp3"</code> {tr(" (same name = same prompt).")}
                </p>
                {move || {
                    let (count, bytes) = total.get();
                    view! {
                        <div class="text-information">
                            <span class="caption">{tr("Files")}</span>
                            <span>{format!("{count} ({})", human_size(bytes))}</span>
                        </div>
                    }
                }}
            </ReloadableCard>
            {move || {
                if files.is_pending() {
                    return view! { <div class="skeleton"></div> }.into_any();
                }
                let Some(list) = files.data() else {
                    return view! { <p class="error-text">{tr("Error loading audio files")}</p> }
                        .into_any();
                };
                if list.is_empty() {
                    return view! { <p class="secondary-text">{tr("No audio files found")}</p> }
                        .into_any();
                }
                list.into_iter()
                    .map(|f| {
                        let url = client::audio_file_url(&f.name);
                        let dl_name = f.name.clone();
                        let row_name = f.name.clone();
                        let busy = {
                            let name = f.name.clone();
                            Signal::derive(move || uploading.get().as_deref() == Some(&name))
                        };
                        let on_pick = move |ev: web_sys::Event| {
                            let Some(input) = ev
                                .target()
                                .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                            else {
                                return;
                            };
                            if let Some(file) = input.files().and_then(|l| l.get(0)) {
                                replace(row_name.clone(), file);
                            }
                            input.set_value("");
                        };
                        view! {
                            <div class="audio-file-row">
                                <div class="audio-file-head">
                                    <span class="audio-file-name">{f.name.clone()}</span>
                                    <span class="caption">{human_size(f.size)}</span>
                                    <span class="grow"></span>
                                    <Show
                                        when=move || busy.get()
                                        fallback=move || {
                                            let url = url.clone();
                                            let dl_name = dl_name.clone();
                                            let on_pick = on_pick.clone();
                                            view! {
                                                <a
                                                    class="btn"
                                                    href=url
                                                    download=dl_name
                                                    title=tr("Download")
                                                    aria-label=tr("Download")
                                                >
                                                    <IconView icon=Icon::Download/>
                                                </a>
                                                <label class="btn" title=tr("Replace") aria-label=tr("Replace")>
                                                    <IconView icon=Icon::Upload/>
                                                    <input
                                                        type="file"
                                                        accept=".mp3,.wav,audio/*"
                                                        style="display:none"
                                                        on:change=on_pick
                                                    />
                                                </label>
                                            }
                                        }
                                    >
                                        <Spinner/>
                                    </Show>
                                </div>
                                <audio
                                    class="audio-file-player"
                                    controls
                                    preload="none"
                                    src=client::audio_file_url(&f.name)
                                ></audio>
                            </div>
                        }
                    })
                    .collect_view()
                    .into_any()
            }}
        </PaperContainer>
    }
}
