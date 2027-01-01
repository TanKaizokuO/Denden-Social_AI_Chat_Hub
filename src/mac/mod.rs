//! The Mac window. It does what `hub.rs` does on Linux, with Apple's own
//! window parts and web engine. The rules it follows are in `sites`,
//! `accounts` and `store`, which both share.

mod page;
mod setup;

use crate::{
    accounts::Account,
    sites::{self, Dest, SITES},
    store::Store,
};
use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_user_notifications::*;
use objc2_web_kit::*;
use page::{Page, fill};
use setup::Setup;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    ffi::c_void,
    path::PathBuf,
    ptr,
    rc::Rc,
    time::{Duration, Instant},
};

/// A count that rises this soon after a page loads is old news, not a new message.
const SETTLE: Duration = Duration::from_secs(20);
/// Sites blink their titles, so a lower count must hold this long to be believed.
const BLINK: f64 = 3.0;
/// A pointer that rests on a tab this many seconds is about to click it.
const REST: f64 = 0.12;
/// The next account loads after this many seconds, even when a page is still loading.
const TURN: u32 = 8;
/// A tab out of view this long gives its memory back.
const KEEP: Duration = Duration::from_secs(15 * 60);
/// How often to look for such tabs, in seconds.
const LOOK: f64 = 60.0;
/// What the app wants to know about a page while it runs.
const WATCHED: [&str; 3] = ["title", "URL", "canGoBack"];

/// A login window that a site opened.
struct Popup {
    view: Retained<WKWebView>,
    window: Retained<NSWindow>,
    page: Rc<Page>,
}

struct Parts {
    window: Retained<NSWindow>,
    bar: Retained<NSTitlebarAccessoryViewController>,
    back: Retained<NSButton>,
    tabs: Retained<NSStackView>,
    /// Holds the page, the start screen, and the message at the bottom.
    content: Retained<NSView>,
    toast: Retained<NSBox>,
    toast_text: Retained<NSTextField>,
    toast_show: Retained<NSButton>,
    tab_menu: Retained<NSMenu>,
}

pub struct State {
    store: Store,
    parts: OnceCell<Parts>,
    pages: RefCell<Vec<Rc<Page>>>,
    current: RefCell<Option<Rc<Page>>>,
    popups: RefCell<Vec<Popup>>,
    setup: RefCell<Option<Setup>>,
    icons: RefCell<HashMap<&'static str, Retained<NSImage>>>,
    downloads: RefCell<Vec<(Retained<WKDownload>, PathBuf)>>,
    toast_file: RefCell<Option<PathBuf>>,
    toast_turn: Cell<u32>,
}

