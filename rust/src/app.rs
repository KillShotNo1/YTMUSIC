//! Application-level handlers for the YTMusic CEF app.

use cef::*;
use std::cell::RefCell;

use crate::client::YtmBrowserProcessHandler;

wrap_app! {
    pub struct YtmApp;

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            // CEF passes an empty string (not NULL) for the browser process.
            // Child processes (renderer, gpu-process, utility) have a
            // non-empty type, so only the browser process gets configured.
            let is_browser_process = process_type
                .map(|value| value.to_string().is_empty())
                .unwrap_or(true);
            if !is_browser_process {
                return;
            }
            let Some(cmd) = command_line else {
                return;
            };

            // Trim Chromium startup work that a single-site desktop shell does
            // not need. This shortens cold-start time and keeps background CPU
            // and memory low.
            for name in [
                "disable-background-networking",
                "disable-component-update",
                "disable-component-extensions-with-background-pages",
                "disable-default-apps",
                "disable-extensions",
                "disable-sync",
                "disable-breakpad",
                "disable-client-side-phishing-detection",
                "disable-domain-reliability",
                "disable-site-isolation-trials",
                "no-service-autorun",
                "metrics-recording-only",
                "no-default-browser-check",
                "no-first-run",
                "process-per-site",
                "enable-low-end-device-mode",
                "disable-logging",
            ] {
                cmd.append_switch(Some(&CefString::from(name)));
            }

            cmd.append_switch_with_value(
                Some(&CefString::from("renderer-process-limit")),
                Some(&CefString::from("1")),
            );

            // Keep helper services inside the browser process where CEF
            // supports it. This removes several utility/network processes and
            // cuts the total working set of the app noticeably. EcoQoS lowers
            // background CPU priority while the window is hidden or minimized.
            cmd.append_switch_with_value(
                Some(&CefString::from("enable-features")),
                Some(&CefString::from(
                    "NetworkServiceInProcess2,RunVideoCaptureServiceInBrowserProcess,UseEcoQoSForBackgroundProcess",
                )),
            );

            cmd.append_switch_with_value(
                Some(&CefString::from("disable-features")),
                Some(&CefString::from(
                    "AudioServiceOutOfProcess,Translate,MediaRouter,OptimizationHints,AutofillServerCommunication,BackForwardCache,HardwareMediaKeyHandling,SpareRendererForSitePerProcess",
                )),
            );

            cmd.append_switch_with_value(
                Some(&CefString::from("num-raster-threads")),
                Some(&CefString::from("1")),
            );

            // Keep V8's heap small and tuned for memory instead of speed;
            // YouTube Music's UI stays responsive with this budget.
            cmd.append_switch_with_value(
                Some(&CefString::from("js-flags")),
                Some(&CefString::from(
                    "--max-old-space-size=256 --max-semi-space-size=4 --optimize-for-size",
                )),
            );
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(YtmBrowserProcessHandler::new(RefCell::new(None)))
        }
    }
}
