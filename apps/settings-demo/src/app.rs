//! 设置壳：页面布局在 `pages/*.json`，这里只维护状态、事件与页面高度。
//!
//! 这是设置页迁移到 Cloud UI 的原型：数据全部是演示值，文件 / 服务 / 注册表都还没接，
//! 但控件、事件、状态回写与页面切换按真实设置页的结构走。

use std::sync::Arc;

use cloud_ui::{
    AppEvent, AppLayout, Application, Context, LayoutEvent, MessageDialog, Rgba, Theme, View,
};
use cloud_ui_render::{Document, Pixmap, decode_image};

/// 与 `app.json` 的 8 个可滚动页面、按钮滑轨项目数一致。
const PAGE_COUNT: usize = 8;

/// 页面布局的固定占高（点）：与 `app.json` 里的 page padding / 导航高度 / 列间距保持一致。
const PAGE_PADDING: f32 = 16.0;
const RAIL_HEIGHT: f32 = 40.0;
const COLUMN_GAP: f32 = 12.0;

/// 短语表格每页条数。
const PAGE_SIZE: usize = 3;

/// 短语表格页数；空表也算 1 页。
fn page_count(len: usize) -> usize {
    len.div_ceil(PAGE_SIZE).max(1)
}

/// 识别 `table.rows[12][4]/edit` 这类带行号的控件名。
fn row_action(name: &str, action: &str) -> Option<usize> {
    let rest = name.strip_prefix("table.rows[")?;
    let (index, rest) = rest.split_once(']')?;
    let (_, tail) = rest.split_once("]/")?;
    (tail == action).then(|| index.parse().ok()).flatten()
}

/// `#AARRGGBB`，与主题配置的写法一致。
fn rgba_hex(color: Rgba) -> String {
    format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        color.a, color.r, color.g, color.b
    )
}

struct Phrase {
    text: String,
    title: String,
    code: String,
    position: i64,
}

#[derive(Default)]
struct PhraseForm {
    text: String,
    title: String,
    code: String,
    position: String,
}

struct DictRow {
    name: &'static str,
    detail: &'static str,
}

struct ScriptRow {
    name: String,
    description: String,
    enabled: bool,
}

struct RemoteRow {
    name: &'static str,
    description: &'static str,
}

pub(crate) struct SettingsDemo {
    layout: AppLayout,
    page: usize,
    pointer: Option<(f32, f32)>,

    // 输入
    input_scheme: usize,
    use_jian_pin: bool,
    fuzzy: Vec<bool>,
    mixture_input: bool,
    show_raw_input: bool,
    dual_mixture: bool,
    aux_using: bool,
    candidate_aux: bool,
    shape_mixture: bool,
    shape_unique: bool,
    shape_fifth: bool,
    english_correction: usize,
    simp_trad: usize,
    full_half: usize,
    smart_symbols: bool,
    mapping: Vec<bool>,
    pairwise: Vec<bool>,
    half_wide_after_digit: bool,
    special_input_word: bool,
    status_tip: usize,
    caps_lock_backspace: bool,
    v_mode_seconds: bool,
    input_status: String,

    // 翻译（已迁移页面的演示状态）
    translate_enabled: bool,
    translate_need_times: i64,
    translate_notice: String,

    // 候选
    arrangement: usize,
    compact: bool,
    auto_reverse: bool,
    candidate_count: i64,
    association_count: i64,
    sentence_delay: i64,
    item_number_style: usize,
    candidate_min_width: String,
    show_more: bool,
    mouse_word: usize,
    item_max_width: String,
    local_model: usize,
    preedit: usize,
    programs: Vec<String>,
    program_query: String,
    font_family: Vec<String>,
    font_size: Vec<u32>,
    candidate_status: String,

    // 词库
    rare_items: bool,
    dict_rows: Vec<DictRow>,
    dictionary_status: String,

    // 短语
    use_default_phrases: bool,
    phrases: Vec<Phrase>,
    phrase_page: usize,
    phrase_form: PhraseForm,
    phrase_edit: Option<usize>,
    phrase_status: String,

    // 主题
    theme_names: Vec<String>,
    theme_selected: usize,
    theme_new_name: String,
    theme_colors: Vec<String>,
    theme_status: String,
    /// 主题页预览图；demo 用内嵌 PNG，避免依赖运行目录。
    preview: Option<Arc<Pixmap>>,

