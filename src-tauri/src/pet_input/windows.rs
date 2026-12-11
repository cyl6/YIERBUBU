use std::{
    collections::HashMap,
    io,
    sync::{mpsc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use tao::keyboard::KeyCode;
use tauri::{AppHandle, Manager};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Devices::HumanInterfaceDevice::{
            HID_USAGE_GENERIC_KEYBOARD, HID_USAGE_GENERIC_MOUSE, HID_USAGE_PAGE_GENERIC,
        },
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::{
                GetRawInputData,
                KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_VSC_EX, VK_NUMLOCK, VK_SHIFT},
                RegisterRawInputDevices, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, MOUSE_VIRTUAL_DESKTOP,
                RAWINPUT, RAWINPUTDEVICE, RAWINPUTDEVICE_FLAGS, RAWINPUTHEADER, RAWKEYBOARD,
                RAWMOUSE, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT,
                RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                GetCursorPos, GetSystemMetrics, KillTimer, PostThreadMessageW, SetTimer, GIDC_REMOVAL,
                HWND_MESSAGE, MSG, RIM_INPUTSINK, RI_KEY_BREAK, RI_KEY_E0, RI_KEY_E1,
                RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_HWHEEL,
                RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN,
                RI_MOUSE_WHEEL, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
                SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_QUIT,
                WM_TIMER,
            },
        },
    },
};

use super::PetAction;
use crate::desktop::Desktop;

const MOUSE_INTERVAL: Duration = Duration::from_millis(16);
const MOUSE_TIMER: usize = 1;
const MOUSE_ACTIVATE: u32 = RI_MOUSE_LEFT_BUTTON_DOWN
    | RI_MOUSE_RIGHT_BUTTON_DOWN
    | RI_MOUSE_MIDDLE_BUTTON_DOWN
    | RI_MOUSE_BUTTON_4_DOWN
    | RI_MOUSE_BUTTON_5_DOWN
    | RI_MOUSE_WHEEL
    | RI_MOUSE_HWHEEL;

#[derive(Default)]
pub struct PetInput {
    subscription: Mutex<Option<Subscription>>,
}

impl PetInput {
    pub fn sync(
        &self,
        app: &AppHandle,
        enabled: bool,
        publish_state: impl FnOnce(),
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut subscription = self.subscription.lock().unwrap();
        let dispatch = if !enabled {
            Self::stop_subscription(&mut subscription).map(|()| None).map_err(Into::into)
        } else if subscription.as_ref().is_none_or(|input| input.worker.is_finished()) {
            Subscription::start(app.clone()).map(|(input, dispatch)| {
                *subscription = Some(input);
                Some(dispatch)
            })
        } else {
            Ok(None)
        };
        publish_state();
        // Raw Input can queue as soon as registration succeeds. Deliver the new window state first.
        if let Some(dispatch) = dispatch? {
            dispatch.send(())?;
        }
        Ok(())
    }

    pub fn stop(&self) -> windows::core::Result<()> {
        Self::stop_subscription(&mut self.subscription.lock().unwrap())
    }

