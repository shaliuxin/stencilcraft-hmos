//! 渲染循环：OHOS NativeWindow(XComponent EGL surface) + wgpu(gles) + egui-wgpu 自绘。
//!
//! 与 NoteCraft / FilmCraft 同栈：headless egui Context，`ctx.run_ui(raw_input, …)` 驱动真实
//! `StencilApp`（eframe::App trait：raw_input_hook / logic / ui / clear_color），
//! 不经 winit / eframe 窗口层。
//!
//! 关窗保存确认（铁律第 1 项）：ArkTS 在 windowWillClose 无条件调 native.close() 拦截；
//! 本循环收到 Message::Close 后不反向推断，而是向下一帧 RawInput 注入
//! `ViewportEvent::Close`，由上游 `StencilApp::logic → framework::close_path` 决策：
//! 发 `CancelClose` = 保留窗口（弹出保存确认）；未发 = 已保存/允许关闭 → notify("close")。

use crate::{input, StencilApp};
use eframe::{App as _, Frame};
use std::{
    ptr::NonNull,
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};
use wgpu::{Color, Device, Instance, Queue, Surface, SurfaceConfiguration, TextureFormat, TextureUsages};

unsafe extern "C" {
    fn ac_request_vsync();
}

fn request_frame() {
    unsafe { ac_request_vsync() };
}

struct Gpu {
    surface: Surface<'static>,
    device: Device,
    queue: Queue,
    config: SurfaceConfiguration,
    #[allow(dead_code)]
    adapter: wgpu::Adapter,
    renderer: egui_wgpu::Renderer,
    ppp: f32,
}

fn attach_window(
    instance: &Instance,
    window: usize,
    width: u32,
    height: u32,
    width_vp: f32,
) -> Result<Gpu, String> {
    let ppp = if width_vp > 1.0 {
        (width as f32 / width_vp).clamp(1.0, 6.0)
    } else {
        1.0
    };
    log::info!("stencilcraft dpi ppp={ppp} (width_px={width}, width_vp={width_vp})");

    let win_ptr = window as *mut std::ffi::c_void;
    let non_null = NonNull::new(win_ptr).ok_or_else(|| "null OHNativeWindow pointer".to_string())?;
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(raw_window_handle::RawDisplayHandle::Ohos(
            raw_window_handle::OhosDisplayHandle::new(),
        )),
        raw_window_handle: raw_window_handle::RawWindowHandle::OhosNdk(
            raw_window_handle::OhosNdkWindowHandle::new(non_null),
        ),
    };
    // SAFETY: target 是有效的 OHOS NativeWindow + display handle，生命周期由 ArkTS 保证。
    let surface = unsafe { instance.create_surface_unsafe(target) }
        .map_err(|e| format!("create_surface_unsafe failed: {e:?}"))?;

    let options = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: Some(&surface),
        apply_limit_buckets: false,
    };
    let adapter = pollster::block_on(instance.request_adapter(&options))
        .map_err(|e| format!("request_adapter failed: {e:?}"))?;
    let info = adapter.get_info();
    log::info!("stencilcraft adapter backend={:?} type={:?}", info.backend, info.device_type);

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("StencilCraft"),
        ..Default::default()
    }))
    .map_err(|e| format!("request_device failed: {e:?}"))?;

    let caps = surface.get_capabilities(&adapter);
    let format = caps
        .formats
        .first()
        .copied()
        .unwrap_or(TextureFormat::Bgra8Unorm);
    let config = SurfaceConfiguration {
        usage: TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: width.max(1),
        height: height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto),
        view_formats: vec![],
    };
    surface.configure(&device, &config);
    log::info!(
        "stencilcraft surface configured {}x{} format={:?}",
        config.width,
        config.height,
        format
    );

    let renderer = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());

    Ok(Gpu { surface, device, queue, config, adapter, renderer, ppp })
}

