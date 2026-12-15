//! The packs a build carries in its binary (docs/packs.md, section 5):
//! `linux` in every build, and a build named for a chipset's pack that pack
//! too. A configuration file that names pack directories replaces them.

use super::runner::Pack;

/// The packs compiled into this build.
pub fn packs() -> Vec<Result<Pack, String>> {
    let mut out = vec![linux()];
    if let Some(p) = chipset() {
        out.push(p);
    }
    out
}

fn linux() -> Result<Pack, String> {
    Pack::compile(
        include_str!("../../packs/linux/pack.recipe"),
        &[
            (
                "meminfo",
                include_str!("../../packs/linux/templates/meminfo.tpl"),
            ),
            ("stat", include_str!("../../packs/linux/templates/stat.tpl")),
            (
                "loadavg",
                include_str!("../../packs/linux/templates/loadavg.tpl"),
            ),
            (
                "uptime",
                include_str!("../../packs/linux/templates/uptime.tpl"),
            ),
            (
                "agent",
                include_str!("../../packs/linux/templates/agent.tpl"),
            ),
        ],
        include_str!("../../packs/linux/outputs"),
    )
}

#[cfg(feature = "pack-broadcom-wl")]
fn chipset() -> Option<Result<Pack, String>> {
    Some(Pack::compile(
        include_str!("../../packs/broadcom-wl/pack.recipe"),
        &[
            (
                "acs",
                include_str!("../../packs/broadcom-wl/templates/acs.tpl"),
            ),
            (
                "airtime",
                include_str!("../../packs/broadcom-wl/templates/airtime.tpl"),
            ),
            (
                "chanim",
                include_str!("../../packs/broadcom-wl/templates/chanim.tpl"),
            ),
            (
                "counters",
                include_str!("../../packs/broadcom-wl/templates/counters.tpl"),
            ),
            (
                "map",
                include_str!("../../packs/broadcom-wl/templates/map.tpl"),
            ),
            (
                "rxchain",
                include_str!("../../packs/broadcom-wl/templates/rxchain.tpl"),
            ),
            (
                "tempsense",
                include_str!("../../packs/broadcom-wl/templates/tempsense.tpl"),
            ),
            (
                "txchain",
                include_str!("../../packs/broadcom-wl/templates/txchain.tpl"),
            ),
            (
                "dfs",
                include_str!("../../packs/broadcom-wl/templates/dfs.tpl"),
            ),
            (
                "ssid",
                include_str!("../../packs/broadcom-wl/templates/ssid.tpl"),
            ),
            (
                "sta",
                include_str!("../../packs/broadcom-wl/templates/sta.tpl"),
            ),
            (
                "syslog",
                include_str!("../../packs/broadcom-wl/templates/syslog.tpl"),
            ),
        ],
        include_str!("../../packs/broadcom-wl/outputs"),
    ))
}

#[cfg(not(feature = "pack-broadcom-wl"))]
fn chipset() -> Option<Result<Pack, String>> {
    None
}
