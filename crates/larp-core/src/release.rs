//! What this project calls itself where a player reads it: panels, windows, the head of a log. Names of crates and variables (`larp-*`, `LARP_*`) stay
//! as they are: settings and scripts of players know them.
//!
//! The number is that of the source the shared part comes from, and is not passed: builds on the way are `0.9.2-vh.1`, `0.9.2-vh.2` and so on, which every
//! reader of versions sorts before `0.9.2`. The one that is ready is `0.9.2`. A build that somebody else gets, or that is measured, has a number of
//! its own.

pub const NAME: &str = "VIceH";
/// For where there is little room.
pub const SHORT: &str = "VIceH";
/// The release whose source the shared part is.
pub const BASE: &str = "0.9.2";
pub const VERSION: &str = "0.9.2-vh.1-rc1";

/// The name and version shown in window captions.
pub fn line() -> String {
    format!("{NAME} {VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_its_bases_or_one_on_the_way_there() {
        assert_eq!(BASE.split('.').filter(|n| n.parse::<u32>().is_ok()).count(), 3, "{BASE}");
        let rest = VERSION.strip_prefix(BASE).expect("it begins with the base's");
        if let Some(candidate) = rest.strip_prefix("-vh.") {
            let positive = |n: &str| n.parse::<u32>().is_ok_and(|n| n > 0);
            if let Some((number, rc)) = candidate.split_once("-rc") {
                assert!(positive(number) && positive(rc), "{VERSION}");
            } else {
                assert!(positive(candidate), "{VERSION}");
            }
        } else {
            assert!(rest.is_empty(), "{VERSION}");
        }
    }
}
