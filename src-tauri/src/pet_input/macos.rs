use std::{
    cell::{Cell, RefCell},
    ffi::{c_void, CStr},
    ptr::NonNull,
    time::{Duration, Instant},
};

use objc2_core_foundation::{
    kCFRunLoopCommonModes, CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventTapOptions,
    CGEventTapPlacement, CGEventTapProxy, CGEventType,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::PetAction;
use crate::desktop::Desktop;

const MOUSE_INTERVAL: Duration = Duration::from_millis(16);
const OBSERVED_EVENTS: [CGEventType; 14] = [
    CGEventType::KeyDown,
    CGEventType::KeyUp,
    CGEventType::FlagsChanged,
    CGEventType::MouseMoved,
    CGEventType::LeftMouseDragged,
    CGEventType::RightMouseDragged,
    CGEventType::OtherMouseDragged,
    CGEventType::LeftMouseDown,
    CGEventType::RightMouseDown,
    CGEventType::OtherMouseDown,
    CGEventType::LeftMouseUp,
    CGEventType::RightMouseUp,
    CGEventType::OtherMouseUp,
    CGEventType::ScrollWheel,
];

thread_local! {
    // Setup, synchronous Tauri commands, and the tap all use the main run loop.
    static TAP: RefCell<Option<EventTap>> = const { RefCell::new(None) };
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InputStatus {
    Running,
    Paused,
    Suspended,
    NeedsPermission,
    Unavailable,
    Unsupported,
}

// Resolve the permission functions at runtime so the app can still open before macOS 10.15.
fn listen_api(name: &CStr) -> Option<bool> {
    let address = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if address.is_null() {
        return None;
    }
    // Both CoreGraphics functions looked up here have the signature `bool (void)`.
    let call: unsafe extern "C" fn() -> bool = unsafe { std::mem::transmute(address) };
    Some(unsafe { call() })
}

pub fn request_permission() {
    if listen_api(c"CGPreflightListenEventAccess") == Some(false) {
        let _ = listen_api(c"CGRequestListenEventAccess");
    }
}

pub fn sync(app: &AppHandle, paused: bool) -> InputStatus {
    let permission = listen_api(c"CGPreflightListenEventAccess");
    if paused || !app.state::<Desktop>().input_enabled() || permission != Some(true) {
        if stop() {
            PetAction::Reset.emit(app);
        }
        return match permission {
            None => InputStatus::Unsupported,
            Some(_) if paused => InputStatus::Paused,
            Some(false) => InputStatus::NeedsPermission,
            Some(true) => InputStatus::Suspended,
        };
    }

    let running = TAP.with_borrow(|tap| {
        tap.as_ref()
            .is_some_and(|tap| tap.port.is_valid() && CGEvent::tap_is_enabled(&tap.port))
    });
    if running {
        return InputStatus::Running;
    }
    if stop() {
        PetAction::Reset.emit(app);
    }
    let tap = EventTap::new(app.clone());
    let running = tap.is_some();
    TAP.set(tap);
    if running {
        InputStatus::Running
    } else {
        InputStatus::Unavailable
    }
}

pub fn stop() -> bool {
    TAP.take().is_some()
}

struct EventTap {
    port: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    _state: Box<CallbackState>,
}

impl EventTap {
    fn new(app: AppHandle) -> Option<Self> {
        let run_loop = CFRunLoop::main()?;
        let state = Box::new(CallbackState {
            app,
            mouse_delta: Cell::new((0.0, 0.0)),
            last_mouse: Cell::new(None),
        });
        let mask = OBSERVED_EVENTS
            .iter()
            .fold(0, |mask, event| mask | (1 << event.0));
        // The source runs on the main thread and is invalidated before the boxed state is freed.
        let port = unsafe {
            CGEventTapCreate(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::TailAppendEventTap,
                CGEventTapOptions::ListenOnly,
                mask,
                tap_callback,
                std::ptr::from_ref(state.as_ref()).cast_mut().cast(),
            )
        }?;
        let port = unsafe { CFRetained::from_raw(port) };
        let Some(source) = CFMachPort::new_run_loop_source(None, Some(&port), 0) else {
            port.invalidate();
            return None;
        };
        let tap = Self {
            port,
            source,
            _state: state,
        };
        run_loop.add_source(Some(&tap.source), unsafe { kCFRunLoopCommonModes });
        CGEvent::tap_enable(&tap.port, true);
        CGEvent::tap_is_enabled(&tap.port).then_some(tap)
    }
}

impl Drop for EventTap {
    fn drop(&mut self) {
        self.source.invalidate();
        self.port.invalidate();
    }
}

// CoreGraphics can call the tap without an event when it reports that the tap was disabled.
extern "C" {
    fn CGEventTapCreate(
        location: CGEventTapLocation,
        placement: CGEventTapPlacement,
        options: CGEventTapOptions,
        mask: u64,
        callback: unsafe extern "C" fn(
            CGEventTapProxy,
            CGEventType,
            *mut CGEvent,
            *mut c_void,
        ) -> *mut CGEvent,
        state: *mut c_void,
    ) -> Option<NonNull<CFMachPort>>;
}

unsafe extern "C" fn tap_callback(
    _proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: *mut CGEvent,
    state: *mut c_void,
) -> *mut CGEvent {
    let state = unsafe { &*state.cast::<CallbackState>() };
    match event_type {
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
            state.reset_mouse();
            PetAction::Reset.emit(&state.app);
            if state.app.state::<Desktop>().input_enabled()
                && listen_api(c"CGPreflightListenEventAccess") == Some(true)
            {
                TAP.with_borrow(|tap| {
                    if let Some(tap) = tap.as_ref().filter(|tap| tap.port.is_valid()) {
                        CGEvent::tap_enable(&tap.port, true);
                    }
                });
            }
        }
        _ => {
            if let Some(event) = unsafe { event.as_ref() } {
                state.handle(event_type, event);
            }
        }
    }
    event
}

struct CallbackState {
    app: AppHandle,
    mouse_delta: Cell<(f64, f64)>,
    last_mouse: Cell<Option<Instant>>,
}

impl CallbackState {
    fn handle(&self, event_type: CGEventType, event: &CGEvent) {
        if !self.app.state::<Desktop>().input_enabled() {
            self.reset_mouse();
            return;
        }
        match event_type {
            CGEventType::KeyDown | CGEventType::KeyUp | CGEventType::FlagsChanged => {
                self.handle_key(event_type, event);
            }
            CGEventType::MouseMoved
            | CGEventType::LeftMouseDragged
            | CGEventType::RightMouseDragged
            | CGEventType::OtherMouseDragged => {
                let (dx, dy) = self.mouse_delta.get();
                self.mouse_delta.set((
                    dx + CGEvent::integer_value_field(Some(event), CGEventField::MouseEventDeltaX)
                        as f64,
                    dy + CGEvent::integer_value_field(Some(event), CGEventField::MouseEventDeltaY)
                        as f64,
                ));
                let now = Instant::now();
                if self
                    .last_mouse
                    .get()
                    .is_none_or(|last| now.duration_since(last) >= MOUSE_INTERVAL)
                {
                    self.flush_mouse(now, false);
                }
            }
            CGEventType::ScrollWheel
            | CGEventType::LeftMouseDown
            | CGEventType::RightMouseDown
            | CGEventType::OtherMouseDown => {
                self.flush_mouse(Instant::now(), event_type == CGEventType::ScrollWheel);
            }
            _ => PetAction::Activity.emit(&self.app),
        }
    }

    fn handle_key(&self, event_type: CGEventType, event: &CGEvent) {
        if event_type == CGEventType::KeyDown
            && CGEvent::integer_value_field(Some(event), CGEventField::KeyboardEventAutorepeat) != 0
        {
            return;
        }
        let key = CGEvent::integer_value_field(Some(event), CGEventField::KeyboardEventKeycode);
        let Some(code) = key_code(key) else {
            if event_type != CGEventType::KeyUp {
                PetAction::Activity.emit(&self.app);
            }
            return;
        };
        let down = if event_type == CGEventType::FlagsChanged {
            if code == "CapsLock" {
                // Give each Caps Lock toggle a momentary key animation.
                PetAction::Key {
                    code: code.into(),
                    down: true,
                }
                .emit(&self.app);
                false
            } else {
                let flags = CGEvent::flags(Some(event));
                match modifier_pressed(key, flags) {
                    Some(pressed) => pressed,
                    None => return,
                }
            }
        } else {
            event_type == CGEventType::KeyDown
        };
        PetAction::Key {
            code: code.into(),
            down,
        }
        .emit(&self.app);
    }

    fn flush_mouse(&self, now: Instant, scrolled: bool) {
        let (dx, dy) = self.mouse_delta.replace((0.0, 0.0));
        self.last_mouse.set(Some(now));
        PetAction::mouse(dx, dy, scrolled).emit(&self.app);
    }

    fn reset_mouse(&self) {
        self.mouse_delta.set((0.0, 0.0));
        self.last_mouse.set(None);
    }
}

fn modifier_pressed(key: i64, flags: CGEventFlags) -> Option<bool> {
    // The low Darwin flag bits identify the side, so releasing one Shift does not release both.
    let mask = match key {
        0x36 => 0x0010, // right Command
        0x37 => 0x0008, // left Command
        0x38 => 0x0002, // left Shift
        0x3a => 0x0020, // left Option
        0x3b => 0x0001, // left Control
        0x3c => 0x0004, // right Shift
        0x3d => 0x0040, // right Option
        0x3e => 0x2000, // right Control
        0x3f => CGEventFlags::MaskSecondaryFn.bits(),
        _ => return None,
    };
    Some(flags.bits() & mask != 0)
}

// Quartz virtual key codes describe physical positions, like the DOM codes the pet uses.
fn key_code(key: i64) -> Option<&'static str> {
    Some(match key {
        0x00 => "KeyA",
        0x01 => "KeyS",
        0x02 => "KeyD",
        0x03 => "KeyF",
        0x04 => "KeyH",
        0x05 => "KeyG",
        0x06 => "KeyZ",
        0x07 => "KeyX",
        0x08 => "KeyC",
        0x09 => "KeyV",
        0x0b => "KeyB",
        0x0c => "KeyQ",
        0x0d => "KeyW",
        0x0e => "KeyE",
        0x0f => "KeyR",
        0x10 => "KeyY",
        0x11 => "KeyT",
        0x12 => "Digit1",
        0x13 => "Digit2",
        0x14 => "Digit3",
        0x15 => "Digit4",
        0x16 => "Digit6",
        0x17 => "Digit5",
        0x18 => "Equal",
        0x19 => "Digit9",
        0x1a => "Digit7",
        0x1b => "Minus",
        0x1c => "Digit8",
        0x1d => "Digit0",
        0x1e => "BracketRight",
        0x1f => "KeyO",
        0x20 => "KeyU",
        0x21 => "BracketLeft",
        0x22 => "KeyI",
        0x23 => "KeyP",
        0x24 => "Enter",
        0x25 => "KeyL",
        0x26 => "KeyJ",
        0x27 => "Quote",
        0x28 => "KeyK",
        0x29 => "Semicolon",
        0x2a => "Backslash",
        0x2b => "Comma",
        0x2c => "Slash",
        0x2d => "KeyN",
        0x2e => "KeyM",
        0x2f => "Period",
        0x30 => "Tab",
        0x31 => "Space",
        0x33 => "Backspace",
        0x35 => "Escape",
        0x36 => "MetaRight",
        0x37 => "MetaLeft",
        0x38 => "ShiftLeft",
        0x39 => "CapsLock",
        0x3a => "AltLeft",
        0x3b => "ControlLeft",
        0x3c => "ShiftRight",
        0x3d => "AltRight",
        0x3e => "ControlRight",
        0x3f => "Fn",
        0x4c => "NumpadEnter",
        0x7b => "ArrowLeft",
        0x7c => "ArrowRight",
        0x7d => "ArrowDown",
        0x7e => "ArrowUp",
        _ => return None,
    })
}
