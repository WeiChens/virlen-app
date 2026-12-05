//! TUI 配色 —— 唯一的颜色来源（渲染层不再出现字面量 `Color::…`）。
//!
//! 口径与桌面端一致：取「品牌基色 + 暗色档派生」（见 `src/ui/theme/accentPalette.ts` 的
//! `ACCENT_MIX.darkPrimaryBrand = 0.82`：`#4f46e5` 提到 `#6f67ea` 才在深底上跳得出来）。
//! 其余灰阶是**中性偏靛**的一档，避免纯灰在彩色终端里显得脏。
//!
//! 主题是**数据**（contract-v4，见 `docs/cli-tui-tech-plan.md` §4.4）：内置三套 + 外置 palette 文件，
//! 运行期可通过 `/theme` 切换（产品 PI）：
//! * `dark`（默认）：深底终端；面板/代码块有底色（opencode 的「亮面板 + 左侧竖条」靠它）；
//! * `light`：浅底终端，面板色改为浅灰；
//! * `mono`：不写任何底色与 24 位色（只保留「加粗 / 反显」）；`NO_COLOR` 也落到这里。
//!
//! 外置 palette：`<数据根>/cli-theme.json` 与 `<数据根>/cli-themes/*.json`（解析失败只记日志，
//! 不影响启动 —— 与 `app_settings` 读失败同口径）。
//!
//! ⚠️ 真彩（`Color::Rgb`）在 Windows 10 1703+ 的 conhost / Windows Terminal 都支持；`mono`
//! 是给不支持真彩的终端与「重定向到文件」场景留的退路。

use ratatui::style::{Color, Style};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// 内置主题名（外置 palette 不许重名覆盖这几套：`/theme dark` 必须永远指的同一件东西）
pub(crate) const BUILTIN_NAMES: [&str; 3] = ["dark", "light", "mono"];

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

/// 一套**有名字**的主题（内置三套 + 外置 palette 统一排进同一张表）
#[derive(Debug, Clone)]
pub(crate) struct NamedTheme {
    pub(crate) name: String,
    pub(crate) theme: Theme,
}

/// 全表（内置三套在前，外置按文件名字母序追加）——首字母引用即完成初始化
static THEMES: OnceLock<Vec<NamedTheme>> = OnceLock::new();
/// 外置 palette（`load_palettes` 在启动时灌入；必须早于第一次 `theme()`）
static EXTRAS: OnceLock<Vec<NamedTheme>> = OnceLock::new();
/// 当前主题在全表里的下标
static CURRENT: AtomicUsize = AtomicUsize::new(0);

fn builtin() -> Vec<NamedTheme> {
    vec![
        NamedTheme {
            name: "dark".to_string(),
            theme: Theme::dark(),
        },
        NamedTheme {
            name: "light".to_string(),
            theme: Theme::light(),
        },
        NamedTheme {
            name: "mono".to_string(),
            theme: Theme::mono(),
        },
    ]
}

/// 全表（只初始化一次）
fn all() -> &'static [NamedTheme] {
    THEMES.get_or_init(|| {
        let mut list = builtin();
        if let Some(extra) = EXTRAS.get() {
            list.extend(extra.iter().cloned());
        }
        if let Some(i) = initial_index(&list) {
            CURRENT.store(i, Ordering::Relaxed);
        }
        list
    })
}

/// 启动时选哪一套：`NO_COLOR` > `VIRLEN_CLI_THEME` > 表里第一项（`dark`）
fn initial_index(list: &[NamedTheme]) -> Option<usize> {
    // `NO_COLOR`（https://no-color.org）优先于自选主题：它是用户的明确表态
    if std::env::var_os("NO_COLOR").is_some() {
        return index_of(list, "mono");
    }
    let want = std::env::var("VIRLEN_CLI_THEME")
        .unwrap_or_default()
        .to_ascii_lowercase();
    match want.as_str() {
        "" => None,
        // `none` / `plain` 是历史别名（老脚本里这么写的）
        "none" | "plain" => index_of(list, "mono"),
        name => index_of(list, name),
    }
}

/// 名字 → 下标（大小写不敏感；找不到 `None`）
fn index_of(list: &[NamedTheme], name: &str) -> Option<usize> {
    list.iter()
        .position(|t| t.name.eq_ignore_ascii_case(name.trim()))
}

fn current_index() -> usize {
    let list = all();
    CURRENT.load(Ordering::Relaxed).min(list.len().saturating_sub(1))
}

/// 进程级主题（可切换：见 [`set_theme`]）
///
/// 返回 `&'static Theme` 而不是 `Theme`（技术方案里写的是后者）：表本身活在整个进程里，
/// 借用它与返回值在调用点上**完全一样**（`let t = theme();` 一处都不用改），而 `Theme` 有 22 个字段，
/// 按值传会让每处 `fn foo(t: &Theme)` 的调用点都要补 `&` —— 收益为零、改动面却是全仓。
pub(crate) fn theme() -> &'static Theme {
    &all()[current_index()].theme
}

