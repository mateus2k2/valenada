//! Host facts read from procfs/sysfs and a few system commands (the
//! original's `LinuxTools` and `LinuxToolsHelper`).

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::process::Command;

/// `/proc/meminfo` as bytes per key. Lines that are not `Key:  N kB` are skipped.
pub fn parse_proc_meminfo(meminfo: &str) -> HashMap<String, u64> {
    meminfo
        .lines()
        .filter_map(|line| {
            let (key, rest) = line.split_once(':')?;
            let value = rest.trim_start().strip_suffix(" kB")?;
            if key.is_empty() || !rest.starts_with(char::is_whitespace) {
                return None;
            }
            Some((key.to_string(), value.parse::<u64>().ok()? * 1024))
        })
        .collect()
}

/// Memory that can be handed out without swapping, in bytes.
pub fn free_memory_from(meminfo: &HashMap<String, u64>) -> u64 {
    let get = |k: &str| meminfo.get(k).copied().unwrap_or(0);
    match meminfo.get("MemAvailable") {
        Some(available) => *available,
        // Kernels before 3.14 do not report MemAvailable.
        None => get("MemFree") + get("Buffers") + get("Cached"),
    }
}

/// The first octet lowered by two, written the way JavaScript would
/// (`parseInt("0x" + octet)`, then `toString(16)` without padding).
fn possible_base_mac(mac: &str) -> String {
    let (first, rest) = match mac.split_once(':') {
        Some((first, rest)) => (first, Some(rest)),
        None => (mac, None),
    };
    let digits: String = first.chars().take_while(char::is_ascii_hexdigit).collect();
    let lowered = match i64::from_str_radix(&digits, 16) {
        Ok(v) if v >= 2 => format!("{:x}", v - 2),
        Ok(v) => format!("-{:x}", 2 - v),
        Err(_) => "NaN".to_string(),
    };
    match rest {
        Some(rest) => format!("{lowered}:{rest}"),
        None => lowered,
    }
}

/// The MAC addresses that identify this host, read from a sysfs `net`
/// directory. Interfaces are visited in name order. Addresses starting with
/// `00:00` are skipped, and so is an address that is another one's with the
/// first octet raised by two (the unused Wi-Fi direct interface some robots
/// have). An unreadable address fails the whole listing, as in the original.
pub fn network_interface_macs_from(dir: &Path) -> std::io::Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(dir)?
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<Result<_, _>>()?;
    names.sort();
    let mut macs: Vec<String> = Vec::new();
    for name in names.iter().filter(|n| *n != "bonding_masters") {
        let mac = std::fs::read_to_string(dir.join(name).join("address"))?
            .trim()
            .to_string();
        if mac.starts_with("00:00") {
            continue;
        }
        if !macs.contains(&possible_base_mac(&mac)) && !macs.contains(&mac) {
            macs.push(mac);
        }
    }
    Ok(macs)
}

pub fn network_interface_macs() -> std::io::Result<Vec<String>> {
    network_interface_macs_from(Path::new("/sys/class/net"))
}

/// An address of a network interface, as Node's `os.networkInterfaces()` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceAddress {
    pub name: String,
    pub address: IpAddr,
    pub mac: String,
    pub internal: bool,
}

fn sysfs_net(name: &str, file: &str) -> Option<String> {
    std::fs::read_to_string(format!("/sys/class/net/{name}/{file}"))
        .ok()
        .map(|s| s.trim().to_string())
}

/// Whether the interface is up and running (`IFF_UP | IFF_RUNNING`).
fn is_up_and_running(name: &str) -> bool {
    const UP_AND_RUNNING: u32 = 0x1 | 0x40;
    sysfs_net(name, "flags")
        .and_then(|f| u32::from_str_radix(f.trim_start_matches("0x"), 16).ok())
        // Without sysfs there is nothing to judge by; keep the interface.
        .is_none_or(|flags| flags & UP_AND_RUNNING == UP_AND_RUNNING)
}

