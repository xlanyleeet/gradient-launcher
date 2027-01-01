//! Сторінка входу на macOS: системний WKWebView поверх вмісту вікна GPUI.

use std::cell::Cell;
use std::rc::Rc;

use async_channel::Sender;
use block2::DynBlock;
use gpui_kit::{Bounds, Pixels, Window};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::{NSError, NSMutableURLRequest, NSPoint, NSRect, NSSize, NSString, NSURL};
use objc2_web_kit::{
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationType, WKUIDelegate, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
    WKWindowFeatures,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::PageEvent;
use crate::login_page::{Guard, Step};

/// Перехід скасовано: `NSURLErrorCancelled` і `WebKitErrorFrameLoadInterruptedByPolicyChange`.
const CANCELLED: [isize; 2] = [-999, 102];

struct Shared {
    closed: Cell<bool>,
    guard: Guard,
    events: Sender<PageEvent>,
}

impl Shared {
    fn send(&self, event: PageEvent) {
        if !self.closed.get() {
            let _ = self.events.try_send(event);
        }
    }

    /// Чи дозволити перехід головної сторінки.
    fn allows(&self, address: &str, clicked: bool) -> bool {
        match self.guard.step(address) {
            Step::Follow => {
                self.send(PageEvent::Opening(host(address)));
                return true;
            }
            Step::Finish(result) => self.send(PageEvent::Finished(result)),
            Step::Leave(Some(url)) if clicked => self.send(PageEvent::Outside(url)),
            Step::Leave(_) => self.send(PageEvent::Strayed(host(address))),
        }
        false
    }

    fn failed(&self, error: &NSError) {
        if !CANCELLED.contains(&error.code()) {
            self.send(PageEvent::Offline);
        }
    }
}

fn host(address: &str) -> String {
    url::Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Адреса переходу і чи натиснула її людина.
fn target(action: &WKNavigationAction) -> (String, bool) {
    unsafe {
        let address = action
            .request()
            .URL()
            .and_then(|url| url.absoluteString())
            .map(|address| address.to_string())
            .unwrap_or_default();
        let clicked = action.navigationType() == WKNavigationType::LinkActivated;
        (address, clicked)
    }
}

define_class!(
    // SAFETY: NSObject не має вимог до нащадків, а `Delegate` не реалізує `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "GradientLoginDelegate"]
    #[ivars = Rc<Shared>]
    struct Delegate;

    // SAFETY: протокол не має додаткових вимог.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: підписи методів збігаються з оголошеними в протоколі.
    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let allowed = match unsafe { action.targetFrame() } {
                // Вкладені рамки належать самій сторінці Microsoft.
                Some(frame) if !unsafe { frame.isMainFrame() } => true,
                Some(_) => {
                    let (address, clicked) = target(action);
                    self.ivars().allows(&address, clicked)
                }
                // Нове вікно: далі вирішує `create`.
                None => true,
            };
            decide.call((if allowed {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            self.ivars().send(PageEvent::Shown);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.ivars().failed(error);
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_early(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.ivars().failed(error);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn terminated(&self, _: &WKWebView) {
            self.ivars().send(PageEvent::Broken);
        }
    }

    // SAFETY: підпис методу збігається з оголошеним у протоколі.
    unsafe impl WKUIDelegate for Delegate {
        /// Нових вікон не відкриваємо: натиснуте посилання йде у звичайний браузер.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create(
            &self,
            _: &WKWebView,
            _: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            let (address, clicked) = target(action);
            if clicked
                && let Ok(url) = url::Url::parse(&address)
                && url.scheme() == "https"
            {
                self.ivars().send(PageEvent::Outside(url));
            }
            None
        }
    }
);

impl Delegate {
    fn new(shared: Rc<Shared>, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(shared);
        unsafe { msg_send![super(this), init] }
    }
}

pub struct WebView {
    shared: Rc<Shared>,
    page: Retained<WKWebView>,
    parent: Retained<NSView>,
    /// WKWebView тримає делегата слабким посиланням, тож він має жити тут.
    _delegate: Retained<Delegate>,
    url: String,
    placed: Cell<Option<NSRect>>,
}

impl WebView {
    pub fn open(
        window: &Window,
        url: &str,
        guard: Guard,
        events: Sender<PageEvent>,
    ) -> Result<Self, String> {
        let main = MainThreadMarker::new().ok_or("Вікно входу відкрито не з головного потоку.")?;
        let Ok(RawWindowHandle::AppKit(handle)) =
            HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
        else {
            return Err("Вікно не має системного дескриптора.".to_owned());
        };
        // SAFETY: GPUI віддає свій живий NSView, а ми в головному потоці.
        let parent = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }
            .ok_or("Вікно вже закрито.")?;
        let shared = Rc::new(Shared {
            closed: Cell::new(false),
            guard,
            events,
        });
        let delegate = Delegate::new(shared.clone(), main);
        let page = unsafe {
            let options = WKWebViewConfiguration::new(main);
            // Сховище лише в пам'яті: другий акаунт починає з чистої сторінки.
            options.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
            let page = WKWebView::initWithFrame_configuration(
                WKWebView::alloc(main),
                NSRect::ZERO,
                &options,
            );
            page.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            page.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            page
        };
        page.setHidden(true);
        parent.addSubview(&page);
        let this = Self {
            shared,
            page,
            parent,
            _delegate: delegate,
            url: url.to_owned(),
            placed: Cell::new(None),
        };
        this.reload();
        Ok(this)
    }

    /// Розміри у вікні GPUI та в AppKit однакові, відрізняється лише початок осі Y.
    pub fn place(&self, bounds: Bounds<Pixels>, _: f32) {
        let side = |value: Pixels| f64::from(f32::from(value));
        let height = side(bounds.size.height);
        let top = side(bounds.top());
        let y = if self.parent.isFlipped() {
            top
        } else {
            self.parent.bounds().size.height - top - height
        };
        let rect = NSRect::new(
            NSPoint::new(side(bounds.left()), y),
            NSSize::new(side(bounds.size.width), height),
        );
        if self.placed.replace(Some(rect)) != Some(rect) {
            self.page.setFrame(rect);
        }
    }

    pub fn show(&self, visible: bool) {
        if self.page.isHidden() == visible {
            self.page.setHidden(!visible);
            if visible {
                self.focus();
            }
        }
    }

    pub fn focus(&self) {
        if !self.page.isHidden()
            && let Some(window) = self.page.window()
        {
            window.makeFirstResponder(Some(&self.page));
        }
    }

    /// Відкриває сторінку входу спочатку.
    pub fn reload(&self) {
        let Some(url) = NSURL::URLWithString(&NSString::from_str(&self.url)) else {
            self.shared.send(PageEvent::Broken);
            return;
        };
        let request = NSMutableURLRequest::requestWithURL(&url);
        // Мова сторінки Microsoft така сама, як у лаунчера.
        request.setValue_forHTTPHeaderField(
            Some(&NSString::from_str("uk")),
            &NSString::from_str("Accept-Language"),
        );
        let _ = unsafe { self.page.loadRequest(&request) };
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        self.shared.closed.set(true);
        unsafe {
            self.page.setNavigationDelegate(None);
            self.page.setUIDelegate(None);
            self.page.stopLoading();
        }
        self.page.removeFromSuperview();
    }
}
