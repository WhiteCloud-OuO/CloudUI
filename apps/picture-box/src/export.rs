//! 导出当前效果图：系统保存对话框 + 后台 PNG / JPEG / BMP 编码。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use cloud_ui_render::Pixmap;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM};
use windows::Win32::UI::Controls::Dialogs::{
    GetSaveFileNameW, OFN_EX_NONE, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::core::{PCWSTR, PWSTR};

/// 导出格式；由保存对话框的过滤器或用户输入的扩展名决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExportFormat {
    Png,
    Jpeg,
    Bmp,
}

impl ExportFormat {
    fn from_filter(index: u32) -> Self {
        match index {
            2 => Self::Jpeg,
            3 => Self::Bmp,
            _ => Self::Png,
        }
    }

    fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "bmp" => Some(Self::Bmp),
            _ => None,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Bmp => "bmp",
        }
    }
}

/// 弹出系统保存对话框；返回 `None` 表示取消。
pub(crate) fn choose_save_path(
    hwnd: HWND,
    default_name: &str,
    initial_dir: Option<&Path>,
) -> Result<Option<(PathBuf, ExportFormat)>, String> {
    let mut file_buffer = vec![0u16; 4096];
    let name: Vec<u16> = default_name.encode_utf16().collect();
    let name_len = name.len().min(file_buffer.len() - 1);
    file_buffer[..name_len].copy_from_slice(&name[..name_len]);

    let filter_text = "PNG 图片\0*.png\0JPEG 图片\0*.jpg;*.jpeg\0BMP 图片\0*.bmp\0";
    let mut filter: Vec<u16> = filter_text.encode_utf16().collect();
    filter.push(0);
    let title = wide("导出图片");
    let initial = initial_dir.map(|path| wide(&path.to_string_lossy()));

    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        hInstance: HINSTANCE::default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrCustomFilter: PWSTR::null(),
        nMaxCustFilter: 0,
        nFilterIndex: 1,
        lpstrFile: PWSTR(file_buffer.as_mut_ptr()),
        nMaxFile: file_buffer.len() as u32,
        lpstrFileTitle: PWSTR::null(),
        nMaxFileTitle: 0,
        lpstrInitialDir: initial
            .as_ref()
            .map_or(PCWSTR::null(), |dir| PCWSTR(dir.as_ptr())),
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: PCWSTR::null(),
        lCustData: LPARAM(0),
        lpfnHook: None,
        lpTemplateName: PCWSTR::null(),
        pvReserved: std::ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: OFN_EX_NONE,
    };

    if !unsafe { GetSaveFileNameW(&mut dialog) }.as_bool() {
        return Ok(None);
    }

    let length = file_buffer
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(file_buffer.len());
    let text = String::from_utf16_lossy(&file_buffer[..length]);
    if text.is_empty() {
        return Ok(None);
    }
    let mut path = PathBuf::from(text);
    let format = match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) => ExportFormat::from_extension(extension)
            .ok_or_else(|| format!("导出只支持 PNG / JPEG / BMP，读到的扩展名是 .{extension}"))?,
        None => {
            let format = ExportFormat::from_filter(dialog.nFilterIndex);
            path.set_extension(format.extension());
            format
        }
    };
    Ok(Some((path, format)))
}

/// 一次导出请求。
pub(crate) struct ExportRequest {
    pub(crate) image: Arc<Pixmap>,
    pub(crate) path: PathBuf,
    pub(crate) format: ExportFormat,
}

/// 单线程导出 worker；编码大图时不阻塞 UI。
pub(crate) struct ExportWorker {
    requests: Sender<ExportRequest>,
    results: Receiver<(PathBuf, Result<(), String>)>,
}

impl ExportWorker {
    pub(crate) fn new() -> Self {
        let (request_tx, request_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("picture-box-export".to_owned())
            .spawn(move || worker_loop(request_rx, result_tx))
            .expect("启动图片导出线程");
        Self {
            requests: request_tx,
            results: result_rx,
        }
    }

    pub(crate) fn request(&self, request: ExportRequest) {
        let _ = self.requests.send(request);
    }

    pub(crate) fn try_result(&self) -> Option<(PathBuf, Result<(), String>)> {
        self.results.try_recv().ok()
    }
}

fn worker_loop(requests: Receiver<ExportRequest>, results: Sender<(PathBuf, Result<(), String>)>) {
    while let Ok(request) = requests.recv() {
        let result = save(&request.image, &request.path, request.format);
        if results.send((request.path, result)).is_err() {
            break;
        }
    }
}

fn save(image: &Pixmap, path: &Path, format: ExportFormat) -> Result<(), String> {
    let (width, height) = (image.width(), image.height());
    let mut rgba = image.data().to_vec();
    unpremultiply(&mut rgba);

    let result = match format {
        ExportFormat::Png => image::save_buffer_with_format(
            path,
            &rgba,
            width,
            height,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        ),
        ExportFormat::Jpeg | ExportFormat::Bmp => {
            let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
            for pixel in rgba.chunks_exact(4) {
                rgb.extend_from_slice(&pixel[..3]);
            }
            let image_format = if format == ExportFormat::Jpeg {
                image::ImageFormat::Jpeg
            } else {
                image::ImageFormat::Bmp
            };
            image::save_buffer_with_format(
                path,
                &rgb,
                width,
                height,
                image::ColorType::Rgb8,
                image_format,
            )
        }
    };
    result.map_err(|error| error.to_string())
}

/// tiny-skia 的预乘 RGBA → 直通 RGBA，供编码器使用。
fn unpremultiply(data: &mut [u8]) {
    for pixel in data.chunks_exact_mut(4) {
        let alpha = pixel[3];
        if alpha == 0 {
            pixel[..3].fill(0);
            continue;
        }
        for channel in &mut pixel[..3] {
            let value = (u32::from(*channel) * 255 + u32::from(alpha) / 2) / u32::from(alpha);
            *channel = value.min(255) as u8;
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pixmap() -> Pixmap {
        let mut pixmap = Pixmap::new(2, 2).expect("pixmap");
        pixmap.data_mut().copy_from_slice(&[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ]);
        pixmap
    }

    #[test]
    fn saves_png_jpeg_and_bmp() {
        let directory =
            std::env::temp_dir().join(format!("picture-box-export-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("临时目录");
        let image = sample_pixmap();
        for (format, name) in [
            (ExportFormat::Png, "sample.png"),
            (ExportFormat::Jpeg, "sample.jpg"),
            (ExportFormat::Bmp, "sample.bmp"),
        ] {
            let path = directory.join(name);
            save(&image, &path, format).expect("保存");
            let length = std::fs::metadata(&path).expect("文件").len();
            assert!(length > 0, "{name} 应该非空");
            let _ = std::fs::remove_file(&path);
        }
        let _ = std::fs::remove_dir(&directory);
    }
}
