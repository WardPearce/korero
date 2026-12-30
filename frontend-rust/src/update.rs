//! Checking for a newer native release (the Update page and `UpdatePrompt.svelte`).
//!
//! Native packages are attached to the same GitHub releases as the Electron app, named
//! `korero-gpui…`. The client asks GitHub for the latest release, compares versions, and opens
//! the package that matches this installation in the browser. Nothing is installed in-app.

use crate::i18n::{t, t_with};
use std::io::Read;
use std::time::Duration;

use gpui::Context;
use serde::Deserialize;

use crate::app::{KoreroApp, Modal};
use crate::state::runtime::run;

/// This build's version: the release tag's in packaged builds (`KORERO_VERSION`, set by CI),
/// otherwise the crate's.
pub const VERSION: &str = match option_env!("KORERO_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

const LATEST_RELEASE: &str = "https://api.github.com/repos/WardPearce/korero/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/WardPearce/korero/releases/latest";
/// GitHub's release JSON with a few hundred assets stays well below this.
const MAX_RESPONSE: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    Current,
    /// A newer version, and the page to download it from.
    Available { version: String, url: String },
    Failed(String),
}

impl Default for Status {
    fn default() -> Self {
        Status::Idle
    }
}

#[derive(Default)]
pub struct UpdateUi {
    pub status: Status,
    /// The automatic check runs once per launch.
    checked_at_launch: bool,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// How this copy was installed, which decides the package to offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Package {
    AppImage,
    Deb,
    Rpm,
    WindowsInstaller,
    WindowsZip,
    /// No native package for this platform: link to the release page.
    Other,
}

impl Package {
    fn current() -> Package {
        if cfg!(windows) {
            // The installer puts the app under Program Files; anything else is the portable zip.
            let installed = std::env::current_exe().ok().zip(std::env::var_os("ProgramFiles"))
                .is_some_and(|(exe, programs)| exe.starts_with(programs));
            return if installed { Package::WindowsInstaller } else { Package::WindowsZip };
        }
        if cfg!(target_os = "linux") {
            if std::env::var_os("APPIMAGE").is_some() {
                return Package::AppImage;
            }
            return if std::path::Path::new("/etc/debian_version").exists() { Package::Deb } else { Package::Rpm };
        }
        Package::Other
    }

    fn matches(self, name: &str) -> bool {
        name.starts_with("korero-gpui") && match self {
            Package::AppImage => name.ends_with(".AppImage"),
            Package::Deb => name.ends_with(".deb"),
            Package::Rpm => name.ends_with(".rpm"),
            Package::WindowsInstaller => name.ends_with("-windows-x64.exe"),
            Package::WindowsZip => name.ends_with("-windows-x64.zip"),
            Package::Other => false,
        }
    }
}

/// Parses `v1.2.3` or `1.2.3-beta.1`.
fn parse(version: &str) -> Option<semver::Version> {
    semver::Version::parse(version.trim().trim_start_matches('v')).ok()
}

/// What a release means for this build: `None` when it's not newer.
fn evaluate(release: &Release, current: &str, package: Package) -> Result<Option<(String, String)>, String> {
    let latest = parse(&release.tag_name).ok_or_else(|| t_with("native.update.latestReleaseHasUnexpectedVersion", &[("tagName", &release.tag_name)]))?;
    let current = parse(current).ok_or_else(|| t_with("native.update.thisBuildHasUnexpectedVersion", &[("current", &current)]))?;
    if latest <= current {
        return Ok(None);
    }
    let url = release.assets.iter().find(|asset| package.matches(&asset.name))
        .map(|asset| asset.browser_download_url.clone())
        .unwrap_or_else(|| release.html_url.clone());
    Ok(Some((latest.to_string(), url)))
}

fn fetch_latest() -> Result<Release, String> {
    let response = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        // GitHub's API rejects requests without a User-Agent.
        .user_agent(concat!("Korero.chat-native/", env!("CARGO_PKG_VERSION")))
        .build()
        .get(LATEST_RELEASE)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| match error {
            ureq::Error::Status(404, _) => t("native.update.noReleaseHasBeenPublished").to_owned(),
            ureq::Error::Status(code, _) => t_with("native.update.githubAnsweredWithStatus", &[("code", &code)]),
            ureq::Error::Transport(_) => t("native.update.couldntReachGithub").to_owned(),
        })?;
    let mut body = String::new();
    response.into_reader().take(MAX_RESPONSE).read_to_string(&mut body).map_err(|_| t("native.update.couldntReadGithubsAnswer").to_owned())?;
    serde_json::from_str(&body).map_err(|_| t("native.update.githubsAnswerWasntRelease").to_owned())
}

