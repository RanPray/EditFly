//! Checks GitHub Releases for a newer EditFly. No release yet means "up to date".

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const API: &str = "https://api.github.com/repos/RanPray/EditFly/releases/latest";

/// A newer release: (version without the leading "v", release page).
pub type Found = Option<(String, String)>;

fn parts(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches(['v', 'V']).split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect()
}

/// True when `latest` is a higher x.y.z than `current`.
pub fn newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (parts(latest), parts(current));
    a.resize(3, 0);
    b.resize(3, 0);
    a > b
}

/// Reads the latest release from GitHub. Runs on a background thread.
pub fn check() -> Result<Found, String> {
    let (code, body) = get(API).ok_or("Tidak bisa memeriksa update")?;
    if code == 404 { return Ok(None); } // no release published yet
    if code != 200 { return Err("Tidak bisa memeriksa update".into()); }
    let j: serde_json::Value = serde_json::from_str(&body).map_err(|_| "Tidak bisa memeriksa update")?;
    let tag = j["tag_name"].as_str().unwrap_or("");
    let url = j["html_url"].as_str().unwrap_or("https://github.com/RanPray/EditFly/releases").to_string();
    Ok(newer(tag, VERSION).then(|| (tag.trim_start_matches(['v', 'V']).to_string(), url)))
}

#[cfg(target_os = "android")]
fn get(url: &str) -> Option<(i32, String)> { crate::android::http_get(url) }

/// Desktop: curl is enough for development builds.
#[cfg(not(target_os = "android"))]
fn get(url: &str) -> Option<(i32, String)> {
    let out = std::process::Command::new("curl").args(["-sL", "-m", "10", "-H", "Accept: application/vnd.github+json", "-w", "\n%{http_code}", url]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let (body, code) = s.rsplit_once('\n')?;
    Some((code.trim().parse().ok()?, body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::newer;
    #[test]
    fn compares_versions() {
        assert!(newer("v1.0.1", "1.0.0"));
        assert!(newer("1.1", "1.0.9"));
        assert!(newer("2.0.0", "1.9.9"));
        assert!(!newer("v1.0.0", "1.0.0"));
        assert!(!newer("0.9.9", "1.0.0"));
        assert!(!newer("", "1.0.0"));
    }
}
