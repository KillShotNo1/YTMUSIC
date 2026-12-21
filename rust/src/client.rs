//! CEF client and handler implementations for the YTMusic app.
//!
//! The browser process handler creates the native shell window and a single
//! Alloy-style CEF child browser that loads the YouTube Music web app. Client
//! handlers inject the keyboard tweaks, volume keeper, theme reporter and playback
//! helpers.

use cef::*;
use std::cell::RefCell;
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::config;
use crate::render;
use crate::shell;
use crate::util;

/// Number of browser windows that are currently open. The CEF message loop
/// is stopped when the last window closes.
static BROWSER_COUNT: AtomicUsize = AtomicUsize::new(0);

/// The main window is shown once, as soon as the browser exists, so the app
/// appears immediately while the page is still loading.
static WINDOW_SHOWN: AtomicBool = AtomicBool::new(false);

/// Hosts that the embedded browser is allowed to navigate to. Everything else
/// is cancelled so the app cannot be used as a general-purpose browser.
fn is_allowed_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.is_empty()
        || lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || lower.starts_with("devtools:")
        || lower.starts_with("chrome:")
    {
        return true;
    }

    let Some((_, rest)) = lower.split_once("://") else {
        return true;
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default();

    matches!(
        host,
        "music.youtube.com"
            | "accounts.google.com"
            | "accounts.youtube.com"
            | "consent.youtube.com"
            | "myaccount.google.com"
            // YouTube Music's in-page Help panel loads its content from these
            // hosts inside nested iframes. Blocking them leaves the panel blank.
            | "www.google.com"
            | "support.google.com"
            | "policies.google.com"
    )
}

/// True for URLs that can safely replace the current page. Popups that use
/// `about:blank` or script URLs must simply be cancelled instead.
fn is_navigable(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")) && is_allowed_url(&lower)
}

//====================================================================
// Browser process handler — creates the main browser window.
//====================================================================

wrap_browser_process_handler! {
    pub struct YtmBrowserProcessHandler {
        client: RefCell<Option<Client>>,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            if self.client.borrow().is_some() {
                return;
            }

            // Build the client first so the browser has something to call back.
            *self.client.borrow_mut() = Some(YtmClient::new());
            let mut client = self.default_client();

            let mut settings = BrowserSettings::default();
            // Dark frame behind the page while it loads (no white flash).
            settings.background_color = 0xFF121212;

            // The native shell owns the top-level window and the custom title
            // bar. CEF only provides the web content, as a child window below
            // the title bar, using Alloy style so no browser chrome appears.
            if !shell::create() {
                quit_message_loop();
                return;
            }

            let parent = cef::sys::HWND(shell::hwnd() as *mut cef::sys::HWND__);
            let window_info = WindowInfo {
                runtime_style: RuntimeStyle::ALLOY,
                ..Default::default()
            }
            .set_as_child(parent, &shell::content_bounds());

            let url = CefString::from(config::startup_url().as_str());

            let created = browser_host_create_browser(
                Some(&window_info),
                client.as_mut(),
                Some(&url),
                Some(&settings),
                None,
                None,
            );

            if created == 0 {
                // No browser means no content to show; quit to avoid a blank
                // shell hanging around forever.
                shell::destroy();
                quit_message_loop();
            }
        }

        fn default_client(&self) -> Option<Client> {
            self.client.borrow().clone()
        }
    }
}

//====================================================================
// Client — aggregates the individual handlers.
//====================================================================

wrap_client! {
    struct YtmClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(YtmLifeSpanHandler::new())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(YtmDisplayHandler::new())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(YtmLoadHandler::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(YtmRequestHandler::new())
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(YtmContextMenuHandler::new())
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(YtmJsdialogHandler::new())
        }
    }
}

/// Show the shell window exactly once.
fn show_main_once() {
    if !WINDOW_SHOWN.swap(true, Ordering::SeqCst) {
        shell::show_ready();
    }
}

/// Safety net: if a page never reports the end of loading (very slow network,
/// hung request), show the window after a while instead of leaving the app
/// invisible. A normal load shows it much earlier.
fn spawn_show_watchdog() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(30));
        show_main_once();
    });
}

/// Force the native window caption and icon to the YTMusic branding. CEF
/// appends " - Chromium" to the page title, so every title update is
/// overridden instead of forwarded.
fn brand_window(browser: Option<&mut Browser>) {
    let Some(browser) = browser else {
        return;
    };
    let Some(host) = browser.host() else {
        return;
    };
    util::start_window_branding();
    let hwnd = host.window_handle();
    if !hwnd.0.is_null() {
        util::brand_window_now(hwnd.0 as *mut c_void);
    }
}

//====================================================================
// 1. Life-span handler — tracks windows and ends the message loop.
//====================================================================

wrap_life_span_handler! {
    struct YtmLifeSpanHandler;

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut c_int>,
        ) -> c_int {
            // Single-window app: never create a second tab or window. If the
            // popup points at an allowed page, open it in the current window.
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            if is_navigable(&url) {
                if let Some(browser) = browser {
                    if let Some(frame) = browser.main_frame() {
                        let target = CefString::from(url.as_str());
                        frame.load_url(Some(&target));
                    }
                }
            }
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                shell::attach_browser(browser);
                brand_window(Some(browser));
            }
            BROWSER_COUNT.fetch_add(1, Ordering::SeqCst);
            // Keep the window hidden until the page has loaded (see
            // `on_load_end`), so the user never sees an empty/half-drawn app.
            spawn_show_watchdog();
        }

        fn do_close(&self, _browser: Option<&mut Browser>) -> c_int {
            // Use the platform default close behaviour.
            0
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            shell::on_browser_closed();
            if BROWSER_COUNT.fetch_sub(1, Ordering::SeqCst) <= 1 {
                BROWSER_COUNT.store(0, Ordering::SeqCst);
                quit_message_loop();
            }
        }
    }
}