impl KoreroApp {
    /// Asks GitHub for the latest release. A newer one found by the launch check opens the
    /// update prompt; one found from the Update page only updates the page.
    pub fn check_for_updates(&mut self, prompt: bool, cx: &mut Context<Self>) {
        if self.update.status == Status::Checking {
            return;
        }
        self.update.status = Status::Checking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = run(async {
                tokio::task::spawn_blocking(|| fetch_latest().and_then(|release| evaluate(&release, VERSION, Package::current())))
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result)
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                app.update.status = match result {
                    Ok(None) => Status::Current,
                    Ok(Some((version, url))) => Status::Available { version, url },
                    Err(error) => Status::Failed(error),
                };
                if prompt && matches!(app.update.status, Status::Available { .. }) && app.modal.is_none() {
                    app.modal = Some(Modal::UpdatePrompt);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The once-per-launch check, when automatic checks are on.
    pub fn check_for_updates_at_launch(&mut self, cx: &mut Context<Self>) {
        if self.live.is_none() || !self.prefs.check_updates || self.update.checked_at_launch {
            return;
        }
        self.update.checked_at_launch = true;
        self.check_for_updates(true, cx);
    }

    /// Opens the newer version's download, or the releases page.
    pub fn open_update_download(&mut self, cx: &mut Context<Self>) {
        let url = match &self.update.status {
            Status::Available { url, .. } => url.clone(),
            _ => RELEASES_PAGE.to_owned(),
        };
        cx.open_url(&url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, assets: &[&str]) -> Release {
        Release {
            tag_name: tag.into(),
            html_url: format!("https://github.com/WardPearce/korero/releases/tag/{tag}"),
            assets: assets.iter().map(|name| Asset { name: (*name).into(), browser_download_url: format!("https://example.test/{name}") }).collect(),
        }
    }

    const ASSETS: &[&str] = &[
        "Korero.chat-linux-x86_64.AppImage",
        "Korero.chat-win-x64.exe",
        "korero-gpui-0.2.0-x86_64.AppImage",
        "korero-gpui_0.2.0_amd64.deb",
        "korero-gpui-0.2.0.x86_64.rpm",
        "korero-gpui-0.2.0-windows-x64.exe",
        "korero-gpui-0.2.0-windows-x64.zip",
    ];

    #[test]
    fn offers_the_native_package_for_this_installation() {
        let latest = release("v0.2.0", ASSETS);
        let url = |package| evaluate(&latest, "0.1.35", package).unwrap().unwrap().1;
        assert_eq!(url(Package::AppImage), "https://example.test/korero-gpui-0.2.0-x86_64.AppImage");
        assert_eq!(url(Package::Deb), "https://example.test/korero-gpui_0.2.0_amd64.deb");
        assert_eq!(url(Package::Rpm), "https://example.test/korero-gpui-0.2.0.x86_64.rpm");
        assert_eq!(url(Package::WindowsInstaller), "https://example.test/korero-gpui-0.2.0-windows-x64.exe");
        assert_eq!(url(Package::WindowsZip), "https://example.test/korero-gpui-0.2.0-windows-x64.zip");
        assert_eq!(url(Package::Other), latest.html_url);
    }

    #[test]
    fn compares_versions() {
        let latest = release("v0.2.0", ASSETS);
        assert_eq!(evaluate(&latest, "0.2.0", Package::Deb).unwrap(), None);
        assert_eq!(evaluate(&latest, "0.3.0-beta.1", Package::Deb).unwrap(), None);
        assert!(evaluate(&latest, "0.2.0-dev.42", Package::Deb).unwrap().is_some(), "a dev build precedes its release");
        assert!(evaluate(&release("nightly", ASSETS), "0.1.0", Package::Deb).is_err());
    }

    #[test]
    fn falls_back_to_the_release_page_without_native_packages() {
        let latest = release("v0.2.0", &["Korero.chat-win-x64.exe"]);
        assert_eq!(evaluate(&latest, "0.1.0", Package::WindowsInstaller).unwrap().unwrap().1, latest.html_url);
    }
}