/// 全部主题名（`/theme` 面板的候选；顺序 = 展示顺序）
pub(crate) fn theme_names() -> Vec<&'static str> {
    all().iter().map(|t| t.name.as_str()).collect()
}

/// 当前主题名
pub(crate) fn current_theme_name() -> &'static str {
    all()[current_index()].name.as_str()
}

/// 切换主题（`/theme <名称>`）—— 返回**规范名**（大小写已归一），失败给可读的错误
pub(crate) fn set_theme(name: &str) -> Result<&'static str, String> {
    let list = all();
    match index_of(list, name) {
        Some(i) => {
            CURRENT.store(i, Ordering::Relaxed);
            Ok(list[i].name.as_str())
        }
        None => Err(format!(
            "未知主题: {}（可用: {}）",
            name.trim(),
            theme_names().join(" / ")
        )),
    }
}

/// 读外置 palette → 追加到全表（启动时调一次；**必须早于第一次 [`theme`]**）
///
/// 读不到 / 解析失败只记日志：主题是观感，不能因为它拦着用户开工（与 `app_settings` 同口径）。
pub(crate) fn load_palettes(dir: &Path) {
    let mut extras: Vec<NamedTheme> = Vec::new();
    // 单个 `cli-theme.json`（只想要一套时最省事）+ `cli-themes/*.json`（多套）两种写法都认
    let single = dir.join("cli-theme.json");
    if single.is_file() {
        if let Some(t) = read_palette(&single) {
            extras.push(t);
        }
    }
    let many = dir.join("cli-themes");
    let mut files: Vec<std::path::PathBuf> = match std::fs::read_dir(&many) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")))
            .collect(),
        Err(_) => Vec::new(),
    };
    // 目录遍历顺序不确定 → 按文件名排，保证 `/theme` 列表每次启动都一样
    files.sort();
    for path in files {
        if let Some(t) = read_palette(&path) {
            extras.push(t);
        }
    }
    // 内置名不许被覆盖；同名外置只留第一个（`dark` 必须永远指内置那一套）
    extras.retain(|t| !BUILTIN_NAMES.iter().any(|n| t.name.eq_ignore_ascii_case(n)));
    let mut seen: Vec<String> = Vec::new();
    extras.retain(|t| {
        if seen.iter().any(|n| n.eq_ignore_ascii_case(&t.name)) {
            crate::tui::term::log(&format!("palette 重名，已忽略: {}", t.name));
            false
        } else {
            seen.push(t.name.clone());
            true
        }
    });
    if !extras.is_empty() {
        crate::tui::term::log(&format!("已加载外置 palette: {}", extras.len()));
    }
    let _ = EXTRAS.set(extras);
}

fn read_palette(path: &Path) -> Option<NamedTheme> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            crate::tui::term::log(&format!("palette 读取失败 {}: {e}", path.display()));
            return None;
        }
    };
    match parse_palette(&text) {
        Ok(t) => Some(t),
        Err(e) => {
            crate::tui::term::log(&format!("palette 解析失败 {}: {e}", path.display()));
            None
        }
    }
}

/// 解析一份 palette JSON（纯函数：单测直接喂字符串）
///
/// 缺的字段 = `dark` 那一档（用户只想改强调色时不必抄整张表）；认不出的颜色**报错**而不是
/// 静默退回默认 —— 打错一个 `#` 就让整屏变成别的颜色，比直接说「看不懂」更难查。
pub(crate) fn parse_palette(text: &str) -> Result<NamedTheme, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("不是合法 JSON: {e}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "palette 必须是一个 JSON 对象".to_string())?;
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return Err("缺少 name（主题名，用来在 /theme 里选）".to_string());
    }
    let mut t = Theme::dark();
    if let Some(v) = obj.get("fills") {
        t.fills = v.as_bool().ok_or_else(|| "fills 必须是 true / false".to_string())?;
    }
    let slots: [(&str, &mut Color); 21] = [
        ("accent", &mut t.accent),
        ("accentDim", &mut t.accent_dim),
        ("raised", &mut t.raised),
        ("selection", &mut t.selection),
        ("codeBg", &mut t.code_bg),
        ("text", &mut t.text),
        ("muted", &mut t.muted),
        ("faint", &mut t.faint),
        ("success", &mut t.success),
        ("error", &mut t.error),
        ("warning", &mut t.warning),
        ("heading", &mut t.heading),
        ("strong", &mut t.strong),
        ("emph", &mut t.emph),
        ("link", &mut t.link),
        ("inlineCode", &mut t.inline_code),
        ("quote", &mut t.quote),
        ("comment", &mut t.comment),
        ("string", &mut t.string),
        ("number", &mut t.number),
        ("keyword", &mut t.keyword),
    ];
    for (key, slot) in slots {
        let Some(v) = obj.get(key) else { continue };
        let s = v
            .as_str()
            .ok_or_else(|| format!("{key} 必须是颜色字符串（如 \"#6f67ea\"）"))?;
        *slot = parse_color(s).ok_or_else(|| format!("{key} 的颜色看不懂: {s}"))?;
    }
    Ok(NamedTheme { name, theme: t })
}

