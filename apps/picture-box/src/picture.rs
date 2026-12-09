//! 图片盒：`custom` 节点 `picture` 的状态与绘制。
//!
//! 控件由两块矩形组成：整块画布就是命中区域，图片按 `fit` / `zoom` / `pan`
//! 算出一块显示矩形，再交给 [`Element::StaticImage`] 缩放绘制。像素效果由
//! [`crate::filters`] 在后台线程生成，这里只保存原图、当前显示图和参数。

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use cloud_ui::{
    AppLayout, NodeId, Rect, SelfDrawingPanelContext, SelfDrawingPanelStyle, SelfDrawingPanelText,
};
use cloud_ui_render::{Color, Element, Pixmap, StaticImage};

use crate::filters::{FilterRequest, FilterSettings, MAX_DEFORM_PIXELS};

/// 图片在画布里的摆放方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Fit {
    /// 完整放进画布（可能留黑边）。
    #[default]
    Contain,
    /// 铺满画布（可能裁掉边缘）。
    Cover,
    /// 1:1 原始像素，居中。
    Original,
    /// 拉伸到画布大小。
    Stretch,
}

/// 图片盒的跨帧状态。
pub(crate) struct PictureState {
    /// 主要属性：本地路径或 http(s) URL。
    pub(crate) path: String,
    /// 解码后的原图；所有效果都从它重新生成。
    pub(crate) original: Option<Arc<Pixmap>>,
    /// 当前要画的图（原图经过效果管线）。
    pub(crate) display: Option<Arc<Pixmap>>,
    /// 像素效果参数（旋转 / 翻转 / 模糊 / 颜色等）。
    pub(crate) settings: FilterSettings,
    pub(crate) fit: Fit,
    /// 相对 `fit` 的额外缩放，1.0 = 不额外缩放。
    pub(crate) zoom: f32,
    /// 画布内的平移（点）。
    pub(crate) pan: (f32, f32),
    /// 自定义节点 id；布局后用它取画布矩形。
    pub(crate) node: Option<NodeId>,
    /// 上一帧布局得到的画布矩形（客户区坐标）。
    pub(crate) rect: Option<Rect>,
    /// 每次参数变化递增，用来丢弃过期的后台结果。
    revision: u64,
    /// 参数已变化、还没提交给 worker。
    dirty: bool,
    /// worker 正在处理某一版参数。
    processing: bool,
}

impl Default for PictureState {
    fn default() -> Self {
        Self {
            path: String::new(),
            original: None,
            display: None,
            settings: FilterSettings::default(),
            fit: Fit::Contain,
            zoom: 1.0,
            pan: (0.0, 0.0),
            node: None,
            rect: None,
            revision: 0,
            dirty: false,
            processing: false,
        }
    }
}

impl PictureState {
    /// 装入一张新图并复位视图 / 效果。
    pub(crate) fn set_image(&mut self, image: Arc<Pixmap>) {
        self.original = Some(image.clone());
        self.display = Some(image);
        self.settings = FilterSettings::default();
        self.fit = Fit::Contain;
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        self.revision = self.revision.wrapping_add(1);
        self.dirty = false;
        self.processing = false;
    }

    /// 清空图片，但保留节点 id 与画布矩形。
    pub(crate) fn clear(&mut self) {
        self.path.clear();
        self.original = None;
        self.display = None;
        self.settings = FilterSettings::default();
        self.fit = Fit::Contain;
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        self.revision = self.revision.wrapping_add(1);
        self.dirty = false;
        self.processing = false;
    }

    pub(crate) fn set_fit(&mut self, fit: Fit) {
        self.fit = fit;
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
    }

