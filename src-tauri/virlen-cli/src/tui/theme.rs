//! TUI 配色 —— 唯一的颜色来源（渲染层不再出现字面量 `Color::…`）。
//!
//! 口径与桌面端一致：取「品牌基色 + 暗色档派生」（见 `src/ui/theme/accentPalette.ts` 的
//! `ACCENT_MIX.darkPrimaryBrand = 0.82`：`#4f46e5` 提到 `#6f67ea` 才在深底上跳得出来）。
//! 其余灰阶是**中性偏靛**的一档，避免纯灰在彩色终端里显得脏。
//!
//! 三套主题（`VIRLEN_CLI_THEME`）：
//! * `dark`（默认）：深底终端；面板/代码块有底色（opencode 的「亮面板 + 左侧竖条」靠它）；
//! * `light`：浅底终端，面板色改为浅灰；
//! * `mono`：不写任何底色与 24 位色（只保留「加粗 / 反显」）；`NO_COLOR` 也落到这里。
//!
//! ⚠️ 真彩（`Color::Rgb`）在 Windows 10 1703+ 的 conhost / Windows Terminal 都支持；`mono`
//! 是给不支持真彩的终端与「重定向到文件」场景留的退路。

use ratatui::style::{Color, Style};
use std::sync::OnceLock;

/// 一套主题
#[derive(Debug, Clone, Copy)]
pub(crate) struct Theme {
    /// 是否涂底色（`mono` 下为 false：只靠符号与字重区分面板）
    pub fills: bool,
    /// 品牌强调色（左侧竖条、标题、选中项）
    pub accent: Color,
    /// 强调色的暗一档（未选中的项、次要强调）
    pub accent_dim: Color,
    /// 面板底色（用户消息块 / 输入块）
    pub raised: Color,
    /// 选中底景（鼠标拖选的高亮；`mono` 下是 `Reset`，那边改用反显）
    pub selection: Color,
    /// 代码块底色
    pub code_bg: Color,
    /// 正文
    pub text: Color,
    /// 次要文本（工具行、元信息、提示）
    pub muted: Color,
    /// 更弱的一档（分隔线、时间戳）
    pub faint: Color,
    pub success: Color,
    pub error: Color,
    pub warning: Color,
    /// markdown 专项
    pub heading: Color,
    pub strong: Color,
    pub emph: Color,
    pub link: Color,
    pub inline_code: Color,
    pub quote: Color,
    /// 代码高亮的四档
    pub comment: Color,
    pub string: Color,
    pub number: Color,
    pub keyword: Color,
}

impl Theme {
    const fn dark() -> Self {
        Self {
            fills: true,
            accent: Color::Rgb(0x6f, 0x67, 0xea),
            accent_dim: Color::Rgb(0x51, 0x4b, 0xa8),
            raised: Color::Rgb(0x21, 0x21, 0x2d),
            // 比面板亮一点、保留黄紫调：高亮落在用户块（`raised`）与普通底上都能看出来
            selection: Color::Rgb(0x3f, 0x3a, 0x86),
            code_bg: Color::Rgb(0x1a, 0x1a, 0x24),
            text: Color::Rgb(0xd9, 0xd9, 0xe3),
            muted: Color::Rgb(0x9a, 0x9a, 0xac),
            faint: Color::Rgb(0x63, 0x63, 0x74),
            success: Color::Rgb(0x7f, 0xd8, 0x8f),
            error: Color::Rgb(0xe0, 0x6c, 0x75),
            warning: Color::Rgb(0xf5, 0xa7, 0x42),
            heading: Color::Rgb(0x8d, 0x86, 0xf5),
            strong: Color::Rgb(0xf5, 0xa7, 0x42),
            emph: Color::Rgb(0xe5, 0xc0, 0x7b),
            link: Color::Rgb(0x6f, 0x67, 0xea),
            inline_code: Color::Rgb(0x7f, 0xd8, 0x8f),
            quote: Color::Rgb(0xe5, 0xc0, 0x7b),
            comment: Color::Rgb(0x6b, 0x6b, 0x7d),
            string: Color::Rgb(0x7f, 0xd8, 0x8f),
            number: Color::Rgb(0xf5, 0xa7, 0x42),
            keyword: Color::Rgb(0xb4, 0x8d, 0xf0),
        }
    }

