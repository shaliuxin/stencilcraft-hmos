//! StencilCraft 鸿蒙原生适配层（NAPI 入口 + egui-wgpu 渲染集成）。
//!
//! 上游 `apps/stencilcraft/src` 以零磁盘改动方式通过 `#[path]` 接入（见 scripts/sync_upstream.py），
//! 适配层只负责：ArkTS 配置反序列化、NAPI 符号、输入事件中转、宿主缝（文件选择器 / 剪贴板 /
//! IME / 语言 / 数据路径）、以及 headless 驱动 `StencilApp` 的 wgpu GLES 渲染循环。

#![allow(dead_code, unused_imports, unused_variables)]
#![allow(clippy::needless_lifetimes)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::too_many_arguments, clippy::type_complexity)]

mod input;
mod render;
mod runtime;

// 上游 main.rs 的模块树在 crate 根展开，保持所有 `crate::*` 路径不变。
include!("upstream_root.rs");

pub(crate) use runtime::install_runtime;
use std::{
    sync::{
        Mutex, OnceLock,
        mpsc::{self, Sender},
    },
    time::Duration,
};

/// 把 `log` crate 的记录转到 hilog：wgpu/wgpu-hal 的 EGL 诊断默认没有 logger 就会丢掉。
#[cfg(target_env = "ohos")]
mod glog {
    use std::ffi::{CString, c_char};

    unsafe extern "C" {
        fn ac_hilog(level: i32, message: *const c_char);
    }

    struct Hilog;

    impl log::Log for Hilog {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &log::Record<'_>) {
            let level = match record.level() {
                log::Level::Error => 2,
                log::Level::Warn => 1,
                _ => 0,
            };
            let line = format!("[{}] {}: {}", record.level(), record.target(), record.args());
            if let Ok(text) = CString::new(line) {
                // SAFETY: 有效的 NUL 结尾 C 字符串；ac_hilog 只读该指针。
                unsafe { ac_hilog(level, text.as_ptr()) };
            }
        }

        fn flush(&self) {}
    }

    static LOGGER: Hilog = Hilog;

    pub fn install() {
        if log::set_logger(&LOGGER).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
    }
}

/// ArkTS 传入的配置（Index.ets 的 NativeConfig 十字段）。
#[derive(serde::Deserialize)]
struct Config {
    files: String,
    #[serde(default)]
    documents: String,
    #[serde(default = "default_scale")]
    scale: f32,
    #[serde(default)]
    language: String,
    #[serde(default, rename = "systemLocale")]
    system_locale: String,
    #[serde(default, rename = "displayP3")]
    display_p3: bool,
    #[serde(default, rename = "systemTheme")]
    system_theme: String,
    #[serde(default)]
    fullscreen: bool,
    #[serde(default, rename = "deviceType")]
    device_type: String,
    #[serde(default, rename = "widthVp")]
    width_vp: f32,
}

fn default_scale() -> f32 {
    1.
}

/// NAPI 线程 → 渲染线程的消息。
pub(crate) enum Message {
    Attach(usize, u32, u32),
    Resize(u32, u32),
    Detach,
    Frame,
    Active(bool),
    Input(input::Input),
    Open(String, Vec<u8>),
    Close,
    Wake(Duration),
}

static SEND: OnceLock<Sender<Message>> = OnceLock::new();
pub(crate) fn send(message: Message) {
    match SEND.get() {
        Some(tx) => {
            let _ = tx.send(message);
        }
        None => {
            log::warn!("stencilcraft send: SEND not initialized, message dropped");
        }
    }
}

/// 渲染线程的 egui Context（供 ArkTS 异步回调请求重绘）。
static EGUI_CTX: OnceLock<egui::Context> = OnceLock::new();

pub(crate) fn set_egui_ctx(ctx: egui::Context) {
    let _ = EGUI_CTX.set(ctx);
}

pub(crate) fn request_repaint() {
    if let Some(ctx) = EGUI_CTX.get() {
        ctx.request_repaint();
    }
}

/// 待提交给 egui 的输入事件队列：NAPI 线程写入，渲染线程 drain 后喂 `ctx.run_ui`。
static PENDING_EVENTS: OnceLock<Mutex<Vec<egui::Event>>> = OnceLock::new();

pub fn push_events(evs: Vec<egui::Event>) {
    let q = PENDING_EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut g) = q.lock() {
        g.extend(evs);
    }
}

