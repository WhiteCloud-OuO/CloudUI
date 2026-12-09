//! 图片盒原型后端：路径输入、加载状态、像素效果与鼠标交互。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use cloud_ui::{
    AppEvent, AppLayout, Application, Context, LayoutEvent, MouseButton, Rect, Theme, View,
};
use cloud_ui_render::Document;

use crate::export::{self, ExportRequest, ExportWorker};
use crate::filters::FilterWorker;
use crate::loader::{self, Loaded};
use crate::picture::{Fit, PictureState};

const PATH_INPUT: &str = "path";

pub(crate) struct App {
    layout: AppLayout,
    picture: Rc<RefCell<PictureState>>,
    status: String,
    pointer: Option<(f32, f32)>,
    drag: Option<Drag>,
    loader: Loader,
    filters: FilterWorker,
    export: ExportWorker,
    generation: u64,
    loading: bool,
    exporting: bool,
}

struct Loader {
    tx: Sender<(u64, Result<Loaded, String>)>,
    rx: Receiver<(u64, Result<Loaded, String>)>,
}

#[derive(Clone, Copy)]
struct Drag {
    start: (f32, f32),
    pan: (f32, f32),
}

impl App {
    pub(crate) fn new(mut layout: AppLayout) -> Self {
        let picture = Rc::new(RefCell::new(PictureState::default()));
        picture.borrow_mut().path = initial_path();
        crate::picture::register(&mut layout, picture.clone());
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            layout,
            picture,
            status: "就绪".to_owned(),
            pointer: None,
            drag: None,
            loader: Loader { tx, rx },
            filters: FilterWorker::new(),
            export: ExportWorker::new(),
            generation: 0,
            loading: false,
            exporting: false,
        };
        app.start_load();
        app
    }

    fn start_load(&mut self) {
        let path = self.picture.borrow().path.trim().to_owned();
        if path.is_empty() {
            self.status = "请输入图片路径或 URL".to_owned();
            return;
        }
        self.picture.borrow_mut().path = path.clone();
        self.generation = self.generation.wrapping_add(1);
        self.loading = true;
        self.status = "加载中…".to_owned();
        loader::spawn(
            self.generation,
            loader::Target::from_uri(&path),
            self.loader.tx.clone(),
        );
    }

    fn poll_loader(&mut self) {
        while let Ok((id, result)) = self.loader.rx.try_recv() {
            if id != self.generation {
                continue;
            }
            self.loading = false;
            match result {
                Ok(loaded) => {
                    self.status = format!(
                        "{} · {} × {} · {}",
                        loaded.label, loaded.width, loaded.height, loaded.format
                    );
                    self.picture.borrow_mut().set_image(loaded.image);
                }
                Err(error) => self.status = format!("加载失败：{error}"),
            }
        }
    }

    fn poll_filters(&mut self) {
        while let Some(result) = self.filters.try_result() {
            self.picture
                .borrow_mut()
                .apply_result(result.revision, result.image);
        }
    }

    fn poll_export(&mut self) {
        while let Some((path, result)) = self.export.try_result() {
            self.exporting = false;
            self.status = match result {
                Ok(()) => format!("已导出到 {}", path.display()),
                Err(error) => format!("导出失败：{error}"),
            };
        }
    }

    fn request_filter(&mut self) {
        if let Some(request) = self.picture.borrow_mut().take_request() {
            self.filters.request(request);
        }
    }

    fn on_event(&mut self, ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => {
                self.pointer = Some((*x, *y));
                self.drag_to(*x, *y);
            }
            AppEvent::MouseLeft => self.pointer = None,
            AppEvent::MouseWheel { delta } => self.wheel(*delta),
            AppEvent::MouseButton {
                button,
                pressed,
                x,
                y,
            } => {
                if *button == MouseButton::Left {
                    if *pressed {
                        self.drag_start(*x, *y);
                    } else {
                        self.drag = None;
                    }
                }
            }
            AppEvent::RegionClicked(name) if name == "export" => self.export_image(ctx),
            AppEvent::RegionClicked(name) => self.on_region(name),
            AppEvent::RegionDoubleClicked(name) if name == "picture" => {
                self.picture.borrow_mut().reset_view();
            }
            AppEvent::SlideRailChanged { name, value } => self.on_slide(name, *value),
            AppEvent::CheckBoxChanged { name, value } if name == "gray" => {
                self.picture.borrow_mut().set_gray(*value);
            }
            AppEvent::Key { vk, pressed: true } if *vk == 0x1B => ctx.close(),
            _ => {}
        }
    }

    fn on_region(&mut self, name: &str) {
        match name {
            "load" => self.start_load(),
            "sample" => {
                self.picture.borrow_mut().path = sample_path();
                self.start_load();
            }
            "clear" => {
                self.picture.borrow_mut().clear();
                self.status = "已清空".to_owned();
            }
            "fit-contain" => self.picture.borrow_mut().set_fit(Fit::Contain),
            "fit-original" => self.picture.borrow_mut().set_fit(Fit::Original),
            "fit-cover" => self.picture.borrow_mut().set_fit(Fit::Cover),
            "fit-stretch" => self.picture.borrow_mut().set_fit(Fit::Stretch),
            "zoom-in" => self.picture.borrow_mut().zoom_by(1.25),
            "zoom-out" => self.picture.borrow_mut().zoom_by(0.8),
            "zoom-reset" => self.picture.borrow_mut().reset_view(),
            "rotate-90" => self.picture.borrow_mut().set_rotation(90),
            "rotate-180" => self.picture.borrow_mut().set_rotation(180),
            "rotate-270" => self.picture.borrow_mut().set_rotation(270),
            "rotate-0" => self.picture.borrow_mut().set_rotation(0),
            "flip-h" => self.picture.borrow_mut().toggle_flip(true),
            "flip-v" => self.picture.borrow_mut().toggle_flip(false),
            "reset-effects" => self.picture.borrow_mut().reset_effects(),
            _ => {}
        }
    }

    fn on_slide(&mut self, name: &str, value: i64) {
        match name {
            "deform-x" => {
                let y = self.picture.borrow().settings().deform.1;
                self.picture
                    .borrow_mut()
                    .set_deform(value as f32 / 100.0, y);
            }
            "deform-y" => {
                let x = self.picture.borrow().settings().deform.0;
                self.picture
                    .borrow_mut()
                    .set_deform(x, value as f32 / 100.0);
            }
            "blur" => self.picture.borrow_mut().set_blur(value as f32),
            "surface" => self.picture.borrow_mut().set_surface_blur(value as f32),
            "mosaic" => self.picture.borrow_mut().set_mosaic(value.max(1) as u32),
            "sharpen" => self.picture.borrow_mut().set_sharpen(value as f32),
            "screen" => self.picture.borrow_mut().set_screen(value as f32),
            "brightness" => self.picture.borrow_mut().set_brightness(value as f32),
            "contrast" => self.picture.borrow_mut().set_contrast(value as f32),
            "saturation" => self.picture.borrow_mut().set_saturation(value as f32),
            "hue" => self.picture.borrow_mut().set_hue(value as f32),
            _ => {}
        }
    }

    fn export_image(&mut self, ctx: &mut Context) {
        if self.exporting {
            self.status = "正在导出，请稍后".to_owned();
            return;
        }
        let (display, source, busy) = {
            let state = self.picture.borrow();
            (
                state.display.clone(),
                state.path.clone(),
                state.processing() || state.dirty(),
            )
        };
        if busy {
            self.status = "效果处理中，请稍后再导出".to_owned();
            return;
        }
        let Some(image) = display else {
            self.status = "没有可导出的图片".to_owned();
            return;
        };
        let name = export_name(&source);
        let directory = export_dir(&source);
        let outcome = export::choose_save_path(ctx.hwnd(), &name, directory.as_deref());
        match outcome {
            Ok(Some((path, format))) => {
                self.exporting = true;
                self.status = format!("导出中：{}", path.display());
                self.export.request(ExportRequest {
                    image,
                    path,
                    format,
                });
            }
            Ok(None) => {}
            Err(error) => self.status = format!("导出失败：{error}"),
        }
    }

    fn drag_start(&mut self, x: f32, y: f32) {
        let (rect, pan) = {
            let state = self.picture.borrow();
            (state.rect, state.pan)
        };
        let Some(rect) = rect else {
            return;
        };
        if !contains(rect, x, y) {
            return;
        }
        self.drag = Some(Drag { start: (x, y), pan });
    }

    fn drag_to(&mut self, x: f32, y: f32) {
        let Some(drag) = self.drag else {
            return;
        };
        let mut state = self.picture.borrow_mut();
        state.pan = (
            drag.pan.0 + (x - drag.start.0),
            drag.pan.1 + (y - drag.start.1),
        );
    }

    fn wheel(&mut self, delta: f32) {
        let (rect, pointer) = {
            let state = self.picture.borrow();
            (state.rect, self.pointer)
        };
        let (Some(rect), Some((x, y))) = (rect, pointer) else {
            return;
        };
        if !contains(rect, x, y) {
            return;
        }
        let factor = 1.12_f32.powf(delta);
        self.picture
            .borrow_mut()
            .zoom_at((x - rect.x, y - rect.y), factor);
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        for event in self.layout.update(ctx) {
            if let LayoutEvent::TextChanged { name, text } = event
                && name == PATH_INPUT
            {
                self.picture.borrow_mut().path = text;
            }
        }
        self.poll_loader();
        self.poll_filters();
        self.poll_export();

        let events = ctx.events().to_vec();
        for event in &events {
            self.on_event(ctx, event);
        }
        self.request_filter();

        let busy = self.loading
            || self.exporting
            || self.picture.borrow().processing()
            || self.picture.borrow().dirty();
        if busy {
            // 加载、效果和导出都在后台线程完成；用下一帧重绘来轮询结果。
            ctx.request_redraw_after(Duration::from_millis(30));
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::default();
        let (path, zoom_text, settings, busy) = {
            let state = self.picture.borrow();
            (
                state.path.clone(),
                state.zoom_text(),
                state.settings(),
                state.processing() || state.dirty(),
            )
        };
        let deform = settings.deform;
        let status = if busy {
            format!("{} · 处理中…", self.status)
        } else {
            self.status.clone()
        };
        let data = serde_json::json!({
            "path": path,
            "status": status,
            "zoom_text": zoom_text,
            "picture_height": picture_height(height),
            "side_height": side_height(height),
            "deform_x": (deform.0 * 100.0).round() as i64,
            "deform_x_text": format!("{:.0}%", deform.0 * 100.0),
            "deform_y": (deform.1 * 100.0).round() as i64,
            "deform_y_text": format!("{:.0}%", deform.1 * 100.0),
            "blur": settings.blur.round() as i64,
            "blur_text": format!("{:.0}", settings.blur),
            "surface": settings.surface.round() as i64,
            "surface_text": format!("{:.0}", settings.surface),
            "mosaic": settings.mosaic as i64,
            "mosaic_text": settings.mosaic.to_string(),
            "sharpen": settings.sharpen.round() as i64,
            "sharpen_text": format!("{:.0}", settings.sharpen),
            "screen": settings.screen.round() as i64,
            "screen_text": format!("{:.0}", settings.screen),
            "brightness": settings.brightness.round() as i64,
            "brightness_text": format!("{:.0}", settings.brightness),
            "contrast": settings.contrast.round() as i64,
            "contrast_text": format!("{:.0}", settings.contrast),
            "saturation": settings.saturation.round() as i64,
            "saturation_text": format!("{:.0}", settings.saturation),
            "hue": settings.hue.round() as i64,
            "hue_text": format!("{:.0}°", settings.hue),
            "gray": settings.gray,
        });

        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        if let Some((x, y)) = self.pointer {
            view.pointer(x, y);
        }
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        let document = view.build_with_shaper(ctx);

        let node = self.picture.borrow().node;
        if let Some(node) = node {
            self.picture.borrow_mut().rect = view.node_rect(node);
        }
        document
    }
}

