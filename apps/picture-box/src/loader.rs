//! 图片加载：本地文件 / http(s) 下载后解码，结果通过通道送回 UI 线程。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use cloud_ui_render::{Pixmap, decode_image};

/// 单张图片的字节上限（读取与下载共用）。
const MAX_IMAGE_BYTES: u64 = 128 * 1024 * 1024;

/// 目标格式里已经接入解码器的扩展名（`image` crate 实际启用的格式）。
const SUPPORTED: &[&str] = &[
    "bmp", "png", "jpg", "jpeg", "webp", "ico", "gif", "apng", "tiff", "tif", "heic", "heif",
];

/// 一次加载的输入。
#[derive(Debug, Clone)]
pub(crate) enum Target {
    Local(PathBuf),
    Remote(String),
}

impl Target {
    /// 按 URI 形态区分本地路径与在线地址。
    pub(crate) fn from_uri(uri: &str) -> Self {
        let uri = uri.trim();
        if uri.starts_with("http://") || uri.starts_with("https://") {
            return Self::Remote(uri.to_owned());
        }
        let path = uri.strip_prefix("file://").unwrap_or(uri);
        Self::Local(PathBuf::from(path.trim_start_matches('/')))
    }
}

/// 解码完成的一张图。
pub(crate) struct Loaded {
    pub(crate) image: Arc<Pixmap>,
    pub(crate) label: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) format: String,
}

/// 在后台线程加载并解码；结果带请求 id 回传，便于丢弃过期请求。
pub(crate) fn spawn(id: u64, target: Target, tx: Sender<(u64, Result<Loaded, String>)>) {
    std::thread::spawn(move || {
        let result = load(target);
        let _ = tx.send((id, result));
    });
}

fn load(target: Target) -> Result<Loaded, String> {
    match target {
        Target::Local(path) => {
            let extension = extension_of(&path.to_string_lossy());
            ensure_supported(extension.as_deref())?;
            let metadata = fs::metadata(&path)
                .map_err(|error| format!("读取 {} 失败：{error}", path.display()))?;
            if metadata.len() > MAX_IMAGE_BYTES {
                return Err(format!(
                    "图片超过 {} MB 上限",
                    MAX_IMAGE_BYTES / 1024 / 1024
                ));
            }
            let bytes = fs::read(&path)
                .map_err(|error| format!("读取 {} 失败：{error}", path.display()))?;
            let label = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            decode(bytes, label, extension)
        }
        Target::Remote(url) => {
            let extension = extension_of(&url);
            ensure_supported(extension.as_deref())?;
            let bytes = crate::fetch::download(&url)?;
            let label = url
                .rsplit('/')
                .next()
                .filter(|name| !name.is_empty())
                .unwrap_or(&url)
                .to_owned();
            decode(bytes, label, extension)
        }
    }
}

fn decode(bytes: Vec<u8>, label: String, extension: Option<String>) -> Result<Loaded, String> {
    let image = decode_image(&bytes).map_err(|error| format!("解码失败：{error}"))?;
    let (width, height) = (image.width(), image.height());
    Ok(Loaded {
        image: Arc::new(image),
        label,
        width,
        height,
        format: extension
            .unwrap_or_else(|| "image".to_owned())
            .to_ascii_uppercase(),
    })
}

/// 从路径 / URL 里取小写扩展名；URL 的查询串与片段不参与判断。
pub(crate) fn extension_of(uri: &str) -> Option<String> {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let (_, extension) = name.rsplit_once('.')?;
    (!extension.is_empty()).then(|| extension.to_ascii_lowercase())
}

fn ensure_supported(extension: Option<&str>) -> Result<(), String> {
    let Some(extension) = extension else {
        // 没有扩展名时交给解码器按内容嗅探。
        return Ok(());
    };
    if !SUPPORTED.contains(&extension) {
        return Err(format!("不支持的图片格式：{extension}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_local_and_remote_targets() {
        assert!(matches!(
            Target::from_uri("https://example.com/a.png"),
            Target::Remote(_)
        ));
        assert!(matches!(
            Target::from_uri("C:\\images\\a.png"),
            Target::Local(_)
        ));
        assert!(matches!(
            Target::from_uri("file:///C:/images/a.png"),
            Target::Local(_)
        ));
    }

    #[test]
    fn extension_ignores_query_and_fragment() {
        assert_eq!(
            extension_of("https://example.com/a.PNG?x=1"),
            Some("png".to_owned())
        );
        assert_eq!(
            extension_of("C:\\images\\a.jpeg#frag"),
            Some("jpeg".to_owned())
        );
        assert_eq!(extension_of("https://example.com/image"), None);
    }

    #[test]
    fn rejects_unlisted_formats() {
        assert!(ensure_supported(Some("psd")).is_err());
        assert!(ensure_supported(Some("raw")).is_err());
        assert!(ensure_supported(Some("heic")).is_ok());
        assert!(ensure_supported(Some("png")).is_ok());
    }
}