pub fn drain_events() -> Vec<egui::Event> {
    if let Some(q) = PENDING_EVENTS.get() {
        if let Ok(mut g) = q.lock() {
            std::mem::take(&mut *g)
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    }
}

// ===================== request-reply 注册表（文件选择 / 剪贴板） =====================

static PENDING_REPLIES: OnceLock<Mutex<std::collections::HashMap<u64, Sender<ReplyResult>>>> = OnceLock::new();
static REPLY_SEQ: OnceLock<std::sync::atomic::AtomicU64> = OnceLock::new();
type ReplyResult = (bool, String);

fn pending_slot() -> &'static Mutex<std::collections::HashMap<u64, Sender<ReplyResult>>> {
    PENDING_REPLIES.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn reply_seq() -> &'static std::sync::atomic::AtomicU64 {
    REPLY_SEQ.get_or_init(|| std::sync::atomic::AtomicU64::new(0))
}

fn register_reply() -> (u64, mpsc::Receiver<ReplyResult>) {
    let id = reply_seq().fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let (tx, rx) = mpsc::channel();
    if let Ok(mut g) = pending_slot().lock() {
        g.insert(id, tx);
    }
    (id, rx)
}

fn ensure_glog() {
    #[cfg(target_env = "ohos")]
    glog::install();
}

/// C++ bridge.cpp 通过 ac_init 传入的线程安全通知回调类型。
pub type Notify = extern "C" fn(id: u64, kind: *const u8, kind_len: usize, data: *const u8, data_len: usize);
static NOTIFY: OnceLock<Notify> = OnceLock::new();

/// 从渲染线程通知 ArkTS（完整 JSON：`{"kind":...,"text":...}`，与 Index.ets receive 对齐）。
pub fn notify_arkts(id: u64, kind: &str, text: &str, data: &[u8]) {
    let Some(notify) = NOTIFY.get() else {
        log::warn!("stencilcraft notify before ac_init; drop kind={kind:?}");
        return;
    };
    let json = format!("{{\"kind\":{},\"text\":{}}}", json_escape(kind), json_escape(text));
    let kind_bytes = json.as_bytes();
    let kind_ptr = if kind_bytes.is_empty() { std::ptr::null() } else { kind_bytes.as_ptr() };
    let data_ptr = if data.is_empty() { std::ptr::null() } else { data.as_ptr() };
    notify(id, kind_ptr, kind_bytes.len(), data_ptr, data.len());
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// ArkTS init(config, callback)
///
/// # Safety
/// `config_ptr`/`config_len` 指向 ArkTS 传入的可读 UTF-8 JSON；`notify` 由 bridge.cpp 保证有效。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_init(config_ptr: *const u8, config_len: usize, notify: Notify) -> bool {
    ensure_glog();
    // SAFETY: 调用方保证指向可读 UTF-8 JSON 缓冲区。
    let config_bytes = unsafe { std::slice::from_raw_parts(config_ptr, config_len) };
    let config_str = match std::str::from_utf8(config_bytes) {
        Ok(s) => s,
        Err(e) => {
            log::error!("stencilcraft config not utf8: {e}");
            return false;
        }
    };
    let config: Config = match serde_json::from_str(config_str) {
        Ok(c) => c,
        Err(e) => {
            log::error!("stencilcraft config parse: {e}");
            return false;
        }
    };

    // ===== 数据路径与语言接线（全部在 spawn 渲染线程之前） =====
    let system_locale = config.system_locale.trim().to_string();
    if !system_locale.is_empty() {
        // SAFETY: 单线程 init 阶段设置一次；craft-i18n 的 system_lang() 与 sys-locale shim 读取。
        unsafe {
            std::env::set_var("CRAFT_SYSTEM_LOCALE", system_locale.clone());
            std::env::set_var("LANG", system_locale);
        }
    }
    let profile = std::path::PathBuf::from(config.files.trim()).join("stencilcraft");
    let exports = std::path::PathBuf::from(config.files.trim()).join("exports");
    for dir in [&profile, &exports] {
        if let Err(e) = std::fs::create_dir_all(dir) {
            log::warn!("stencilcraft cannot create {}: {e}", dir.display());
        }
    }
    // SAFETY: 同上，spawn 前单线程设置；上游 profile::root_with 读取 STENCILCRAFT_CONFIG_DIR。
    unsafe {
        std::env::set_var("STENCILCRAFT_CONFIG_DIR", profile.display().to_string());
    }
    log::info!(
        "stencilcraft data paths: profile={} exports={} locale={}",
        profile.display(),
        exports.display(),
        config.system_locale
    );

    install_picker_hook();

    let (tx, rx) = mpsc::channel::<Message>();
    let _ = SEND.set(tx);
    let _ = NOTIFY.set(notify);

    log::info!(
        "stencilcraft native initialized (lang={}, theme={}, width_vp={})",
        config.language,
        config.system_theme,
        config.width_vp
    );

    std::thread::spawn(move || {
        render::run(rx, config);
    });

    true
}