/// The addresses of every interface that is up, grouped by interface in the
/// order the system reports them.
pub fn interface_addresses() -> Vec<InterfaceAddress> {
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    let mut names: Vec<&str> = Vec::new();
    for i in &all {
        if !names.contains(&i.name.as_str()) {
            names.push(&i.name);
        }
    }
    let mut out = Vec::new();
    for name in names {
        if !is_up_and_running(name) {
            continue;
        }
        let mac = sysfs_net(name, "address").unwrap_or_else(|| "00:00:00:00:00:00".into());
        for i in all.iter().filter(|i| i.name == name) {
            out.push(InterfaceAddress {
                name: name.to_string(),
                address: i.ip(),
                mac: mac.clone(),
                internal: i.is_loopback(),
            });
        }
    }
    out
}

/// Splits one line of `df -P` output into its columns. Whitespace only
/// separates columns when a digit or a slash follows, so that a file system
/// name with spaces stays in one piece.
fn split_df_line(line: &str) -> Vec<&str> {
    let line = line.trim();
    let mut columns = Vec::new();
    let mut start = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !c.is_whitespace() {
            continue;
        }
        let mut end = i + c.len_utf8();
        while let Some((j, w)) = chars.peek().copied() {
            if !w.is_whitespace() {
                break;
            }
            end = j + w.len_utf8();
            chars.next();
        }
        if line[end..].starts_with(|n: char| n.is_ascii_digit() || n == '/') {
            columns.push(&line[start..i]);
            start = end;
        }
    }
    columns.push(&line[start..]);
    columns
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskSpaceInfo {
    pub total: u64,
    pub free: u64,
}

/// Reads total and available bytes out of `df -Pk -- <path>` output.
pub fn parse_df_output(output: &str) -> Option<DiskSpaceInfo> {
    let rows: Vec<Vec<&str>> = output.trim().lines().skip(1).map(split_df_line).collect();
    let [row] = rows.as_slice() else {
        return None;
    };
    if row.len() != 6 {
        return None;
    }
    Some(DiskSpaceInfo {
        total: row[1].parse::<u64>().ok()? * 1024,
        free: row[3].parse::<u64>().ok()? * 1024,
    })
}

/// Size and free space of the file system holding `path`, if `df` can tell.
pub fn disk_space_info(path: &Path) -> Option<DiskSpaceInfo> {
    let output = Command::new("df")
        .arg("-Pk")
        .arg("--")
        .arg(path)
        .output()
        .ok()?;
    parse_df_output(&String::from_utf8_lossy(&output.stdout))
}

/// A `/proc/net/route` address: eight hex digits, least significant octet first.
fn parse_route_address(hex: &str) -> Option<Ipv4Addr> {
    if hex.len() != 8 || !hex.is_ascii() {
        return None;
    }
    let octet = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Ipv4Addr::new(octet(6)?, octet(4)?, octet(2)?, octet(0)?))
}

/// The gateway of the default route in `/proc/net/route` content.
pub fn gateway_from_route_table(route: &str) -> Option<Ipv4Addr> {
    let mut lines = route.lines().map(str::trim).filter(|l| !l.is_empty());
    let fields: Vec<&str> = lines.next()?.split_whitespace().collect();
    let column = |name: &str| fields.iter().position(|f| *f == name);
    let (destination, gateway) = (column("Destination")?, column("Gateway")?);
    lines.find_map(|line| {
        let values: Vec<&str> = line.split_whitespace().collect();
        let destination = parse_route_address(values.get(destination)?)?;
        let gateway = parse_route_address(values.get(gateway)?)?;
        (destination.is_unspecified() && !gateway.is_unspecified()).then_some(gateway)
    })
}

pub fn gateway_ip() -> Option<Ipv4Addr> {
    gateway_from_route_table(&std::fs::read_to_string("/proc/net/route").ok()?)
}

/// The arguments for `date` that set the clock to `time`.
///
/// The original passes local time to `date -s`. The port passes UTC with
/// `-u`, which sets the same instant without having to know the time zone.
pub fn set_time_arguments(time: time::OffsetDateTime) -> [String; 3] {
    let t = time.to_offset(time::UtcOffset::UTC);
    [
        "-u".to_string(),
        "-s".to_string(),
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            t.year(),
            u8::from(t.month()),
            t.day(),
            t.hour(),
            t.minute(),
            t.second()
        ),
    ]
}