thread_local! {
    /// The one hub, on the main thread.
    static HUB: OnceCell<Retained<Hub>> = const { OnceCell::new() };
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "DendenHub"]
    #[ivars = State]
    pub struct Hub;

    unsafe impl NSObjectProtocol for Hub {}

    // ---- The app and its window ----------------------------------------------

    unsafe impl NSApplicationDelegate for Hub {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_launch(&self, _: &NSNotification) {
            self.start();
        }

        /// Closing the window quits.
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn quit_with_window(&self, _: &NSApplication) -> bool {
            true
        }

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn secure_state(&self, _: &NSApplication) -> bool {
            true
        }
    }

    unsafe impl NSWindowDelegate for Hub {
        #[unsafe(method(windowDidBecomeKey:))]
        fn did_become_key(&self, _: &NSNotification) {
            self.mark_seen();
        }

        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, note: &NSNotification) {
            let Some(closing) = note.object() else { return };
            if ptr::addr_eq(&*closing, &*self.parts().window) {
                NSApplication::sharedApplication(self.mtm()).terminate(None);
                return;
            }
            let same = |p: &Popup| ptr::addr_eq(&*closing, &*p.window);
            let gone: Vec<_> = self.ivars().popups.borrow_mut().extract_if(.., |p| same(p)).collect();
            for popup in gone {
                unsafe {
                    popup.view.removeObserver_forKeyPath(self, ns_string!("title"));
                    popup.view.stopLoading();
                }
            }
        }
    }

    // ---- What buttons and menus do -------------------------------------------

    impl Hub {
        /// Starts loading a tab a moment before the click that opens it.
        #[unsafe(method(mouseEntered:))]
        fn pointer_on_tab(&self, event: &NSEvent) {
            let Some(area) = event.trackingArea() else { return };
            let page = self.ivars().pages.borrow().iter()
                .find(|p| p.tab.trackingAreas().iter().any(|a| ptr::addr_eq(&*a, &*area))).cloned();
            let Some(page) = page else { return };
            let hub = self.retain();
            later(REST, move || {
                let at = page.tab.convertPoint_fromView(hub.parts().window.mouseLocationOutsideOfEventStream(), None);
                // The tab may have been closed in the meantime.
                if page.tab.window().is_some() && page.tab.mouse_inRect(at, page.tab.bounds()) {
                    hub.open(&page);
                }
            });
        }

        // Asked for together with the one above.
        #[unsafe(method(mouseExited:))]
        fn pointer_off_tab(&self, _: &NSEvent) {}

        #[unsafe(method(showTab:))]
        fn show_tab(&self, tab: &NSButton) {
            let page = self.ivars().pages.borrow().iter().find(|p| ptr::eq(&*p.tab, tab)).cloned();
            if let Some(page) = page {
                self.show(&page);
            }
        }

        #[unsafe(method(showNumbered:))]
        fn show_numbered(&self, item: &NSMenuItem) {
            let page = self.ivars().pages.borrow().get(item.tag() as usize).cloned();
            if let Some(page) = page {
                self.show(&page);
            }
        }

        #[unsafe(method(nextTab:))]
        fn next_tab(&self, _: Option<&AnyObject>) {
            self.step(1);
        }

        #[unsafe(method(previousTab:))]
        fn previous_tab(&self, _: Option<&AnyObject>) {
            self.step(-1);
        }

        #[unsafe(method(goBackInTab:))]
        fn go_back_in_tab(&self, _: Option<&AnyObject>) {
            if let Some(view) = self.current_view() {
                unsafe { view.goBack() };
            }
        }

        #[unsafe(method(reload:))]
        fn reload(&self, _: Option<&AnyObject>) {
            if let Some(page) = self.page() {
                self.reload_page(&page);
            }
        }

        #[unsafe(method(zoomIn:))]
        fn zoom_in(&self, _: Option<&AnyObject>) {
            self.zoom(|z| z + 0.1);
        }

        #[unsafe(method(zoomOut:))]
        fn zoom_out(&self, _: Option<&AnyObject>) {
            self.zoom(|z| z - 0.1);
        }

        #[unsafe(method(zoomReset:))]
        fn zoom_reset(&self, _: Option<&AnyObject>) {
            self.zoom(|_| 1.0);
        }

        #[unsafe(method(showAccounts:))]
        fn show_accounts(&self, _: Option<&AnyObject>) {
            self.show_setup();
        }

        #[unsafe(method(reloadTab:))]
        fn reload_tab(&self, item: &NSMenuItem) {
            if let Some(page) = self.page_of_item(item) {
                self.reload_page(&page);
            }
        }

        #[unsafe(method(homeTab:))]
        fn home_tab(&self, item: &NSMenuItem) {
            if let Some(page) = self.page_of_item(item) {
                self.show(&page);
                self.load(&page, &self.for_user(&page, page.site.home));
            }
        }

        #[unsafe(method(toggleNotify:))]
        fn toggle_notify(&self, item: &NSMenuItem) {
            if let Some(page) = self.page_of_item(item) {
                let on = !page.notify.get();
                self.ivars().store.set_notify(&page.id, on);
                self.set_notify(&page, on);
            }
        }

        #[unsafe(method(forgetMicrophone:))]
        fn forget_microphone(&self, item: &NSMenuItem) {
            if let Some(page) = self.page_of_item(item) {
                let (_, camera) = self.ivars().store.media(&page.id);
                self.set_media(&page, (false, camera));
            }
        }

        #[unsafe(method(forgetCamera:))]
        fn forget_camera(&self, item: &NSMenuItem) {
            if let Some(page) = self.page_of_item(item) {
                let (mic, _) = self.ivars().store.media(&page.id);
                self.set_media(&page, (mic, false));
            }
        }

        #[unsafe(method(showDownload:))]
        fn show_download(&self, _: Option<&AnyObject>) {
            if let Some(path) = self.ivars().toast_file.take() {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
                NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
            }
            self.parts().toast.setHidden(true);
        }

        /// A clicked notification. It can arrive on another thread, so it is
        /// sent here by way of the main one.
        #[unsafe(method(openAccount:))]
        fn open_account(&self, id: &NSString) {
            if let Some(page) = self.find(&id.to_string()) {
                self.show(&page);
                self.parts().window.makeKeyAndOrderFront(None);
                NSApplication::sharedApplication(self.mtm()).activate();
            }
        }

        // The start screen.

        #[unsafe(method(setupChanged:))]
        fn setup_changed(&self, _: Option<&AnyObject>) {
            if let Some(setup) = &*self.ivars().setup.borrow() {
                setup.check();
            }
        }

        #[unsafe(method(setupAdd:))]
        fn setup_add(&self, button: &NSButton) {
            let new = self.ivars().setup.borrow().as_ref().map(|s| s.with_another(self, button.tag() as usize));
            self.replace_setup(new);
        }

        #[unsafe(method(setupRemove:))]
        fn setup_remove(&self, button: &NSButton) {
            let row = button.tag() as usize;
            let saved = self.ivars().setup.borrow().as_ref().and_then(|s| s.saved_label(row));
            let hub = self.retain();
            let remove = move || {
                let new = hub.ivars().setup.borrow().as_ref().map(|s| s.without(&hub, row));
                hub.replace_setup(new);
            };
            let Some(label) = saved else { return remove() };
            self.ask(
                &self.parts().window,
                &format!("Remove {label}?"),
                "This deletes its saved login and data on this Mac. The account itself is not affected.",
                ["Cancel", "Remove"],
                move |answer| {
                    if answer == 1 {
                        remove();
                    }
                },
            );
        }

        #[unsafe(method(setupSave:))]
        fn setup_save(&self, _: Option<&AnyObject>) {
            let choice = self.ivars().setup.borrow().as_ref().map(|s| (s.choice(), s.next_number));
            if let Some((accounts, next_number)) = choice {
                self.ivars().store.set_accounts(&accounts, next_number);
                self.apply(accounts);
            }
            self.leave_setup();
        }

        #[unsafe(method(setupCancel:))]
        fn setup_cancel(&self, _: Option<&AnyObject>) {
            self.leave_setup();
        }

        /// A page's title, address or history changed.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(&self, key: Option<&NSString>, object: Option<&AnyObject>, _: Option<&AnyObject>, _: *mut c_void) {
            let (Some(key), Some(object)) = (key, object) else { return };
            let popups = self.ivars().popups.borrow();
            if let Some(popup) = popups.iter().find(|p| ptr::addr_eq(&*p.view, object)) {
                if let Some(title) = unsafe { popup.view.title() }.filter(|t| !t.is_empty()) {
                    popup.window.setTitle(&title);
                }
                return;
            }
            drop(popups);
            let page = self.ivars().pages.borrow().iter()
                .find(|p| p.view.borrow().as_ref().is_some_and(|v| ptr::addr_eq(&**v, object)))
                .cloned();
            let Some(page) = page else { return };
            match key.to_string().as_str() {
                "title" => self.title_changed(&page),
                "URL" => self.address_changed(&page),
                _ => self.update_back(),
            }
        }
    }

    // ---- Links ---------------------------------------------------------------

    unsafe impl WKNavigationDelegate for Hub {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_action(&self, view: &WKWebView, action: &WKNavigationAction, answer: &DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
            let Some(page) = self.page_of_view(view) else {
                return answer.call((WKNavigationActionPolicy::Cancel,));
            };
            // New windows are decided when they are created.
            if unsafe { action.targetFrame() }.is_none() {
                return answer.call((WKNavigationActionPolicy::Allow,));
            }
            let url = address(action);
            let clicked = unsafe { action.navigationType() } == WKNavigationType::LinkActivated;
            let dest = sites::classify(page.site, &url);
            if clicked && !stays(dest) {
                answer.call((WKNavigationActionPolicy::Cancel,));
                self.send_away(dest, &url);
            } else if unsafe { action.shouldPerformDownload() } {
                answer.call((WKNavigationActionPolicy::Download,));
            } else {
                answer.call((WKNavigationActionPolicy::Allow,));
            }
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(&self, view: &WKWebView, answer_to: &WKNavigationResponse, answer: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) {
            let Some(page) = self.page_of_view(view) else {
                return answer.call((WKNavigationResponsePolicy::Cancel,));
            };
            let response = unsafe { answer_to.response() };
            let url = response.URL().and_then(|u| u.absoluteString()).map(|u| u.to_string()).unwrap_or_default();
            let dest = sites::classify(page.site, &url);
            // Redirects and scripts can lead outside without a click. This is
            // the one place that knows whether it is the page or just a frame.
            if unsafe { answer_to.isForMainFrame() } && !stays(dest) {
                answer.call((WKNavigationResponsePolicy::Cancel,));
                self.send_away(dest, &url);
                self.close_popup(view);
            } else if !unsafe { answer_to.canShowMIMEType() } || is_attachment(&response) {
                answer.call((WKNavigationResponsePolicy::Download,));
            } else {
                answer.call((WKNavigationResponsePolicy::Allow,));
            }
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_became_download(&self, _: &WKWebView, _: &WKNavigationAction, download: &WKDownload) {
            unsafe { download.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_became_download(&self, _: &WKWebView, _: &WKNavigationResponse, download: &WKDownload) {
            unsafe { download.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, view: &WKWebView, _: Option<&WKNavigation>) {
            if let Some(page) = self.page_of_tab(view) {
                page.loaded_at.set(Some(Instant::now()));
                self.find_icon(&page, view);
            }
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail(&self, view: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            // Stopped by a newer address, or by this app because it opens elsewhere.
            let expected = error.code() == NSURLErrorCancelled
                || (error.domain().to_string() == "WebKitErrorDomain" && error.code() == 102);
            if let Some(page) = self.page_of_tab(view).filter(|_| !expected) {
                let failed = error.userInfo().objectForKey(ns_string!("NSErrorFailingURLStringKey"));
                let failed = failed.and_then(|u| u.downcast::<NSString>().ok()).map(|u| u.to_string());
                page.failed_url.replace(Some(failed.unwrap_or_else(|| page.site.home.into())));
                let title = format!("{} did not load", page.label.borrow());
                page.show_status(&title, &error.localizedDescription().to_string());
            }
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn process_ended(&self, view: &WKWebView) {
            if let Some(page) = self.page_of_tab(view) {
                let title = format!("{} closed", page.label.borrow());
                page.show_status(&title, "The page stopped unexpectedly.");
            }
        }
    }

    unsafe impl WKUIDelegate for Hub {
        /// Sites open their login providers in a small window that must be able
        /// to talk back to the page, so it cannot be sent to another browser.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create(&self, view: &WKWebView, configuration: &WKWebViewConfiguration, action: &WKNavigationAction, _: &WKWindowFeatures) -> Option<Retained<WKWebView>> {
            self.new_window_for(view, configuration, action)
        }

        #[unsafe(method(webViewDidClose:))]
        fn did_close(&self, view: &WKWebView) {
            self.close_popup(view);
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn js_alert(&self, view: &WKWebView, message: &NSString, _: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
            let done = done.copy();
            self.ask(&self.window_of(view), &message.to_string(), "", ["OK"], move |_| done.call(()));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn js_confirm(&self, view: &WKWebView, message: &NSString, _: &WKFrameInfo, done: &DynBlock<dyn Fn(Bool)>) {
            let done = done.copy();
            self.ask(&self.window_of(view), &message.to_string(), "", ["OK", "Cancel"], move |answer| {
                done.call((Bool::new(answer == 0),));
            });
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn js_prompt(&self, view: &WKWebView, question: &NSString, text: Option<&NSString>, _: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSString)>) {
            let field = NSTextField::textFieldWithString(text.unwrap_or(ns_string!("")), self.mtm());
            field.setFrameSize(NSSize::new(260.0, 24.0));
            let (typed, done) = (field.clone(), done.copy());
            self.ask_with(
                &self.window_of(view), &question.to_string(), "", ["OK", "Cancel"], Some(&field),
                move |answer| match answer {
                    0 => done.call((Retained::as_ptr(&typed.stringValue()).cast_mut(),)),
                    _ => done.call((ptr::null_mut(),)),
                },
            );
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media(&self, view: &WKWebView, _: &WKSecurityOrigin, _: &WKFrameInfo, kind: WKMediaCaptureType, answer: &DynBlock<dyn Fn(WKPermissionDecision)>) {
            let Some(page) = self.page_of_view(view) else {
                return answer.call((WKPermissionDecision::Deny,));
            };
            let (mic, camera, what) = match kind {
                WKMediaCaptureType::Microphone => (true, false, "microphone"),
                WKMediaCaptureType::Camera => (false, true, "camera"),
                _ => (true, true, "microphone and camera"),
            };
            let (mic_ok, camera_ok) = self.ivars().store.media(&page.id);
            if (!mic || mic_ok) && (!camera || camera_ok) {
                return answer.call((WKPermissionDecision::Grant,));
            }
            let (hub, answer) = (self.retain(), answer.copy());
            let question = format!("Let {} always use your {what}?", page.label.borrow());
            self.ask(
                &self.window_of(view), &question, "To undo it, right-click the tab.", ["Allow", "Don't Allow"],
                move |choice| {
                    if choice == 0 {
                        // Another question may have been answered since.
                        let (mic_ok, camera_ok) = hub.ivars().store.media(&page.id);
                        hub.set_media(&page, (mic_ok || mic, camera_ok || camera));
                        answer.call((WKPermissionDecision::Grant,));
                    } else {
                        answer.call((WKPermissionDecision::Deny,));
                    }
                },
            );
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn open_panel(&self, view: &WKWebView, wanted: &WKOpenPanelParameters, _: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setAllowsMultipleSelection(unsafe { wanted.allowsMultipleSelection() });
            panel.setCanChooseDirectories(unsafe { wanted.allowsDirectories() });
            panel.setCanChooseFiles(true);
            let (chosen, done) = (panel.clone(), done.copy());
            let handler = RcBlock::new(move |response: NSModalResponse| {
                if response == NSModalResponseOK {
                    done.call((Retained::as_ptr(&chosen.URLs()).cast_mut(),));
                } else {
                    done.call((ptr::null_mut(),));
                }
            });
            panel.beginSheetModalForWindow_completionHandler(&self.window_of(view), &handler);
        }
    }

    // ---- Downloads -------------------------------------------------------------

    unsafe impl WKDownloadDelegate for Hub {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn destination(&self, download: &WKDownload, _: &NSURLResponse, suggested: &NSString, answer: &DynBlock<dyn Fn(*mut NSURL)>) {
            let folder = std::env::home_dir().unwrap_or_default().join("Downloads");
            // Two downloads can start before either file exists on disk.
            let mut busy = self.ivars().downloads.borrow_mut();
            let name = sites::free_name(&sites::safe_name(&suggested.to_string()), |n| {
                let path = folder.join(n);
                path.exists() || busy.iter().any(|(_, p)| *p == path)
            });
            let path = folder.join(name);
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            busy.push((download.retain(), path));
            drop(busy);
            answer.call((Retained::as_ptr(&url).cast_mut(),));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn download_finished(&self, download: &WKDownload) {
            if let Some(path) = self.end_download(download) {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.show_toast(&format!("Saved {name} to Downloads"), Some(path));
            }
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_failed(&self, download: &WKDownload, error: &NSError, _: Option<&NSData>) {
            self.end_download(download);
            self.show_toast(&format!("Download failed: {}", error.localizedDescription()), None);
        }
    }

    // ---- Notifications -----------------------------------------------------------

    unsafe impl WKScriptMessageHandler for Hub {
        /// From `note.js`: a site sent a notification.
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn message(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            let Some(page) = unsafe { message.webView() }.and_then(|v| self.page_of_view(&v)) else { return };
            let Ok(list) = unsafe { message.body() }.downcast::<NSArray>() else { return };
            let text = |i| {
                let item = (i < list.count()).then(|| list.objectAtIndex(i));
                item.and_then(|t| t.downcast::<NSString>().ok()).map(|t| t.to_string()).unwrap_or_default()
            };
            self.site_notification(&page, &text(0), &text(1));
        }
    }

    unsafe impl UNUserNotificationCenterDelegate for Hub {
        /// Also show them while Denden is in front: they are only sent for
        /// tabs that are not being looked at.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(&self, _: &UNUserNotificationCenter, _: &UNNotification, answer: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
            answer.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            let id = response.notification().request().identifier();
            unsafe { self.performSelectorOnMainThread_withObject_waitUntilDone(sel!(openAccount:), Some(&id), false) };
            done.call(());
        }
    }
);

impl Hub {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State {
            store: Store::open(),
            parts: OnceCell::new(),
            pages: RefCell::default(),
            current: RefCell::default(),
            popups: RefCell::default(),
            setup: RefCell::default(),
            icons: RefCell::default(),
            downloads: RefCell::default(),
            toast_file: RefCell::default(),
            toast_turn: Cell::default(),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn parts(&self) -> &Parts {
        self.ivars().parts.get().expect("the window is built at the start")
    }

    fn start(&self) {
        let _ = self.ivars().parts.set(self.build_window());
        self.load_saved_icons();
        // Otherwise macOS slows the app down while its window is covered, and
        // new messages come late. The Mac itself may still sleep.
        let awake = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, ns_string!("Waiting for messages"),
        );
        std::mem::forget(awake); // for as long as the app runs
        if let Some(center) = notification_center() {
            center.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        match self.ivars().store.accounts() {
            Some(accounts) => {
                self.apply(accounts);
                self.show_last();
            }
            None => self.show_setup(),
        }
        self.parts().window.makeKeyAndOrderFront(None);
        NSApplication::sharedApplication(self.mtm()).activate();
        self.unload_hidden();
    }

    fn page(&self) -> Option<Rc<Page>> {
        self.ivars().current.borrow().clone()
    }

    fn current_view(&self) -> Option<Retained<WKWebView>> {
        self.page().and_then(|p| p.view.borrow().clone())
    }

    fn find(&self, id: &str) -> Option<Rc<Page>> {
        self.ivars().pages.borrow().iter().find(|p| p.id == id).cloned()
    }

    /// The page whose tab shows `view`.
    fn page_of_tab(&self, view: &WKWebView) -> Option<Rc<Page>> {
        let pages = self.ivars().pages.borrow();
        pages.iter().find(|p| p.view.borrow().as_ref().is_some_and(|v| ptr::eq(&**v, view))).cloned()
    }

    /// The page that `view` belongs to, as its tab or as one of its login windows.
    fn page_of_view(&self, view: &WKWebView) -> Option<Rc<Page>> {
        let popups = self.ivars().popups.borrow();
        let popup = popups.iter().find(|p| ptr::eq(&*p.view, view)).map(|p| p.page.clone());
        popup.or_else(|| self.page_of_tab(view))
    }

    fn page_of_item(&self, item: &NSMenuItem) -> Option<Rc<Page>> {
        let id = item.representedObject()?.downcast::<NSString>().ok()?;
        self.find(&id.to_string())
    }

    fn window_of(&self, view: &WKWebView) -> Retained<NSWindow> {
        view.window().unwrap_or_else(|| self.parts().window.clone())
    }

    pub fn icon(&self, site: &str) -> Option<Retained<NSImage>> {
        self.ivars().icons.borrow().get(site).cloned()
    }

    // ---- Tabs ------------------------------------------------------------------

    fn show_last(&self) {
        let last = self.ivars().store.last_tab().and_then(|id| self.find(&id));
        let page = last.or_else(|| self.ivars().pages.borrow().first().cloned());
        if let Some(page) = page {
            self.show(&page);
        }
    }

    /// Moves `step` tabs to the right, going round at the end.
    fn step(&self, step: isize) {
        let pages = self.ivars().pages.borrow().clone();
        let at = self.page().and_then(|now| pages.iter().position(|p| p.id == now.id));
        if let Some(at) = at {
            self.show(&pages[(at as isize + step).rem_euclid(pages.len() as isize) as usize]);
        }
    }

    fn show(&self, page: &Rc<Page>) {
        let parts = self.parts();
        self.remove_setup();
        parts.bar.setHidden(false);
        if let Some(before) = self.ivars().current.replace(Some(page.clone())) {
            before.left_at.set(Instant::now());
        }
        for p in self.ivars().pages.borrow().iter() {
            let on = p.id == page.id;
            p.tab.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
            p.body.setHidden(!on);
        }
        if self.ivars().store.last_tab().as_deref() != Some(&page.id) {
            self.ivars().store.set_last_tab(&page.id);
        }
        parts.window.setTitle(&NSString::from_str(&page.label.borrow()));
        self.open(page);
        self.update_back();
        self.mark_seen();
        if let Some(view) = &*page.view.borrow() {
            parts.window.makeFirstResponder(Some(view));
        }
    }

    fn show_setup(&self) {
        if self.ivars().setup.borrow().is_some() {
            return;
        }
        let store = &self.ivars().store;
        let saved = store.accounts();
        let first_time = saved.is_none();
        let accounts = saved.unwrap_or_else(|| store.suggested_accounts());
        let accounts = accounts.into_iter().map(|a| (a, true)).collect();
        self.replace_setup(Some(Setup::new(self, accounts, store.next_number(), first_time)));
    }

    fn replace_setup(&self, new: Option<Setup>) {
        let Some(new) = new else { return };
        let parts = self.parts();
        self.remove_setup();
        parts.bar.setHidden(true);
        parts.window.setTitle(ns_string!("Denden"));
        for page in self.ivars().pages.borrow().iter() {
            page.body.setHidden(true);
        }
        fill(&new.root, &parts.content);
        new.focus(&parts.window);
        self.ivars().setup.replace(Some(new));
    }

    fn remove_setup(&self) {
        if let Some(old) = self.ivars().setup.take() {
            old.root.removeFromSuperview();
            // The button that was clicked is part of it and still in use.
            later(0.0, move || drop(old));
        }
    }

    fn leave_setup(&self) {
        match self.page() {
            Some(page) => self.show(&page),
            None => self.show_last(),
        }
    }

    /// Makes the tabs match the accounts. Tabs that stay keep their page.
    fn apply(&self, accounts: Vec<Account>) {
        let parts = self.parts();
        let mut old = self.ivars().pages.take();
        let mut pages: Vec<Rc<Page>> = Vec::new();
        for account in accounts.into_iter().filter(|a| a.open) {
            let page = match old.iter().position(|p| p.id == account.id) {
                Some(i) => old.remove(i),
                None => self.add_page(&account),
            };
            page.set_label(&account.label(), pages.len());
            page.notify.set(account.notify);
            pages.push(page);
        }
        for page in old {
            self.close_page(&page);
        }
        for view in parts.tabs.arrangedSubviews() {
            view.removeFromSuperview();
        }
        parts.tab_menu.removeAllItems();
        for (i, page) in pages.iter().enumerate() {
            parts.tabs.addArrangedSubview(&page.tab);
            self.set_menu(page);
            let key = if i < 9 { (i + 1).to_string() } else { String::new() };
            let item = self.item(&page.label.borrow(), sel!(showNumbered:), &key);
            item.setTag(i as isize);
            parts.tab_menu.addItem(&item);
        }
        let notifies = pages.iter().any(|p| p.notify.get());
        self.ivars().pages.replace(pages);
        if notifies {
            allow_notifications();
        }

        self.load_waiting(1);
        // By then the web view of a removed account is gone.
        let hub = self.retain();
        later(4.0, move || hub.delete_removed());
    }

    /// Accounts that may notify have to be loaded to do so. They come one at a
    /// time and after the tab on screen, so opening the app does not feel slow.
    fn load_waiting(&self, waited: u32) {
        let hub = self.retain();
        later(1.0, move || {
            let pages = hub.ivars().pages.borrow().clone();
            let Some(next) = pages.iter().find(|p| p.notify.get() && p.view.borrow().is_none()) else { return };
            let loading = pages.iter().any(|p| p.view.borrow().as_ref().is_some_and(|v| unsafe { v.isLoading() }));
            if loading && waited < TURN {
                return hub.load_waiting(waited + 1);
            }
            hub.open(next);
            hub.load_waiting(1);
        });
    }

    fn add_page(&self, account: &Account) -> Rc<Page> {
        let page = Rc::new(Page::new(self, account));
        page.set_icon(self.icon(page.site.id).as_deref());
        page.body.setHidden(true);
        fill(&page.body, &self.parts().content);
        let pointer = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO, // as large as the tab, because of InVisibleRect
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveInKeyWindow
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(self),
                None,
            )
        };
        page.tab.addTrackingArea(&pointer);
        page
    }

    fn close_page(&self, page: &Rc<Page>) {
        if self.page().is_some_and(|p| p.id == page.id) {
            self.ivars().current.take();
        }
        self.withdraw(page);
        let popups: Vec<_> = self.ivars().popups.borrow().iter()
            .filter(|p| p.page.id == page.id).map(|p| p.window.clone()).collect();
        for window in popups {
            window.close();
        }
        self.drop_view(page);
        page.body.removeFromSuperview();
    }

    fn drop_view(&self, page: &Page) {
        let Some(view) = page.view.take() else { return };
        unsafe {
            for key in WATCHED {
                view.removeObserver_forKeyPath(self, &NSString::from_str(key));
            }
            view.stopLoading();
            // It holds this object and the scripts, so this lets it go.
            let scripts = view.configuration().userContentController();
            scripts.removeAllScriptMessageHandlers();
        }
        view.removeFromSuperview();
    }

    /// Whether unloading the tab would go unnoticed, as far as the app can tell.
    fn is_idle(&self, page: &Page) -> bool {
        let Some(view) = &*page.view.borrow() else { return false };
        let off = WKMediaCaptureState::None;
        page.left_at.get().elapsed() >= KEEP
            && self.page().is_none_or(|p| p.id != page.id)
            && !page.notify.get()
            && unsafe { view.microphoneCaptureState() == off && view.cameraCaptureState() == off }
            && !self.ivars().popups.borrow().iter().any(|p| p.page.id == page.id)
            && self.ivars().downloads.borrow().is_empty()
    }

    /// Unloads tabs that were out of view for long, and looks again later.
    /// Hidden pages keep all their memory otherwise.
    fn unload_hidden(&self) {
        let hub = self.retain();
        later(LOOK, move || {
            let pages = hub.ivars().pages.borrow().clone();
            for page in pages.iter().filter(|p| hub.is_idle(p)) {
                hub.unload_unless_used(page);
            }
            hub.unload_hidden();
        });
    }

    /// Asks the page whether it plays something or holds typed text first.
    fn unload_unless_used(&self, page: &Page) {
        let Some(view) = page.view.borrow().clone() else { return };
        let id = page.id.clone();
        let asked = view.clone();
        let playing = RcBlock::new(move |state: WKMediaPlaybackState| {
            if state == WKMediaPlaybackState::Playing {
                return;
            }
            let id = id.clone();
            let typed = RcBlock::new(move |typed: *mut AnyObject, _: *mut NSError| {
                let typed = unsafe { typed.as_ref() }.and_then(|t| t.downcast_ref::<NSNumber>());
                if typed.is_some_and(|typed| !typed.boolValue()) {
                    HUB.with(|hub| {
                        // The tab may have been opened while the page was answering.
                        let Some(hub) = hub.get() else { return };
                        if let Some(page) = hub.find(&id).filter(|p| hub.is_idle(p)) {
                            hub.unload(&page);
                        }
                    });
                }
            });
            unsafe {
                asked.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    ns_string!(include_str!("../draft.js")),
                    None,
                    &WKContentWorld::defaultClientWorld(asked.mtm()),
                    Some(&typed),
                );
            }
        });
        unsafe { view.requestMediaPlaybackStateWithCompletionHandler(&playing) };
    }

    /// Ends the page but keeps the tab. `open` brings it back.
    fn unload(&self, page: &Page) {
        page.state.replace(page.view.borrow().as_ref().and_then(|v| unsafe { v.interactionState() }));
        page.loaded_at.set(None);
        page.failed_url.take();
        self.drop_view(page);
    }

    /// Deletes the saved logins of accounts the user removed. `Store::removed`
    /// only ever returns ids of extra accounts, never the shared login.
    fn delete_removed(&self) {
        let removed = self.ivars().store.removed();
        let left = Rc::new(Cell::new(removed.len()));
        for id in &removed {
            let (hub, left, removed) = (self.retain(), left.clone(), removed.clone());
            let done = RcBlock::new(move |error: *mut NSError| {
                if let Some(error) = unsafe { error.as_ref() } {
                    eprintln!("denden: could not delete a removed account yet: {}", error.localizedDescription());
                    return;
                }
                left.set(left.get() - 1);
                // More may have been removed since. Those get their own turn.
                if left.get() == 0 && hub.ivars().store.removed() == removed {
                    hub.ivars().store.clear_removed();
                }
            });
            unsafe {
                WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&store_id(id), &done, self.mtm());
            }
        }
    }

    /// Creates the web view when a tab is needed and not loaded.
    fn open(&self, page: &Rc<Page>) {
        if page.view.borrow().is_some() {
            return;
        }
        let mtm = self.mtm();
        let view = unsafe {
            let configuration = WKWebViewConfiguration::new(mtm);
            // First accounts share one login store, so that signing in with
            // Google works across sites. Every other account has its own.
            let logins = if page.id == page.site.id {
                WKWebsiteDataStore::defaultDataStore(mtm)
            } else {
                WKWebsiteDataStore::dataStoreForIdentifier(&store_id(&page.id), mtm)
            };
            configuration.setWebsiteDataStore(&logins);
            // Without it, sites take the view for something older than Safari.
            configuration.setApplicationNameForUserAgent(Some(&safari_name()));
            let preferences = configuration.preferences();
            preferences.setElementFullscreenEnabled(true);
            // Tabs in the background have to notice new messages.
            preferences.setInactiveSchedulingPolicy(WKInactiveSchedulingPolicy::None);
            let scripts = configuration.userContentController();
            scripts.addScriptMessageHandler_name(ProtocolObject::from_ref(self), ns_string!("note"));
            scripts.addUserScript(&WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm),
                ns_string!(include_str!("note.js")),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
            ));
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), page.body.bounds(), &configuration)
        };
        fill(&view, &page.body);
        self.wire(&view);
        unsafe {
            view.setAllowsBackForwardNavigationGestures(true);
            view.setPageZoom(self.ivars().store.zoom(&page.id));
            for key in WATCHED {
                view.addObserver_forKeyPath_options_context(
                    self, &NSString::from_str(key), NSKeyValueObservingOptions::New, ptr::null_mut(),
                );
            }
        }
        page.left_at.set(Instant::now());
        page.view.replace(Some(view.clone()));
        if let Some(state) = page.state.take() {
            page.show_web(true);
            unsafe { view.setInteractionState(Some(&state)) };
            // Nothing to go back to when the page had never loaded.
            if unsafe { view.backForwardList().currentItem() }.is_some() {
                return;
            }
        }
        self.load(page, &self.for_user(page, page.site.home));
    }

    /// The login window for a link that wants a new one, or nothing if the
    /// link belongs somewhere else.
    fn new_window_for(
        &self, view: &WKWebView, configuration: &WKWebViewConfiguration, action: &WKNavigationAction,
    ) -> Option<Retained<WKWebView>> {
        let page = self.page_of_view(view)?;
        let url = address(action);
        let clicked = unsafe { action.navigationType() } == WKNavigationType::LinkActivated;
        let dest = sites::classify(page.site, &url);
        if !stays(dest) {
            self.send_away(dest, &url);
            return None;
        }
        // A plain "open in new tab" link to the same site: there is one tab per site.
        if clicked && dest == Dest::Here && url.starts_with("http") {
            unsafe {
                let request = action.request();
                view.loadRequest(&request);
            }
            return None;
        }
        Some(self.open_popup(page, configuration))
    }

    /// What tabs and login windows have in common.
    fn wire(&self, view: &WKWebView) {
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(self)));
        }
    }

    fn open_popup(&self, page: Rc<Page>, configuration: &WKWebViewConfiguration) -> Retained<WKWebView> {
        let mtm = self.mtm();
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(520.0, 680.0));
        let view = unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, configuration) };
        self.wire(&view);
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable;
        let window = new_window(mtm, frame, style);
        window.setTitle(&NSString::from_str(page.site.name));
        window.setContentView(Some(&view));
        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        window.center();
        window.makeKeyAndOrderFront(None);
        unsafe {
            view.addObserver_forKeyPath_options_context(
                self, ns_string!("title"), NSKeyValueObservingOptions::New, ptr::null_mut(),
            );
        }
        self.ivars().popups.borrow_mut().push(Popup { view: view.clone(), window, page });
        view
    }

    fn close_popup(&self, view: &WKWebView) {
        let popups = self.ivars().popups.borrow();
        let window = popups.iter().find(|p| ptr::eq(&*p.view, view)).map(|p| p.window.clone());
        drop(popups);
        if let Some(window) = window {
            // Not from inside the web view's own call.
            later(0.0, move || window.close());
        }
    }

    fn zoom(&self, change: impl Fn(f64) -> f64) {
        let Some(page) = self.page() else { return };
        if let Some(view) = &*page.view.borrow() {
            let level = (change(unsafe { view.pageZoom() }) * 10.0).round().clamp(5.0, 30.0) / 10.0;
            unsafe { view.setPageZoom(level) };
            self.ivars().store.set_zoom(&page.id, level);
        }
    }

    fn reload_page(&self, page: &Rc<Page>) {
        let was_loaded = page.view.borrow().is_some();
        self.open(page);
        if !was_loaded {
            return;
        }
        let failed = page.failed_url.take();
        if let Some(url) = failed {
            self.load(page, &url);
        } else if let Some(view) = &*page.view.borrow() {
            page.show_web(true);
            unsafe { view.reload() };
        }
    }

    /// Gemini's plain address opens Google's first account. This one opens the
    /// account the tab used last.
    fn for_user(&self, page: &Page, url: &str) -> String {
        sites::for_google_user(url, self.ivars().store.google_user(&page.id))
    }

    fn load(&self, page: &Page, url: &str) {
        if let (Some(view), Some(url)) = (&*page.view.borrow(), NSURL::URLWithString(&NSString::from_str(url))) {
            page.show_web(true);
            unsafe { view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
        }
    }

    fn update_back(&self) {
        let can = self.current_view().is_some_and(|v| unsafe { v.canGoBack() });
        self.parts().back.setEnabled(can);
    }

    fn address_changed(&self, page: &Page) {
        let url = page.view.borrow().as_ref().and_then(|v| unsafe { v.URL() }).and_then(|u| u.absoluteString());
        if let Some(user) = url.and_then(|u| sites::google_user(&u.to_string()))
            && user != self.ivars().store.google_user(&page.id)
        {
            self.ivars().store.set_google_user(&page.id, user);
        }
    }

    /// Opens a URL wherever `classify` says it belongs, when that is not the page itself.
    fn send_away(&self, dest: Dest, url: &str) {
        match dest {
            Dest::Tab(i) => {
                let page = self.ivars().pages.borrow().iter().find(|p| p.site.id == SITES[i].id).cloned();
                match page {
                    Some(page) => {
                        self.show(&page);
                        self.load(&page, &self.for_user(&page, url));
                    }
                    // The user has not opened that app here.
                    None => self.send_away(Dest::Browser, url),
                }
            }
            Dest::Browser => {
                if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
                    NSWorkspace::sharedWorkspace().openURL(&url);
                }
            }
            Dest::Blocked => eprintln!("denden: blocked a link this app cannot open"),
            Dest::Here | Dest::Login => {}
        }
    }

    // ---- Icons -------------------------------------------------------------------

    /// Asks the page for its icon and fetches it. Apple's web view has no way
    /// to ask for it directly.
    fn find_icon(&self, page: &Rc<Page>, view: &WKWebView) {
        let (page, asked) = (page.clone(), view.retain());
        let script = "(() => {
            const icons = [...document.querySelectorAll('link[rel~=icon]')].filter(l => l.type !== 'image/svg+xml' && !/\\.svg(\\?|$)/.test(l.href));
            return (icons.at(-1)?.href) || new URL('/favicon.ico', location).href;
        })()";
        let answer = RcBlock::new(move |result: *mut AnyObject, _: *mut NSError| {
            let Some(url) = unsafe { Retained::retain(result) }.and_then(|r| r.downcast::<NSString>().ok()) else { return };
            // Login pages of other companies pass through the tab too.
            let here = unsafe { asked.URL() }.and_then(|u| u.absoluteString()).map(|u| u.to_string()).unwrap_or_default();
            if sites::classify(page.site, &here) != Dest::Here || !url.to_string().starts_with("https://") {
                return;
            }
            let Some(url) = NSURL::URLWithString(&url) else { return };
            // It is called on the main thread but may be freed on another, so
            // it holds nothing but the name.
            let site = page.site.id;
            let fetched = RcBlock::new(move |data: *mut NSData, _: *mut NSURLResponse, _: *mut NSError| {
                let Some(data) = (unsafe { data.as_ref() }) else { return };
                if HUB.with(|hub| hub.get().is_some_and(|hub| hub.use_icon(site, data)))
                    && let Some(file) = icon_file(site)
                {
                    let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
                    let _ = std::fs::write(file, data.to_vec());
                }
            });
            unsafe {
                // On the main queue, because the answer changes the window.
                let session = NSURLSession::sessionWithConfiguration_delegate_delegateQueue(
                    &NSURLSessionConfiguration::ephemeralSessionConfiguration(), None, Some(&NSOperationQueue::mainQueue()),
                );
                session.dataTaskWithURL_completionHandler(&url, &fetched).resume();
                session.finishTasksAndInvalidate();
            }
        });
        unsafe { view.evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&answer)) };
    }

    /// Shows an icon on a site's tabs. False if it is not a picture.
    fn use_icon(&self, site: &'static str, data: &NSData) -> bool {
        let Some(icon) = NSImage::initWithData(NSImage::alloc(), data).filter(|i| i.isValid()) else { return false };
        for page in self.ivars().pages.borrow().iter().filter(|p| p.site.id == site) {
            page.set_icon(Some(&icon));
        }
        icon.setSize(NSSize::new(16.0, 16.0));
        self.ivars().icons.borrow_mut().insert(site, icon);
        true
    }

    /// Icons saved by earlier runs, for tabs that are not loaded yet.
    fn load_saved_icons(&self) {
        for site in SITES {
            if let Some(bytes) = icon_file(site.id).and_then(|f| std::fs::read(f).ok()) {
                self.use_icon(site.id, &NSData::with_bytes(&bytes));
            }
        }
    }

    // ---- Unread counts and notifications -------------------------------------------

    fn is_watching(&self, page: &Page) -> bool {
        self.parts().window.isKeyWindow()
            && self.ivars().setup.borrow().is_none()
            && self.page().is_some_and(|p| p.id == page.id)
    }

    fn mark_seen(&self) {
        let Some(page) = self.page() else { return };
        if self.is_watching(&page) {
            page.announced.set(page.count.get());
            self.withdraw(&page);
        }
    }

    fn title_changed(&self, page: &Rc<Page>) {
        let now = page.title_count();
        if now >= page.count.get() {
            let rose = now > page.count.get();
            page.set_count(now);
            if rose {
                self.count_rose(page);
            }
            return;
        }
        let (hub, page) = (self.retain(), page.clone());
        later(BLINK, move || {
            let now = page.title_count();
            if now < page.count.get() {
                page.set_count(now);
                page.announced.set(page.announced.get().min(now));
                hub.mark_seen();
            }
        });
    }

    /// Browser push does not exist here either, so for most sites their unread
    /// count is what we can go by.
    fn count_rose(&self, page: &Rc<Page>) {
        let count = page.count.get();
        let settled = page.loaded_at.get().is_some_and(|t| t.elapsed() > SETTLE);
        if !settled || self.is_watching(page) {
            page.announced.set(page.announced.get().max(count));
            return;
        }
        if count <= page.announced.get() {
            return;
        }
        page.announced.set(count);
        // Give the site a moment to send its own, more detailed notification.
        let (hub, page) = (self.retain(), page.clone());
        later(2.0, move || {
            let site_did = page.last_site_note.get().is_some_and(|t| t.elapsed() < Duration::from_secs(6));
            if !site_did && !hub.is_watching(&page) {
                hub.notify(&page, &page.label.borrow(), &format!("{count} unread"));
            }
        });
    }

    fn site_notification(&self, page: &Page, title: &str, body: &str) {
        page.last_site_note.set(Some(Instant::now()));
        if self.is_watching(page) {
            return;
        }
        let label = page.label.borrow();
        // With several accounts of one app, say which one it is.
        let several = self.ivars().pages.borrow().iter().filter(|p| p.site.id == page.site.id).count() > 1;
        let title = match title {
            "" => label.clone(),
            title if several => format!("{title} - {label}"),
            title => title.into(),
        };
        self.notify(page, &title, body);
    }

    /// One notification per account at a time: a newer one replaces the older.
    fn notify(&self, page: &Page, title: &str, body: &str) {
        let Some(center) = notification_center().filter(|_| page.notify.get()) else { return };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&page.id), &content, None,
        );
        center.addNotificationRequest_withCompletionHandler(&request, None);
    }

    fn withdraw(&self, page: &Page) {
        if let Some(center) = notification_center() {
            let ids = NSArray::from_retained_slice(&[NSString::from_str(&page.id)]);
            center.removeDeliveredNotificationsWithIdentifiers(&ids);
        }
    }

    fn set_notify(&self, page: &Rc<Page>, on: bool) {
        page.notify.set(on);
        self.set_menu(page);
        if on {
            allow_notifications();
            self.open(page);
        } else {
            self.withdraw(page);
        }
    }

    fn set_media(&self, page: &Rc<Page>, allowed: (bool, bool)) {
        let before = self.ivars().store.media(&page.id);
        self.ivars().store.set_media(&page.id, allowed);
        self.set_menu(page);
        // Taking it back also stops a recording that is running. Only then:
        // stopping the camera would cancel a request for the microphone.
        if let Some(view) = &*page.view.borrow() {
            unsafe {
                if before.0 && !allowed.0 {
                    view.setMicrophoneCaptureState_completionHandler(WKMediaCaptureState::None, None);
                }
                if before.1 && !allowed.1 {
                    view.setCameraCaptureState_completionHandler(WKMediaCaptureState::None, None);
                }
            }
        }
    }

    // ---- Questions and messages -------------------------------------------------------

    /// Asks in a sheet on `window`. `answer` gets the number of the button.
    fn ask<const N: usize>(
        &self, window: &NSWindow, title: &str, text: &str, buttons: [&str; N], answer: impl FnOnce(usize) + 'static,
    ) {
        self.ask_with(window, title, text, buttons, None, answer);
    }

    fn ask_with<const N: usize>(
        &self, window: &NSWindow, title: &str, text: &str, buttons: [&str; N], field: Option<&NSTextField>,
        answer: impl FnOnce(usize) + 'static,
    ) {
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(text));
        for button in buttons {
            alert.addButtonWithTitle(&NSString::from_str(button));
        }
        if let Some(field) = field {
            alert.setAccessoryView(Some(field));
            alert.window().setInitialFirstResponder(Some(field));
        }
        let answer = Cell::new(Some(answer));
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if let Some(answer) = answer.take() {
                // A sheet that was closed for another reason counts as the last button.
                let number = response - NSAlertFirstButtonReturn;
                answer(if (0..N as isize).contains(&number) { number as usize } else { N - 1 });
            }
        });
        alert.beginSheetModalForWindow_completionHandler(window, Some(&handler));
    }

    fn end_download(&self, download: &WKDownload) -> Option<PathBuf> {
        let mut downloads = self.ivars().downloads.borrow_mut();
        let at = downloads.iter().position(|(d, _)| ptr::eq(&**d, download))?;
        Some(downloads.remove(at).1)
    }

    fn show_toast(&self, text: &str, file: Option<PathBuf>) {
        let parts = self.parts();
        parts.toast_text.setStringValue(&NSString::from_str(text));
        parts.toast_show.setHidden(file.is_none());
        self.ivars().toast_file.replace(file);
        // Above the pages, which are added later.
        parts.content.addSubview_positioned_relativeTo(&parts.toast, NSWindowOrderingMode::Above, None);
        self.place_toast();
        parts.toast.setHidden(false);
        let turn = self.ivars().toast_turn.get().wrapping_add(1);
        self.ivars().toast_turn.set(turn);
        let hub = self.retain();
        later(8.0, move || {
            if hub.ivars().toast_turn.get() == turn {
                hub.parts().toast.setHidden(true);
            }
        });
    }

    fn place_toast(&self) {
        let (toast, content) = (&self.parts().toast, &self.parts().content);
        toast.setTranslatesAutoresizingMaskIntoConstraints(false);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            toast.centerXAnchor().constraintEqualToAnchor(&content.centerXAnchor()),
            toast.bottomAnchor().constraintEqualToAnchor_constant(&content.bottomAnchor(), -20.0),
            toast.widthAnchor().constraintLessThanOrEqualToAnchor_constant(&content.widthAnchor(), -40.0),
        ]));
    }

    // ---- Window and menus ----------------------------------------------------------------

    fn build_window(&self) -> Parts {
        let mtm = self.mtm();
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        let window = new_window(mtm, NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1200.0, 800.0)), style);
        window.setTitle(ns_string!("Denden"));
        window.setMinSize(NSSize::new(640.0, 420.0));
        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        window.center();
        window.setFrameAutosaveName(ns_string!("Denden"));

        let tool = |symbol: &str, tip: &str, action: Sel| {
            let (symbol, tip) = (NSString::from_str(symbol), NSString::from_str(tip));
            let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&symbol, Some(&tip)).unwrap_or_default();
            let button = unsafe { NSButton::buttonWithImage_target_action(&image, Some(self), Some(action), mtm) };
            button.setBezelStyle(NSBezelStyle::AccessoryBarAction);
            button.setBordered(false);
            button.setToolTip(Some(&tip));
            button.widthAnchor().constraintEqualToConstant(28.0).setActive(true);
            button
        };
        let back = tool("chevron.left", "Back (⌘[)", sel!(goBackInTab:));
        let reload = tool("arrow.clockwise", "Reload (⌘R)", sel!(reload:));
        let add = tool("plus", "Apps and accounts (⌘,)", sel!(showAccounts:));
        let tabs = NSStackView::stackViewWithViews(&NSArray::new(), mtm);
        tabs.setSpacing(4.0);
        let space = NSView::new(mtm);
        space.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
        let row = NSStackView::stackViewWithViews(
            &NSArray::from_slice(&[&**back as &NSView, &reload, &tabs, &add, &space]), mtm,
        );
        row.setSpacing(6.0);
        row.setEdgeInsets(page::insets(0.0, 10.0));
        let holder = NSView::initWithFrame(
            NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1200.0, 38.0)),
        );
        fill(&row, &holder);
        let bar = NSTitlebarAccessoryViewController::new(mtm);
        bar.setView(&holder);
        bar.setLayoutAttribute(NSLayoutAttribute::Bottom);
        window.addTitlebarAccessoryViewController(&bar);

        let content = NSView::new(mtm);
        window.setContentView(Some(&content));

        let toast_text = NSTextField::labelWithString(ns_string!(""), mtm);
        toast_text.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        toast_text.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
        let toast_show = unsafe {
            NSButton::buttonWithTitle_target_action(ns_string!("Show"), Some(self), Some(sel!(showDownload:)), mtm)
        };
        let line = NSStackView::stackViewWithViews(&NSArray::from_slice(&[&**toast_text as &NSView, &toast_show]), mtm);
        line.setSpacing(12.0);
        line.setEdgeInsets(page::insets(10.0, 14.0));
        let toast = NSBox::new(mtm);
        toast.setBoxType(NSBoxType::Custom);
        toast.setCornerRadius(10.0);
        toast.setFillColor(&NSColor::windowBackgroundColor());
        toast.setBorderColor(&NSColor::separatorColor());
        toast.setContentViewMargins(NSSize::new(0.0, 0.0));
        let inside = NSView::new(mtm);
        fill(&line, &inside);
        toast.setContentView(Some(&inside));
        toast.setHidden(true);

        Parts { window, bar, back, tabs, content, toast, toast_text, toast_show, tab_menu: self.build_menus() }
    }

    /// An item that this object handles.
    fn item(&self, title: &str, action: Sel, key: &str) -> Retained<NSMenuItem> {
        let item = system_item(self.mtm(), title, action, key);
        unsafe { item.setTarget(Some(self)) };
        item
    }

    /// The menu bar. Returns the menu that lists the tabs.
    fn build_menus(&self) -> Retained<NSMenu> {
        let mtm = self.mtm();
        let system = |title, action, key| system_item(mtm, title, action, key);
        let with = |item: Retained<NSMenuItem>, keys| {
            item.setKeyEquivalentModifierMask(keys);
            item
        };
        let line = || NSMenuItem::separatorItem(mtm);
        let bar = NSMenu::new(mtm);
        let menu = |title: &str, items: &[Retained<NSMenuItem>]| {
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
            for item in items {
                menu.addItem(item);
            }
            let holder = NSMenuItem::new(mtm);
            holder.setSubmenu(Some(&menu));
            bar.addItem(&holder);
            menu
        };
        let (cmd, shift) = (NSEventModifierFlags::Command, NSEventModifierFlags::Shift);

        menu("Denden", &[
            system("About Denden", sel!(orderFrontStandardAboutPanel:), ""),
            line(),
            self.item("Apps and Accounts…", sel!(showAccounts:), ","),
            line(),
            system("Hide Denden", sel!(hide:), "h"),
            with(system("Hide Others", sel!(hideOtherApplications:), "h"), cmd | NSEventModifierFlags::Option),
            system("Show All", sel!(unhideAllApplications:), ""),
            line(),
            system("Quit Denden", sel!(terminate:), "q"),
        ]);
        menu("Edit", &[
            system("Undo", sel!(undo:), "z"),
            with(system("Redo", sel!(redo:), "z"), cmd | shift),
            line(),
            system("Cut", sel!(cut:), "x"),
            system("Copy", sel!(copy:), "c"),
            system("Paste", sel!(paste:), "v"),
            with(
                system("Paste and Match Style", sel!(pasteAsPlainText:), "v"),
                cmd | shift | NSEventModifierFlags::Option,
            ),
            system("Select All", sel!(selectAll:), "a"),
        ]);
        menu("View", &[
            self.item("Back", sel!(goBackInTab:), "["),
            self.item("Reload", sel!(reload:), "r"),
            line(),
            self.item("Zoom In", sel!(zoomIn:), "+"),
            self.item("Zoom Out", sel!(zoomOut:), "-"),
            self.item("Actual Size", sel!(zoomReset:), "0"),
            line(),
            with(
                system("Enter Full Screen", sel!(toggleFullScreen:), "f"), cmd | NSEventModifierFlags::Control,
            ),
        ]);
        let tabs = menu("Tabs", &[]);
        let window = menu("Window", &[
            system("Minimize", sel!(performMiniaturize:), "m"),
            system("Zoom", sel!(performZoom:), ""),
            system("Close", sel!(performClose:), "w"),
            line(),
            with(self.item("Next Tab", sel!(nextTab:), "\t"), NSEventModifierFlags::Control),
            with(self.item("Previous Tab", sel!(previousTab:), "\t"), NSEventModifierFlags::Control | shift),
        ]);
        let app = NSApplication::sharedApplication(mtm);
        app.setMainMenu(Some(&bar));
        app.setWindowsMenu(Some(&window));
        tabs
    }

    /// The menu behind a right-click on a tab.
    fn set_menu(&self, page: &Page) {
        let menu = NSMenu::new(self.mtm());
        let id = NSString::from_str(&page.id);
        let add = |title: &str, action: Sel, on: bool| {
            let item = self.item(title, action, "");
            unsafe { item.setRepresentedObject(Some(&id)) };
            item.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
            menu.addItem(&item);
        };
        add("Notifications", sel!(toggleNotify:), page.notify.get());
        // Only listed while allowed: there to take it back.
        let (mic, camera) = self.ivars().store.media(&page.id);
        if mic {
            add("Microphone", sel!(forgetMicrophone:), true);
        }
        if camera {
            add("Camera", sel!(forgetCamera:), true);
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        add("Reload", sel!(reloadTab:), false);
        add("Home Page", sel!(homeTab:), false);
        add("Rename and Accounts…", sel!(showAccounts:), false);
        unsafe { page.tab.setMenu(Some(&menu)) };
    }
}