    fn stop_subscription(subscription: &mut Option<Subscription>) -> windows::core::Result<()> {
        let Some(input) = subscription.as_ref() else {
            return Ok(());
        };
        if !input.worker.is_finished() {
            let posted = unsafe { PostThreadMessageW(input.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            if !input.worker.is_finished() {
                posted?;
            }
        }
        if let Some(input) = subscription.take() {
            let _ = input.worker.join();
        }
        Ok(())
    }
}

struct Subscription {
    thread_id: u32,
    worker: JoinHandle<()>,
}

impl Subscription {
    fn start(app: AppHandle) -> Result<(Self, mpsc::Sender<()>), Box<dyn std::error::Error>> {
        let (ready, started) = mpsc::sync_channel(1);
        let (start_dispatch, dispatch) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("pet-input".into())
            .spawn(move || {
                // A message-only window can receive Raw Input without participating in focus or painting.
                let window = match unsafe {
                    CreateWindowExW(
                        Default::default(),
                        w!("STATIC"),
                        PCWSTR::null(),
                        Default::default(),
                        0,
                        0,
                        0,
                        0,
                        Some(HWND_MESSAGE),
                        None,
                        None,
                        None,
                    )
                } {
                    Ok(window) => window,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let mut cursor = POINT::default();
                let cursor = unsafe { GetCursorPos(&mut cursor) }.ok().map(|()| cursor);
                match register_devices(window, RIDEV_INPUTSINK | RIDEV_DEVNOTIFY) {
                    Ok(()) => {
                        let thread_id = unsafe { GetCurrentThreadId() };
                        if ready.send(Ok(thread_id)).is_ok() && dispatch.recv().is_ok() {
                            let desktop = app.state::<Desktop>();
                            InputState::new(app.clone(), window, cursor).run(&desktop);
                        }
                        if let Err(error) = register_devices(HWND::default(), RIDEV_REMOVE) {
                            eprintln!("failed to unregister Windows background input: {error}");
                        }
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                    }
                }
                let _ = unsafe { DestroyWindow(window) };
            })?;
        let subscription = Self {
            thread_id: started.recv()??,
            worker,
        };
        Ok((subscription, start_dispatch))
    }
}

fn register_devices(target: HWND, flags: RAWINPUTDEVICE_FLAGS) -> windows::core::Result<()> {
    let devices = [HID_USAGE_GENERIC_KEYBOARD, HID_USAGE_GENERIC_MOUSE].map(|usage| RAWINPUTDEVICE {
        usUsagePage: HID_USAGE_PAGE_GENERIC,
        usUsage: usage,
        dwFlags: flags,
        hwndTarget: target,
    });
    unsafe { RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32) }
}

struct InputState {
    app: AppHandle,
    window: HWND,
    mouse_delta: (f64, f64),
    last_mouse: Option<Instant>,
    mouse_timer: bool,
    absolute_positions: HashMap<usize, (i32, i32)>,
    initial_cursor: Option<POINT>,
}

impl InputState {
    fn new(app: AppHandle, window: HWND, initial_cursor: Option<POINT>) -> Self {
        Self {
            app,
            window,
            mouse_delta: (0.0, 0.0),
            last_mouse: None,
            mouse_timer: false,
            absolute_positions: HashMap::new(),
            initial_cursor,
        }
    }

    fn run(&mut self, desktop: &Desktop) {
        let mut message = MSG::default();
        loop {
            let result = unsafe { GetMessageW(&mut message, None, 0, 0) }.0;
            if result <= 0 {
                if result < 0 {
                    eprintln!(
                        "failed to receive Windows input: {}",
                        io::Error::last_os_error()
                    );
                    self.send(PetAction::Reset);
                }
                return;
            }
            match message.message {
                WM_INPUT => {
                    let background = (message.wParam.0 & 0xff) as u32 == RIM_INPUTSINK;
                    if desktop.input_enabled() {
                        self.handle_raw_input(HRAWINPUT(message.lParam.0 as _), background);
                    } else {
                        self.reset_mouse();
                    }
                    if !background {
                        // Foreground Raw Input messages require DefWindowProcW for cleanup.
                        unsafe {
                            DefWindowProcW(
                                message.hwnd,
                                message.message,
                                message.wParam,
                                message.lParam,
                            );
                        }
                    }
                }
                WM_INPUT_DEVICE_CHANGE if message.wParam.0 == GIDC_REMOVAL as usize => {
                    self.reset_mouse();
                    self.send(PetAction::Reset);
                }
                WM_TIMER if message.wParam.0 == MOUSE_TIMER && self.mouse_timer => {
                    if desktop.input_enabled() {
                        self.flush_mouse(false);
                    } else {
                        self.reset_mouse();
                    }
                }
                _ => {
                    unsafe { DispatchMessageW(&message) };
                }
            }
        }
    }

    fn handle_raw_input(&mut self, input: HRAWINPUT, background: bool) {
        let mut data = RAWINPUT::default();
        let mut size = size_of::<RAWINPUT>() as u32;
        let read = unsafe {
            GetRawInputData(
                input,
                RID_INPUT,
                Some((&mut data as *mut RAWINPUT).cast()),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if !(size_of::<RAWINPUTHEADER>() as u32..=size_of::<RAWINPUT>() as u32).contains(&read) {
            return;
        }
        match data.header.dwType {
            kind if kind == RIM_TYPEKEYBOARD.0 => {
                self.handle_key(unsafe { data.data.keyboard }, background);
            }
            kind if kind == RIM_TYPEMOUSE.0 => {
                self.handle_mouse(data.header.hDevice.0 as usize, unsafe { data.data.mouse });
            }
            _ => {}
        }
    }

    fn handle_key(&self, key: RAWKEYBOARD, background: bool) {
        let down = u32::from(key.Flags) & RI_KEY_BREAK == 0;
        // The DOM handles foreground presses. A release can finish a background hold.
        if down && !background {
            return;
        }
        // Windows can report a fake key when a keyboard's input buffer overflows.
        if key.MakeCode == 0xff || key.VKey == 0xff {
            return;
        }
        let extension = if u32::from(key.Flags) & RI_KEY_E0 != 0 {
            0xe000
        } else if u32::from(key.Flags) & RI_KEY_E1 != 0 {
            0xe100
        } else {
            0
        };
        let scancode = if key.MakeCode == 0 {
            unsafe { MapVirtualKeyW(u32::from(key.VKey), MAPVK_VK_TO_VSC_EX) }
        } else {
            u32::from(key.MakeCode) | extension
        };
        // Pause and Print Screen arrive with a synthetic modifier prefix.
        if matches!(scancode, 0xe11d | 0xe02a) {
            return;
        }
        let code = if key.VKey == VK_NUMLOCK.0 {
            KeyCode::NumLock
        } else {
            KeyCode::from_scancode(scancode)
        };
        if key.VKey == VK_SHIFT.0
            && matches!(
                code,
                KeyCode::NumpadDecimal
                    | KeyCode::Numpad0
                    | KeyCode::Numpad1
                    | KeyCode::Numpad2
                    | KeyCode::Numpad3
                    | KeyCode::Numpad4
                    | KeyCode::Numpad5
                    | KeyCode::Numpad6
                    | KeyCode::Numpad7
                    | KeyCode::Numpad8
                    | KeyCode::Numpad9
            )
        {
            // Shift with a numpad key can insert a fake Shift event with the numpad scan code.
            return;
        }
        let code = match code {
            KeyCode::SuperLeft => "MetaLeft".into(),
            KeyCode::SuperRight => "MetaRight".into(),
            KeyCode::Unidentified(_) => {
                if background {
                    self.send(PetAction::Activity);
                }
                return;
            }
            code => code.to_string(),
        };
        self.send(PetAction::BackgroundKey { code, down });
    }

    fn handle_mouse(&mut self, device: usize, mouse: RAWMOUSE) {
        let flags = u32::from(unsafe { mouse.Anonymous.Anonymous.usButtonFlags });
        let (dx, dy) = self.mouse_movement(device, &mouse);
        self.mouse_delta.0 += dx;
        self.mouse_delta.1 += dy;

        let moved = dx != 0.0 || dy != 0.0;
        if flags & MOUSE_ACTIVATE != 0
            || (moved
                && self
                    .last_mouse
                    .is_none_or(|last| last.elapsed() >= MOUSE_INTERVAL))
        {
            self.flush_mouse(flags & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0);
        } else if moved {
            if !self.mouse_timer {
                self.mouse_timer = unsafe {
                    SetTimer(
                        Some(self.window),
                        MOUSE_TIMER,
                        MOUSE_INTERVAL.as_millis() as u32,
                        None,
                    )
                } != 0;
                if !self.mouse_timer {
                    self.flush_mouse(false);
                }
            }
        } else if flags != 0 {
            self.send(PetAction::Activity);
        }
    }

    fn mouse_movement(&mut self, device: usize, mouse: &RAWMOUSE) -> (f64, f64) {
        let (x, y) = (mouse.lLastX, mouse.lLastY);
        if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 {
            if x != 0 || y != 0 {
                self.initial_cursor = None;
            }
            return (f64::from(x), f64::from(y));
        }
        let previous = self.absolute_positions.insert(device, (x, y));
        let virtual_desktop = mouse.usFlags.0 & MOUSE_VIRTUAL_DESKTOP.0 != 0;
        let (width_metric, height_metric) = if virtual_desktop {
            (SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN)
        } else {
            (SM_CXSCREEN, SM_CYSCREEN)
        };
        let width = f64::from(unsafe { GetSystemMetrics(width_metric) });
        let height = f64::from(unsafe { GetSystemMetrics(height_metric) });
        if let Some((previous_x, previous_y)) = previous {
            return (
                (f64::from(x) - f64::from(previous_x)) * width / 65535.0,
                (f64::from(y) - f64::from(previous_y)) * height / 65535.0,
            );
        }
        // A newly registered absolute device has no previous report. Use the cursor at registration.
        let Some(cursor) = self.initial_cursor.take() else {
            return (0.0, 0.0);
        };
        let (left, top) = if virtual_desktop {
            unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN)) }
        } else {
            (0, 0)
        };
        (
            (f64::from(x) * (width - 1.0) / 65535.0).round() - (f64::from(cursor.x) - f64::from(left)),
            (f64::from(y) * (height - 1.0) / 65535.0).round() - (f64::from(cursor.y) - f64::from(top)),
        )
    }

    fn send(&self, action: PetAction) {
        action.emit(&self.app);
    }

    fn flush_mouse(&mut self, scrolled: bool) {
        self.cancel_mouse_timer();
        let (dx, dy) = std::mem::take(&mut self.mouse_delta);
        self.last_mouse = Some(Instant::now());
        self.send(PetAction::mouse(dx, dy, scrolled));
    }

    fn reset_mouse(&mut self) {
        self.cancel_mouse_timer();
        self.mouse_delta = (0.0, 0.0);
        self.last_mouse = None;
        self.absolute_positions.clear();
        self.initial_cursor = None;
    }

    fn cancel_mouse_timer(&mut self) {
        if std::mem::take(&mut self.mouse_timer) {
            let _ = unsafe { KillTimer(Some(self.window), MOUSE_TIMER) };
        }
    }
}