/// headless 构造真实 StencilApp（与上游 main() 的构造序列同构，去掉桌面窗口/图标/CLI）。
fn construct_app(ctx: &egui::Context, config: &crate::Config) -> Option<StencilApp> {
    // 与上游 framework::install(cc, decision) + app.with_egui(cc) 一致。
    if let Err(e) = crate::runtime::install_runtime(ctx) {
        log::error!("stencilcraft runtime install failed: {e}");
        crate::notify_arkts(0, "error", &e, &[]);
        return None;
    }
    let cc = eframe::CreationContext { egui_ctx: ctx.clone(), storage: None };
    let mut app = StencilApp::new(None).with_egui(&cc);
    app.object_clipboard = Some(craft_ui::runtime::commands::ClipboardHandle::of(ctx));
    app.native_menu = crate::menus::native::State::install(&app, ctx);
    if app.open_path.is_none() {
        app.open_new_document(0);
    }
    let lang = crate::i18n::current();
    crate::framework::install_fonts(ctx, lang);
    log::info!(
        "stencilcraft StencilApp constructed (lang={}, dark_theme={})",
        crate::i18n::code(lang),
        app.prefs.dark_theme
    );
    let _ = config;
    Some(app)
}

/// 渲染线程主循环。
pub fn run(rx: Receiver<crate::Message>, config: crate::Config) {
    log::info!("stencilcraft render thread starting (width_vp={})", config.width_vp);

    let instance = Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::GL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let ctx = egui::Context::default();
    crate::set_egui_ctx(ctx.clone());
    ctx.set_request_repaint_callback(|info| {
        crate::send(crate::Message::Wake(info.delay));
    });

    let mut gpu: Option<Gpu> = None;
    let mut app = construct_app(&ctx, &config);
    let mut frame = Frame { egui_ctx: ctx.clone() };

    let mut close_pending = false;
    let mut close_requested_by_app = false;
    let mut first_frame_done = false;
    let mut ime_shown = false;
    let mut active = true;
    let mut system_theme = match config.system_theme.trim() {
        "dark" => Some(egui::Theme::Dark),
        "light" => Some(egui::Theme::Light),
        _ => None,
    };

    // 铁律修复（2026-12-25 实测定因）：旧版每轮只取一条消息 + 8ms sleep，吞吐封顶 ~125 条/秒；
    // vsync 泵产生速率超过消费速率时无界积压 → 越用越卡（实测输入延迟 34s→115s 线性增长）。
    // 现改为：每轮排空队列，队列空才 sleep。
    'outer: loop {
        loop {
            match rx.try_recv() {
            Ok(crate::Message::Attach(window, width, height)) => {
                log::info!("stencilcraft attach window={window} {width}x{height}");
                match attach_window(&instance, window, width, height, config.width_vp) {
                    Ok(g) => {
                        gpu = Some(g);
                        request_frame();
                    }
                    Err(e) => {
                        log::error!("stencilcraft attach failed: {e}");
                        crate::notify_arkts(0, "error", &e, &[]);
                    }
                }
            }
            Ok(crate::Message::Resize(width, height)) => {
                if let Some(g) = gpu.as_mut() {
                    g.config.width = width.max(1);
                    g.config.height = height.max(1);
                    g.surface.configure(&g.device, &g.config);
                    log::info!("stencilcraft resize {width}x{height}");
                }
                request_frame();
            }
            Ok(crate::Message::Detach) => {
                gpu = None;
                log::info!("stencilcraft detach");
            }
            Ok(crate::Message::Frame) => {
                if let (Some(g), Some(a)) = (gpu.as_mut(), app.as_mut()) {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        render_one(
                            &ctx,
                            g,
                            a,
                            &mut frame,
                            &mut close_pending,
                            &mut close_requested_by_app,
                            &mut first_frame_done,
                            &mut ime_shown,
                            system_theme.clone(),
                        );
                    }));
                    if r.is_err() {
                        log::error!("stencilcraft render_one PANICKED (caught)");
                    }
                    request_frame();
                }
            }
            Ok(crate::Message::Active(value)) => {
                active = value;
                log::info!("stencilcraft active={active}");
                if active {
                    request_frame();
                }
            }
            Ok(crate::Message::Input(value)) => {
                if let input::Input::SystemTheme { text } = &value {
                    system_theme = match text.as_str() {
                        "dark" => Some(egui::Theme::Dark),
                        "light" => Some(egui::Theme::Light),
                        _ => system_theme,
                    };
                    log::info!("stencilcraft system theme -> {text:?}");
                    continue;
                }
                let scale = gpu.as_ref().map(|g| g.ppp.max(1.0)).unwrap_or(1.0);
                let evs = input::translate(&value, scale);
                if !evs.is_empty() {
                    crate::push_events(evs);
                    // 铁律（清单 §38 / 空闲按需重绘）：vsync 泵空闲时会停转，事件若只入队不排帧，
                    // 就永远没有一帧去 drain 它们 → 「界面点不动」。输入必须主动排一帧。
                    request_frame();
                }
            }
            Ok(crate::Message::Open(name, data)) => {
                log::info!("stencilcraft open {name} ({} bytes)", data.len());
                let inbox = std::path::PathBuf::from(config.files.trim()).join(".inbox");
                if let Err(e) = std::fs::create_dir_all(&inbox) {
                    log::error!("stencilcraft cannot create .inbox {}: {e}", inbox.display());
                } else {
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    let dst = inbox.join(format!("{stamp}_{name}"));
                    match std::fs::write(&dst, &data) {
                        Ok(()) => {
                            log::info!("stencilcraft open saved to {}", dst.display());
                            if let Some(a) = app.as_mut() {
                                a.open_document(&dst.to_string_lossy());
                            }
                        }
                        Err(e) => log::error!("stencilcraft open write failed: {e}"),
                    }
                }
            }
            Ok(crate::Message::Close) => {
                // 铁律第 1/7 项：ArkTS 已拦截，宿主不推断；注入 Close 事件并强制出帧。
                log::info!("stencilcraft close[1/3]: intercepted by ArkTS; engine decision pending");
                close_pending = true;
                request_frame();
            }
            Ok(crate::Message::Wake(_)) => {
                if active {
                    request_frame();
                }
            }
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => break 'outer,
        }
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    log::info!("stencilcraft render thread exiting");
}