fn contains(rect: Rect, x: f32, y: f32) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

/// 图片区高度 = 客户区 - 标题栏 - 页面留白 - 行间距 - 输入框 - 三行工具栏 - 两行文字。
///
/// `custom` 的自绘面板测量时会铺满父容器，不能直接靠 `grow` / `height: 100%`
/// 在自动高度的页面里撑出来；这里按布局常量给出显式高度。
fn picture_height(height: f32) -> f32 {
    const TITLE_BAR: f32 = 36.0;
    const PAGE_PADDING: f32 = 12.0 * 2.0;
    const GAPS: f32 = 10.0 * 6.0;
    const TEXT_EDIT: f32 = 30.0;
    const TOOLBAR_ROWS: f32 = 34.0 * 3.0;
    const TEXT_ROWS: f32 = 20.0 * 2.0;
    (height - TITLE_BAR - PAGE_PADDING - GAPS - TEXT_EDIT - TOOLBAR_ROWS - TEXT_ROWS).max(160.0)
}

/// 右侧效果面板高度 = 客户区 - 标题栏 - 页面留白。
fn side_height(height: f32) -> f32 {
    (height - 36.0 - 12.0 * 2.0).max(160.0)
}

/// 导出默认文件名：源文件名去掉扩展名，追加 `-edited`。
fn export_name(source: &str) -> String {
    let name = source
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("image");
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    format!("{stem}-edited")
}

/// 导出对话框的初始目录：本地源文件所在目录；在线地址不指定。
fn export_dir(source: &str) -> Option<PathBuf> {
    if source.starts_with("http://") || source.starts_with("https://") {
        return None;
    }
    let parent = Path::new(source).parent()?;
    let absolute = parent
        .canonicalize()
        .unwrap_or_else(|_| parent.to_path_buf());
    absolute.is_dir().then_some(absolute)
}

/// 启动时载入的 URI：优先读 `PICTURE_BOX_PATH`，便于手动测试在线图片。
fn initial_path() -> String {
    std::env::var("PICTURE_BOX_PATH").unwrap_or_else(|_| sample_path())
}

/// 仓库里的示例图片；编译期路径，运行时不依赖当前目录。
fn sample_path() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../cloud-ui-demo/resources/cloud-ui-demo-256.png")
        .to_string_lossy()
        .into_owned()
}