    const fn light() -> Self {
        Self {
            fills: true,
            accent: Color::Rgb(0x4f, 0x46, 0xe5),
            accent_dim: Color::Rgb(0x6f, 0x69, 0xd8),
            raised: Color::Rgb(0xf1, 0xf1, 0xf7),
            selection: Color::Rgb(0xcc, 0xc9, 0xf6),
            code_bg: Color::Rgb(0xe8, 0xe8, 0xf0),
            text: Color::Rgb(0x1f, 0x1f, 0x2a),
            muted: Color::Rgb(0x5f, 0x5f, 0x70),
            faint: Color::Rgb(0x8a, 0x8a, 0x9c),
            success: Color::Rgb(0x1f, 0x7a, 0x3f),
            error: Color::Rgb(0xc0, 0x2b, 0x33),
            warning: Color::Rgb(0x9a, 0x63, 0x00),
            heading: Color::Rgb(0x3f, 0x39, 0xc9),
            strong: Color::Rgb(0x9a, 0x63, 0x00),
            emph: Color::Rgb(0x7a, 0x5c, 0x00),
            link: Color::Rgb(0x4f, 0x46, 0xe5),
            inline_code: Color::Rgb(0x1f, 0x7a, 0x3f),
            quote: Color::Rgb(0x7a, 0x5c, 0x00),
            comment: Color::Rgb(0x7a, 0x7a, 0x88),
            string: Color::Rgb(0x1f, 0x7a, 0x3f),
            number: Color::Rgb(0x9a, 0x63, 0x00),
            keyword: Color::Rgb(0x6d, 0x28, 0xd9),
        }
    }

    /// 无色主题：不写底色、不写 24 位色，只保留反显 / 加粗（最保守的一档）
    const fn mono() -> Self {
        Self {
            fills: false,
            accent: Color::Reset,
            accent_dim: Color::Reset,
            raised: Color::Reset,
            selection: Color::Reset,
            code_bg: Color::Reset,
            text: Color::Reset,
            muted: Color::Reset,
            faint: Color::Reset,
            success: Color::Reset,
            error: Color::Reset,
            warning: Color::Reset,
            heading: Color::Reset,
            strong: Color::Reset,
            emph: Color::Reset,
            link: Color::Reset,
            inline_code: Color::Reset,
            quote: Color::Reset,
            comment: Color::Reset,
            string: Color::Reset,
            number: Color::Reset,
            keyword: Color::Reset,
        }
    }

    /// 面板底色（`mono` 下退回 `Reset`，调用方据此决定要不要涂满整行）
    pub(crate) fn panel(self) -> Style {
        if self.fills {
            Style::default().bg(self.raised)
        } else {
            Style::default()
        }
    }

    /// 品牌竖条：`▌` + 强调色，落在面板底色上
    pub(crate) fn bar(self) -> Style {
        let s = Style::default().fg(self.accent);
        if self.fills {
            s.bg(self.raised)
        } else {
            s
        }
    }

    pub(crate) fn dim(self) -> Style {
        Style::default().fg(self.muted)
    }

    pub(crate) fn faint_style(self) -> Style {
        Style::default().fg(self.faint)
    }

    pub(crate) fn error_style(self) -> Style {
        Style::default().fg(self.error)
    }
}

/// 进程级主题（读一次环境变量）
pub(crate) fn theme() -> &'static Theme {
    static THEME: OnceLock<Theme> = OnceLock::new();
    THEME.get_or_init(|| {
        // `NO_COLOR`（https://no-color.org）优先于自选主题：它是用户的明确表态
        if std::env::var_os("NO_COLOR").is_some() {
            return Theme::mono();
        }
        match std::env::var("VIRLEN_CLI_THEME")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "light" => Theme::light(),
            "mono" | "none" | "plain" => Theme::mono(),
            _ => Theme::dark(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_theme_fills_panels_and_has_a_brand_accent() {
        let t = Theme::dark();
        assert!(t.fills, "暗色主题要涂面板底色（左侧竖条与输入块靠它成形）");
        assert_eq!(
            t.accent,
            Color::Rgb(0x6f, 0x67, 0xea),
            "品牌色 = #4f46e5 的暗色档"
        );
        assert_ne!(t.raised, Color::Reset);
        assert_ne!(t.code_bg, t.raised, "代码块底色要能跟面板区分开");
    }

    #[test]
    fn mono_theme_never_paints_backgrounds() {
        let t = Theme::mono();
        assert!(!t.fills);
        // 面板样式不带 bg —— 无色终端上涂底色等于把字也糊掉
        assert_eq!(t.panel().bg, None);
        assert_eq!(t.bar().bg, None);
    }
    /// 颜色只在这里出现：渲染层不该有能力挑一套「自己的」色板
    #[test]
    fn theme_is_a_singleton() {
        let a = theme() as *const Theme;
        let b = theme() as *const Theme;
        assert_eq!(a, b);
    }
}
