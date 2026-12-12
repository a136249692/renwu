use serde::Deserialize;
use std::sync::mpsc::{self, Receiver};

const LATEST_URL: &str = "https://github.com/a136249692/renwu/releases/latest/download/latest.json";
const RELEASES_URL: &str = "https://github.com/a136249692/renwu/releases/latest";
const UPDATE_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEI2RTdENDAxM0UxQkJGNDYKUldSR3Z4cytBZFRudHF6K1VsWGlIRy9lMGV0VjQxVDgzR2NvRG1Ramxwdi8rRnBrNXFNaXRGMnoK";

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub download_url: Option<String>,
    pub signature: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LatestManifest {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    platforms: std::collections::HashMap<String, Platform>,
}

#[derive(Debug, Deserialize)]
struct Platform {
    url: String,
    signature: String,
}

pub struct UpdateState {
    pub visible: bool,
    pub checking: bool,
    pub downloading: bool,
    pub status: String,
    pub info: Option<UpdateInfo>,
    check_rx: Option<Receiver<Result<Option<UpdateInfo>, String>>>,
    download_rx: Option<Receiver<Result<std::path::PathBuf, String>>>,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            visible: false,
            checking: false,
            downloading: false,
            status: String::new(),
            info: None,
            check_rx: None,
            download_rx: None,
        }
    }
}

impl UpdateState {
    pub fn check(&mut self, current: &str, silent: bool) {
        if self.checking {
            if !silent {
                self.visible = true;
            }
            return;
        }
        self.checking = true;
        self.status.clear();
        let current = current.to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(fetch_latest(&current));
        });
        self.check_rx = Some(rx);
        if !silent {
            self.visible = true;
        }
    }

    pub fn poll(&mut self) {
        if let Some(rx) = &self.check_rx {
            if let Ok(result) = rx.try_recv() {
                self.checking = false;
                self.check_rx = None;
                match result {
                    Ok(Some(info)) => {
                        self.status.clear();
                        self.visible = true;
                        self.info = Some(info);
                    }
                    Ok(None) => {
                        self.status = "已是最新版本".into();
                        self.info = None;
                    }
                    Err(e) => {
                        self.status = format!("检查更新失败：{e}");
                        self.info = None;
                    }
                }
            }
        }
        if let Some(rx) = &self.download_rx {
            if let Ok(result) = rx.try_recv() {
                self.downloading = false;
                self.download_rx = None;
                match result {
                    Ok(path) => {
                        self.status = "安装包已下载，正在打开…".into();
                        if let Err(e) = open::that(&path) {
                            self.status =
                                format!("安装包位于 {}，请手动打开（{e}）", path.display());
                        }
                    }
                    Err(e) => self.status = format!("下载失败：{e}"),
                }
            }
        }
    }

    pub fn download(&mut self) {
        if self.downloading {
            return;
        }
        let Some(info) = &self.info else {
            return;
        };
        let Some(url) = info.download_url.clone() else {
            let _ = open::that(RELEASES_URL);
            return;
        };
        let Some(signature) = info.signature.clone() else {
            self.status = "更新包缺少签名，已阻止自动安装".into();
            return;
        };
        self.downloading = true;
        self.status = "正在下载安装包并校验签名…".into();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(download_file(&url, &signature));
        });
        self.download_rx = Some(rx);
    }
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .try_proxy_from_env(true)
        .timeout(std::time::Duration::from_secs(30))
        .build()
}

fn fetch_latest(current: &str) -> Result<Option<UpdateInfo>, String> {
    let manifest: LatestManifest = http_agent()
        .get(LATEST_URL)
        .set("User-Agent", "glass-canvas-native")
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    if compare_versions(&manifest.version, current) != std::cmp::Ordering::Greater {
        return Ok(None);
    }
    let key = if cfg!(windows) {
        "windows-x86_64"
    } else if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    };
    Ok(Some(UpdateInfo {
        version: manifest.version,
        notes: if manifest.notes.is_empty() {
            manifest.body
        } else {
            manifest.notes
        },
        download_url: manifest.platforms.get(key).map(|p| p.url.clone()),
        signature: manifest.platforms.get(key).map(|p| p.signature.clone()),
    }))
}