    // 脚本
    scripts: Vec<ScriptRow>,
    remote_loaded: bool,
    remote_rows: Vec<RemoteRow>,
    script_hotkeys: bool,
    script_status: String,

    // 调试
    zhiyi_threads: i64,
    auto_disable: bool,
    show_bar: bool,
    auto_hide_bar: bool,
    prefer_gpu: bool,
    verbose_log: bool,
    learning: bool,
    input_log: bool,
    debug_status: String,
}

impl SettingsDemo {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            page: 0,
            pointer: None,
            input_scheme: 0,
            use_jian_pin: false,
            fuzzy: vec![false; 12],
            mixture_input: true,
            show_raw_input: false,
            dual_mixture: true,
            aux_using: false,
            candidate_aux: true,
            shape_mixture: true,
            shape_unique: true,
            shape_fifth: false,
            english_correction: 1,
            simp_trad: 0,
            full_half: 0,
            smart_symbols: false,
            mapping: vec![true, true, true, false, false],
            pairwise: vec![
                true, true, true, true, true, false, false, false, false, false,
            ],
            half_wide_after_digit: true,
            special_input_word: false,
            status_tip: 1,
            caps_lock_backspace: false,
            v_mode_seconds: false,
            input_status: String::new(),

            translate_enabled: true,
            translate_need_times: 3,
            translate_notice: String::new(),

            arrangement: 0,
            compact: false,
            auto_reverse: false,
            candidate_count: 5,
            association_count: 3,
            sentence_delay: 5,
            item_number_style: 0,
            candidate_min_width: "120".to_owned(),
            show_more: true,
            mouse_word: 0,
            item_max_width: "0".to_owned(),
            local_model: 0,
            preedit: 0,
            programs: vec!["notepad.exe".to_owned(), "mstsc.exe".to_owned()],
            program_query: String::new(),
            font_family: vec![
                "Microsoft YaHei".to_owned(),
                "Microsoft YaHei".to_owned(),
                "Segoe UI".to_owned(),
                "Microsoft YaHei".to_owned(),
                "Segoe UI Symbol".to_owned(),
                "Yu Gothic UI".to_owned(),
            ],
            font_size: vec![14, 16, 12, 12, 14, 14],
            candidate_status: String::new(),

            rare_items: true,
            dict_rows: vec![
                DictRow {
                    name: "moegirl.db",
                    detail: "萌娘百科 · 12,345 条 · CC BY-NC-SA 3.0",
                },
                DictRow {
                    name: "zhwiki-lite.db",
                    detail: "中文维基精简 · 82,001 条 · CC BY-SA 4.0",
                },
            ],
            dictionary_status: String::new(),

            use_default_phrases: true,
            phrases: vec![
                Phrase {
                    text: "云朵输入法".to_owned(),
                    title: String::new(),
                    code: "yd".to_owned(),
                    position: 1,
                },
                Phrase {
                    text: "输入法设置".to_owned(),
                    title: String::new(),
                    code: "ydsr".to_owned(),
                    position: 1,
                },
                Phrase {
                    text: "contact@example.com".to_owned(),
                    title: "邮箱".to_owned(),
                    code: "yx".to_owned(),
                    position: 2,
                },
                Phrase {
                    text: "第一行\n第二行".to_owned(),
                    title: "多行".to_owned(),
                    code: "dh".to_owned(),
                    position: 1,
                },
            ],
            phrase_page: 0,
            phrase_form: PhraseForm::default(),
            phrase_edit: None,
            phrase_status: String::new(),

