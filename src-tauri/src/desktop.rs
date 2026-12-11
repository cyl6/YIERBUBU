use std::{fs, io, path::PathBuf, sync::Mutex, time::Duration};

#[cfg(any(windows, target_os = "macos"))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
#[cfg(windows)]
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tauri::{
    async_runtime, App, AppHandle, Emitter, LogicalSize, Manager, Monitor, PhysicalPosition, State, WebviewWindow,
    WebviewWindowBuilder,
};
#[cfg(windows)]
use tauri::{
    menu::{MenuBuilder, MenuItem},
    tray::TrayIcon,
};
use tauri_plugin_autostart::ManagerExt;
use tokio::time::{sleep_until, Instant};

#[cfg(target_os = "macos")]
use crate::pet_input::macos::{self, InputStatus};

const SCALE_RANGE: std::ops::RangeInclusive<u16> = 25..=150;
const OPACITY_RANGE: std::ops::RangeInclusive<u16> = 10..=100;
const SETTINGS_SAVE_DELAY: Duration = Duration::from_millis(250);
const SETTINGS_SAVE_FAILED_EVENT: &str = "pet-settings-save-failed";
#[cfg(any(windows, target_os = "macos"))]
const PET_MENU_IDLE_GRACE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
pub enum Character {
    #[default]
    一二,
    布布,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Preferences {
    character: Character,
    scale: u16,
    opacity: u16,
    always_on_top: bool,
    key_projection: bool,
    devices_face_pet: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            character: Character::一二,
            scale: 100,
            opacity: 100,
            always_on_top: true,
            key_projection: false,
            devices_face_pet: false,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum PreferenceChange {
    Character(Character),
    Scale(u16),
    Opacity(u16),
    AlwaysOnTop(bool),
    KeyProjection(bool),
    DevicesFacePet(bool),
    Autostart(bool),
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
struct Position {
    x: i32,
    y: i32,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct SavedSettings {
    preferences: Preferences,
    position: Option<Position>,
    #[cfg(target_os = "macos")]
    macos_input_paused: bool,
}

struct SettingsFile {
    path: PathBuf,
    saved: SavedSettings,
    dirty: bool,
    save_failed: bool,
    save_due_at: Option<Instant>,
}

impl SettingsFile {
    fn load(path: PathBuf) -> Self {
        let mut saved = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                eprintln!("failed to read pet settings: {error}");
                SavedSettings::default()
            }),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    eprintln!("failed to open pet settings: {error}");
                }
                SavedSettings::default()
            }
        };
        if !SCALE_RANGE.contains(&saved.preferences.scale) {
            saved.preferences.scale = 100;
        }
        if !OPACITY_RANGE.contains(&saved.preferences.opacity) {
            saved.preferences.opacity = 100;
        }
        Self {
            path,
            saved,
            dirty: false,
            save_failed: false,
            save_due_at: None,
        }
    }

    fn save(&mut self) -> io::Result<()> {
        if let Some(directory) = self.path.parent() {
            fs::create_dir_all(directory)?;
        }
        let temp = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec(&self.saved)?)?;
        fs::rename(&temp, &self.path)?;
        self.dirty = false;
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.dirty {
            self.save()?;
        }
        Ok(())
    }
}

pub struct Desktop {
    file: Mutex<SettingsFile>,
    base_size: LogicalSize<f64>,
    settings_window: Mutex<()>,
    #[cfg(any(windows, target_os = "macos"))]
    pet_menu: PetMenuCache,
    #[cfg(any(windows, target_os = "macos"))]
    visible: AtomicBool,
    #[cfg(any(windows, target_os = "macos"))]
    paused: AtomicBool,
    #[cfg(any(windows, target_os = "macos"))]
    click_through: AtomicBool,
    #[cfg(any(windows, target_os = "macos"))]
    settings_focused: AtomicBool,
    #[cfg(windows)]
    tray_items: OnceLock<TrayItems>,
    #[cfg(windows)]
    webview_suspension: crate::webview_suspension::WebviewSuspension,
}

