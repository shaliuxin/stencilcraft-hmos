//! ArkTS 输入事件 → egui Event 的翻译层。
//!
//! bridge.cpp 上报触摸/鼠标/键盘/滚轮/失焦/IME 事件，这里只做事件格式转换，
//! 不重写上游输入逻辑。坐标是物理像素，除以 scale（设备密度 ppp）得到 egui 逻辑点。
//!
//! OH SDK `OH_NativeXComponent_KeyAction`：UNKNOWN=-1、DOWN=0、UP=1
//! （native_xcomponent_key_event.h:393-395）。

use serde::Deserialize;

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Input {
    Touch { points: Vec<TouchPoint> },
    Pointer {
        action: u8,
        #[serde(default)]
        button: u8,
        #[serde(default)]
        x: f32,
        #[serde(default)]
        y: f32,
    },
    Key {
        action: u8,
        code: i32,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        text: String,
    },
    Axis {
        action: u8,
        #[serde(default)]
        x: f32,
        #[serde(default)]
        y: f32,
        #[serde(default)]
        dx: f32,
        #[serde(default)]
        dy: f32,
        #[serde(default)]
        zoom: f32,
    },
    Blur,
    HoverLeave,
    /// ArkTS 自定义编辑框监听器（Index.ets sendIme）：
    /// preedit / commit / delete / enter。
    Ime {
        op: String,
        #[serde(default)]
        text: String,
    },
    /// 系统主题运行时切换：'dark' | 'light'。
    SystemTheme { text: String },
}

#[derive(Deserialize, Debug, Clone)]
pub struct TouchPoint {
    #[allow(dead_code)]
    pub id: u32,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub pressed: bool,
}

/// 把一条输入翻译成一组 egui 的 `Event`。
pub fn translate(input: &Input, scale: f32) -> Vec<egui::Event> {
    let inv = 1.0 / scale.max(0.001);
    let mut raw = egui::RawInput::default();
    match input {
        Input::Touch { points } => {
            for p in points {
                let pos = egui::pos2(p.x * inv, p.y * inv);
                raw.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: p.pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                raw.events.push(egui::Event::PointerMoved(pos));
            }
        }
        Input::Pointer { action, button, x, y } => {
            let pos = egui::pos2(*x * inv, *y * inv);
            let btn = match button {
                1 => egui::PointerButton::Secondary,
                2 => egui::PointerButton::Middle,
                _ => egui::PointerButton::Primary,
            };
            let modifiers = egui::Modifiers::NONE;
            match action {
                0 => raw.events.push(egui::Event::PointerButton { pos, button: btn, pressed: true, modifiers }),
                1 => raw.events.push(egui::Event::PointerButton { pos, button: btn, pressed: false, modifiers }),
                2 => raw.events.push(egui::Event::PointerMoved(pos)),
                3 => raw.events.push(egui::Event::PointerGone),
                _ => {}
            }
        }
        Input::Key { action, code, ctrl, shift, alt, text } => {
            let down = *action == 0;
            if !text.is_empty() && down {
                raw.events.push(egui::Event::Text(text.clone()));
            }
            if let Some(k) = xcode_to_egui(*code) {
                let modifiers = egui::Modifiers {
                    ctrl: *ctrl,
                    shift: *shift,
                    alt: *alt,
                    ..Default::default()
                };
                raw.events.push(egui::Event::Key {
                    key: k,
                    physical_key: None,
                    pressed: down,
                    repeat: false,
                    modifiers,
                });
            }
        }
        Input::Axis { action, dx, dy, .. } => {
            if *action == 2 {
                raw.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(*dx, *dy),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                });
            }
        }
        Input::Blur | Input::HoverLeave => {
            raw.events.push(egui::Event::PointerGone);
        }
        Input::Ime { op, text } => {
            let modifiers = egui::Modifiers::NONE;
            match op.as_str() {
                // 组合候选预览不上屏；commit 才送 Text。
                "preedit" => {}
                // ArkTS 粘贴板读到的文本经 ime/paste 送进来：同时喂 craft-ui 的
                // EventClipboard（框架 Paste 命令）与 egui 的 Event::Paste（TextEdit）。
                "paste" => {
                    crate::runtime::feed_paste(text);
                    if !text.is_empty() {
                        raw.events.push(egui::Event::Paste(text.clone()));
                    }
                }
                "commit" => {
                    if !text.is_empty() {
                        raw.events.push(egui::Event::Text(text.clone()));
                    }
                }
                "delete" => {
                    let n = text.trim().parse::<usize>().unwrap_or(1).clamp(1, 32);
                    for _ in 0..n {
                        raw.events.push(egui::Event::Key {
                            key: egui::Key::Backspace,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers,
                        });
                        raw.events.push(egui::Event::Key {
                            key: egui::Key::Backspace,
                            physical_key: None,
                            pressed: false,
                            repeat: false,
                            modifiers,
                        });
                    }
                }
                "enter" => {
                    raw.events.push(egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    });
                    raw.events.push(egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers,
                    });
                }
                other => log::warn!("stencilcraft unknown ime op: {other:?}"),
            }
        }
        Input::SystemTheme { .. } => {}
    }
    raw.events
}

/// OHOS 官方键码（multimodalinput/oh_key_code.h）→ egui::Key。
fn xcode_to_egui(code: i32) -> Option<egui::Key> {
    use egui::Key::*;
    match code {
        2017..=2042 => {
            let letters = [A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z];
            letters.get((code - 2017) as usize).copied()
        }
        2000..=2009 => {
            let digits = [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9];
            digits.get((code - 2000) as usize).copied()
        }
        2012 => Some(ArrowUp),
        2013 => Some(ArrowDown),
        2014 => Some(ArrowLeft),
        2015 => Some(ArrowRight),
        2043 => Some(Comma),
        2044 => Some(Period),
        2056 => Some(Backtick),
        2057 => Some(Minus),
        2058 => Some(Equals),
        2059 => Some(OpenBracket),
        2060 => Some(CloseBracket),
        2061 => Some(Backslash),
        2062 => Some(Semicolon),
        2063 => Some(Quote),
        2064 => Some(Slash),
        2049 => Some(Tab),
        2050 => Some(Space),
        2054 => Some(Enter),
        2055 => Some(Backspace),
        2068 => Some(PageUp),
        2069 => Some(PageDown),
        2070 => Some(Escape),
        2071 => Some(Delete),
        2081 => Some(Home),
        2082 => Some(End),
        2083 => Some(Insert),
        2090..=2101 => {
            let f = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
            f.get((code - 2090) as usize).copied()
        }
        // 修饰键单独按/放不产生按键事件，修饰状态由 bridge 的 modifiers 字段携带。
        2045 | 2046 | 2047 | 2048 | 2072 | 2073 | 2074 | 2076 => None,
        _ => None,
    }
}