fn system_item(mtm: MainThreadMarker, title: &str, action: Sel, key: &str) -> Retained<NSMenuItem> {
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(action), &NSString::from_str(key),
        )
    }
}

fn new_window(mtm: MainThreadMarker, frame: NSRect, style: NSWindowStyleMask) -> Retained<NSWindow> {
    unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm), frame, style, NSBackingStoreType::Buffered, false,
        );
        // Rust lets go of it instead.
        window.setReleasedWhenClosed(false);
        window.setTabbingMode(NSWindowTabbingMode::Disallowed);
        window
    }
}

/// Runs `then` on the main thread after some seconds.
fn later(seconds: f64, then: impl FnOnce() + 'static) {
    let then = Cell::new(Some(then));
    let block = RcBlock::new(move |_| {
        if let Some(then) = then.take() {
            then();
        }
    });
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(seconds, false, &block) };
}

fn stays(dest: Dest) -> bool {
    matches!(dest, Dest::Here | Dest::Login)
}

fn address(action: &WKNavigationAction) -> String {
    unsafe { action.request() }.URL().and_then(|u| u.absoluteString()).map(|u| u.to_string()).unwrap_or_default()
}

fn is_attachment(response: &NSURLResponse) -> bool {
    response
        .downcast_ref::<NSHTTPURLResponse>()
        .and_then(|r| r.valueForHTTPHeaderField(ns_string!("Content-Disposition")))
        .is_some_and(|v| v.to_string().trim_start().to_ascii_lowercase().starts_with("attachment"))
}

