use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use async_channel::Sender;
use gpui_kit::{Bounds, Pixels, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DownloadStartingEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessFailedEventHandler,
    take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::core::{BOOL, Error, HSTRING, Interface as _, PCWSTR, PWSTR, Result as WinResult};

use super::PageEvent;
use crate::login_page::{Guard, Step};

const FOLDER_PREFIX: &str = "gradient-login-";

/// Спільне для вікна й обробників WebView2: усе працює в потоці інтерфейсу.
struct Shared {
    controller: RefCell<Option<ICoreWebView2Controller>>,
    bounds: Cell<RECT>,
    visible: Cell<bool>,
    closed: Cell<bool>,
    /// Останній перехід, який скасували ми самі: його «невдача» не помилка.
    refused: Cell<u64>,
    url: HSTRING,
    guard: Guard,
    events: Sender<PageEvent>,
}

pub struct WebView {
    shared: Rc<Shared>,
    folder: PathBuf,
}

impl Shared {
    fn send(&self, event: PageEvent) {
        if !self.closed.get() {
            let _ = self.events.try_send(event);
        }
    }

    fn page(&self) -> Option<ICoreWebView2> {
        let controller = self.controller.borrow().clone()?;
        unsafe { controller.CoreWebView2() }.ok()
    }
}

impl WebView {
    pub fn open(
        window: &Window,
        url: &str,
        guard: Guard,
        events: Sender<PageEvent>,
    ) -> Result<Self, String> {
        let Ok(RawWindowHandle::Win32(handle)) =
            HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
        else {
            return Err("Вікно не має системного дескриптора.".to_owned());
        };
        let parent = HWND(handle.hwnd.get() as *mut _);
        let mut version = PWSTR::null();
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) }
            .map_err(|error| error.message())?;
        if take_pwstr(version).is_empty() {
            return Err("WebView2 не встановлено.".to_owned());
        }

        remove_forgotten_folders();
        let folder = std::env::temp_dir().join(format!("{FOLDER_PREFIX}{}", uuid::Uuid::new_v4()));
        let shared = Rc::new(Shared {
            controller: RefCell::new(None),
            bounds: Cell::default(),
            visible: Cell::new(false),
            closed: Cell::new(false),
            refused: Cell::new(0),
            url: HSTRING::from(url),
            guard,
            events,
        });
        let options = CoreWebView2EnvironmentOptions::default();
        // Мова сторінки Microsoft така сама, як у лаунчера.
        unsafe { options.set_language("uk".to_owned()) };
        let options: ICoreWebView2EnvironmentOptions = options.into();
        let ready = {
            let shared = shared.clone();
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |status, environment| {
                    let created = status
                        .and_then(|()| environment.ok_or_else(|| Error::from(E_POINTER)))
                        .and_then(|environment| create_controller(&shared, &environment, parent));
                    if created.is_err() {
                        shared.send(PageEvent::Broken);
                    }
                    Ok(())
                },
            ))
        };
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &HSTRING::from(folder.as_path()),
                &options,
                &ready,
            )
        }
        .map_err(|error| error.message())?;
        Ok(Self { shared, folder })
    }

    pub fn place(&self, bounds: Bounds<Pixels>, scale: f32) {
        let pixels = |value: Pixels| (f32::from(value) * scale).round() as i32;
        let rect = RECT {
            left: pixels(bounds.left()),
            top: pixels(bounds.top()),
            right: pixels(bounds.right()),
            bottom: pixels(bounds.bottom()),
        };
        if self.shared.bounds.replace(rect) != rect
            && let Some(controller) = self.shared.controller.borrow().as_ref()
        {
            let _ = unsafe { controller.SetBounds(rect) };
        }
    }

    pub fn show(&self, visible: bool) {
        if self.shared.visible.replace(visible) != visible
            && let Some(controller) = self.shared.controller.borrow().as_ref()
        {
            let _ = unsafe { controller.SetIsVisible(visible) };
            if visible {
                let _ =
                    unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
            }
        }
    }

    pub fn focus(&self) {
        if let Some(controller) = self.shared.controller.borrow().as_ref() {
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    /// Відкриває сторінку входу спочатку.
    pub fn reload(&self) {
        if let Some(page) = self.shared.page() {
            let _ = unsafe { page.Navigate(&self.shared.url) };
        }
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        self.shared.closed.set(true);
        if let Some(controller) = self.shared.controller.take() {
            let _ = unsafe { controller.Close() };
        }
        // Процеси WebView2 відпускають теку не одразу.
        let folder = std::mem::take(&mut self.folder);
        let _ = std::thread::Builder::new()
            .name("login-cleanup".into())
            .spawn(move || {
                for _ in 0..40 {
                    std::thread::sleep(Duration::from_millis(250));
                    if std::fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
                        return;
                    }
                }
            });
    }
}

/// Прибирає теки входів, після яких лаунчер закрили надто швидко.
fn remove_forgotten_folders() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix(FOLDER_PREFIX))
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok());
        // Теку, якою ще користується інше вікно входу, Windows перейменувати не дасть.
        let idle = std::env::temp_dir().join(format!("{FOLDER_PREFIX}{}", uuid::Uuid::new_v4()));
        if ours && std::fs::rename(entry.path(), &idle).is_ok() {
            let _ = std::fs::remove_dir_all(idle);
        }
    }
}