//====================================================================
// 2. Display handler — title and console plumbing.
//====================================================================

wrap_display_handler! {
    struct YtmDisplayHandler;

    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, _title: Option<&CefString>) {
            brand_window(browser);
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: c_int,
        ) -> c_int {
            // The injected theme reporter tells the native shell whether
            // YouTube Music is currently in its dark or light appearance.
            if let Some(message) = message {
                let text = message.to_string();
                if let Some(theme) = text.strip_prefix("__YTM_THEME__:") {
                    shell::set_page_theme(theme.trim() == "dark");
                } else if let Some(json) = text.strip_prefix("__YTM_PLAYBACK__:") {
                    crate::session::report(json);
                }
            }
            0
        }
    }
}

//====================================================================
// 3. Load handler — injects the theme and restores playback position.
//====================================================================

wrap_load_handler! {
    struct YtmLoadHandler;

    impl LoadHandler {
        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: c_int,
        ) {
            let Some(frame) = frame else {
                return;
            };
            if frame.is_main() == 0 {
                return;
            }

            render::inject_static_scripts(frame);

            if let Some(position) = crate::session::take_restore_position() {
                render::inject_restore_script(frame, position);
            }

            show_main_once();

            if let Some(browser) = browser {
                shell::sync_navigation(browser);
            }
        }

        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            _is_loading: c_int,
            can_go_back: c_int,
            can_go_forward: c_int,
        ) {
            shell::set_navigation_state(can_go_back != 0, can_go_forward != 0);
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _error_code: Errorcode,
            _error_text: Option<&CefString>,
            _failed_url: Option<&CefString>,
        ) {
            // Never leave the app invisible because the first page failed.
            if frame.map(|f| f.is_main() != 0).unwrap_or(true) {
                show_main_once();
            }
        }
    }
}

//====================================================================
// 4. Request handler — keep navigation inside the embedded browser.
//====================================================================

wrap_request_handler! {
    struct YtmRequestHandler;

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: c_int,
            _is_redirect: c_int,
        ) -> c_int {
            let url = request
                .map(|r| CefString::from(&r.url()).to_string())
                .unwrap_or_default();
            if is_allowed_url(&url) {
                0
            } else {
                1
            }
        }

        fn on_open_urlfrom_tab(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: c_int,
        ) -> c_int {
            // Ctrl+click / middle-click must not create another tab either.
            // Allowed links are loaded into the current page instead.
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            if is_navigable(&url) {
                if let Some(frame) = frame {
                    let target = CefString::from(url.as_str());
                    frame.load_url(Some(&target));
                }
            }
            1
        }
    }
}

//====================================================================
// 5. Context menu handler — use CEF's default menu.
//====================================================================

wrap_context_menu_handler! {
    struct YtmContextMenuHandler;

    impl ContextMenuHandler {
        fn run_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
            _callback: Option<&mut RunContextMenuCallback>,
        ) -> c_int {
            // Keep CEF's own items (copy, paste, ...) and append the help entries.
            if let Some(model) = model {
                // Printing and the page source make no sense in this shell.
                for id in [MenuId::PRINT, MenuId::VIEW_SOURCE] {
                    let raw: cef::sys::cef_menu_id_t = id.into();
                    model.remove(raw as c_int);
                }
                // No separator lines in the menu.
                let mut index = model.count();
                while index > 0 {
                    index -= 1;
                    if model.type_at(index) == MenuItemType::SEPARATOR {
                        model.remove_at(index);
                    }
                }
                for (index, (label, _)) in crate::help::items().iter().enumerate() {
                    let text = CefString::from(*label);
                    model.add_item(crate::help::CEF_CMD_BASE + index as c_int, Some(&text));
                }
            }
            0
        }

        fn on_context_menu_command(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            command_id: c_int,
            _event_flags: EventFlags,
        ) -> c_int {
            match crate::help::url_for_cef(command_id) {
                Some(url) => {
                    util::shell_open(url);
                    1
                }
                None => 0,
            }
        }
    }
}

//====================================================================
// 6. JS dialog handler — dialogs would block this single-site shell.
//====================================================================

wrap_jsdialog_handler! {
    struct YtmJsdialogHandler;

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            _dialog_type: JsdialogType,
            _message_text: Option<&CefString>,
            _default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            _suppress_message: Option<&mut c_int>,
        ) -> c_int {
            // Never let alert/confirm/prompt freeze the player. Cancel them.
            if let Some(callback) = callback {
                callback.cont(0, None);
            }
            1
        }

        fn on_before_unload_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            _is_reload: c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> c_int {
            // YouTube Music asks "Leave site?" once playback has started. In a
            // single-window desktop shell that prompt only blocks navigation
            // and app shutdown, so always approve it.
            if let Some(callback) = callback {
                callback.cont(1, None);
            }
            1
        }
    }
}