            theme_names: vec!["Default".to_owned(), "Paper".to_owned()],
            theme_selected: 0,
            theme_new_name: String::new(),
            theme_colors: vec![
                "#FFFFFFFF",
                "#FFE8F2FF",
                "#40000000",
                "#FF222222",
                "#FF3388FF",
                "#FF1E6FFF",
                "#FF333333",
                "#FF1E6FFF",
                "#FF666666",
                "#FF999999",
                "#FFFF8800",
                "#FF8C8C8C",
                "#FF1E9E48",
                "#FFC86400",
                "#FF7A7A7A",
                "#FFFFFFFF",
                "#FF333333",
                "#40000000",
                "#FF303030",
                "#FFFFFFFF",
                "#40000000",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            theme_status: String::new(),
            preview: decode_image(include_bytes!(
                "../../cloud-ui-demo/resources/cloud-ui-demo-256.png"
            ))
            .ok()
            .map(Arc::new),

            scripts: vec![
                ScriptRow {
                    name: "小牛整句翻译".to_owned(),
                    description: "整句翻译（独立窗口）".to_owned(),
                    enabled: true,
                },
                ScriptRow {
                    name: "剪贴板历史".to_owned(),
                    description: "把最近复制的文字做成候选".to_owned(),
                    enabled: false,
                },
            ],
            remote_loaded: false,
            remote_rows: vec![
                RemoteRow {
                    name: "小牛整句翻译",
                    description: "整句翻译（独立窗口）",
                },
                RemoteRow {
                    name: "计算器",
                    description: "V 模式表达式计算器示例",
                },
            ],
            script_hotkeys: true,
            script_status: String::new(),

            zhiyi_threads: 4,
            auto_disable: false,
            show_bar: true,
            auto_hide_bar: false,
            prefer_gpu: false,
            verbose_log: false,
            learning: true,
            input_log: false,
            debug_status: String::new(),
        }
    }

    fn reset_translate(&mut self) {
        let answer = MessageDialog::new(
            "重置学习内容",
            "确定要清空这份词典里记过的所有词条吗？上屏次数会回到 0，并重新按「没学会」上色。",
            "warning",
            &["取消", "重置"],
        )
        .show();
        self.translate_notice = if answer == 1 {
            "已重置学习内容（演示）".to_owned()
        } else {
            "已取消重置".to_owned()
        };
    }

    fn save_phrase(&mut self) {
        let form = &self.phrase_form;
        if form.code.trim().is_empty() || form.text.is_empty() {
            self.phrase_status = "短语内容和触发字母串都不能为空。".to_owned();
            return;
        }
        let phrase = Phrase {
            text: form.text.clone(),
            title: form.title.trim().to_owned(),
            code: form.code.trim().to_ascii_lowercase(),
            position: form.position.trim().parse().unwrap_or(1),
        };
        match self.phrase_edit {
            Some(index) if index < self.phrases.len() => self.phrases[index] = phrase,
            _ => {
                self.phrases.push(phrase);
                self.phrase_page = (self.phrases.len() - 1) / PAGE_SIZE;
            }
        }
        self.phrase_edit = None;
        self.phrase_form = PhraseForm::default();
        self.phrase_status = "已保存（演示），输入法将自动更新。".to_owned();
    }

    fn edit_phrase(&mut self, index: usize) {
        let Some(phrase) = self.phrases.get(index) else {
            return;
        };
        self.phrase_form = PhraseForm {
            text: phrase.text.clone(),
            title: phrase.title.clone(),
            code: phrase.code.clone(),
            position: phrase.position.to_string(),
        };
        self.phrase_edit = Some(index);
        self.phrase_status.clear();
    }

    fn remove_phrase(&mut self, index: usize) {
        if index >= self.phrases.len() {
            return;
        }
        let removed = self.phrases.remove(index);
        if self.phrase_edit == Some(index) {
            self.phrase_edit = None;
            self.phrase_form = PhraseForm::default();
        }
        self.phrase_page = self.phrase_page.min(page_count(self.phrases.len()) - 1);
        self.phrase_status = format!(
            "已删除「{}」",
            removed.text.lines().next().unwrap_or_default()
        );
    }

    /// 给布局校验测试用。
    #[cfg(test)]
    pub(crate) fn layout(&self) -> &AppLayout {
        &self.layout
    }

    pub(crate) fn data(&self, page_height: f32) -> serde_json::Value {
        let mut visible = [false; PAGE_COUNT];
        visible[self.page.min(PAGE_COUNT - 1)] = true;

        let pages = page_count(self.phrases.len()).max(1);
        let current = self.phrase_page.min(pages - 1);
        let start = current * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(self.phrases.len());
        let phrase_rows: Vec<serde_json::Value> = self.phrases[start..end]
            .iter()
            .map(|phrase| {
                serde_json::json!({
                    "content": phrase.text,
                    "title": phrase.title,
                    "code": phrase.code,
                    "position": phrase.position,
                })
            })
            .collect();

        let program_rows: Vec<serde_json::Value> = self
            .programs
            .iter()
            .map(|program| serde_json::json!({ "name": program }))
            .collect();
        let local_scripts: Vec<serde_json::Value> = self
            .scripts
            .iter()
            .map(|script| {
                serde_json::json!({
                    "name": script.name,
                    "description": script.description,
                    "enabled": script.enabled,
                })
            })
            .collect();
        let remote_rows: Vec<serde_json::Value> = self
            .remote_rows
            .iter()
            .map(|row| serde_json::json!({ "name": row.name, "description": row.description }))
            .collect();
        let dict_rows: Vec<serde_json::Value> = self
            .dict_rows
            .iter()
            .map(|row| serde_json::json!({ "name": row.name, "detail": row.detail }))
            .collect();

        serde_json::json!({
            "page_visible": visible,
            "page_height": page_height,

            "input_scheme_full": self.input_scheme == 0,
            "input_scheme_dual": self.input_scheme == 1,
            "input_scheme_shape": self.input_scheme == 2,
            "input_scheme_options": [
                self.input_scheme == 0,
                self.input_scheme == 1,
                self.input_scheme == 2,
            ],
            "use_jian_pin": self.use_jian_pin,
            "fuzzy": self.fuzzy,
            "mixture_input": self.mixture_input,
            "show_raw_input": self.show_raw_input,
            "dual_mixture": self.dual_mixture,
            "aux_using": self.aux_using,
            "candidate_aux": self.candidate_aux,
            "shape_mixture": self.shape_mixture,
            "shape_unique": self.shape_unique,
            "shape_fifth": self.shape_fifth,
            "en_corr": [self.english_correction == 0, self.english_correction == 1, self.english_correction == 2],
            "simp": [self.simp_trad == 0, self.simp_trad == 1],
            "smart_symbols": self.smart_symbols,
            "mapping": self.mapping,
            "pairwise": self.pairwise,
            "half_wide_after_digit": self.half_wide_after_digit,
            "special_input_word": self.special_input_word,
            "status_tip": [self.status_tip == 0, self.status_tip == 1, self.status_tip == 2],
            "caps_lock_backspace": self.caps_lock_backspace,
            "v_mode_seconds": self.v_mode_seconds,
            "full_half": self.full_half,
            "input_full_half_options": [
                self.full_half == 0,
                self.full_half == 1,
                self.full_half == 2,
            ],
            "input_status": self.input_status,

            "translate_enabled": self.translate_enabled,
            "translate_need_times": self.translate_need_times,
            "translate_need_times_text": self.translate_need_times.to_string(),
            "translate_notice": self.translate_notice,
            "dictionaries": ["默认词典", "示例词典"],

            "arrangement": [self.arrangement == 0, self.arrangement == 1],
            "arr_v": self.arrangement == 0,
            "arr_h": self.arrangement == 1,
            "compact": self.compact,
            "auto_reverse": self.auto_reverse,
            "candidate_count": self.candidate_count,
            "candidate_count_text": self.candidate_count.to_string(),
            "association_count": self.association_count,
            "association_count_text": self.association_count.to_string(),
            "sentence_delay": self.sentence_delay,
            "sentence_delay_text": if self.sentence_delay == 0 {
                "直接".to_owned()
            } else {
                format!("{}ms", self.sentence_delay * 100)
            },
            "item_number_style": self.item_number_style,
            "candidate_min_width": self.candidate_min_width,
            "show_more": self.show_more,
            "mouse_word": self.mouse_word,
            "item_max_width": self.item_max_width,
            "local_model": self.local_model,
            "preedit": self.preedit,
            "program_rows": program_rows,
            "program_query": self.program_query,
            "font_family": self.font_family,
            "font_size": self.font_size,
            "candidate_status": self.candidate_status,
            "full_pinyin_accessibility": if self.input_scheme == 0 { "full" } else { "disabled" },

            "rare_items": self.rare_items,
            "dict_rows": dict_rows,
            "dictionary_status": self.dictionary_status,

            "use_default_phrases": self.use_default_phrases,
            "phrase_rows": phrase_rows,
            "phrase_page_label": format!(
                "第 {} / {} 页 · 共 {} 条 · 每页最多 {} 条",
                current + 1,
                pages,
                self.phrases.len(),
                PAGE_SIZE
            ),
            "phrase_prev_enabled": current > 0,
            "phrase_next_enabled": current + 1 < pages,
            "phrase_text": self.phrase_form.text,
            "phrase_title": self.phrase_form.title,
            "phrase_code": self.phrase_form.code,
            "phrase_position": self.phrase_form.position,
            "phrase_save_label": if self.phrase_edit.is_some() { "保存修改" } else { "添加短语" },
            "phrase_editing": self.phrase_edit.is_some(),
            "phrase_status": self.phrase_status,

            "theme_names": self.theme_names,
            "theme_colors": self.theme_colors,
            "theme_new_name": self.theme_new_name,
            "theme_status": self.theme_status,

            "script_rows": local_scripts,
            "remote_rows": remote_rows,
            "remote_loaded": self.remote_loaded,
            "remote_idle": !self.remote_loaded,
            "script_hotkeys": self.script_hotkeys,
            "script_status": self.script_status,

            "zhiyi_threads": self.zhiyi_threads,
            "zhiyi_threads_text": self.zhiyi_threads.to_string(),
            "auto_disable": self.auto_disable,
            "show_bar": self.show_bar,
            "auto_hide_bar": self.auto_hide_bar,
            "prefer_gpu": self.prefer_gpu,
            "verbose_log": self.verbose_log,
            "learning": self.learning,
            "input_log": self.input_log,
            "debug_status": self.debug_status,
        })
    }

    fn handle_layout_event(&mut self, event: LayoutEvent) {
        match event {
            LayoutEvent::ButtonSlideRailSelectedIndexChanged {
                name,
                selected_index,
            } if name == "settings-nav" => {
                self.page = usize::from(selected_index).min(PAGE_COUNT - 1);
            }
            LayoutEvent::ComboChanged { name, index } => {
                if name == "theme-select" {
                    self.theme_selected = index;
                }
            }
            LayoutEvent::SwitchChanged { name, value } => self.set_switch(&name, value),
            LayoutEvent::CheckBoxChanged { name, value } => self.set_check(&name, value),
            LayoutEvent::RadioButtonChanged {
                name, index, value, ..
            } => {
                if value {
                    let index = usize::try_from(index).unwrap_or(0);
                    if name.starts_with("en-corr-") {
                        self.english_correction = index.min(2);
                    } else if name.starts_with("arrangement-") {
                        self.arrangement = index.min(1);
                    } else if name.starts_with("simp-") {
                        self.simp_trad = index.min(1);
                    } else if name.starts_with("status-tip-") {
                        self.status_tip = index.min(2);
                    } else if name.starts_with("input-scheme-") {
                        self.input_scheme = index.min(2);
                        self.input_status = format!(
                            "已切换到「{}」，输入法服务会自动重读（演示）。",
                            ["全键拼音", "双键拼音", "形码输入"][self.input_scheme]
                        );
                    } else if name.starts_with("input-full-half-") {
                        self.full_half = index.min(2);
                    }
                }
            }
            LayoutEvent::NumericSlideRailChanged { name, value } => match name.as_str() {
                "translate-need-times" => self.translate_need_times = value.clamp(3, 10),
                "candidate-count" => self.candidate_count = value.clamp(1, 9),
                "association-count" => self.association_count = value.clamp(0, 10),
                "sentence-delay" => self.sentence_delay = value.clamp(0, 5),
                "zhiyi-threads" => self.zhiyi_threads = value.clamp(1, 32),
                _ => {}
            },
            LayoutEvent::TextChanged { name, text } => match name.as_str() {
                "candidate-min-width" => self.candidate_min_width = text,
                "item-max-width" => self.item_max_width = text,
                "program-query" => self.program_query = text,
                "phrase-text" => self.phrase_form.text = text,
                "phrase-title" => self.phrase_form.title = text,
                "phrase-code" => self.phrase_form.code = text,
                "phrase-position" => self.phrase_form.position = text,
                "theme-new-name" => self.theme_new_name = text,
                _ => {}
            },
            LayoutEvent::ColorChanged { name, color } => {
                if let Some(index) = name.strip_prefix("theme-color-")
                    && let Ok(index) = index.parse::<usize>()
                    && let Some(slot) = self.theme_colors.get_mut(index)
                {
                    *slot = rgba_hex(color);
                    self.theme_status = "颜色已改动，点「确认保存」写入草稿（演示）。".to_owned();
                }
            }
            LayoutEvent::FontChanged { name, selection } => {
                if let Some(index) = name.strip_prefix("font-")
                    && let Ok(index) = index.parse::<usize>()
                {
                    if let Some(family) = self.font_family.get_mut(index) {
                        *family = selection.family.clone();
                    }
                    if let Some(size) = self.font_size.get_mut(index) {
                        *size = selection.size;
                    }
                    self.candidate_status = format!(
                        "字体已改为 {} {}（演示）。",
                        selection.family, selection.size
                    );
                }
            }
            LayoutEvent::ButtonClicked { name } => self.click(&name),
            _ => {}
        }
    }

    fn set_switch(&mut self, name: &str, value: bool) {
        match name {
            "translate-enabled" => self.translate_enabled = value,
            "use-jian-pin" => self.use_jian_pin = value,
            "mixture-input" => self.mixture_input = value,
            "show-raw-input" => self.show_raw_input = value,
            "dual-mixture" => self.dual_mixture = value,
            "aux-using" => self.aux_using = value,
            "candidate-aux" => self.candidate_aux = value,
            "shape-mixture" => self.shape_mixture = value,
            "shape-unique" => self.shape_unique = value,
            "shape-fifth" => self.shape_fifth = value,
            "auto-reverse" => self.auto_reverse = value,
            "smart-symbols" => self.smart_symbols = value,
            "half-wide-after-digit" => self.half_wide_after_digit = value,
            "special-input-word" => self.special_input_word = value,
            "caps-lock-backspace" => self.caps_lock_backspace = value,
            "v-mode-seconds" => self.v_mode_seconds = value,
            "compact" => self.compact = value,
            "show-more" => self.show_more = value,
            "rare-items" => self.rare_items = value,
            "use-default-phrases" => self.use_default_phrases = value,
            "script-hotkeys" => self.script_hotkeys = value,
            "auto-disable" => self.auto_disable = value,
            "show-bar" => self.show_bar = value,
            "auto-hide-bar" => self.auto_hide_bar = value,
            "prefer-gpu" => self.prefer_gpu = value,
            "verbose-log" => self.verbose_log = value,
            "learning" => self.learning = value,
            "input-log" => self.input_log = value,
            _ => {
                if let Some(index) = row_action(name, "enabled")
                    && let Some(script) = self.scripts.get_mut(index)
                {
                    script.enabled = value;
                }
            }
        }
    }

    fn set_check(&mut self, name: &str, value: bool) {
        if let Some(rest) = name.strip_prefix("fuzzy-")
            && let Ok(index) = rest.parse::<usize>()
            && let Some(slot) = self.fuzzy.get_mut(index)
        {
            *slot = value;
        } else if let Some(rest) = name.strip_prefix("mapping-")
            && let Ok(index) = rest.parse::<usize>()
            && let Some(slot) = self.mapping.get_mut(index)
        {
            *slot = value;
        } else if let Some(rest) = name.strip_prefix("pairwise-")
            && let Ok(index) = rest.parse::<usize>()
            && let Some(slot) = self.pairwise.get_mut(index)
        {
            *slot = value;
        }
    }

    fn click(&mut self, name: &str) {
        if let Some(index) = row_action(name, "edit") {
            self.edit_phrase(self.phrase_page * PAGE_SIZE + index);
            return;
        }
        if let Some(index) = row_action(name, "remove") {
            self.remove_phrase(self.phrase_page * PAGE_SIZE + index);
            return;
        }
        match name {
            "translate-reset" => self.reset_translate(),
            "phrase-prev" => self.phrase_page = self.phrase_page.saturating_sub(1),
            "phrase-next" => {
                self.phrase_page = (self.phrase_page + 1).min(page_count(self.phrases.len()) - 1)
            }
            "phrase-save" => self.save_phrase(),
            "phrase-cancel" => {
                self.phrase_edit = None;
                self.phrase_form = PhraseForm::default();
            }
            "dictionary-import" => {
                self.dict_rows.push(DictRow {
                    name: "imported.db",
                    detail: "刚导入的词库 · 1,024 条（演示）",
                });
                self.dictionary_status = "导入完成：成功 1 个，失败 0 个（演示）。".to_owned();
            }
            "program-add" => {
                let query = self.program_query.trim();
                if !query.is_empty() && !self.programs.iter().any(|program| program == query) {
                    self.programs.push(query.to_owned());
                }
                self.program_query.clear();
            }
            "theme-new" => {
                self.theme_new_name.clear();
                self.theme_status = "输入新主题名字后点「确认保存」（演示）。".to_owned();
            }
            "theme-refresh" => {
                self.theme_names =
                    vec!["Default".to_owned(), "Paper".to_owned(), "Night".to_owned()];
                self.theme_status = "已刷新主题列表（演示）。".to_owned();
            }
            "theme-apply" => {
                let name = self
                    .theme_names
                    .get(self.theme_selected)
                    .cloned()
                    .unwrap_or_else(|| "Default".to_owned());
                self.theme_status = format!("已应用「{name}」，输入法服务正在重启（演示）。");
            }
            "theme-import" => {
                self.theme_names.push("Imported".to_owned());
                self.theme_status =
                    "已导入「Imported」；点「应用主题」让三个窗口换上（演示）。".to_owned();
            }
            "theme-export" => {
                self.theme_status = "已导出当前主题到桌面（演示）。".to_owned();
            }
            "theme-save" => {
                let name = self.theme_new_name.trim();
                if name.is_empty() {
                    self.theme_status = "先给新主题起个名字。".to_owned();
                } else {
                    self.theme_names.push(name.to_owned());
                    self.theme_status = format!("已保存「{name}」（演示）。");
                    self.theme_new_name.clear();
                }
            }
            "script-refresh-online" => {
                self.remote_loaded = true;
                self.script_status = "在线脚本列表已加载（演示）。".to_owned();
            }
            "script-open-dir" => {
                self.script_status = "已打开脚本目录（演示）。".to_owned();
            }
            "script-restart" => {
                self.script_status = "已请输入法服务重启，几秒后生效（演示）。".to_owned();
            }
            "open-data-dir" => {
                self.debug_status = "已打开数据目录（演示）。".to_owned();
            }
            "open-log-dir" => {
                self.debug_status = "已打开日志目录（演示）。".to_owned();
            }
            "export-logs" => {
                self.debug_status = "已把日志打包到桌面（演示）。".to_owned();
            }
            "clear-log" => {
                self.debug_status = "已清空输入日志（演示）。".to_owned();
            }
            "open-github" => {
                self.debug_status = "已在浏览器打开 GitHub 页面（演示）。".to_owned();
            }
            "open-manual" => {
                self.debug_status = "已打开帮助手册（演示）。".to_owned();
            }
            "open-thanks" => {
                self.debug_status = "已打开致谢清单（演示）。".to_owned();
            }
            _ => {
                if let Some(index) = row_action(name, "install")
                    && let Some(row) = self.remote_rows.get(index)
                {
                    let name = row.name.to_owned();
                    self.script_status =
                        format!("已获取「{name}」；点「重启输入法服务」生效（演示）。");
                } else if let Some(index) = row_action(name, "script-remove")
                    && index < self.scripts.len()
                {
                    self.scripts.remove(index);
                    self.script_status = "已删除脚本（演示）。".to_owned();
                } else if let Some(index) = row_action(name, "script-edit") {
                    if let Some(script) = self.scripts.get(index) {
                        self.script_status = format!("已用记事本打开「{}」（演示）。", script.name);
                    }
                } else if let Some(index) = row_action(name, "dict-remove")
                    && index < self.dict_rows.len()
                {
                    let removed = self.dict_rows.remove(index);
                    self.dictionary_status =
                        format!("已移除「{}」，输入法将自动更新（演示）。", removed.name);
                } else if let Some(index) = row_action(name, "program-remove")
                    && index < self.programs.len()
                {
                    self.programs.remove(index);
                }
            }
        }
    }
}

impl Application for SettingsDemo {
    fn update(&mut self, ctx: &mut Context) {
        for event in ctx.events() {
            match event {
                AppEvent::Key { vk, pressed: true } if *vk == 0x1B => {
                    if self.layout.popup_open() {
                        self.layout.close_popups();
                        return;
                    }
                    ctx.close();
                    return;
                }
                AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
                AppEvent::MouseLeft => self.pointer = None,
                _ => {}
            }
        }
        for event in self.layout.update(ctx) {
            self.handle_layout_event(event);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::default();
        let (width, height) = ctx.size();
        // 页面高度 = 客户区 − 标题栏 − 页面上下 padding − 导航高度 − 导航与页面的间距。
        let page_height =
            (height - theme.title_bar().height - PAGE_PADDING * 2.0 - RAIL_HEIGHT - COLUMN_GAP)
                .max(120.0);
        let data = self.data(page_height);
        if let Some(preview) = &self.preview {
            for name in ["theme-preview", "theme-preview-bar", "theme-preview-tip"] {
                self.layout.set_image(name, Arc::clone(preview));
            }
        }
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        if let Some((x, y)) = self.pointer {
            view.pointer(x, y);
        }
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        view.build_with_shaper(ctx)
    }
}
