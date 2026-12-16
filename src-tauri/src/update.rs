//! Update check: asks GitHub for Rekko's newest release, so the app can offer
//! to download it. Only Rekko's own release pages are ever handed back.

use serde::Serialize;

const LATEST: &str = "https://api.github.com/repos/toscani-tenekeu/rekko/releases/latest";
const RELEASES: &str = "https://github.com/toscani-tenekeu/rekko/releases/";

#[derive(Debug, Clone, Serialize)]
pub struct Latest {
    /// The release tag, like "v0.7.0".
    pub tag: String,
    /// The download (the .exe) or, without one, the release page.
    pub url: String,
}

/// Picks the release's download from GitHub's answer.
pub fn parse(body: &str) -> Result<Latest, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default().to_string();
    let exe = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["browser_download_url"].as_str())
        .find(|u| u.ends_with(".exe") && !u.contains("portable"));
    let page = v["html_url"].as_str();
    let url = [exe, page]
        .into_iter()
        .flatten()
        .find(|u| u.starts_with(RELEASES))
        .ok_or("GitHub gave no download for the newest release.")?
        .to_string();
    if tag.is_empty() {
        return Err("GitHub gave no version for the newest release.".into());
    }
    Ok(Latest { tag, url })
}

#[tauri::command]
pub async fn check_update() -> Result<Latest, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let body = ureq::get(LATEST)
            .set("Accept", "application/vnd.github+json")
            .set("User-Agent", "Rekko")
            .timeout(std::time::Duration::from_secs(10))
            .call()
            .map_err(|e| format!("Couldn't reach GitHub: {e}"))?
            .into_string()
            .map_err(|e| e.to_string())?;
        parse(&body)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_exe_of_the_release() {
        let body = r#"{"tag_name":"v0.7.0","html_url":"https://github.com/toscani-tenekeu/rekko/releases/tag/v0.7.0",
          "assets":[{"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.7.0/Rekko_0.7.0_x64_portable.zip"},
                    {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.7.0/Rekko_0.7.0_x64.exe"}]}"#;
        let l = parse(body).unwrap();
        assert_eq!(l.tag, "v0.7.0");
        assert!(l.url.ends_with("Rekko_0.7.0_x64.exe"));
    }

    #[test]
    fn picks_the_setup_exe_of_the_release() {
        let body = r#"{"tag_name":"v0.9.3","html_url":"https://github.com/toscani-tenekeu/rekko/releases/tag/v0.9.3",
          "assets":[{"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.9.3/Rekko_0.9.3_x64_Setup.exe"},
                    {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.9.3/Rekko_0.9.3_x64_portable.zip"}]}"#;
        assert!(parse(body).unwrap().url.ends_with("Rekko_0.9.3_x64_Setup.exe"));
    }

    #[test]
    fn never_hands_back_another_site() {
        let body = r#"{"tag_name":"v9","html_url":"https://example.com/x","assets":[{"browser_download_url":"https://example.com/a.exe"}]}"#;
        assert!(parse(body).is_err());
    }
}
