//! Quirks (`robot/capabilities/Quirks.tsx`): firmware-specific tunables,
//! each a drop-down.

use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{Capability, Quirk, SetQuirkValueCommand};
use crate::components::{DetailPageHeaderRow, LoadingFade, PaperContainer};
use crate::i18n::{tr, tr_or};
use crate::icons::Icon;
use crate::options::settings_logic::sorted_quirks;
use leptos::prelude::*;

const QUIRKS_HELP: &str = r#"
## Quirks

Valetudo aims to be a generic abstraction. That means that it tries to unify vendor-specific commands and concepts
into generic ones so that you don't have to worry about which brand of robot you buy as Valenada will work
the same on all of them.

Sometimes however there might be things that only one Vendor or even only one model of robot does.
Adding that to the core infrastructure of Valetudo wouldn't make sense as the generic interface would soon become an
interface specific to one particular robot which would go against the core goal of being vendor-agnostic.

Still, limiting features to the least common denominator may at times also not be ideal.
This is where quirks come in.

**A quirk is a vendor, robot or firmware-specific tunable that doesn't fit into Valetudo (yet?).**

The availability of a quirk may change at any time depending on various factors.
If there are similar quirks across multiple vendors, these will likely at one point become a real capability with
real REST endpoints etc.

Think of quirks as some kind of convenience playground testing section.
Usually, they will be tunables that you change once and then likely never touch again.

Please don't try to automate changing quirks as there are no guarantees whatsoever in regards to both stability
as well as availability. They just exist for this UI.
"#;

const QUIRKS_HELP_PT: &str = r#"
## Quirks

O Valetudo busca ser uma abstração genérica. Isso significa que ele tenta unificar comandos e conceitos específicos de cada fabricante
em comandos genéricos, para que você não precise se preocupar com qual marca de robô comprar, já que o Valenada funcionará
da mesma forma em todos eles.

Às vezes, porém, pode haver coisas que apenas um fabricante ou até apenas um modelo de robô faz.
Adicionar isso à infraestrutura central do Valetudo não faria sentido, pois a interface genérica logo se tornaria uma
interface específica de um robô em particular, o que iria contra o objetivo central de ser agnóstico de fabricante.

Ainda assim, limitar os recursos ao menor denominador comum às vezes também não é o ideal.
É aqui que entram os quirks.

**Um quirk é um ajuste específico de fabricante, robô ou firmware que (ainda?) não se encaixa no Valetudo.**

A disponibilidade de um quirk pode mudar a qualquer momento dependendo de vários fatores.
Se houver quirks semelhantes em vários fabricantes, eles provavelmente em algum momento se tornarão uma capacidade de verdade, com
endpoints REST reais etc.

Pense nos quirks como uma espécie de seção de testes, um playground de conveniência.
Geralmente, serão ajustes que você altera uma vez e depois provavelmente nunca mais toca.

Por favor, não tente automatizar a alteração de quirks, pois não há garantia nenhuma quanto a estabilidade
e disponibilidade. Eles existem apenas para esta interface.
"#;

/// One quirk: title, drop-down, description.
#[component]
fn QuirkControl(quirk: Quirk, quirks: Query<Vec<Quirk>>) -> impl IntoView {
    let store = use_store();
    let setting = RwSignal::new(false);
    let id = StoredValue::new(quirk.id.clone());
    let current = quirk.value.clone();
    view! {
        <section class="card quirk">
            <h3>{quirk.title}</h3>
            <hr/>
            <select
                class="select quirk-select"
                disabled=move || setting.get()
                on:change=move |ev| {
                    let command = SetQuirkValueCommand {
                        id: id.get_value(),
                        value: event_target_value(&ev),
                    };
                    store
                        .run_command(
                            setting,
                            Capability::Quirks.as_str(),
                            async move { client::send_set_quirk_value_command(&command).await },
                            move |()| quirks.refetch(),
                        );
                }
            >
                {quirk
                    .options
                    .into_iter()
                    .map(|option| {
                        let selected = option == current;
                        view! {
                            <option value=option.clone() selected=selected>
                                {option.clone()}
                            </option>
                        }
                    })
                    .collect_view()}
            </select>
            <p class="quirk-description">{quirk.description}</p>
        </section>
    }
}

/// The page.
#[component]
pub fn Quirks() -> impl IntoView {
    let quirks = Query::new(client::fetch_quirks);
    let sorted = Memo::new(move |_| quirks.data().map(sorted_quirks));
    view! {
        <PaperContainer>
            <DetailPageHeaderRow
                title=tr("Quirks")
                icon=Icon::Star
                help_text=tr_or(QUIRKS_HELP, QUIRKS_HELP_PT)
                on_refresh=move |()| quirks.refetch()
                refreshing=Signal::derive(move || quirks.is_fetching())
            />
            <div class="quirks">
                {move || {
                    if quirks.is_error() {
                        return view! { <p class="error-text load-state">{tr("Error loading quirks.")}</p> }
                            .into_any();
                    }
                    match sorted.get() {
                        None => view! { <LoadingFade/> }.into_any(),
                        Some(list) if list.is_empty() => {
                            view! { <p class="load-state">{tr("No quirks. You might want to reload")}</p> }
                                .into_any()
                        }
                        Some(list) => {
                            list.into_iter()
                                .map(|quirk| view! { <QuirkControl quirk=quirk quirks=quirks/> })
                                .collect_view()
                                .into_any()
                        }
                    }
                }}
            </div>
        </PaperContainer>
    }
}
