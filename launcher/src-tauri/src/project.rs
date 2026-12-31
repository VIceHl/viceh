//! Where VIceH is public. The one place that names it: reports, releases, the
//! builds and the launcher's own updates all follow from here.
macro_rules! repository {
    () => {
        "VIceH/viceh"
    };
}
// `--features test-forge` builds a launcher that asks `scripts/test-forge.py` on this machine, to try an update before there is one.
#[cfg(not(feature = "test-forge"))]
macro_rules! forge { () => { "https://git.gtahub.st/" }; }
#[cfg(feature = "test-forge")]
macro_rules! forge { () => { "http://127.0.0.1:8791/" }; }
pub(crate) const PAGE: &str = concat!(forge!(), repository!());
pub(crate) const RELEASES: &str = concat!(forge!(), repository!(), "/releases");
pub(crate) const RELEASE_MIRROR: &str = "https://github.com/VIceHl/viceh/releases";
pub(crate) const RELEASES_API: &str = concat!(forge!(), "api/v1/repos/", repository!(), "/releases?limit=50");
pub(crate) const ISSUES: &str = concat!(forge!(), repository!(), "/issues");
pub(crate) const RELEASE_STORAGE: &str = concat!("https://lucia.st/git/", repository!(), "/");
pub(crate) const NOTHING_YET: &str = "VIceH has no public release yet";
