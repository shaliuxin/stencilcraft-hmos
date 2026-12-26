//! OHOS headless 装配：对应上游 `framework::install`，去掉 winit 窗口依赖。
//!
//! `craft_ui::shell::embed::install` 需要 `InstallSpec`（shell 能力 + 窗口系统 + 剪贴板 +
//! 上游窗口帧策略）。OHOS 上窗口由 ArkTS/XComponent 持有，所以这里沿用上游
//! `framework::install_headless` 的 headless 路径，但提供 `SystemWindows`、`SystemReader`
//! 与基于 `EventClipboard` 的 ArkTS pasteboard 桥。

use craft_host::target::{Backend, Caps, ShellInfo};
use craft_platform::clipboard::{Clipboard, EventClipboard, Flavor};
use craft_ui::fonts::{FontCandidates, I18nScripts, SystemCandidates, UiFonts};
use craft_ui::runtime::InstallSpec;
use craft_ui::runtime::env::SystemReader;
use craft_ui::shell::embed;
use craft_window::{Prefix, policy::{self, TitleBarPref}};
use craft_window::system::SystemWindows;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU64, Ordering},
};

/// 每帧递增的 pass 计数器：EventClipboard 用它判断 offering 是否属于当前帧。
static PASS: AtomicU64 = AtomicU64::new(1);
/// ArkTS 贴入文本的投递句柄（由 install_runtime 初始化）。
static LATE_OFFERS: OnceLock<craft_platform::clipboard::LateOffers> = OnceLock::new();

/// 渲染线程每帧调用一次，推进 EventClipboard 的 pass。
pub fn next_pass() {
    PASS.fetch_add(1, Ordering::Relaxed);
}

/// ArkTS 粘贴板内容送达时调用：向 craft-ui 投一次 paste offer 并唤醒重绘。
pub fn feed_paste(text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(late) = LATE_OFFERS.get() {
        late.offer(vec![Flavor::new("text/plain", text.as_bytes().to_vec())]);
        crate::request_repaint();
    }
}

/// OHOS 系统 CJK 字体候选（检查清单 §7 铁律：宿主直接喂系统字体路径）。
///
/// craft-ui 的按需加载器默认用 [`SystemCandidates`] 扫系统字体目录（Linux 走 fontconfig、
/// macOS/Windows 走字体目录），OHOS 一个都扫不到，翻译命中的中文全部回落成 tofu 竖条。
/// 真机 `/system/fonts/HarmonyOS_Sans_SC.ttf` / `_TC.ttf` 世界可读，宿主把这两条路径喂给
/// 按需加载器：遇到缺字形时读文件、注册字形面，中文即可正常渲染。
pub(crate) struct OhosCjkFonts;

impl FontCandidates for OhosCjkFonts {
    fn files(&self, script: &str, han: Option<craft_i18n::Han>) -> Vec<std::path::PathBuf> {
        if script != "Hani" {
            return Vec::new();
        }
        let sc = "/system/fonts/HarmonyOS_Sans_SC.ttf";
        let tc = "/system/fonts/HarmonyOS_Sans_TC.ttf";
        match han {
            Some(craft_i18n::Han::Traditional) | Some(craft_i18n::Han::HongKong) => {
                vec![tc.into(), sc.into()]
            }
            _ => vec![sc.into(), tc.into()],
        }
    }

    fn covers(&self, data: &[u8], c: char) -> Option<u32> {
        SystemCandidates.covers(data, c)
    }
}

/// UI 字体栈：按当前语言选脚本，并挂上 OHOS 系统 CJK 按需候选。
pub(crate) fn ui_fonts_for(lang: craft_i18n::Lang) -> UiFonts<'static> {
    // ac_init 在 spawn 渲染线程前已把系统 locale 写进 CRAFT_SYSTEM_LOCALE（见 lib.rs）。
    let locale = std::env::var("CRAFT_SYSTEM_LOCALE").unwrap_or_default();
    UiFonts::new(&I18nScripts)
        .ui_language(crate::i18n::code(lang))
        .os_locale(&locale)
        .on_demand(Arc::new(OhosCjkFonts))
}

/// 由 render 循环调用一次，在 egui Context 上安装 craft-ui 运行时。
pub fn install_runtime(ctx: &egui::Context) -> Result<(), String> {
    let decision = policy::decide_for(
        Prefix::new("STENCILCRAFT"),
        Backend::from_env(),
        TitleBarPref::Integrated,
    );
    let wake = crate::framework::root_wake(ctx);
    let system = SystemReader::start(move || wake.wake());

    let mut shell = ShellInfo::default();
    shell.caps.remove(Caps::NATIVE_MENU_BAR);
    shell = shell.backend(Backend::from_env());
    let clipboard = EventClipboard::new(
        || PASS.load(Ordering::Relaxed),
        |flavors| {
            // Copy / Cut：把首个纯文本风味交给 ArkTS pasteboard。
            if let Some(text) = flavors.iter().find(|f| f.mime == "text/plain")
                && let Ok(s) = std::str::from_utf8(&text.data)
            {
                crate::notify_arkts(0, "clipboard_set", s, &[]);
            }
            Ok(0)
        },
    )
    .with_wake({
        let ctx = ctx.clone();
        move || ctx.request_repaint()
    });
    let _ = LATE_OFFERS.set(clipboard.late_offers());

    let spec = InstallSpec::new(shell, Arc::new(SystemWindows))
        .app_id("stencilcraft")
        .system(system)
        .clipboard(Clipboard::new(clipboard))
        .frame(decision);

    let lang = crate::i18n::current();
    let codes: Vec<&'static str> = crate::i18n::languages().iter().map(|l| l.code).collect();
    let fonts = ui_fonts_for(lang).languages(&codes);
    embed::install(ctx, spec, &fonts)
        .map(|_| ())
        .map_err(|error| format!("the runtime could not be installed: {error}"))
}
