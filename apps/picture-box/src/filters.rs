//! 图片盒的像素效果：几何变换、颜色调整、模糊、马赛克与锐化。
//!
//! 所有效果都从原图重新生成，避免反复叠加导致失真；处理在后台线程完成，
//! UI 线程只负责提交最新一组参数和接收结果。

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use cloud_ui_render::{Pixmap, draw_image, flip_image, gray_image, rotate_image};

/// 形变后允许的最大像素数；与 HEIF 的 48M 上限一致，避免 300% 拉伸把 48MP
/// 原图放大到几亿像素。
pub(crate) const MAX_DEFORM_PIXELS: u64 = 48 * 1024 * 1024;

/// 导向滤波的正则化项；越大越平滑越少保留细节。
const SURFACE_EPSILON: f32 = 0.0025;

/// 一组像素效果参数；`rotation` / 翻转 / 去色 / 形变也在这里。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FilterSettings {
    pub(crate) rotation: u16,
    pub(crate) flip_h: bool,
    pub(crate) flip_v: bool,
    pub(crate) deform: (f32, f32),
    pub(crate) blur: f32,
    pub(crate) surface: f32,
    pub(crate) mosaic: u32,
    pub(crate) sharpen: f32,
    pub(crate) screen: f32,
    pub(crate) brightness: f32,
    pub(crate) contrast: f32,
    pub(crate) saturation: f32,
    pub(crate) hue: f32,
    pub(crate) gray: bool,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            rotation: 0,
            flip_h: false,
            flip_v: false,
            deform: (1.0, 1.0),
            blur: 0.0,
            surface: 0.0,
            mosaic: 1,
            sharpen: 0.0,
            screen: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            hue: 0.0,
            gray: false,
        }
    }
}

/// 一次效果请求；`original` 用 `Arc` 共享，克隆很便宜。
pub(crate) struct FilterRequest {
    pub(crate) revision: u64,
    pub(crate) original: Arc<Pixmap>,
    pub(crate) settings: FilterSettings,
}

/// 效果结果；`revision` 用来丢弃过期结果。
pub(crate) struct FilterResult {
    pub(crate) revision: u64,
    pub(crate) image: Arc<Pixmap>,
}

/// 单线程效果 worker；队列里只保留最新一组参数。
pub(crate) struct FilterWorker {
    requests: Sender<FilterRequest>,
    results: Receiver<FilterResult>,
}

