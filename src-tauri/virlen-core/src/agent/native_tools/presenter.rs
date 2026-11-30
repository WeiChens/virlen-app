//! 工具结果的两套投影 —— 模型侧的 `text` 与界面侧的 `ui_data` 都从**同一份数据**派生。
//!
//! 为什么要这一层：`text` 进模型上下文（固定英文、有 token 预算、要带「下一步该干什么」的提示），
//! `ui_data` 进界面**并且会落库**（`messages.ui_data`，长期保留）。两者各自手写一遍必然分叉 ——
//! 典型症状：`text` 里写着「还有 N 行未显示」，`ui_data` 却没有 `remainingLines`，界面只能装作
//! 没截断；或者失败时抛一个裸字符串，`ui_data` 整份丢掉，用户看到的是英文原句。
//!
//! 纪律：工具只产出 [`ToolOutcome`]（结构化数据 / 结构化失败），投影集中在 [`ToolSpec::present`]。
//! 新增工具时**不要在 `execute` 里拼文案**，也不要在两个投影里各算一次统计。

use super::NativeToolOutcome;
use serde_json::Value;

// ==================== 结构化结果 ====================

/// 工具执行结果 —— 二态；`Data` 的具体类型由各工具的 [`ToolSpec::Data`] 决定。
///
/// 交互（`user_choice`）与暂存不在这层：它们本来就没有 `text` / `ui_data` 两个投影，
/// 直接返回 [`NativeToolOutcome::Interaction`] / [`NativeToolOutcome::Shelved`]。
#[derive(Debug, Clone)]
pub enum ToolOutcome<D> {
    /// 正常产出：由 `present` 投影成 `text` + `ui_data`
    Data(D),
    /// 失败：`code` 稳定（前端据此本地化），`text` 为模型侧英文原句
    Fail(ToolFailure),
}

/// 结构化失败。
///
/// `code` 必须是稳定标识（`invalid_argument` / `not_found` / `read_failed` …），界面按它选文案；
/// `text` 保持英文原句给模型（不要 i18n）。
///
/// `code` 一定会落地成 `ui_data.errorKind`（见 [`ToolSpec::present_failure`]）—— 所以即使没有
/// 其他结构化字段，失败也**不会**是「`ui_data: None`」，界面永远有本地化依据。
#[derive(Debug, Clone)]
pub struct ToolFailure {
    pub code: &'static str,
    pub text: String,
    /// 失败侧也可以带结构化字段（例如出错的文件路径），界面据此本地化
    pub ui_data: Option<Value>,
}

impl ToolFailure {
    pub fn new(code: &'static str, text: impl Into<String>) -> Self {
        Self {
            code,
            text: text.into(),
            ui_data: None,
        }
    }

    /// 附带结构化字段：自动补 `errorKind`（与既有 `uiData.errorKind` 约定一致）
    pub fn with_ui(mut self, ui_data: Value) -> Self {
        self.ui_data = Some(with_error_kind(ui_data, self.code));
        self
    }

    /// 失败侧的 `ui_data`：没字段时也要带上 `errorKind`（界面永远有本地化依据）
    fn ui_or_code_only(&self) -> Value {
        with_error_kind(
            self.ui_data
                .clone()
                .unwrap_or_else(|| Value::Object(Default::default())),
            self.code,
        )
    }
}

/// 一套投影的结果。
#[derive(Debug, Clone)]
pub struct Presenter {
    /// 模型侧文本：固定英文、有界、带下一步提示
    pub text: String,
    /// 界面侧结构：语言无关、**会落库**，必须有界
    pub ui_data: Option<Value>,
}

// ==================== 工具规格 ====================

/// 「一个工具 = 一份数据 + 一套投影」。
///
/// 实现方只需要写 `present`：`text` 与 `ui_data` 都从同一份 `Data` 出，漏字段就编译不过
/// （字段在 `Data` 上，两个投影一起看）。失败投影默认走「原句 + 原 uiData」，
/// 需要额外字段时覆盖 `present_failure`。
pub trait ToolSpec {
    type Data;

    fn present(data: &Self::Data) -> Presenter;

