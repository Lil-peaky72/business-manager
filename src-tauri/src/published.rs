//! Reads what the vendor published, for the phone app. Windows reads its own
//! signed file through the updater; on a phone Android checks the signature.

/// The version and the address of the phone app in the newest release, if it is
/// newer than `current`. The address must be in the vendor's own repository.
pub fn newer_phone_app(release: &[u8], current: &str, home: &str) -> Option<(String, String)> {
    let release: serde_json::Value = serde_json::from_slice(release).ok()?;
    let version = release["tag_name"].as_str()?.trim_start_matches('v');
    if numbers(version)? <= numbers(current)? {
        return None;
    }
    let address = release["assets"]
        .as_array()?
        .iter()
        .filter_map(|file| file["browser_download_url"].as_str())
        .find(|address| address.starts_with(home) && address.ends_with(".apk"))?;
    Some((version.to_owned(), address.to_owned()))
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.splitn(3, '.').map(str::parse);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(a)), Some(Ok(b)), Some(Ok(c))) => Some([a, b, c]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "https://github.com/vendor/app/";

    fn release(version: &str, files: &[&str]) -> Vec<u8> {
        let assets: Vec<_> = files
            .iter()
            .map(|file| serde_json::json!({ "browser_download_url": file }))
            .collect();
        serde_json::json!({ "tag_name": version, "assets": assets })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn finds_only_a_newer_phone_app_from_the_vendor() {
        let apk = "https://github.com/vendor/app/releases/download/v0.10.0/app.apk";
        let exe = "https://github.com/vendor/app/releases/download/v0.10.0/setup.exe";
        let found = |version, files: &[&str], current| {
            newer_phone_app(&release(version, files), current, HOME)
        };
        assert_eq!(
            found("v0.10.0", &[exe, apk], "0.9.4"),
            Some(("0.10.0".to_owned(), apk.to_owned()))
        );
        assert_eq!(found("v0.10.0", &[exe, apk], "0.10.0"), None, "the same");
        assert_eq!(found("v0.10.0", &[exe, apk], "0.11.0"), None, "older");
        assert_eq!(found("v0.10.0", &[exe], "0.9.4"), None, "Windows only");
        let elsewhere = "https://example.com/vendor/app/app.apk";
        assert_eq!(found("v0.10.0", &[elsewhere], "0.9.4"), None, "not his");
        assert_eq!(found("soon", &[apk], "0.9.4"), None, "no version");
        assert_eq!(newer_phone_app(b"<html>", "0.9.4", HOME), None);
    }
}
