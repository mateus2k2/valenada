//! Live motor/sensor telemetry for the S20+ (b108gl custom endpoint). Polls
//! `/api/v2/robot/debug/sensors` twice a second and shows wheel duty/current,
//! brush/fan/pump duty, cliff/avoid/IR, battery and bumper.

use crate::api::client;
use crate::api::store::Query;
use crate::components::{PaperContainer, ReloadableCard};
use crate::i18n::tr;
use leptos::prelude::*;

fn oi(v: Option<i64>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "—".into())
}
fn ohex(v: Option<i64>) -> String {
    v.map(|x| format!("0x{x:X}")).unwrap_or_else(|| "—".into())
}
fn row(label: impl Into<String>, value: String) -> impl IntoView {
    let label = label.into();
    view! {
        <div class="text-information">
            <span class="caption">{label}</span>
            <span>{value}</span>
        </div>
    }
}

#[component]
pub fn DebugSensors() -> impl IntoView {
    let q = Query::new(client::fetch_debug_sensors);
    q.refetch_every(1000);
    view! {
        <PaperContainer>
            {move || {
                q.with(|d| {
                    let d = d.cloned().unwrap_or_default();
                    let du = d.duty.unwrap_or_default();
                    let cu = d.curr.unwrap_or_default();
                    let b = d.bms.unwrap_or_default();
                    let last = d
                        .bump
                        .last
                        .map(|e| format!("{} @ {}", e.v, e.time))
                        .unwrap_or_else(|| "—".into());
                    let events = d
                        .bump
                        .events
                        .iter()
                        .rev()
                        .map(|e| row(e.time.clone(), e.v.clone()))
                        .collect_view();
                    view! {
                        <ReloadableCard title=tr("Robot state")>
                            {row(tr("State"), d.state.unwrap_or_else(|| "—".into()))}
                        </ReloadableCard>
                        <ReloadableCard title=tr("Wheels")>
                            {row(tr("L duty / curr"), format!("{} / {}", oi(du.lwheel), oi(cu.lwheel)))}
                            {row(tr("R duty / curr"), format!("{} / {}", oi(du.rwheel), oi(cu.rwheel)))}
                        </ReloadableCard>
                        <ReloadableCard title=tr("Brushes & pump (duty)")>
                            {row(tr("Fan"), oi(du.fan))}
                            {row(tr("Roll / Side"), format!("{} / {}", oi(du.roll), oi(du.side)))}
                            {row(tr("Mop L / R"), format!("{} / {}", oi(du.lmop), oi(du.rmop)))}
                            {row(tr("Pump"), oi(du.pump))}
                        </ReloadableCard>
                        <ReloadableCard title=tr("Cliff / avoid / IR")>
                            {row(tr("Cliff"), oi(d.cliff))}
                            {row(tr("Avoid"), oi(d.avoid))}
                            {row(tr("IR0 / IR1"), format!("{} / {}", ohex(d.ir0), ohex(d.ir1)))}
                        </ReloadableCard>
                        <ReloadableCard title=tr("Battery (BMS)")>
                            {row(tr("Voltage"), b.mv.map(|x| format!("{x} mV")).unwrap_or_else(|| "—".into()))}
                            {row(tr("Current"), b.ma.map(|x| format!("{x} mA")).unwrap_or_else(|| "—".into()))}
                            {row(tr("SoC / Temp"), format!("{} / {}", oi(b.soc), oi(b.temp)))}
                        </ReloadableCard>
                        <ReloadableCard title=tr("Bumper")>
                            {row(tr("Last"), last)}
                            {events}
                        </ReloadableCard>
                    }
                        .into_any()
                })
            }}
        </PaperContainer>
    }
}