fn create_controller(
    shared: &Rc<Shared>,
    environment: &ICoreWebView2Environment,
    parent: HWND,
) -> WinResult<()> {
    if shared.closed.get() {
        return Ok(());
    }
    // Приватний режим: другий акаунт починає з чистої сторінки.
    let environment: ICoreWebView2Environment10 = environment.cast()?;
    let options = unsafe { environment.CreateCoreWebView2ControllerOptions()? };
    unsafe { options.SetIsInPrivateModeEnabled(true)? };
    let shared = shared.clone();
    let ready = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |status, controller| {
            let opened = status
                .and_then(|()| controller.ok_or_else(|| Error::from(E_POINTER)))
                .and_then(|controller| start(&shared, controller));
            if opened.is_err() {
                shared.send(PageEvent::Broken);
            }
            Ok(())
        },
    ));
    unsafe { environment.CreateCoreWebView2ControllerWithOptions(parent, &options, &ready) }
}

fn start(shared: &Rc<Shared>, controller: ICoreWebView2Controller) -> WinResult<()> {
    if shared.closed.get() {
        return unsafe { controller.Close() };
    }
    unsafe {
        let page = controller.CoreWebView2()?;
        restrict(&page)?;
        watch(shared, &page)?;
        controller.SetBounds(shared.bounds.get())?;
        controller.SetIsVisible(shared.visible.get())?;
        shared.controller.replace(Some(controller.clone()));
        page.Navigate(&shared.url)
    }
}

/// Вимикає все, чого сторінці входу не треба.
unsafe fn restrict(page: &ICoreWebView2) -> WinResult<()> {
    unsafe {
        let settings = page.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        let settings: ICoreWebView2Settings4 = settings.cast()?;
        settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
        settings.SetIsPasswordAutosaveEnabled(false)?;
        settings.SetIsGeneralAutofillEnabled(false)
    }
}

unsafe fn text(read: impl FnOnce(*mut PWSTR) -> WinResult<()>) -> WinResult<String> {
    let mut value = PWSTR::null();
    read(&mut value)?;
    Ok(take_pwstr(value))
}

unsafe fn flag(read: impl FnOnce(*mut BOOL) -> WinResult<()>) -> bool {
    let mut value = BOOL::default();
    read(&mut value).is_ok() && value.as_bool()
}

fn host(address: &str) -> String {
    url::Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default()
}

unsafe fn watch(shared: &Rc<Shared>, page: &ICoreWebView2) -> WinResult<()> {
    let mut token = 0;
    unsafe {
        let state = shared.clone();
        page.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                // Поки не вирішили інакше, перехід заборонено.
                args.SetCancel(true)?;
                let mut id = 0;
                args.NavigationId(&mut id)?;
                let address = text(|value| args.Uri(value))?;
                match state.guard.step(&address) {
                    Step::Follow => {
                        state.send(PageEvent::Opening(host(&address)));
                        return args.SetCancel(false);
                    }
                    Step::Finish(result) => state.send(PageEvent::Finished(result)),
                    Step::Leave(Some(url)) if flag(|value| args.IsUserInitiated(value)) => {
                        state.send(PageEvent::Outside(url));
                    }
                    Step::Leave(_) => state.send(PageEvent::Strayed(host(&address))),
                }
                state.refused.set(id);
                Ok(())
            })),
            &mut token,
        )?;

        let state = shared.clone();
        page.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut id = 0;
                args.NavigationId(&mut id)?;
                if id == state.refused.get() {
                    return Ok(());
                }
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                args.WebErrorStatus(&mut status)?;
                let failed = !flag(|value| args.IsSuccess(value));
                // Помилка HTTP має статус UNKNOWN: таку сторінку показує сама Microsoft.
                state.send(
                    if failed
                        && status != COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN
                        && status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
                    {
                        PageEvent::Offline
                    } else {
                        PageEvent::Shown
                    },
                );
                Ok(())
            })),
            &mut token,
        )?;

        let state = shared.clone();
        page.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetHandled(true)?;
                let address = text(|value| args.Uri(value))?;
                if flag(|value| args.IsUserInitiated(value))
                    && let Ok(url) = url::Url::parse(&address)
                    && url.scheme() == "https"
                {
                    state.send(PageEvent::Outside(url));
                }
                Ok(())
            })),
            &mut token,
        )?;

        page.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| match args {
                Some(args) => args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY),
                None => Ok(()),
            })),
            &mut token,
        )?;

        let state = shared.clone();
        page.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                if let Some(args) = args {
                    args.ProcessFailedKind(&mut kind)?;
                }
                // Допоміжні процеси WebView2 перезапускає сам.
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                    || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                {
                    state.send(PageEvent::Broken);
                }
                Ok(())
            })),
            &mut token,
        )?;

        let page: ICoreWebView2_4 = page.cast()?;
        page.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| match args {
                Some(args) => args.SetCancel(true),
                None => Ok(()),
            })),
            &mut token,
        )
    }
}
