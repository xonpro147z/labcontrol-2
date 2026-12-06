//! Danh sách trắng web: chỉ cho mở các trang giáo viên cho phép, bằng chính sách quản lý (enterprise policy)
//! của Chrome, Edge, Brave, Chromium và Firefox. Helper (root / SYSTEM) ghi chính sách; `allow` trống thì gỡ.
//!
//! Chrome/Edge/Brave áp dụng gần như ngay; Firefox chỉ đọc khi mở lại (Agent đóng trình duyệt khi danh sách đổi).

use anyhow::Result;
use serde_json::{json, Value};

/// "scratch.mit.edu" (khớp cả tên miền con) cho họ Chrome; mẫu tương ứng cho Firefox
fn firefox_patterns(allow: &[String]) -> Vec<String> {
    allow.iter().flat_map(|d| [format!("*://{d}/*"), format!("*://*.{d}/*")]).collect()
}

#[cfg(not(windows))]
const CHROMIUM_DIRS: [&str; 5] = [
    "/etc/opt/chrome/policies/managed",
    "/etc/chromium/policies/managed",
    "/etc/chromium-browser/policies/managed",
    "/etc/brave/policies/managed",
    "/etc/opt/edge/policies/managed",
];
#[cfg(not(windows))]
const FIREFOX_POLICIES: &str = "/etc/firefox/policies/policies.json";

/// Chỉ giữ tên miền hợp lệ (bỏ http://, đường dẫn...)
fn clean(allow: &[String]) -> Vec<String> {
    allow.iter()
        .map(|d| d.trim().trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or("").to_lowercase())
        .map(|d| d.trim_start_matches("www.").to_string())
        .filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .collect()
}

pub fn apply(allow: &[String]) -> Result<()> {
    write(&clean(allow))
}

#[cfg(not(windows))]
fn write(allow: &[String]) -> Result<()> {
    for d in CHROMIUM_DIRS {
        let p = std::path::Path::new(d).join("labcontrol.json");
        if allow.is_empty() {
            let _ = std::fs::remove_file(&p);
        } else {
            std::fs::create_dir_all(d)?;
            std::fs::write(&p, serde_json::to_vec_pretty(&json!({"URLBlocklist": ["*"], "URLAllowlist": allow}))?)?;
        }
    }
    // Firefox: gộp vào policies.json sẵn có (chỉ đụng tới mục WebsiteFilter)
    let p = std::path::Path::new(FIREFOX_POLICIES);
    let mut v: Value = std::fs::read(p).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_else(|| json!({"policies": {}}));
    if !v["policies"].is_object() {
        v["policies"] = json!({});
    }
    let pol = v["policies"].as_object_mut().unwrap();
    if allow.is_empty() {
        if pol.remove("WebsiteFilter").is_none() {
            return Ok(());
        }
    } else {
        pol.insert("WebsiteFilter".into(), json!({"Block": ["<all_urls>"], "Exceptions": firefox_patterns(allow)}));
    }
    std::fs::create_dir_all(p.parent().unwrap())?;
    std::fs::write(p, serde_json::to_vec_pretty(&v)?)?;
    Ok(())
}

#[cfg(windows)]
fn write(allow: &[String]) -> Result<()> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let set_list = |path: &str, items: &[String]| -> Result<()> {
        let _ = hklm.delete_subkey_all(path);
        if !items.is_empty() {
            let (k, _) = hklm.create_subkey(path)?;
            for (i, it) in items.iter().enumerate() {
                k.set_value((i + 1).to_string(), it)?;
            }
        }
        Ok(())
    };
    let block: Vec<String> = if allow.is_empty() { vec![] } else { vec!["*".into()] };
    for base in [r"SOFTWARE\Policies\Google\Chrome", r"SOFTWARE\Policies\Microsoft\Edge", r"SOFTWARE\Policies\BraveSoftware\Brave",
                 r"SOFTWARE\Policies\Chromium"] {
        set_list(&format!(r"{base}\URLBlocklist"), &block)?;
        set_list(&format!(r"{base}\URLAllowlist"), allow)?;
    }
    let ff_block: Vec<String> = if allow.is_empty() { vec![] } else { vec!["<all_urls>".into()] };
    set_list(r"SOFTWARE\Policies\Mozilla\Firefox\WebsiteFilter\Block", &ff_block)?;
    set_list(r"SOFTWARE\Policies\Mozilla\Firefox\WebsiteFilter\Exceptions", &firefox_patterns(allow))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn firefox_patterns_cover_subdomains() {
        let p = super::firefox_patterns(&["scratch.mit.edu".into()]);
        assert_eq!(p, vec!["*://scratch.mit.edu/*", "*://*.scratch.mit.edu/*"]);
        assert_eq!(super::clean(&["https://www.Scratch.mit.edu/projects".into(), "a b".into()]), vec!["scratch.mit.edu"]);
    }
}