impl Desktop {
    fn size(&self, scale: u16) -> LogicalSize<f64> {
        let factor = f64::from(scale) / 100.0;
        LogicalSize::new(
            self.base_size.width * factor,
            self.base_size.height * factor,
        )
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn show_pet_window(&self, window: &WebviewWindow) -> tauri::Result<()> {
        window.show()?;
        #[cfg(windows)]
        self.webview_suspension.resume(window);
        Ok(())
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn sync_pet_menu_idle(&self, app: &AppHandle) {
        let reason = if !self.visible.load(Ordering::Relaxed) {
            Some(PetMenuIdleReason::Hidden)
        } else if self.paused.load(Ordering::Relaxed) {
            Some(PetMenuIdleReason::Paused)
        } else {
            None
        };
        self.pet_menu.set_idle(app, reason);
        #[cfg(windows)]
        if reason != Some(PetMenuIdleReason::Paused) {
            if let Some(window) = app.get_webview_window("main") {
                self.webview_suspension.set_visible_pause(&window, false);
            }
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn input_enabled(&self) -> bool {
        self.window_state().input_enabled
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn emit_window_state(&self, app: &AppHandle) {
        let _ = app.emit_to("main", "pet-window-state", self.window_state());
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn sync_native_input(&self, app: &AppHandle) {
        #[cfg(windows)]
        if let Err(error) = app.state::<crate::pet_input::PetInput>().sync(
            app,
            self.input_enabled(),
            || self.emit_window_state(app),
        ) {
            eprintln!("failed to update Windows background input: {error}");
        }
        #[cfg(target_os = "macos")]
        {
            let paused = self.file.lock().unwrap().saved.macos_input_paused;
            macos::sync(app, paused);
            self.emit_window_state(app);
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn window_state(&self) -> PetWindowState {
        let visible = self.visible.load(Ordering::Relaxed);
        PetWindowState {
            visible,
            input_enabled: visible
                && !self.paused.load(Ordering::Relaxed)
                && !self.settings_focused.load(Ordering::Relaxed),
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn window_state(&self) -> PetWindowState {
        PetWindowState {
            visible: true,
            input_enabled: true,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct PetWindowState {
    visible: bool,
    input_enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PetSettings {
    preferences: Preferences,
    #[serde(flatten)]
    window_state: PetWindowState,
    autostart: bool,
    save_failed: bool,
    #[cfg(target_os = "macos")]
    macos_input: InputStatus,
}

#[tauri::command]
pub fn get_pet_settings(app: AppHandle, desktop: State<'_, Desktop>) -> PetSettings {
    #[cfg(target_os = "macos")]
    let macos_input = {
        let paused = desktop.file.lock().unwrap().saved.macos_input_paused;
        macos::sync(&app, paused)
    };
    let (preferences, save_failed) = {
        let file = desktop.file.lock().unwrap();
        (file.saved.preferences, file.save_failed)
    };
    PetSettings {
        preferences,
        window_state: desktop.window_state(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        save_failed,
        #[cfg(target_os = "macos")]
        macos_input,
    }
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub fn set_macos_input(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    enabled: bool,
) -> Result<InputStatus, String> {
    if window.label() != "settings" {
        return Err("请从桌宠设置调整键鼠同步".into());
    }
    let app = window.app_handle();
    let paused = !enabled;
    {
        let mut file = desktop.file.lock().unwrap();
        let previous = file.saved.macos_input_paused;
        if previous != paused {
            file.saved.macos_input_paused = paused;
            if let Err(error) = file.save() {
                file.saved.macos_input_paused = previous;
                return Err(error.to_string());
            }
            report_settings_save(app, &mut file, false);
        }
    }
    if enabled {
        macos::request_permission();
    }
    Ok(macos::sync(app, paused))
}

#[tauri::command]
pub fn set_pet_preference(
    app: AppHandle,
    desktop: State<'_, Desktop>,
    change: PreferenceChange,
) -> Result<(), String> {
    let window = app.get_webview_window("main").ok_or("找不到桌宠窗口")?;
    match change {
        PreferenceChange::Scale(scale) => {
            if !SCALE_RANGE.contains(&scale) {
                return Err("不支持这个尺寸".into());
            }
            if scale == desktop.file.lock().unwrap().saved.preferences.scale {
                return Ok(());
            }
            resize_window(&window, desktop.size(scale)).map_err(|error| error.to_string())?;
        }
        PreferenceChange::AlwaysOnTop(value) => {
            window
                .set_always_on_top(value)
                .map_err(|error| error.to_string())?;
        }
        PreferenceChange::Autostart(enabled) => {
            let manager = app.autolaunch();
            let result = if enabled {
                manager.enable()
            } else {
                manager.disable()
            };
            return result.map_err(|error| error.to_string());
        }
        _ => {}
    }
    let mut file = desktop.file.lock().unwrap();
    match change {
        PreferenceChange::Character(value) => file.saved.preferences.character = value,
        PreferenceChange::Scale(value) => file.saved.preferences.scale = value,
        PreferenceChange::Opacity(value) => {
            if !OPACITY_RANGE.contains(&value) {
                return Err("透明度需在 10% 到 100% 之间".into());
            }
            if file.saved.preferences.opacity == value {
                return Ok(());
            }
            file.saved.preferences.opacity = value;
        }
        PreferenceChange::AlwaysOnTop(value) => file.saved.preferences.always_on_top = value,
        PreferenceChange::KeyProjection(value) => file.saved.preferences.key_projection = value,
        PreferenceChange::DevicesFacePet(value) => file.saved.preferences.devices_face_pet = value,
        PreferenceChange::Autostart(_) => unreachable!(),
    }
    file.dirty = true;
    let preferences = file.saved.preferences;
    if matches!(change, PreferenceChange::Scale(_) | PreferenceChange::Opacity(_)) {
        schedule_settings_save(&app, &mut file);
    } else {
        log_settings_save(&app, &mut file);
    }
    drop(file);
    if matches!(
        change,
        PreferenceChange::Character(_)
            | PreferenceChange::Opacity(_)
            | PreferenceChange::KeyProjection(_)
            | PreferenceChange::DevicesFacePet(_)
    ) {
        window
            .emit("pet-preferences", preferences)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn retry_pet_settings_save(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
) -> Result<(), String> {
    if window.label() != "settings" {
        return Err("请从桌宠设置重试保存".into());
    }
    persist_settings(window.app_handle(), &mut desktop.file.lock().unwrap())
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn open_pet_settings(app: AppHandle) -> Result<(), String> {
    async_runtime::spawn_blocking(move || show_settings(&app))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn show_settings(app: &AppHandle) -> tauri::Result<()> {
    let desktop = app.state::<Desktop>();
    let _opening = desktop.settings_window.lock().unwrap();
    if let Some(window) = app.get_webview_window("settings") {
        window.unminimize()?;
        window.show()?;
        return window.set_focus();
    }

    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "settings")
        .expect("desktop settings window is configured");
    let builder = WebviewWindowBuilder::from_config(app, config)?;
    #[cfg(windows)]
    let builder = {
        let tray = app
            .tray_by_id("pet-tray")
            .expect("Windows tray is configured");
        // Set the owner at creation so the shell never sees an independent taskbar window.
        builder.owner_raw(tray_owner(&tray)?)
    };
    let window = builder.build()?;
    window.show()?;
    window.set_focus()
}

#[cfg(windows)]
fn tray_owner(tray: &TrayIcon) -> tauri::Result<windows::Win32::Foundation::HWND> {
    let owner = tray.with_inner_tray_icon(|icon| icon.window_handle() as usize)?;
    Ok(windows::Win32::Foundation::HWND(owner as *mut _))
}

#[cfg(any(windows, target_os = "macos"))]
pub fn set_settings_focus(app: &AppHandle, focused: bool) {
    let desktop = app.state::<Desktop>();
    if desktop.settings_focused.swap(focused, Ordering::Relaxed) != focused {
        desktop.sync_native_input(app);
    }
}

pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .expect("desktop pet window is configured")
        .clone();
    let file = SettingsFile::load(app.path().app_config_dir()?.join("desktop.json"));
    let initial = file.saved.preferences;
    let position = file.saved.position;
    app.manage(Desktop {
        file: Mutex::new(file),
        base_size: LogicalSize::new(config.width, config.height),
        settings_window: Mutex::new(()),
        #[cfg(any(windows, target_os = "macos"))]
        pet_menu: PetMenuCache::default(),
        #[cfg(any(windows, target_os = "macos"))]
        visible: AtomicBool::new(true),
        #[cfg(any(windows, target_os = "macos"))]
        paused: AtomicBool::new(false),
        #[cfg(any(windows, target_os = "macos"))]
        click_through: AtomicBool::new(false),
        #[cfg(any(windows, target_os = "macos"))]
        settings_focused: AtomicBool::new(false),
        #[cfg(windows)]
        tray_items: OnceLock::new(),
        #[cfg(windows)]
        webview_suspension: Default::default(),
    });
    #[cfg(windows)]
    app.manage(crate::pet_input::PetInput::default());

    let size = app.state::<Desktop>().size(initial.scale);
    config.width = size.width;
    config.height = size.height;
    config.always_on_top = initial.always_on_top;
    config.visible = false;
    let builder = WebviewWindowBuilder::from_config(app, &config)?;
    #[cfg(windows)]
    let (builder, tray) = {
        let tray = app
            .tray_by_id("pet-tray")
            .expect("Windows tray is configured");
        // The tray owns the pet window, including while it has keyboard focus.
        (builder.owner_raw(tray_owner(&tray)?), tray)
    };
    let window = builder.build()?;
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
        };
        let color = DWMWA_COLOR_NONE;
        // Windows 11 can draw a DWM border even on an undecorated pet window.
        // Older versions ignore this attribute.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                std::ptr::from_ref(&color).cast(),
                std::mem::size_of_val(&color) as u32,
            )
        };
    }
    if let Some(position) = position {
        let result = if position_is_reachable(&window, position, size) {
            window.set_position(PhysicalPosition::new(position.x, position.y))
        } else {
            reset_position(&window, size)
        };
        if let Err(error) = result {
            eprintln!("failed to restore pet position: {error}");
        }
    }
    #[cfg(windows)]
    setup_tray(app, &tray)?;
    #[cfg(target_os = "macos")]
    crate::dock_menu::install(app.handle());
    window.show()?;
    #[cfg(any(windows, target_os = "macos"))]
    app.state::<Desktop>().sync_native_input(app.handle());
    if let Ok(position) = window.outer_position() {
        remember_position(app.handle(), position);
    }
    Ok(())
}

fn position_is_reachable(
    window: &WebviewWindow,
    position: Position,
    size: LogicalSize<f64>,
) -> bool {
    window.available_monitors().is_ok_and(|monitors| {
        monitors.iter().any(|monitor| {
            let area = monitor.work_area();
            let size = size.to_physical::<i32>(monitor.scale_factor());
            let margin = (50.0 * monitor.scale_factor()).round() as i32;
            let visible_width = position
                .x
                .saturating_add(size.width)
                .min(area.position.x + area.size.width as i32)
                .saturating_sub(position.x.max(area.position.x));
            let visible_height = position
                .y
                .saturating_add(size.height)
                .min(area.position.y + area.size.height as i32)
                .saturating_sub(position.y.max(area.position.y));
            visible_width >= margin && visible_height >= margin
        })
    })
}

fn reset_position(window: &WebviewWindow, size: LogicalSize<f64>) -> tauri::Result<()> {
    let monitor = window
        .primary_monitor()?
        .or_else(|| window.current_monitor().ok().flatten());
    if let Some(monitor) = monitor {
        window.set_position(bottom_right(&monitor, size))?;
    }
    Ok(())
}

fn resize_window(window: &WebviewWindow, size: LogicalSize<f64>) -> tauri::Result<()> {
    window.set_size(size)?;
    if let (Ok(Some(monitor)), Ok(position)) = (window.current_monitor(), window.outer_position()) {
        let area = monitor.work_area();
        let size = size.to_physical::<i32>(monitor.scale_factor());
        let target = PhysicalPosition::new(
            position.x.clamp(
                area.position.x,
                area.position.x + (area.size.width as i32 - size.width).max(0),
            ),
            position.y.clamp(
                area.position.y,
                area.position.y + (area.size.height as i32 - size.height).max(0),
            ),
        );
        if target != position {
            if let Err(error) = window.set_position(target) {
                eprintln!("failed to keep resized pet on screen: {error}");
            }
        }
    }
    Ok(())
}

fn bottom_right(monitor: &Monitor, size: LogicalSize<f64>) -> PhysicalPosition<i32> {
    let area = monitor.work_area();
    let size = size.to_physical::<i32>(monitor.scale_factor());
    let margin = (16.0 * monitor.scale_factor()).round() as i32;
    PhysicalPosition::new(
        area.position.x + (area.size.width as i32 - size.width - margin).max(0),
        area.position.y + (area.size.height as i32 - size.height - margin).max(0),
    )
}

pub fn remember_position(app: &AppHandle, at: PhysicalPosition<i32>) {
    let Some(desktop) = app.try_state::<Desktop>() else {
        return;
    };
    let mut file = desktop.file.lock().unwrap();
    let position = Position { x: at.x, y: at.y };
    if file.saved.position == Some(position) {
        return;
    }
    file.saved.position = Some(position);
    file.dirty = true;
    schedule_settings_save(app, &mut file);
}

fn schedule_settings_save(app: &AppHandle, file: &mut SettingsFile) {
    let mut deadline = Instant::now() + SETTINGS_SAVE_DELAY;
    if file.save_due_at.replace(deadline).is_some() {
        return;
    }
    let app = app.clone();
    async_runtime::spawn(async move {
        loop {
            sleep_until(deadline).await;
            let desktop = app.state::<Desktop>();
            let mut file = desktop.file.lock().unwrap();
            // A newer drag or slider value can extend the delay while this task is asleep.
            if let Some(next) = file.save_due_at.filter(|next| *next > Instant::now()) {
                deadline = next;
                continue;
            }
            file.save_due_at = None;
            log_settings_save(&app, &mut file);
            break;
        }
    });
}

#[cfg(target_os = "macos")]
pub fn pet_needs_recovery(app: &AppHandle) -> bool {
    app.try_state::<Desktop>().is_some_and(|desktop| {
        !desktop.visible.load(Ordering::Relaxed) || desktop.click_through.load(Ordering::Relaxed)
    })
}

pub fn focus_existing(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(desktop) = app.try_state::<Desktop>() {
        #[cfg(target_os = "macos")]
        if desktop.click_through.load(Ordering::Relaxed) {
            if let Err(error) = run_menu_action(app, MenuAction::DisablePassThrough) {
                eprintln!("恢复桌宠点击失败: {error}");
            }
        }
        let _ = set_visible(&window, &desktop, true);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

pub fn flush_settings(app: &AppHandle) {
    if let Some(desktop) = app.try_state::<Desktop>() {
        log_settings_save(app, &mut desktop.file.lock().unwrap());
    }
}

fn log_settings_save(app: &AppHandle, file: &mut SettingsFile) {
    if let Err(error) = persist_settings(app, file) {
        eprintln!("failed to save pet settings: {error}");
    }
}

fn persist_settings(app: &AppHandle, file: &mut SettingsFile) -> io::Result<()> {
    let result = file.flush();
    report_settings_save(app, file, result.is_err());
    result
}

fn report_settings_save(app: &AppHandle, file: &mut SettingsFile, failed: bool) {
    if std::mem::replace(&mut file.save_failed, failed) != failed {
        let _ = app.emit_to("settings", SETTINGS_SAVE_FAILED_EVENT, failed);
    }
}

#[cfg(windows)]
struct TrayItems {
    visibility: MenuItem<tauri::Wry>,
    pause: MenuItem<tauri::Wry>,
    click_through: MenuItem<tauri::Wry>,
}

#[cfg(windows)]
fn setup_tray(app: &App, tray: &TrayIcon) -> tauri::Result<()> {
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let items = TrayItems {
        visibility: item("visibility", "隐藏桌宠")?,
        pause: item("pause-input", "暂停键鼠响应")?,
        click_through: item("click-through", "开启鼠标穿透")?,
    };
    let menu = MenuBuilder::new(app)
        .text("settings", "设置…")
        .separator()
        .items(&[&items.visibility, &items.pause, &items.click_through])
        .text("reset-position", "重置位置")
        .separator()
        .text("quit", "退出")
        .build()?;
    tray.set_menu(Some(menu))?;
    let _ = app.state::<Desktop>().tray_items.set(items);
    tray.on_menu_event(|app, event| {
        let desktop = app.state::<Desktop>();
        let action = match event.id().as_ref() {
            "settings" => MenuAction::Settings,
            "visibility" if desktop.visible.load(Ordering::Relaxed) => MenuAction::Hide,
            "visibility" => MenuAction::Show,
            "pause-input" if desktop.paused.load(Ordering::Relaxed) => MenuAction::Resume,
            "pause-input" => MenuAction::Pause,
            "click-through" if desktop.click_through.load(Ordering::Relaxed) => {
                MenuAction::DisablePassThrough
            }
            "click-through" => MenuAction::EnablePassThrough,
            "reset-position" => MenuAction::Reset,
            "quit" => MenuAction::Quit,
            _ => return,
        };
        if let Err(error) = run_menu_action(app, action) {
            eprintln!("failed to apply tray action: {error}");
        }
    });
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
fn set_visible(window: &WebviewWindow, desktop: &Desktop, visible: bool) -> tauri::Result<()> {
    if visible {
        desktop.show_pet_window(window)?;
    } else {
        window.hide()?;
    }
    desktop.visible.store(visible, Ordering::Relaxed);
    desktop.sync_pet_menu_idle(window.app_handle());
    desktop.sync_native_input(window.app_handle());
    #[cfg(windows)]
    if !visible {
        desktop.webview_suspension.after_hide(window);
    }
    #[cfg(windows)]
    if let Some(items) = desktop.tray_items.get() {
        items.visibility.set_text(if visible {
            "隐藏桌宠"
        } else {
            "显示桌宠"
        })?;
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MenuAction {
    Settings,
    Hide,
    Show,
    Pause,
    Resume,
    EnablePassThrough,
    DisablePassThrough,
    Reset,
    Quit,
}

#[cfg(any(windows, target_os = "macos"))]
pub fn run_menu_action(app: &AppHandle, action: MenuAction) -> Result<(), String> {
    if matches!(action, MenuAction::Quit) {
        static EXITING: AtomicBool = AtomicBool::new(false);
        if !EXITING.swap(true, Ordering::Relaxed) {
            let desktop = app.state::<Desktop>();
            desktop.pet_menu.set_idle(app, None);
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(windows)]
                desktop.webview_suspension.set_visible_pause(&window, false);
                let _ = desktop.show_pet_window(&window);
                let _ = window.emit("pet-exit", ());
            }
            let handle = app.clone();
            async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(2850)).await;
                handle.exit(0);
            });
        }
        return Ok(());
    }
    let window = app.get_webview_window("main").ok_or("找不到桌宠窗口")?;
    let desktop = app.state::<Desktop>();
    let apply = || -> tauri::Result<()> {
        match action {
            MenuAction::Settings => {
                let app = app.clone();
                async_runtime::spawn(async move {
                    if let Err(error) = open_pet_settings(app).await {
                        eprintln!("打开设置失败: {error}");
                    }
                });
            }
            MenuAction::Hide | MenuAction::Show => {
                set_visible(&window, &desktop, matches!(action, MenuAction::Show))?;
            }
            MenuAction::Pause | MenuAction::Resume => {
                let paused = matches!(action, MenuAction::Pause);
                desktop.paused.store(paused, Ordering::Relaxed);
                desktop.sync_pet_menu_idle(app);
                desktop.sync_native_input(app);
                #[cfg(windows)]
                if let Some(items) = desktop.tray_items.get() {
                    items.pause.set_text(if paused {
                        "恢复键鼠响应"
                    } else {
                        "暂停键鼠响应"
                    })?;
                }
            }
            MenuAction::EnablePassThrough | MenuAction::DisablePassThrough => {
                let enabled = matches!(action, MenuAction::EnablePassThrough);
                window.set_ignore_cursor_events(enabled)?;
                desktop.click_through.store(enabled, Ordering::Relaxed);
                #[cfg(windows)]
                if let Some(items) = desktop.tray_items.get() {
                    items.click_through.set_text(if enabled {
                        "关闭鼠标穿透"
                    } else {
                        "开启鼠标穿透"
                    })?;
                }
            }
            MenuAction::Reset => {
                let scale = desktop.file.lock().unwrap().saved.preferences.scale;
                reset_position(&window, desktop.size(scale))?;
                set_visible(&window, &desktop, true)?;
            }
            MenuAction::Quit => unreachable!(),
        }
        Ok(())
    };
    apply().map_err(|e| e.to_string())
}

#[cfg(any(windows, target_os = "macos"))]
#[derive(Default)]
struct PetMenuCache {
    operation: Mutex<()>,
    idle: Mutex<Option<PetMenuIdle>>,
    destroyed: Mutex<Option<mpsc::Sender<()>>>,
}

#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum PetMenuIdleReason {
    Paused,
    Hidden,
}

#[cfg(any(windows, target_os = "macos"))]
struct PetMenuIdle {
    reason: PetMenuIdleReason,
    deadline: Instant,
    timer: async_runtime::JoinHandle<()>,
}

#[cfg(any(windows, target_os = "macos"))]
impl PetMenuCache {
    fn set_idle(&self, app: &AppHandle, reason: Option<PetMenuIdleReason>) {
        let mut idle = self.idle.lock().unwrap();
        if idle.as_ref().map(|state| state.reason) == reason {
            return;
        }
        if let Some(previous) = idle.take() {
            previous.timer.abort();
        }
        let Some(reason) = reason else {
            return;
        };
        let deadline = Instant::now() + PET_MENU_IDLE_GRACE;
        let app = app.clone();
        let timer = async_runtime::spawn(async move {
            sleep_until(deadline).await;
            release_idle_resources_if_due(&app);
        });
        *idle = Some(PetMenuIdle {
            reason,
            deadline,
            timer,
        });
    }

    fn reclaim_reason(&self) -> Option<PetMenuIdleReason> {
        self.idle
            .lock()
            .unwrap()
            .as_ref()
            .filter(|state| Instant::now() >= state.deadline)
            .map(|state| state.reason)
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn release_idle_resources_if_due(app: &AppHandle) {
    if app.state::<Desktop>().pet_menu.reclaim_reason().is_none() {
        return;
    }
    let app = app.clone();
    async_runtime::spawn_blocking(move || {
        let desktop = app.state::<Desktop>();
        // Reopening uses the same lock and waits until Tauri releases the menu label.
        let _operation = desktop.pet_menu.operation.lock().unwrap();
        let (destroyed, wait) = mpsc::channel();
        let handle = app.clone();
        if let Err(error) = app.run_on_main_thread(move || {
            if let Err(error) = release_idle_resources(&handle, destroyed) {
                eprintln!("failed to release idle desktop pet resources: {error}");
            }
        }) {
            eprintln!("failed to access the idle pet menu: {error}");
            return;
        }
        let _ = wait.recv();
    });
}

#[cfg(any(windows, target_os = "macos"))]
fn release_idle_resources(app: &AppHandle, destroyed: mpsc::Sender<()>) -> tauri::Result<()> {
    let desktop = app.state::<Desktop>();
    // A show action may have cancelled or replaced the idle period while this job was queued.
    let Some(reason) = desktop.pet_menu.reclaim_reason() else {
        return Ok(());
    };
    let Some(main) = app.get_webview_window("main") else {
        return Ok(());
    };
    match reason {
        PetMenuIdleReason::Paused => {
            if !main.is_visible()? || main.is_minimized()? {
                return Ok(());
            }
            #[cfg(windows)]
            desktop.webview_suspension.set_visible_pause(&main, true);
        }
        PetMenuIdleReason::Hidden => {
            if main.is_visible()? {
                return Ok(());
            }
        }
    }
    let Some(menu) = app.get_webview_window("pet-menu") else {
        return Ok(());
    };
    if !menu.is_visible()? {
        *desktop.pet_menu.destroyed.lock().unwrap() = Some(destroyed);
        if let Err(error) = menu.destroy() {
            desktop.pet_menu.destroyed.lock().unwrap().take();
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
pub fn on_pet_menu_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let app = window.app_handle();
    match event {
        tauri::WindowEvent::CloseRequested { api, .. } => api.prevent_close(),
        tauri::WindowEvent::Focused(false) => {}
        tauri::WindowEvent::Destroyed => {
            let desktop = app.state::<Desktop>();
            if let Some(destroyed) = desktop.pet_menu.destroyed.lock().unwrap().take() {
                let _ = destroyed.send(());
            }
            return;
        }
        _ => return,
    }
    if window.hide().is_ok() {
        release_idle_resources_if_due(app);
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[tauri::command]
pub async fn open_pet_menu(window: WebviewWindow, x: f64, y: f64) -> Result<(), String> {
    load_pet_menu(window, Some((x, y))).await
}

#[cfg(any(windows, target_os = "macos"))]
#[tauri::command]
pub async fn preload_pet_menu(window: WebviewWindow) -> Result<(), String> {
    load_pet_menu(window, None).await
}

#[cfg(any(windows, target_os = "macos"))]
async fn load_pet_menu(window: WebviewWindow, anchor: Option<(f64, f64)>) -> Result<(), String> {
    if window.label() != "main" {
        return Err("请从桌宠打开菜单".into());
    }
    async_runtime::spawn_blocking(move || prepare_pet_menu(&window, anchor))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[cfg(any(windows, target_os = "macos"))]
fn prepare_pet_menu(window: &WebviewWindow, anchor: Option<(f64, f64)>) -> tauri::Result<()> {
    use tauri::LogicalPosition;

    let app = window.app_handle();
    let desktop = app.state::<Desktop>();
    let _operation = desktop.pet_menu.operation.lock().unwrap();
    if !window.is_visible()? || (anchor.is_none() && desktop.pet_menu.reclaim_reason().is_some()) {
        return Ok(());
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "pet-menu")
        .expect("pet menu is configured");
    let menu = if let Some(menu) = app.get_webview_window("pet-menu") {
        menu
    } else {
        let builder = WebviewWindowBuilder::from_config(app, config)?;
        #[cfg(windows)]
        let builder = builder.owner(window)?;
        builder.build()?
    };

    let Some((x, y)) = anchor else {
        return Ok(());
    };
    if !window.is_visible()? {
        return Ok(());
    }
    let scale = window.scale_factor()?;
    let origin = window.inner_position()?.to_logical::<f64>(scale);
    let anchor = LogicalPosition::new(origin.x + x, origin.y + y);

    // Windows locates monitors in physical pixels; CoreGraphics uses screen points.
    #[cfg(windows)]
    let point = anchor.to_physical::<f64>(scale);
    #[cfg(target_os = "macos")]
    let point = anchor;

    let mut left = point.x;
    let mut top = point.y;
    if let Some(monitor) = window
        .monitor_from_point(left, top)?
        .or(window.current_monitor()?)
    {
        let area = monitor.work_area();
        let dpi = monitor.scale_factor();
        #[cfg(windows)]
        let (start, span, size) = (
            area.position.cast::<f64>(),
            area.size.cast::<f64>(),
            LogicalSize::new(config.width, config.height).to_physical::<f64>(dpi),
        );
        #[cfg(target_os = "macos")]
        let (start, span, size) = (
            area.position.to_logical::<f64>(dpi),
            area.size.to_logical::<f64>(dpi),
            LogicalSize::new(config.width, config.height),
        );
        left = fit_menu_axis(left, size.width, start.x, span.width);
        top = fit_menu_axis(top, size.height, start.y, span.height);
    }
    #[cfg(windows)]
    menu.set_position(PhysicalPosition::new(
        left.round() as i32,
        top.round() as i32,
    ))?;
    #[cfg(target_os = "macos")]
    menu.set_position(LogicalPosition::new(left, top))?;
    menu.show()?;
    menu.set_focus()
}

#[cfg(any(windows, target_os = "macos"))]
fn fit_menu_axis(anchor: f64, size: f64, start: f64, span: f64) -> f64 {
    let end = start + span;
    let origin = if anchor + size > end {
        anchor - size
    } else {
        anchor
    };
    origin.clamp(start, (end - size).max(start))
}

#[cfg(not(any(windows, target_os = "macos")))]
#[tauri::command]
pub async fn open_pet_menu(app: AppHandle) -> Result<(), String> {
    open_pet_settings(app).await
}

#[cfg(not(any(windows, target_os = "macos")))]
#[tauri::command]
pub fn preload_pet_menu() {}

#[cfg(any(windows, target_os = "macos"))]
#[tauri::command]
pub fn pet_menu_paused(desktop: State<'_, Desktop>) -> bool {
    desktop.paused.load(Ordering::Relaxed)
}

#[cfg(any(windows, target_os = "macos"))]
#[tauri::command]
pub fn close_pet_menu(window: WebviewWindow, action: Option<MenuAction>) -> Result<(), String> {
    if window.label() != "pet-menu" {
        return Err("请从桌宠菜单操作".into());
    }
    window.hide().map_err(|e| e.to_string())?;
    let app = window.app_handle();
    let result = action.map_or(Ok(()), |action| run_menu_action(app, action));
    release_idle_resources_if_due(app);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn failed_save_preserves_previous_settings_and_retries_latest_values() -> io::Result<()> {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "yierbubu-settings-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&directory)?;
        let path = directory.join("desktop.json");
        fs::write(
            &path,
            r#"{"preferences":{"scale":75},"position":{"x":-200,"y":40}}"#,
        )?;

        let mut file = SettingsFile::load(path.clone());
        assert_eq!(file.saved.preferences.opacity, 100);
        file.saved.preferences.scale = 125;
        file.saved.preferences.opacity = 55;
        file.dirty = true;

        let temporary_path = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::create_dir(&temporary_path)?;
        assert!(file.flush().is_err());
        assert!(file.dirty);
        assert_eq!(SettingsFile::load(path.clone()).saved.preferences.scale, 75);

        fs::remove_dir(&temporary_path)?;
        file.flush()?;
        assert!(!file.dirty);
        let reloaded = SettingsFile::load(path);
        assert_eq!(reloaded.saved.preferences.scale, 125);
        assert_eq!(reloaded.saved.preferences.opacity, 55);
        assert!(reloaded.saved.position == Some(Position { x: -200, y: 40 }));

        fs::remove_file(reloaded.path)?;
        fs::remove_dir(directory)
    }
}
