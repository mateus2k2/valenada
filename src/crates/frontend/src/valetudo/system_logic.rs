//! The values shown on the System Information page (the computations in
//! `valetudo/SystemInformation.tsx`).

use crate::api::types::{
    CpuUsage, RobotInformation, RobotProperties, SystemHostInfo, SystemMemoryInfo,
    SystemRuntimeInfo, ValetudoInformation, ValetudoVersion,
};
use crate::i18n::tr;
use crate::util::format::seconds_to_humans;
use crate::util::ratio_bar::RatioBarPartition;

/// `(header, body)` as the text grids take them.
pub type Item = (String, String);

fn item(header: &str, body: impl Into<String>) -> Item {
    (header.to_owned(), body.into())
}

/// "12.34 MiB".
pub fn mebibytes(bytes: f64) -> String {
    format!("{:.2} MiB", bytes / 1024.0 / 1024.0)
}

/// "1d 02h 03m 04s" for an uptime in (fractional) seconds.
pub fn uptime(seconds: f64) -> String {
    let seconds = if seconds.is_finite() && seconds > 0.0 {
        seconds as u64
    } else {
        0
    };
    seconds_to_humans(seconds, true, true)
}

/// A number as JavaScript prints it in a template string, for the tooltips.
fn number(value: f64) -> String {
    format!("{value}")
}

/// The "Robot" card. Either source may be missing; `None` when both are.
pub fn robot_items(
    information: Option<&RobotInformation>,
    properties: Option<&RobotProperties>,
) -> Option<Vec<Item>> {
    if information.is_none() && properties.is_none() {
        return None;
    }
    let mut items = Vec::new();
    if let Some(information) = information {
        items.push(item(&tr("Manufacturer"), &information.manufacturer));
        items.push(item(&tr("Model"), &information.model_name));
        items.push(item(&tr("Valetudo Implementation"), &information.implementation));
    }
    if let Some(properties) = properties {
        items.push(item(&tr("Firmware Version"), &properties.firmware_version));
    }
    Some(items)
}

/// The "Valenada" card. Either source may be missing; `None` when both are.
pub fn valetudo_items(
    version: Option<&ValetudoVersion>,
    information: Option<&ValetudoInformation>,
) -> Option<Vec<Item>> {
    if version.is_none() && information.is_none() {
        return None;
    }
    let mut items = Vec::new();
    if let Some(version) = version {
        items.push(item(&tr("Release"), &version.release));
        items.push(item(&tr("Commit"), &version.commit));
    }
    // The original shows "false" also when the information is missing.
    let embedded = information.is_some_and(|i| i.embedded);
    items.push(item(&tr("Embedded"), if embedded { "true" } else { "false" }));
    if let Some(information) = information {
        items.push(item(&tr("System ID"), &information.system_id));
    }
    Some(items)
}

/// Hostname, architecture and uptime of the host.
pub fn host_items(host: &SystemHostInfo) -> Vec<Item> {
    vec![
        item(&tr("Hostname"), &host.hostname),
        item(&tr("Arch"), &host.arch),
        item(&tr("Uptime"), uptime(host.uptime)),
    ]
}

/// The memory bar: its total, its tooltip (the free memory) and the parts
/// used by the system, by Valetudo now, and by Valetudo at its peak.
pub struct MemoryBar {
    pub total: f64,
    pub total_label: String,
    pub partitions: Vec<RatioBarPartition>,
}

pub fn memory_bar(mem: &SystemMemoryInfo) -> MemoryBar {
    let system = mem.total - mem.free - mem.valetudo_current;
    let part = |label: &str, value: f64, shown: f64, color: &str| RatioBarPartition {
        label: label.to_owned(),
        value_label: Some(mebibytes(shown)),
        // The bar cannot show less than nothing.
        value: value.max(0.0),
        color: color.to_owned(),
    };
    MemoryBar {
        total: mem.total,
        total_label: mebibytes(mem.free),
        partitions: vec![
            part(&tr("System"), system, system, "var(--c-green)"),
            part(
                "Valenada",
                mem.valetudo_current,
                mem.valetudo_current,
                "var(--c-red)",
            ),
            part(
                "Valenada (Max)",
                mem.valetudo_max - mem.valetudo_current,
                mem.valetudo_max,
                "var(--c-teal)",
            ),
        ],
    }
}

/// One core's bar (of 100 percent): everything but idle time.
pub fn cpu_partitions(usage: &CpuUsage) -> Vec<RatioBarPartition> {
    [
        ("user", usage.user, "var(--c-green)"),
        ("nice", usage.nice, "var(--c-teal)"),
        ("sys", usage.sys, "var(--c-red)"),
        ("irq", usage.irq, "var(--c-purple)"),
    ]
    .into_iter()
    .map(|(label, value, color)| RatioBarPartition {
        label: label.to_owned(),
        value_label: Some(format!("{} %", number(value))),
        value,
        color: color.to_owned(),
    })
    .collect()
}