fn download_file(url: &str, signature: &str) -> Result<std::path::PathBuf, String> {
    let response = http_agent()
        .get(url)
        .set("User-Agent", "glass-canvas-native")
        .call()
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut response.into_reader(), &mut bytes)
        .map_err(|e| e.to_string())?;
    verify_download(&bytes, signature, UPDATE_PUBLIC_KEY)?;
    let name = url.rsplit('/').next().unwrap_or("glass-canvas-update.bin");
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

fn decode_manifest_text(value: &str) -> Result<String, String> {
    use base64::Engine;
    let mut text = value.trim().to_string();
    // Tauri 清单里的签名字段是 minisign 文本的 base64；历史清单里出现过二次编码，
    // 这里逐层解开（最多 3 层），避免因此拒绝合法更新。
    for _ in 0..3 {
        if text.starts_with("untrusted comment:") {
            break;
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&text)
            .map_err(|e| e.to_string())?;
        text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    }
    if !text.starts_with("untrusted comment:") {
        return Err("更新签名格式无效".into());
    }
    Ok(text.trim().to_string())
}

fn verify_download(data: &[u8], signature: &str, encoded_public_key: &str) -> Result<(), String> {
    use minisign_verify::{PublicKey, Signature};
    let key_file = if encoded_public_key.trim().starts_with("RW") {
        encoded_public_key.trim().to_string()
    } else {
        decode_manifest_text(encoded_public_key)?
    };
    let key_base64 = key_file
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))
        .ok_or("更新公钥格式无效")?;
    let public_key =
        PublicKey::from_base64(key_base64).map_err(|e| format!("更新公钥无效: {e}"))?;
    let signature_text = decode_manifest_text(signature)?;
    let signature = Signature::decode(&signature_text).map_err(|e| format!("更新签名无效: {e}"))?;
    public_key
        .verify(data, &signature, false)
        .map_err(|e| format!("更新签名校验失败，已阻止安装: {e}"))
}

pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches(['v', 'V'])
            .split(['.', '-', '+'])
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    };
    let mut av = parse(a);
    let mut bv = parse(b);
    let len = av.len().max(bv.len());
    av.resize(len, 0);
    bv.resize(len, 0);
    av.cmp(&bv)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn semantic_version_comparison() {
        assert!(compare_versions("v1.0.41", "1.0.40").is_gt());
        assert!(compare_versions("1.0.41", "v1.0.41").is_eq());
        assert!(compare_versions("1.10.0", "1.9.9").is_gt());
        assert!(compare_versions("1.0.0-beta", "1.0.0").is_eq());
    }

    #[test]
    fn minisign_rejects_tampered_update() {
        let key = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        let signature = "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1633700835\tfile:test\tprehashed\nwLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==";
        assert!(verify_download(b"test", signature, key).is_ok());
        assert!(verify_download(b"tampered", signature, key).is_err());

        use base64::Engine;
        let encoded_key = base64::engine::general_purpose::STANDARD
            .encode(format!("untrusted comment: minisign public key\n{key}\n"));
        let encoded_signature = base64::engine::general_purpose::STANDARD.encode(signature);
        assert!(verify_download(b"test", signature, &encoded_key).is_ok());
        assert!(verify_download(b"test", &encoded_signature, key).is_ok());
        // 历史清单里签名被多包了一层 base64，也应能识别。
        let double_encoded = base64::engine::general_purpose::STANDARD.encode(&encoded_signature);
        assert!(verify_download(b"test", &double_encoded, key).is_ok());
    }

    #[test]
    fn manual_check_reveals_an_already_running_automatic_check() {
        let mut update = UpdateState::default();
        update.checking = true;
        update.check("1.0.0", false);
        assert!(update.visible);
        assert!(update.checking);
        assert!(update.check_rx.is_none());
    }

    #[test]
    fn unsigned_update_is_blocked_before_download() {
        let mut update = UpdateState::default();
        update.info = Some(UpdateInfo {
            version: "9.9.9".into(),
            notes: String::new(),
            download_url: Some("https://example.invalid/update.exe".into()),
            signature: None,
        });
        update.download();
        assert!(!update.downloading);
        assert!(update.download_rx.is_none());
        assert_eq!(update.status, "更新包缺少签名，已阻止自动安装");
    }
}