impl FilterWorker {
    pub(crate) fn new() -> Self {
        let (request_tx, request_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("picture-box-filters".to_owned())
            .spawn(move || worker_loop(request_rx, result_tx))
            .expect("启动图片效果线程");
        Self {
            requests: request_tx,
            results: result_rx,
        }
    }

    pub(crate) fn request(&self, request: FilterRequest) {
        let _ = self.requests.send(request);
    }

    pub(crate) fn try_result(&self) -> Option<FilterResult> {
        self.results.try_recv().ok()
    }
}

fn worker_loop(requests: Receiver<FilterRequest>, results: Sender<FilterResult>) {
    while let Ok(mut request) = requests.recv() {
        // 处理期间用户可能又拖了几次滑轨；只做最新的一组。
        while let Ok(next) = requests.try_recv() {
            request = next;
        }
        let image = Arc::new(apply_pipeline(&request.original, request.settings));
        if results
            .send(FilterResult {
                revision: request.revision,
                image,
            })
            .is_err()
        {
            break;
        }
    }
}

/// 从原图生成一张效果图。
pub(crate) fn apply_pipeline(original: &Pixmap, settings: FilterSettings) -> Pixmap {
    let mut image = original.clone();
    if settings.rotation != 0
        && let Ok(rotated) = rotate_image(&image, settings.rotation)
    {
        image = rotated;
    }
    if settings.flip_h {
        image = flip_image(&image, true);
    }
    if settings.flip_v {
        image = flip_image(&image, false);
    }
    if settings.deform != (1.0, 1.0) {
        image = apply_deform(&image, settings.deform);
    }
    if settings.brightness != 0.0
        || settings.contrast != 0.0
        || settings.saturation != 0.0
        || settings.hue != 0.0
    {
        apply_color_adjust(&mut image, settings);
    }
    if settings.screen > 0.0 {
        apply_screen(&mut image, settings.screen);
    }
    if settings.gray {
        image = gray_image(&image);
    }
    if settings.mosaic > 1 {
        apply_mosaic(&mut image, settings.mosaic);
    }
    if settings.blur > 0.0 {
        apply_gaussian_blur(&mut image, settings.blur);
    }
    if settings.surface > 0.0 {
        apply_surface_blur(&mut image, settings.surface);
    }
    if settings.sharpen > 0.0 {
        apply_sharpen(&mut image, settings.sharpen);
    }
    image
}

/// 把横向 / 纵向形变真正烘进像素：双线性重采样到新尺寸。
fn apply_deform(image: &Pixmap, deform: (f32, f32)) -> Pixmap {
    let width = (image.width() as f32 * deform.0).round().max(1.0) as u32;
    let height = (image.height() as f32 * deform.1).round().max(1.0) as u32;
    if u64::from(width) * u64::from(height) > MAX_DEFORM_PIXELS {
        return image.clone();
    }
    let Some(mut target) = Pixmap::new(width, height) else {
        return image.clone();
    };
    draw_image(&mut target, image, 0.0, 0.0, width as f32, height as f32);
    target
}

/// 亮度 → 对比度 → 饱和度 → 色相；都在直通颜色上计算，再预乘回去。
fn apply_color_adjust(image: &mut Pixmap, settings: FilterSettings) {
    let brightness = settings.brightness * 2.55;
    let contrast = (100.0 + settings.contrast) / 100.0;
    let saturation = (100.0 + settings.saturation) / 100.0;
    let hue_shift = settings.hue / 360.0;
    for pixel in image.data_mut().chunks_exact_mut(4) {
        let alpha = pixel[3];
        if alpha == 0 {
            continue;
        }
        let alpha_f = f32::from(alpha);
        let mut red = f32::from(pixel[0]) * 255.0 / alpha_f;
        let mut green = f32::from(pixel[1]) * 255.0 / alpha_f;
        let mut blue = f32::from(pixel[2]) * 255.0 / alpha_f;

        red += brightness;
        green += brightness;
        blue += brightness;

        red = (red - 128.0) * contrast + 128.0;
        green = (green - 128.0) * contrast + 128.0;
        blue = (blue - 128.0) * contrast + 128.0;

        let luma = 0.299 * red + 0.587 * green + 0.114 * blue;
        red = luma + (red - luma) * saturation;
        green = luma + (green - luma) * saturation;
        blue = luma + (blue - luma) * saturation;

        if hue_shift != 0.0 {
            let (hue, saturation, value) = rgb_to_hsv(red, green, blue);
            let (new_red, new_green, new_blue) =
                hsv_to_rgb((hue + hue_shift).rem_euclid(1.0), saturation, value);
            red = new_red;
            green = new_green;
            blue = new_blue;
        }

        pixel[0] = premultiply(clamp_u8(red), alpha);
        pixel[1] = premultiply(clamp_u8(green), alpha);
        pixel[2] = premultiply(clamp_u8(blue), alpha);
    }
}

/// Photoshop 式滤色：与 50% 灰做 Screen，再按 `amount` 混合，用来提亮暗部。
fn apply_screen(image: &mut Pixmap, amount: f32) {
    let amount = (amount / 100.0).clamp(0.0, 1.0);
    for pixel in image.data_mut().chunks_exact_mut(4) {
        let alpha = pixel[3];
        if alpha == 0 {
            continue;
        }
        let alpha_f = f32::from(alpha);
        for channel in pixel.iter_mut().take(3) {
            let value = f32::from(*channel) * 255.0 / alpha_f;
            let screen = 255.0 - (255.0 - value) * (255.0 - 128.0) / 255.0;
            *channel = premultiply(clamp_u8(value + (screen - value) * amount), alpha);
        }
    }
}

/// 马赛克：每个块取块内平均色（预乘 RGBA 上平均）。
fn apply_mosaic(image: &mut Pixmap, block: u32) {
    let block = block.max(1) as usize;
    if block <= 1 {
        return;
    }
    let width = image.width() as usize;
    let height = image.height() as usize;
    let data = image.data_mut();
    for block_y in (0..height).step_by(block) {
        for block_x in (0..width).step_by(block) {
            let end_x = (block_x + block).min(width);
            let end_y = (block_y + block).min(height);
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for y in block_y..end_y {
                for x in block_x..end_x {
                    let index = (y * width + x) * 4;
                    for channel in 0..4 {
                        sum[channel] += u32::from(data[index + channel]);
                    }
                    count += 1;
                }
            }
            let average = [
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
                (sum[3] / count) as u8,
            ];
            for y in block_y..end_y {
                for x in block_x..end_x {
                    let index = (y * width + x) * 4;
                    data[index..index + 4].copy_from_slice(&average);
                }
            }
        }
    }
}

/// 三次盒式模糊近似高斯模糊；在预乘 RGBA 上做，透明边缘不会渗色。
fn apply_gaussian_blur(image: &mut Pixmap, radius: f32) {
    let radius = radius.round().max(1.0) as usize;
    let width = image.width() as usize;
    let height = image.height() as usize;
    if width == 0 || height == 0 {
        return;
    }
    let mut source = image.data().to_vec();
    let mut target = vec![0u8; source.len()];
    for _ in 0..3 {
        blur_horizontal(&source, &mut target, width, height, radius);
        blur_vertical(&target, &mut source, width, height, radius);
    }
    image.data_mut().copy_from_slice(&source);
}

/// 表面模糊：自导向滤波（guided filter），保留强边缘、平滑平坦区域。
fn apply_surface_blur(image: &mut Pixmap, radius: f32) {
    let radius = radius.round().max(1.0) as usize;
    let width = image.width() as usize;
    let height = image.height() as usize;
    if width == 0 || height == 0 {
        return;
    }
    unpremultiply_rgba(image.data_mut());
    guided_filter(image.data_mut(), width, height, radius);
    premultiply_rgba(image.data_mut());
}

/// 自导向滤波：用亮度做 guidance，逐通道求 a / b，再对 a / b 做盒式平均。
///
/// 需要 7 个 f32 缓冲；48MP 时约 1.3 GB 临时内存，所以必须在后台线程跑。
fn guided_filter(data: &mut [u8], width: usize, height: usize, radius: usize) {
    let pixels = width * height;
    let mut luma = vec![0.0f32; pixels];
    let mut mean_i = vec![0.0f32; pixels];
    let mut var_i = vec![0.0f32; pixels];
    let mut buffer_a = vec![0.0f32; pixels];
    let mut buffer_b = vec![0.0f32; pixels];
    let mut buffer_c = vec![0.0f32; pixels];
    let mut temporary = vec![0.0f32; pixels];

    for (index, value) in luma.iter_mut().enumerate() {
        *value = luma_of(&data[index * 4..index * 4 + 3]);
    }
    box_filter_f32(&luma, &mut mean_i, &mut temporary, width, height, radius);
    for (index, value) in buffer_a.iter_mut().enumerate() {
        *value = luma[index] * luma[index];
    }
    box_filter_f32(&buffer_a, &mut var_i, &mut temporary, width, height, radius);
    for index in 0..pixels {
        var_i[index] = (var_i[index] - mean_i[index] * mean_i[index]).max(0.0);
    }

    for channel in 0..3 {
        for index in 0..pixels {
            buffer_a[index] = f32::from(data[index * 4 + channel]) / 255.0;
        }
        box_filter_f32(
            &buffer_a,
            &mut buffer_b,
            &mut temporary,
            width,
            height,
            radius,
        );

        for index in 0..pixels {
            buffer_a[index] = luma[index] * f32::from(data[index * 4 + channel]) / 255.0;
        }
        box_filter_f32(
            &buffer_a,
            &mut buffer_c,
            &mut temporary,
            width,
            height,
            radius,
        );

        for index in 0..pixels {
            let a = (buffer_c[index] - mean_i[index] * buffer_b[index])
                / (var_i[index] + SURFACE_EPSILON);
            buffer_a[index] = a;
            buffer_b[index] -= a * mean_i[index];
        }
        box_filter_f32(
            &buffer_a,
            &mut buffer_c,
            &mut temporary,
            width,
            height,
            radius,
        );
        box_filter_f32(
            &buffer_b,
            &mut buffer_a,
            &mut temporary,
            width,
            height,
            radius,
        );

        for index in 0..pixels {
            let value = buffer_c[index] * luma[index] + buffer_a[index];
            data[index * 4 + channel] = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

fn luma_of(rgb: &[u8]) -> f32 {
    (0.299 * f32::from(rgb[0]) + 0.587 * f32::from(rgb[1]) + 0.114 * f32::from(rgb[2])) / 255.0
}

/// 预乘 RGBA → 直通 RGBA；alpha 为 0 时颜色归零。
fn unpremultiply_rgba(data: &mut [u8]) {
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

/// 直通 RGBA → 预乘 RGBA（四舍五入）。
fn premultiply_rgba(data: &mut [u8]) {
    for pixel in data.chunks_exact_mut(4) {
        let alpha = pixel[3];
        for channel in &mut pixel[..3] {
            *channel = premultiply(*channel, alpha);
        }
    }
}

fn box_filter_f32(
    source: &[f32],
    target: &mut [f32],
    temporary: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
) {
    box_horizontal_f32(source, temporary, width, height, radius);
    box_vertical_f32(temporary, target, width, height, radius);
}

fn box_horizontal_f32(
    source: &[f32],
    target: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
) {
    let window = (2 * radius + 1) as f32;
    for y in 0..height {
        let row = y * width;
        let mut sum = 0.0f32;
        for offset in 0..=2 * radius {
            let x = offset.saturating_sub(radius).min(width - 1);
            sum += source[row + x];
        }
        for x in 0..width {
            target[row + x] = sum / window;
            let leaving = x.saturating_sub(radius).min(width - 1);
            let entering = (x + radius + 1).min(width - 1);
            sum = sum - source[row + leaving] + source[row + entering];
        }
    }
}

fn box_vertical_f32(
    source: &[f32],
    target: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
) {
    let window = (2 * radius + 1) as f32;
    for x in 0..width {
        let mut sum = 0.0f32;
        for offset in 0..=2 * radius {
            let y = offset.saturating_sub(radius).min(height - 1);
            sum += source[y * width + x];
        }
        for y in 0..height {
            target[y * width + x] = sum / window;
            let leaving = y.saturating_sub(radius).min(height - 1);
            let entering = (y + radius + 1).min(height - 1);
            sum = sum - source[leaving * width + x] + source[entering * width + x];
        }
    }
}

/// 反锐化掩模：原图 + (原图 - 模糊) × 强度。
fn apply_sharpen(image: &mut Pixmap, amount: f32) {
    let amount = (amount / 100.0).clamp(0.0, 1.0);
    let width = image.width() as usize;
    let height = image.height() as usize;
    if width == 0 || height == 0 {
        return;
    }
    let original = image.data().to_vec();
    let mut blurred = original.clone();
    let mut temporary = vec![0u8; original.len()];
    blur_horizontal(&original, &mut temporary, width, height, 1);
    blur_vertical(&temporary, &mut blurred, width, height, 1);

    let data = image.data_mut();
    for index in (0..data.len()).step_by(4) {
        let alpha = original[index + 3];
        if alpha == 0 {
            continue;
        }
        let alpha_f = f32::from(alpha);
        for channel in 0..3 {
            let value = f32::from(original[index + channel]) * 255.0 / alpha_f;
            let blurred_value = f32::from(blurred[index + channel]) * 255.0 / alpha_f;
            let sharpened = value + (value - blurred_value) * amount;
            data[index + channel] = premultiply(clamp_u8(sharpened), alpha);
        }
        data[index + 3] = alpha;
    }
}

fn blur_horizontal(source: &[u8], target: &mut [u8], width: usize, height: usize, radius: usize) {
    let window = (2 * radius + 1) as u32;
    for y in 0..height {
        let row = y * width * 4;
        let mut sum = [0u32; 4];
        for offset in 0..=2 * radius {
            let x = offset.saturating_sub(radius).min(width - 1);
            let index = row + x * 4;
            for channel in 0..4 {
                sum[channel] += u32::from(source[index + channel]);
            }
        }
        for x in 0..width {
            let index = row + x * 4;
            for channel in 0..4 {
                target[index + channel] = (sum[channel] / window) as u8;
            }
            let leaving = x.saturating_sub(radius).min(width - 1);
            let entering = (x + radius + 1).min(width - 1);
            let leaving_index = row + leaving * 4;
            let entering_index = row + entering * 4;
            for channel in 0..4 {
                sum[channel] = sum[channel] - u32::from(source[leaving_index + channel])
                    + u32::from(source[entering_index + channel]);
            }
        }
    }
}

fn blur_vertical(source: &[u8], target: &mut [u8], width: usize, height: usize, radius: usize) {
    let window = (2 * radius + 1) as u32;
    let stride = width * 4;
    for x in 0..width {
        let column = x * 4;
        let mut sum = [0u32; 4];
        for offset in 0..=2 * radius {
            let y = offset.saturating_sub(radius).min(height - 1);
            let index = y * stride + column;
            for channel in 0..4 {
                sum[channel] += u32::from(source[index + channel]);
            }
        }
        for y in 0..height {
            let index = y * stride + column;
            for channel in 0..4 {
                target[index + channel] = (sum[channel] / window) as u8;
            }
            let leaving = y.saturating_sub(radius).min(height - 1);
            let entering = (y + radius + 1).min(height - 1);
            let leaving_index = leaving * stride + column;
            let entering_index = entering * stride + column;
            for channel in 0..4 {
                sum[channel] = sum[channel] - u32::from(source[leaving_index + channel])
                    + u32::from(source[entering_index + channel]);
            }
        }
    }
}

fn rgb_to_hsv(red: f32, green: f32, blue: f32) -> (f32, f32, f32) {
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let delta = max - min;
    let hue = if delta == 0.0 {
        0.0
    } else if max == red {
        ((green - blue) / delta).rem_euclid(6.0) / 6.0
    } else if max == green {
        ((blue - red) / delta + 2.0) / 6.0
    } else {
        ((red - green) / delta + 4.0) / 6.0
    };
    let saturation = if max == 0.0 { 0.0 } else { delta / max };
    (hue, saturation, max / 255.0)
}

fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> (f32, f32, f32) {
    let sector = hue.rem_euclid(1.0) * 6.0;
    let index = sector.floor();
    let fraction = sector - index;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - saturation * fraction);
    let t = value * (1.0 - saturation * (1.0 - fraction));
    let (red, green, blue) = match index as i32 % 6 {
        0 => (value, t, p),
        1 => (q, value, p),
        2 => (p, value, t),
        3 => (p, q, value),
        4 => (t, p, value),
        _ => (value, p, q),
    };
    (red * 255.0, green * 255.0, blue * 255.0)
}

fn clamp_u8(value: f32) -> u8 {
    value.clamp(0.0, 255.0).round() as u8
}

fn premultiply(channel: u8, alpha: u8) -> u8 {
    ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, color: [u8; 4]) -> Pixmap {
        let mut pixmap = Pixmap::new(width, height).expect("pixmap");
        for pixel in pixmap.data_mut().chunks_exact_mut(4) {
            pixel.copy_from_slice(&color);
        }
        pixmap
    }

    #[test]
    fn mosaic_averages_blocks() {
        let mut pixmap = Pixmap::new(2, 2).expect("pixmap");
        pixmap.data_mut().copy_from_slice(&[
            0, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255, 255, 255, 255, 255,
        ]);
        apply_mosaic(&mut pixmap, 2);
        let data = pixmap.data();
        assert_eq!(&data[0..4], &[138, 138, 138, 255]);
        assert_eq!(&data[4..8], &data[0..4]);
        assert_eq!(&data[12..16], &data[0..4]);
    }

    #[test]
    fn blur_keeps_a_uniform_image_uniform() {
        let mut pixmap = solid(8, 8, [120, 80, 40, 200]);
        apply_gaussian_blur(&mut pixmap, 2.0);
        for pixel in pixmap.data().chunks_exact(4) {
            assert_eq!(pixel, [120, 80, 40, 200]);
        }
    }

    #[test]
    fn surface_blur_keeps_a_uniform_image_uniform() {
        let mut pixmap = solid(8, 8, [120, 80, 40, 200]);
        apply_surface_blur(&mut pixmap, 2.0);
        for pixel in pixmap.data().chunks_exact(4) {
            assert_eq!(pixel, [120, 80, 40, 200]);
        }
    }

    #[test]
    fn sharpen_keeps_a_uniform_image_uniform() {
        let mut pixmap = solid(8, 8, [120, 80, 40, 200]);
        apply_sharpen(&mut pixmap, 100.0);
        for pixel in pixmap.data().chunks_exact(4) {
            assert_eq!(pixel, [120, 80, 40, 200]);
        }
    }

    #[test]
    fn screen_lifts_black() {
        let mut pixmap = solid(1, 1, [0, 0, 0, 255]);
        apply_screen(&mut pixmap, 100.0);
        assert_eq!(pixmap.data(), [128, 128, 128, 255]);
    }

    #[test]
    fn saturation_minus_100_is_gray() {
        let mut pixmap = solid(1, 1, [200, 100, 50, 255]);
        let settings = FilterSettings {
            saturation: -100.0,
            ..FilterSettings::default()
        };
        apply_color_adjust(&mut pixmap, settings);
        let pixel = &pixmap.data()[..4];
        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[1], pixel[2]);
    }

    #[test]
    fn blur_softens_edges() {
        let mut pixmap = Pixmap::new(3, 1).expect("pixmap");
        pixmap
            .data_mut()
            .copy_from_slice(&[0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255]);
        apply_gaussian_blur(&mut pixmap, 1.0);
        let center = pixmap.data()[4];
        assert!(center > 0 && center < 255, "center={center}");
    }

    #[test]
    fn brightness_lifts_pixels() {
        let mut pixmap = solid(1, 1, [100, 100, 100, 255]);
        apply_color_adjust(
            &mut pixmap,
            FilterSettings {
                brightness: 10.0,
                ..FilterSettings::default()
            },
        );
        assert!(pixmap.data()[0] > 100);
    }

    #[test]
    fn surface_blur_preserves_a_strong_edge() {
        let mut pixmap = Pixmap::new(2, 1).expect("pixmap");
        pixmap
            .data_mut()
            .copy_from_slice(&[0, 0, 0, 255, 255, 255, 255, 255]);
        apply_surface_blur(&mut pixmap, 2.0);
        let left = pixmap.data()[0];
        let right = pixmap.data()[4];
        assert!(right > left, "edge should survive: {left} / {right}");
        assert!(
            right.saturating_sub(left) > 128,
            "edge contrast should stay high: {left} / {right}"
        );
    }

    #[test]
    fn deform_resizes_pixels() {
        let pixmap = solid(2, 1, [10, 20, 30, 255]);
        let deformed = apply_pipeline(
            &pixmap,
            FilterSettings {
                deform: (2.0, 2.0),
                ..FilterSettings::default()
            },
        );
        assert_eq!((deformed.width(), deformed.height()), (4, 2));
    }

    #[test]
    fn rotate_and_flip_work() {
        let mut pixmap = Pixmap::new(2, 1).expect("pixmap");
        pixmap
            .data_mut()
            .copy_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255]);
        let rotated = apply_pipeline(
            &pixmap,
            FilterSettings {
                rotation: 90,
                ..FilterSettings::default()
            },
        );
        assert_eq!((rotated.width(), rotated.height()), (1, 2));
        let flipped = apply_pipeline(
            &pixmap,
            FilterSettings {
                flip_h: true,
                ..FilterSettings::default()
            },
        );
        assert_eq!(&flipped.data()[..4], &[0, 255, 0, 255]);
    }
}
