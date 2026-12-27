//! The packs a build carries in its binary (docs/packs.md, section 5):
//! `linux` in every build, and a build with a chipset pack's feature that
//! pack too. A configuration file that names packs replaces them, each by
//! directory or by the name of one compiled in (`named`), which is how a
//! pack a build carries but does not run by default is turned on.

use super::runner::Pack;

/// The packs compiled into this build.
pub fn packs() -> Vec<Result<Pack, String>> {
    let mut out = vec![linux()];
    out.extend(chipset());
    out.extend(qualcomm_iw());
    out
}

/// The compiled-in pack called `name`, if this build carries it.
pub fn named(name: &str) -> Option<Result<Pack, String>> {
    match name {
        "linux" => Some(linux()),
        "broadcom-wl" => chipset(),
        "qualcomm-iw" => qualcomm_iw(),
        _ => None,
    }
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
            (
                "netdev",
                include_str!("../../packs/linux/templates/netdev.tpl"),
            ),
            ("link", include_str!("../../packs/linux/templates/link.tpl")),
            (
                "kernel",
                include_str!("../../packs/linux/templates/kernel.tpl"),
            ),
            ("cpu", include_str!("../../packs/linux/templates/cpu.tpl")),
            ("cpus", include_str!("../../packs/linux/templates/cpus.tpl")),
            (
                "board",
                include_str!("../../packs/linux/templates/board.tpl"),
            ),
            ("fdb", include_str!("../../packs/linux/templates/fdb.tpl")),
            (
                "brport",
                include_str!("../../packs/linux/templates/brport.tpl"),
            ),
            ("brof", include_str!("../../packs/linux/templates/brof.tpl")),
            (
                "speed",
                include_str!("../../packs/linux/templates/speed.tpl"),
            ),
            (
                "duplex",
                include_str!("../../packs/linux/templates/duplex.tpl"),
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
                "acschanim",
                include_str!("../../packs/broadcom-wl/templates/acschanim.tpl"),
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
                "scan",
                include_str!("../../packs/broadcom-wl/templates/scan.tpl"),
            ),
            (
                "ssid",
                include_str!("../../packs/broadcom-wl/templates/ssid.tpl"),
            ),
            (
                "auth",
                include_str!("../../packs/broadcom-wl/templates/auth.tpl"),
            ),
            (
                "bss",
                include_str!("../../packs/broadcom-wl/templates/bss.tpl"),
            ),
            (
                "chaninfo",
                include_str!("../../packs/broadcom-wl/templates/chaninfo.tpl"),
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

#[cfg(feature = "pack-qualcomm-iw")]
fn qualcomm_iw() -> Option<Result<Pack, String>> {
    Some(Pack::compile(
        include_str!("../../packs/qualcomm-iw/pack.recipe"),
        &[
            (
                "stations",
                include_str!("../../packs/qualcomm-iw/templates/stations.tpl"),
            ),
            (
                "info",
                include_str!("../../packs/qualcomm-iw/templates/info.tpl"),
            ),
            (
                "radio",
                include_str!("../../packs/qualcomm-iw/templates/radio.tpl"),
            ),
            (
                "network",
                include_str!("../../packs/qualcomm-iw/templates/network.tpl"),
            ),
            (
                "air",
                include_str!("../../packs/qualcomm-iw/templates/air.tpl"),
            ),
            (
                "survey",
                include_str!("../../packs/qualcomm-iw/templates/survey.tpl"),
            ),
            (
                "channels",
                include_str!("../../packs/qualcomm-iw/templates/channels.tpl"),
            ),
            (
                "neighbours",
                include_str!("../../packs/qualcomm-iw/templates/neighbours.tpl"),
            ),
            (
                "hostapd",
                include_str!("../../packs/qualcomm-iw/templates/hostapd.tpl"),
            ),
        ],
        include_str!("../../packs/qualcomm-iw/outputs"),
    ))
}

#[cfg(not(feature = "pack-qualcomm-iw"))]
fn qualcomm_iw() -> Option<Result<Pack, String>> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pack_is_found_by_name_only_if_the_build_carries_it() {
        assert!(super::named("linux").unwrap().is_ok());
        assert!(super::named("no-such-pack").is_none());
        assert_eq!(
            super::named("broadcom-wl").is_some(),
            cfg!(feature = "pack-broadcom-wl")
        );
        assert_eq!(
            super::named("qualcomm-iw").is_some(),
            cfg!(feature = "pack-qualcomm-iw")
        );
        if let Some(p) = super::named("qualcomm-iw") {
            p.unwrap();
        }
    }
}