/// 颜色串 → `Color`：`#rrggbb` / `#rgb` / `reset` / 基础 ANSI 名（大小写不敏感）
fn parse_color(s: &str) -> Option<Color> {
    let lower = s.trim().to_ascii_lowercase();
    match lower.as_str() {
        "reset" | "default" | "none" => return Some(Color::Reset),
        "black" => return Some(Color::Black),
        "red" => return Some(Color::Red),
        "green" => return Some(Color::Green),
        "yellow" => return Some(Color::Yellow),
        "blue" => return Some(Color::Blue),
        "magenta" | "purple" => return Some(Color::Magenta),
        "cyan" => return Some(Color::Cyan),
        "gray" | "grey" => return Some(Color::Gray),
        "darkgray" | "darkgrey" => return Some(Color::DarkGray),
        "white" => return Some(Color::White),
        _ => {}
    }
    let hex = lower.strip_prefix('#')?;
    let nib = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let bytes = hex.as_bytes();
    let (r, g, b) = match bytes.len() {
        // `#abc` = `#aabbcc`（每位的 16 倍展开：`0xa` → `0xaa`）
        3 => (
            nib(bytes[0])? * 17,
            nib(bytes[1])? * 17,
            nib(bytes[2])? * 17,
        ),
        6 => (
            nib(bytes[0])? * 16 + nib(bytes[1])?,
            nib(bytes[2])? * 16 + nib(bytes[3])?,
            nib(bytes[4])? * 16 + nib(bytes[5])?,
        ),
        _ => return None,
    };
    Some(Color::Rgb(r, g, b))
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

    /// 内置三套一定在表里，且顺序就是展示顺序（`dark` 是默认的「第一项」）
    #[test]
    fn builtin_themes_come_first() {
        let names = theme_names();
        assert_eq!(&names[..3], &BUILTIN_NAMES, "{names:?}");
        assert!(names.contains(&"mono"));
    }

    /// palette 解析：只写想改的字段，其余沿用 `dark`
    #[test]
    fn palette_overrides_only_the_given_fields() {
        let t = parse_palette(
            r##"{ "name": "my-dark", "fills": false,
                 "accent": "#123456", "text": "#abc", "warning": "yellow" }"##,
        )
        .expect("合法 palette 应当解析成功");
        assert_eq!(t.name, "my-dark");
        assert!(!t.theme.fills, "显式给出 fills 要生效");
        assert_eq!(t.theme.accent, Color::Rgb(0x12, 0x34, 0x56));
        // `#abc` 按 `#aabbcc` 展开
        assert_eq!(t.theme.text, Color::Rgb(0xaa, 0xbb, 0xcc));
        assert_eq!(t.theme.warning, Color::Yellow);
        // 没给的键沿用 dark（用户不必抄整张表）
        assert_eq!(t.theme.raised, Theme::dark().raised);
        assert_eq!(t.theme.keyword, Theme::dark().keyword);
    }

    /// 打错一个颜色 / 漏了名字都要**报错**：静默退回默认会让用户以为「设了但没效果」
    #[test]
    fn palette_with_a_bad_color_or_no_name_is_an_error() {
        // 颜色串里本身带 `"#`，所以用 `r##…##`（`r#…"#` 会在颜色值那里提前结束）
        assert!(parse_palette(r##"{ "name": "x", "accent": "#12345" }"##).is_err());
        assert!(parse_palette(r##"{ "name": "x", "accent": 12 }"##).is_err());
        assert!(parse_palette(r##"{ "accent": "#123456" }"##).is_err());
        assert!(parse_palette("not json").is_err());
    }

    /// 名字 → 下标：大小写与前后空白不敏感（`/theme LIGHT` 要能用）
    #[test]
    fn index_lookup_is_case_insensitive() {
        let list = builtin();
        assert_eq!(index_of(&list, "light"), Some(1));
        assert_eq!(index_of(&list, "  LiGhT "), Some(1));
        assert_eq!(index_of(&list, "nope"), None);
    }

    /// 切换：`set_theme` 真的改了 `theme()` 看到的那一份，未知名字返回带候选的错误
    ///
    /// ⚠️ 这是**全进程**的开关，切完立刻切回去 —— 并行的渲染类用例在这几微秒里不该看到中间态。
    #[test]
    fn set_theme_switches_the_current_theme() {
        let back = current_theme_name();
        assert_eq!(set_theme("LIGHT"), Ok("light"));
        assert_eq!(current_theme_name(), "light");
        assert_eq!(theme().accent, Theme::light().accent);
        let err = set_theme("nope").expect_err("未知主题必须报错");
        assert!(err.contains("light"), "错误里要列出可用主题: {err}");
        assert_eq!(set_theme(back), Ok(back));
        assert_eq!(current_theme_name(), back);
    }
}