    pub(crate) fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
    }

    /// 以画布中心为锚点缩放。
    pub(crate) fn zoom_by(&mut self, factor: f32) {
        let Some(rect) = self.rect else {
            self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
            return;
        };
        self.zoom_at((rect.width * 0.5, rect.height * 0.5), factor);
    }

    /// 以画布内的 `cursor` 为锚点缩放，保持指针下的图像点不动。
    pub(crate) fn zoom_at(&mut self, cursor: (f32, f32), factor: f32) {
        let Some(rect) = self.rect else {
            self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
            return;
        };
        let (zoom, pan) = zoom_around(
            self.zoom,
            self.pan,
            cursor,
            (rect.width, rect.height),
            factor,
        );
        self.zoom = zoom;
        self.pan = pan;
    }

    /// 绝对旋转：0 / 90 / 180 / 270。
    pub(crate) fn set_rotation(&mut self, degrees: u16) {
        let rotation = degrees % 360;
        if self.settings.rotation == rotation {
            return;
        }
        self.settings.rotation = rotation;
        self.mark_dirty();
    }

    pub(crate) fn toggle_flip(&mut self, horizontal: bool) {
        if horizontal {
            self.settings.flip_h = !self.settings.flip_h;
        } else {
            self.settings.flip_v = !self.settings.flip_v;
        }
        self.mark_dirty();
    }

    /// 修改任意像素效果参数，并标记需要重新生成。
    pub(crate) fn update_settings(&mut self, update: impl FnOnce(&mut FilterSettings)) {
        let before = self.settings;
        update(&mut self.settings);
        if self.settings != before {
            self.mark_dirty();
        }
    }

    /// 重置空间 / 颜色效果；保留旋转和翻转。
    pub(crate) fn reset_effects(&mut self) {
        let rotation = self.settings.rotation;
        let flip_h = self.settings.flip_h;
        let flip_v = self.settings.flip_v;
        let settings = FilterSettings {
            rotation,
            flip_h,
            flip_v,
            ..FilterSettings::default()
        };
        let changed = self.settings != settings;
        self.settings = settings;
        if changed {
            self.mark_dirty();
        }
    }

    /// 横向 / 纵向形变；会重采样像素，并在 48M 像素内自动夹取。
    pub(crate) fn set_deform(&mut self, x: f32, y: f32) {
        let x = x.clamp(0.1, 3.0);
        let y = y.clamp(0.1, 3.0);
        let max_scale = self
            .original
            .as_ref()
            .map_or(3.0, |image| {
                let pixels = f64::from(image.width()) * f64::from(image.height());
                if pixels > 0.0 {
                    (MAX_DEFORM_PIXELS as f64 / pixels).sqrt() as f32
                } else {
                    3.0
                }
            })
            .clamp(0.1, 3.0);
        self.update_settings(|settings| {
            settings.deform = (x.min(max_scale), y.min(max_scale));
        });
    }

    /// 高斯模糊半径（像素）。
    pub(crate) fn set_blur(&mut self, radius: f32) {
        self.update_settings(|settings| settings.blur = radius.max(0.0));
    }

    /// 表面模糊半径（像素）。
    pub(crate) fn set_surface_blur(&mut self, radius: f32) {
        self.update_settings(|settings| settings.surface = radius.max(0.0));
    }

    /// 马赛克块大小；1 表示关闭。
    pub(crate) fn set_mosaic(&mut self, block: u32) {
        self.update_settings(|settings| settings.mosaic = block.max(1));
    }

    /// 锐化强度，0–100。
    pub(crate) fn set_sharpen(&mut self, amount: f32) {
        self.update_settings(|settings| settings.sharpen = amount.clamp(0.0, 100.0));
    }

    /// 滤色强度，0–100。
    pub(crate) fn set_screen(&mut self, amount: f32) {
        self.update_settings(|settings| settings.screen = amount.clamp(0.0, 100.0));
    }

    /// 亮度，-100–100。
    pub(crate) fn set_brightness(&mut self, value: f32) {
        self.update_settings(|settings| settings.brightness = value.clamp(-100.0, 100.0));
    }

    /// 对比度，-100–100。
    pub(crate) fn set_contrast(&mut self, value: f32) {
        self.update_settings(|settings| settings.contrast = value.clamp(-100.0, 100.0));
    }

    /// 饱和度，-100–100。
    pub(crate) fn set_saturation(&mut self, value: f32) {
        self.update_settings(|settings| settings.saturation = value.clamp(-100.0, 100.0));
    }

    /// 色相偏移，-180–180 度。
    pub(crate) fn set_hue(&mut self, degrees: f32) {
        self.update_settings(|settings| settings.hue = degrees.clamp(-180.0, 180.0));
    }

    /// 去色开关。
    pub(crate) fn set_gray(&mut self, gray: bool) {
        self.update_settings(|settings| settings.gray = gray);
    }

    pub(crate) fn settings(&self) -> FilterSettings {
        self.settings
    }

    pub(crate) fn dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn processing(&self) -> bool {
        self.processing
    }

    /// 如果参数有变化，取出一次后台处理请求。
    pub(crate) fn take_request(&mut self) -> Option<FilterRequest> {
        if !self.dirty {
            return None;
        }
        let Some(original) = self.original.clone() else {
            self.dirty = false;
            return None;
        };
        self.dirty = false;
        self.processing = true;
        Some(FilterRequest {
            revision: self.revision,
            original,
            settings: self.settings,
        })
    }

    /// 接收后台结果；过期版本直接丢弃。
    pub(crate) fn apply_result(&mut self, revision: u64, image: Arc<Pixmap>) {
        if revision == self.revision {
            self.display = Some(image);
            self.processing = false;
        }
    }

    /// 当前图片在画布里的显示矩形；没有图片时返回全 0。
    pub(crate) fn image_rect(&self, box_size: (f32, f32)) -> (f32, f32, f32, f32) {
        let Some(image) = &self.display else {
            return (0.0, 0.0, 0.0, 0.0);
        };
        fitted_rect(
            (image.width(), image.height()),
            box_size,
            self.fit,
            self.zoom,
            self.pan,
        )
    }

    pub(crate) fn zoom_text(&self) -> String {
        if self.display.is_some() {
            format!("{:.0}%", self.zoom * 100.0)
        } else {
            "—".to_owned()
        }
    }

    fn mark_dirty(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
    }
}