/// Notifications need an app bundle. Without one, asking for them ends the app.
fn notification_center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier().map(|_| UNUserNotificationCenter::currentNotificationCenter())
}

/// macOS asks the user the first time only.
fn allow_notifications() {
    if let Some(center) = notification_center() {
        let done = RcBlock::new(|_: Bool, error: *mut NSError| {
            if let Some(error) = unsafe { error.as_ref() } {
                eprintln!("denden: no notifications: {}", error.localizedDescription());
            }
        });
        let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
        center.requestAuthorizationWithOptions_completionHandler(options, &done);
    }
}

/// How the Safari on this Mac names itself.
fn safari_name() -> Retained<NSString> {
    let version = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))
        .and_then(|b| b.objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString")))
        .and_then(|v| v.downcast::<NSString>().ok())
        .map_or_else(|| "18.0".into(), |v| v.to_string());
    NSString::from_str(&format!("Version/{version} Safari/605.1.15"))
}

fn icon_file(site: &str) -> Option<PathBuf> {
    Some(std::env::home_dir()?.join("Library/Caches").join(crate::APP_ID).join("icons").join(site))
}

/// The name macOS keeps an extra account's login under. It has to stay the
/// same for an id forever, or the account is signed out.
fn store_id(account: &str) -> Retained<NSUUID> {
    NSUUID::from_bytes(crate::accounts::uuid(account))
}

pub fn run() {
    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let hub = Hub::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*hub)));
    HUB.with(|cell| cell.set(hub)).ok();
    app.run();
}
