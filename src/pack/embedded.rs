//! The pack a build carries in its binary (docs/packs.md, section 5): a
//! build named for a pack can run that pack and nothing else unless its
//! configuration file names a pack directory.

use super::runner::Pack;

/// The pack compiled into this build, if any.
#[cfg(feature = "pack-broadcom-wl")]
pub fn pack() -> Option<Result<Pack, String>> {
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
pub fn pack() -> Option<Result<Pack, String>> {
    None
}
