//! 示例程序的事件分发宏；只用于减少重复的路由 / 单事件控件代码。
//!
//! 这些宏不是 `cloud-ui` 的公开 API，只服务于 demo 的后端整理。

/// 依次调用每个控件的事件处理函数。
macro_rules! route {
    ($self:ident, $ctx:ident, $event:ident; $($handler:ident),+ $(,)?) => {
        $( $self.$handler(&mut *$ctx, $event); )+
    };
}

/// 生成一个只关心 `RegionClicked(name)` 的按钮处理函数。
///
/// 第三个参数是 `|demo, ctx| { ... }` 闭包；不需要 ctx 的控件把第二个参数写成 `_ctx`。
/// 闭包会被装成 `fn(&mut Self, &mut Context)`，因此不能捕获环境。
macro_rules! region_button {
    ($handler:ident, $name:expr, $action:expr) => {
        fn $handler(&mut self, ctx: &mut Context, event: &AppEvent) {
            if let AppEvent::RegionClicked(clicked) = event
                && clicked.as_str() == $name
            {
                let action: fn(&mut Self, &mut Context) = $action;
                action(self, ctx);
            }
        }
    };
}

/// 生成一个复选框 / 开关处理函数；事件里带 bool 值。
macro_rules! bool_control {
    ($handler:ident, $variant:ident, $name:literal, $field:ident, $log:ident) => {
        fn $handler(&mut self, _ctx: &mut Context, event: &AppEvent) {
            if let AppEvent::$variant { name, value } = event
                && name.as_str() == $name
            {
                self.$field = *value;
                self.$log = Some(format!("{name} → {value}"));
            }
        }
    };
}

/// 生成一个单选按钮组处理函数：值为 true 时更新组选中下标。
macro_rules! radio_group {
    ($handler:ident, $prefix:literal, $choice:ident, $log:ident) => {
        fn $handler(&mut self, _ctx: &mut Context, event: &AppEvent) {
            if let AppEvent::RadioButtonChanged {
                name, value: true, ..
            } = event
                && let Some(index) = name
                    .strip_prefix($prefix)
                    .and_then(|index| index.parse::<usize>().ok())
            {
                self.$choice = index;
                self.$log = Some(format!("{name} → 选中"));
            }
        }
    };
}