/// 把图片盒注册成 `app.json` 里的 `custom` 节点 `picture`。
pub(crate) fn register(layout: &mut AppLayout, state: Rc<RefCell<PictureState>>) {
    layout.register_custom("picture", move |view, theme, _data, name| {
        let draw_state = state.clone();
        let node_state = state.clone();
        let region = name.to_owned();
        let muted = theme.muted;
        let id = view.self_drawing_panel(
            name,
            SelfDrawingPanelStyle::filled(theme.surface, 8.0),
            move |panel| draw(panel, &draw_state, &region, muted),
        );
        node_state.borrow_mut().node = Some(id);
        id
    });
}

fn draw(
    panel: &mut SelfDrawingPanelContext<'_>,
    state: &Rc<RefCell<PictureState>>,
    region: &str,
    muted: Color,
) {
    let (width, height) = (panel.width(), panel.height());
    let display = state.borrow().display.clone();
    if let Some(image) = display {
        let (x, y, image_width, image_height) = state.borrow().image_rect((width, height));
        panel.push(Element::StaticImage(StaticImage {
            x,
            y,
            width: image_width,
            height: image_height,
            image,
        }));
    } else {
        panel.text_centered(
            "输入本地路径或 http(s) 图片地址，点击「加载」",
            Rect::new(0.0, 0.0, width, height),
            SelfDrawingPanelText::new(14.0, muted),
        );
    }
    panel.region(region.to_owned(), Rect::new(0.0, 0.0, width, height));
}

/// 缩放范围：5%–4000%。
const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 40.0;

/// 按 `fit` / `zoom` / `pan` 算图片显示矩形。
pub(crate) fn fitted_rect(
    image: (u32, u32),
    box_size: (f32, f32),
    fit: Fit,
    zoom: f32,
    pan: (f32, f32),
) -> (f32, f32, f32, f32) {
    let (image_width, image_height) = (image.0.max(1) as f32, image.1.max(1) as f32);
    let (box_width, box_height) = (box_size.0.max(0.0), box_size.1.max(0.0));
    let (width, height) = match fit {
        Fit::Stretch => (box_width * zoom, box_height * zoom),
        Fit::Contain => {
            let scale = (box_width / image_width).min(box_height / image_height) * zoom;
            (image_width * scale, image_height * scale)
        }
        Fit::Cover => {
            let scale = (box_width / image_width).max(box_height / image_height) * zoom;
            (image_width * scale, image_height * scale)
        }
        Fit::Original => (image_width * zoom, image_height * zoom),
    };
    (
        (box_width - width) * 0.5 + pan.0,
        (box_height - height) * 0.5 + pan.1,
        width,
        height,
    )
}

/// 以 `cursor` 为锚点缩放；返回新的 `(zoom, pan)`。
pub(crate) fn zoom_around(
    zoom: f32,
    pan: (f32, f32),
    cursor: (f32, f32),
    box_size: (f32, f32),
    factor: f32,
) -> (f32, (f32, f32)) {
    let new_zoom = (zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    let ratio = new_zoom / zoom.max(0.0001);
    let center_x = cursor.0 - box_size.0 * 0.5;
    let center_y = cursor.1 - box_size.1 * 0.5;
    let new_pan = (
        center_x - (center_x - pan.0) * ratio,
        center_y - (center_y - pan.1) * ratio,
    );
    (new_zoom, new_pan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contain_fits_the_image_inside_and_centers_it() {
        let (x, y, width, height) =
            fitted_rect((400, 200), (200.0, 200.0), Fit::Contain, 1.0, (0.0, 0.0));
        assert_eq!((x, y), (0.0, 50.0));
        assert_eq!((width, height), (200.0, 100.0));
    }

    #[test]
    fn cover_fills_the_box_and_crops_the_overflow() {
        let (x, y, width, height) =
            fitted_rect((400, 200), (200.0, 200.0), Fit::Cover, 1.0, (0.0, 0.0));
        assert_eq!((x, y), (-100.0, 0.0));
        assert_eq!((width, height), (400.0, 200.0));
    }

    #[test]
    fn original_keeps_the_pixel_size() {
        let (x, y, width, height) =
            fitted_rect((400, 200), (200.0, 200.0), Fit::Original, 1.0, (0.0, 0.0));
        assert_eq!((x, y), (-100.0, 0.0));
        assert_eq!((width, height), (400.0, 200.0));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let (zoom, pan) = zoom_around(1.0, (0.0, 0.0), (150.0, 100.0), (200.0, 200.0), 2.0);
        assert_eq!(zoom, 2.0);
        assert_eq!(pan, (-50.0, 0.0));
    }

    #[test]
    fn zoom_is_clamped() {
        let (zoom, _) = zoom_around(MAX_ZOOM, (0.0, 0.0), (0.0, 0.0), (100.0, 100.0), 4.0);
        assert_eq!(zoom, MAX_ZOOM);
    }
}