/// The top of the "Runtime Information" card.
pub fn runtime_items(runtime: &SystemRuntimeInfo) -> Vec<Item> {
    vec![
        item(&tr("Valetudo uptime"), uptime(runtime.uptime)),
        item("UID", runtime.uid.to_string()),
        item("GID", runtime.gid.to_string()),
        item("PID", runtime.pid.to_string()),
        item(
            &tr("Reincarnation"),
            if runtime.phoenix.can_reincarnate {
                tr("Possible")
            } else {
                tr("Impossible")
            },
        ),
        item(&tr("Generation"), runtime.phoenix.generation.to_string()),
        item("argv", runtime.argv.join(" ")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting() {
        assert_eq!(mebibytes(0.0), "0.00 MiB");
        assert_eq!(mebibytes(256.0 * 1024.0 * 1024.0), "256.00 MiB");
        assert_eq!(mebibytes(1_500_000.0), "1.43 MiB");
        assert_eq!(uptime(93_784.9), "1d 02h 03m 04s");
        assert_eq!(uptime(-1.0), "0d 00h 00m 00s");
        assert_eq!(uptime(f64::NAN), "0d 00h 00m 00s");
    }

    #[test]
    fn memory_partitions() {
        let mib = 1024.0 * 1024.0;
        let bar = memory_bar(&SystemMemoryInfo {
            total: 512.0 * mib,
            free: 200.0 * mib,
            valetudo_current: 40.0 * mib,
            valetudo_max: 55.0 * mib,
        });
        assert_eq!(bar.total, 512.0 * mib);
        assert_eq!(bar.total_label, "200.00 MiB");
        let p = &bar.partitions;
        assert_eq!(
            p.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(),
            ["System", "Valenada", "Valenada (Max)"]
        );
        assert_eq!(p[0].value, 272.0 * mib);
        assert_eq!(p[0].value_label.as_deref(), Some("272.00 MiB"));
        assert_eq!(p[1].value, 40.0 * mib);
        // The bar shows the headroom, the tooltip the peak itself.
        assert_eq!(p[2].value, 15.0 * mib);
        assert_eq!(p[2].value_label.as_deref(), Some("55.00 MiB"));

        // Odd numbers from the host must not produce negative widths.
        let bar = memory_bar(&SystemMemoryInfo {
            total: 10.0,
            free: 20.0,
            valetudo_current: 5.0,
            valetudo_max: 1.0,
        });
        assert!(bar.partitions.iter().all(|p| p.value >= 0.0));
    }

    #[test]
    fn cpu_partitions_leave_out_idle() {
        let parts = cpu_partitions(&CpuUsage {
            user: 12.5,
            nice: 0.0,
            sys: 3.0,
            idle: 84.0,
            irq: 0.5,
        });
        assert_eq!(
            parts.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(),
            ["user", "nice", "sys", "irq"]
        );
        assert_eq!(parts[0].value_label.as_deref(), Some("12.5 %"));
        assert_eq!(parts[2].value_label.as_deref(), Some("3 %"));
        assert_eq!(parts.iter().map(|p| p.value).sum::<f64>(), 16.0);
    }

    #[test]
    fn information_cards() {
        assert_eq!(robot_items(None, None), None);
        assert_eq!(valetudo_items(None, None), None);
        let robot: RobotInformation = serde_json::from_str(
            r#"{"manufacturer":"Valetudo","modelName":"MockRobot","implementation":"MockValetudoRobot"}"#,
        )
        .unwrap();
        let items = robot_items(Some(&robot), None).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(
            items[2],
            item("Valetudo Implementation", "MockValetudoRobot")
        );
        let properties = RobotProperties {
            firmware_version: "1.2.3".to_owned(),
        };
        assert_eq!(
            robot_items(Some(&robot), Some(&properties)).unwrap()[3],
            item("Firmware Version", "1.2.3")
        );

        let version = ValetudoVersion {
            release: "2026.10.0".to_owned(),
            commit: "abcdef".to_owned(),
        };
        let items = valetudo_items(Some(&version), None).unwrap();
        assert_eq!(
            items,
            [
                item("Release", "2026.10.0"),
                item("Commit", "abcdef"),
                item("Embedded", "false")
            ]
        );
        let information = ValetudoInformation {
            embedded: true,
            system_id: "CuteRobot".to_owned(),
            welcome_dialog_dismissed: true,
        };
        let items = valetudo_items(Some(&version), Some(&information)).unwrap();
        assert_eq!(items[2], item("Embedded", "true"));
        assert_eq!(items[3], item("System ID", "CuteRobot"));
    }

    #[test]
    fn runtime_card() {
        let runtime: SystemRuntimeInfo = serde_json::from_str(
            r#"{"uptime":61.7,"argv":["/usr/bin/valetudo","--x"],"execArgv":[],"execPath":"/usr/bin/valetudo","uid":0,"gid":0,"pid":1234,"versions":{"rustc":"1.90"},"env":{"B":"2","A":"1"}}"#,
        )
        .unwrap();
        let items = runtime_items(&runtime);
        assert_eq!(items[0], item("Valetudo uptime", "0d 00h 01m 01s"));
        assert_eq!(items[3], item("PID", "1234"));
        assert_eq!(items[4], item("Reincarnation", "Impossible"));
        assert_eq!(items[5], item("Generation", "0"));
        assert_eq!(items[6], item("argv", "/usr/bin/valetudo --x"));
        // The environment dialog lists keys sorted.
        assert_eq!(runtime.env.keys().collect::<Vec<_>>(), ["A", "B"]);
    }
}