    /// 默认投影：原句 + 原 `ui_data`，**且保证带 `errorKind`**。
    ///
    /// `ui_data: None` 的失败等于把界面逼回「贴英文原句」—— 所以这里兜底把 `code` 写成
    /// `errorKind`（工具侧用 [`ToolFailure::with_ui`] 带的字段一概保留）。
    fn present_failure(failure: &ToolFailure) -> Presenter {
        Presenter {
            text: failure.text.clone(),
            ui_data: Some(failure.ui_or_code_only()),
        }
    }
}

/// 把 `errorKind` 写进 `ui_data`（幂等：已有就保留工具侧给的）。
fn with_error_kind(mut ui: Value, code: &str) -> Value {
    if let Some(map) = ui.as_object_mut() {
        if !map.contains_key("errorKind") {
            map.insert("errorKind".into(), Value::String(code.to_string()));
        }
    }
    ui
}

/// 失败 → 引擎结果，**不经 `Data` 层**。
///
/// 给两类地方用：
/// 1. 数据与文本本来就一处组装、拆 `Data` 没有收益的工具（`service` 这类围绕活进程的）；
/// 2. 只有失败分支需要报错的早返路径。
///
/// 与 [`project`] 的 `Fail` 分支同一条出口：文本进 `content`、`errorKind` 一定落地在 `ui_data`。
pub fn fail(failure: ToolFailure) -> NativeToolOutcome {
    NativeToolOutcome::Error {
        content: failure.text.clone(),
        ui_data: Some(failure.ui_or_code_only()),
    }
}

/// 把结构化结果投影成引擎认识的 [`NativeToolOutcome`]。
///
/// 这是**唯一**的落地口：`Data` → `Value`（Completed），`Fail` → `Error`（Failed，仍带 `ui_data`，
/// 界面才能本地化而不是贴英文）。
pub fn project<S: ToolSpec>(outcome: ToolOutcome<S::Data>) -> NativeToolOutcome {
    match outcome {
        ToolOutcome::Data(data) => {
            let presenter = S::present(&data);
            NativeToolOutcome::Value {
                content: presenter.text,
                ui_data: presenter.ui_data,
            }
        }
        ToolOutcome::Fail(failure) => {
            let presenter = S::present_failure(&failure);
            NativeToolOutcome::Error {
                content: presenter.text,
                ui_data: presenter.ui_data,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Demo;

    impl ToolSpec for Demo {
        type Data = (String, usize);

        fn present(data: &Self::Data) -> Presenter {
            Presenter {
                text: format!("{}: {}", data.0, data.1),
                ui_data: Some(json!({ "name": data.0, "count": data.1 })),
            }
        }
    }

    #[test]
    fn data_goes_through_single_presenter() {
        let outcome = project::<Demo>(ToolOutcome::Data(("a".into(), 2)));
        match outcome {
            NativeToolOutcome::Value { content, ui_data } => {
                assert_eq!(content, "a: 2");
                assert_eq!(ui_data, Some(json!({ "name": "a", "count": 2 })));
            }
            other => panic!("expected Value, got {other:?}"),
        }
    }

    /// 失败也带结构化字段：界面按 `errorKind` + 路径本地化，而不是贴英文原句
    #[test]
    fn failure_uses_error_channel_and_keeps_ui_data() {
        let failure = ToolFailure::new("read_failed", "Error: failed to read file — nope")
            .with_ui(json!({ "path": "C:/x.txt" }));
        let outcome = project::<Demo>(ToolOutcome::Fail(failure));
        match outcome {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, "Error: failed to read file — nope");
                assert_eq!(
                    ui_data,
                    Some(json!({ "path": "C:/x.txt", "errorKind": "read_failed" }))
                );
            }
            other => panic!("expected Error, got {other:?}"),
        }
    }

    /// 不带任何结构化字段的失败：`errorKind` 仍然要落地（否则界面只能贴英文）
    #[test]
    fn bare_failure_still_carries_error_kind() {
        let outcome = project::<Demo>(ToolOutcome::Fail(ToolFailure::new(
            "not_found",
            "Error: nope",
        )));
        match outcome {
            NativeToolOutcome::Error { ui_data, .. } => {
                assert_eq!(ui_data, Some(json!({ "errorKind": "not_found" })));
            }
            other => panic!("expected Error, got {other:?}"),
        }
    }
}