/// 文件对话框宿主缝（清单 §41）：rfd shim 的 picker hook → request-reply → ArkTS DocumentViewPicker。
/// - open/open_folder → "open"/"folder"，ArkTS 回传沙箱真实路径；
/// - save → "save"，ArkTS 在 filesDir/exports 下生成真实路径供上游 std::fs 写入。
fn install_picker_hook() {
    rfd::set_picker_hook(|request| {
        let kind = match request.kind {
            rfd::PickKind::OpenFile | rfd::PickKind::OpenFiles => "open",
            rfd::PickKind::OpenFolder => "folder",
            rfd::PickKind::SaveFile => "save",
        };
        let (id, rx) = register_reply();
        let text = if request.file_name.is_empty() {
            request.title.clone()
        } else {
            request.file_name.clone()
        };
        log::info!("stencilcraft picker {kind} request id={id} name={text:?}");
        notify_arkts(id, kind, &text, &[]);
        match rx.recv_timeout(Duration::from_secs(300)) {
            Ok((true, path)) => {
                log::info!("stencilcraft picker {kind} picked: {path}");
                Some(std::path::PathBuf::from(path))
            }
            Ok((false, reason)) => {
                log::info!("stencilcraft picker {kind} cancelled: {reason}");
                None
            }
            Err(e) => {
                log::warn!("stencilcraft picker {kind} reply lost: {e}");
                None
            }
        }
    });
}

/// ArkTS input(json)
///
/// # Safety
/// `ptr`/`len` 指向可读 UTF-8 JSON。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_input(ptr: *const u8, len: usize) {
    // SAFETY: 调用方保证指向可读 UTF-8 JSON。
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let Ok(s) = std::str::from_utf8(bytes) else {
        log::error!("stencilcraft input not utf8 ({} bytes)", len);
        return;
    };
    match serde_json::from_str::<input::Input>(s) {
        Ok(parsed) => {
            send(Message::Input(parsed));
        }
        Err(e) => {
            let head: String = s.chars().take(120).collect();
            log::error!("stencilcraft input parse: {e}; head={head:?}");
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ac_active(active: bool) {
    send(Message::Active(active));
}

#[unsafe(no_mangle)]
pub extern "C" fn ac_attach(window: usize, width: u32, height: u32) {
    send(Message::Attach(window, width, height));
}

#[unsafe(no_mangle)]
pub extern "C" fn ac_resize(width: u32, height: u32) {
    send(Message::Resize(width, height));
}

#[unsafe(no_mangle)]
pub extern "C" fn ac_detach() {
    send(Message::Detach);
}

#[unsafe(no_mangle)]
pub extern "C" fn ac_frame() {
    send(Message::Frame);
}

#[unsafe(no_mangle)]
pub extern "C" fn ac_close() {
    send(Message::Close);
}

/// ArkTS reply(id, ok, text, data, len)
///
/// # Safety
/// 指针由调用方保证有效。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_reply(
    id: u64,
    ok: bool,
    text: *const u8,
    text_len: usize,
    data: *const u8,
    data_len: usize,
) {
    // SAFETY: 非空指针由调用方保证指向可读缓冲区，len 与其一致。
    let text_bytes = if text.is_null() {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(text, text_len) }
    };
    let data_bytes = if data.is_null() || data_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, data_len) }
    };
    let payload = std::str::from_utf8(text_bytes).unwrap_or("").to_string();
    log::info!(
        "stencilcraft reply id={id} ok={ok} text_len={} data_len={} payload={payload:?}",
        text_bytes.len(),
        data_bytes.len()
    );
    let sender = pending_slot().lock().ok().and_then(|mut g| g.remove(&id));
    match sender {
        Some(tx) => {
            let _ = tx.send((ok, payload));
        }
        None => {
            log::warn!("stencilcraft reply id={id} has no pending request");
        }
    }
    let _ = data_bytes;
}

/// ArkTS open(name, data, len)
///
/// # Safety
/// 指针由调用方保证有效。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_open(name: *const u8, name_len: usize, data: *const u8, data_len: usize) {
    // SAFETY: name/data 由调用方保证指向可读缓冲区，len 与其一致。
    let name_bytes = unsafe { std::slice::from_raw_parts(name, name_len) };
    let data_bytes = if data.is_null() || data_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, data_len) }
    };
    if let Ok(name_str) = std::str::from_utf8(name_bytes) {
        send(Message::Open(name_str.to_string(), data_bytes.to_vec()));
    }
}