/// Sets the system clock by running `date`. The error is the command's
/// output, standard output and standard error joined by a space.
pub fn set_time(time: time::OffsetDateTime) -> Result<(), String> {
    match Command::new("date").args(set_time_arguments(time)).output() {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(format!(
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )),
        Err(e) => Err(format!(" {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sysfs(name: &str, interfaces: &[(&str, &str)]) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("valetudo-rs-sysfs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (iface, mac) in interfaces {
            std::fs::create_dir_all(dir.join(iface)).unwrap();
            std::fs::write(dir.join(iface).join("address"), format!("{mac}\n")).unwrap();
        }
        dir
    }

    #[test]
    fn meminfo_is_parsed_into_bytes() {
        let info = parse_proc_meminfo(
            "MemTotal:        2048 kB\nMemFree:          100 kB\nBuffers: 10 kB\nCached: 20 kB\nHugePages_Total:       0\n",
        );
        assert_eq!(info["MemTotal"], 2048 * 1024);
        assert!(!info.contains_key("HugePages_Total"));
        assert_eq!(free_memory_from(&info), 130 * 1024);
        let with_available = parse_proc_meminfo("MemFree: 1 kB\nMemAvailable: 7 kB\n");
        assert_eq!(free_memory_from(&with_available), 7 * 1024);
    }

    #[test]
    fn macs_are_listed_in_name_order_without_bogus_ones() {
        let dir = sysfs(
            "macs",
            &[
                ("wlan1", "b2:11:22:33:44:55"),
                ("wlan0", "b0:11:22:33:44:55"),
                ("lo", "00:00:00:00:00:00"),
                ("eth0", "10:ff:e0:c2:fb:36"),
                ("eth1", "10:ff:e0:c2:fb:36"),
                ("tun0", ""),
            ],
        );
        assert_eq!(
            network_interface_macs_from(&dir).unwrap(),
            vec!["10:ff:e0:c2:fb:36", "", "b0:11:22:33:44:55"]
        );
    }

    #[test]
    fn an_unreadable_address_fails_the_listing() {
        let dir = sysfs("unreadable", &[("eth0", "10:ff:e0:c2:fb:36")]);
        std::fs::create_dir_all(dir.join("bonding_masters")).unwrap();
        assert!(network_interface_macs_from(&dir).is_ok());
        std::fs::create_dir_all(dir.join("broken")).unwrap();
        assert!(network_interface_macs_from(&dir).is_err());
    }

    #[test]
    fn base_mac_follows_javascript_number_formatting() {
        assert_eq!(possible_base_mac("b2:11:22"), "b0:11:22");
        assert_eq!(possible_base_mac("0a:11"), "8:11");
        assert_eq!(possible_base_mac("01:11"), "-1:11");
        assert_eq!(possible_base_mac(""), "NaN");
        assert_eq!(possible_base_mac("zz:11"), "NaN:11");
    }

    #[test]
    fn df_output_is_parsed() {
        let out = "Filesystem     1024-blocks      Used Available Capacity Mounted on\n/dev/sdc       1055762868 123456789 878602368      13% /\n";
        assert_eq!(
            parse_df_output(out),
            Some(DiskSpaceInfo {
                total: 1055762868 * 1024,
                free: 878602368 * 1024
            })
        );
        let spaced = "Filesystem 1024-blocks Used Available Capacity Mounted on\nmy disk   100 40 60 40% /mnt/x\n";
        assert_eq!(parse_df_output(spaced).unwrap().free, 60 * 1024);
        assert_eq!(parse_df_output("Filesystem\n"), None);
        assert_eq!(parse_df_output("header\na 1 2\n"), None);
    }

    #[test]
    fn default_gateway_is_found() {
        let table =
            "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
            wlan0\t0000A8C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0\n\
            wlan0\t00000000\t0100A8C0\t0003\t0\t0\t0\t00000000\t0\t0\t0\n";
        assert_eq!(
            gateway_from_route_table(table),
            Some(Ipv4Addr::new(192, 168, 0, 1))
        );
        assert_eq!(
            gateway_from_route_table("Iface\tDestination\tGateway\n"),
            None
        );
        assert_eq!(gateway_from_route_table(""), None);
    }

    #[test]
    fn clock_is_set_in_utc() {
        let t = time::macros::datetime!(2026-03-04 05:06:07.891 +02:00);
        assert_eq!(set_time_arguments(t), ["-u", "-s", "2026-03-04 03:06:07"]);
    }
}