#[allow(clippy::too_many_arguments)]
fn render_one(
    ctx: &egui::Context,
    gpu: &mut Gpu,
    app: &mut StencilApp,
    frame: &mut Frame,
    close_pending: &mut bool,
    close_requested_by_app: &mut bool,
    first_frame_done: &mut bool,
    ime_shown: &mut bool,
    system_theme: Option<egui::Theme>,
) {
    crate::runtime::next_pass();
    let Gpu { surface, device, queue, config, renderer, adapter: _, ppp } = gpu;
    let ppp = ppp.max(1.0);

    let surface_texture = match surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
        wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
            // 诊断：此分支静默早退会导致「泵在转但永远不出帧」。留痕以便定位。
            log::warn!("stencilcraft get_current_texture -> timeout/occluded, frame skipped");
            return;
        }
        _ => {
            log::warn!("stencilcraft surface not ready; skip frame");
            return;
        }
    };
    let view = surface_texture.texture.create_view(&wgpu::TextureViewDescriptor::default());

    let mut raw_input = egui::RawInput::default();
    raw_input.events = crate::drain_events();
    raw_input.system_theme = system_theme;
    raw_input.screen_rect = Some(egui::Rect::from_min_max(
        egui::pos2(0.0, 0.0),
        egui::pos2(config.width as f32 / ppp, config.height as f32 / ppp),
    ));
    if let Some(vi) = raw_input.viewports.get_mut(&egui::ViewportId::ROOT) {
        vi.native_pixels_per_point = Some(ppp);
        vi.inner_rect = raw_input.screen_rect;
        vi.focused = Some(true);
    }
    let validating_close = *close_pending || *close_requested_by_app;
    if validating_close {
        raw_input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        *close_requested_by_app = false;
    }

    // 上游 eframe::App 三段驱动：raw_input_hook → logic → ui。
    app.raw_input_hook(ctx, &mut raw_input);
    let mut full_output = ctx.run_ui(raw_input, |ui| {
        if ui.ctx().current_pass_index() == 0 {
            app.logic(ctx, frame);
        }
        app.ui(ui, frame);
    });

    let commands = full_output
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map(|vo| vo.commands.clone())
        .unwrap_or_default();

    // 关窗决策（铁律第 1/2/8 项）：只看引擎输出，绝不反向推断。
    if validating_close {
        let cancelled = commands.iter().any(|c| matches!(c, egui::ViewportCommand::CancelClose));
        let app_closed = commands.iter().any(|c| matches!(c, egui::ViewportCommand::Close));
        if cancelled {
            log::info!("stencilcraft close[2/3]: engine sent CancelClose (unsaved); window kept");
            log::info!("stencilcraft close[3/3]: no action; wait for user");
            *close_pending = false;
        } else if app_closed {
            // 上游用户确认（Save / Don't Save）后再次请求关闭：下一帧重新验证。
            log::info!("stencilcraft close[2/3]: app requested close after confirmation; re-validating");
            *close_pending = false;
            *close_requested_by_app = true;
        } else {
            log::info!("stencilcraft close[2/3]: engine allowed close (saved / no unsaved tabs)");
            log::info!("stencilcraft close[3/3]: notifying ArkTS to terminate");
            app.on_exit();
            crate::notify_arkts(0, "close", "", &[]);
            *close_pending = false;
        }
    }

    // 剪贴板写与外链：从 egui OutputCommand 转 ArkTS 宿主缝。
    for cmd in &full_output.platform_output.commands {
        match cmd {
            egui::OutputCommand::OpenUrl(url) => {
                crate::notify_arkts(0, "url", &url.url, &[]);
            }
            egui::OutputCommand::CopyText(text) => {
                crate::notify_arkts(0, "clipboard_set", text, &[]);
            }
            _ => {}
        }
    }

    // 软键盘显隐：egui 在有文本字段获得焦点时置 platform_output.ime。
    let wanted = full_output.platform_output.ime.is_some();
    if wanted != *ime_shown {
        *ime_shown = wanted;
        crate::notify_arkts(0, "ime", if wanted { "show" } else { "hide" }, &[]);
    }

    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [config.width, config.height],
        pixels_per_point: full_output.pixels_per_point,
    };
    let paint_jobs = ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("stencilcraft-encoder"),
    });
    for (tex_id, deltas) in &full_output.textures_delta.set {
        for delta in deltas.iter() {
            renderer.update_texture(device, queue, *tex_id, delta);
        }
    }
    for tex_id in &full_output.textures_delta.free {
        renderer.free_texture(tex_id);
    }
    renderer.update_buffers(device, queue, &mut encoder, &paint_jobs, &screen);

    let clear = app.clear_color(&ctx.style_of(ctx.theme()).visuals);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("stencilcraft-rpass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(Color {
                            r: clear[0] as f64,
                            g: clear[1] as f64,
                            b: clear[2] as f64,
                            a: clear[3] as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        renderer.render(&mut pass, &paint_jobs, &screen);
    }

    queue.submit(std::iter::once(encoder.finish()));
    queue.present(surface_texture);

    if !*first_frame_done {
        *first_frame_done = true;
        log::info!("stencilcraft first frame presented");
        crate::notify_arkts(0, "first_frame", "", &[]);
    }
}
