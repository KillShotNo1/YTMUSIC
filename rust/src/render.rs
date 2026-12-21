//! JavaScript injection helpers for the YTMusic CEF app.

use cef::*;

use crate::scripts;

/// Execute a JavaScript snippet in the given frame.
pub fn inject_js(frame: &cef::Frame, code: &str) {
    let code = CefString::from(code);
    let _ = frame.execute_java_script(Some(&code), None, 0);
}

//--------------------------------------------------------------------
// Static scripts — injected on every main-frame load.
//--------------------------------------------------------------------

/// Inject all static JS snippets into the given frame, in order.
pub fn inject_static_scripts(frame: &cef::Frame) {
    let auto_continue = crate::state::with_state_ref(|s| s.config.auto_continue);
    inject_js(frame, &format!("window.__ytmAutoContinueEnabled={auto_continue};"));
    for code in [
        scripts::BLOCK_PRINT_SAVE,
        scripts::VOLUME_KEEPER,
        scripts::PLAYBACK_REPORTER,
        scripts::AUTO_CONTINUE,
        scripts::THEME_REPORTER,
        scripts::HELP_PANEL,
    ] {
        inject_js(frame, code);
    }
}

//--------------------------------------------------------------------
// Dynamic scripts - injected at on_load_end (e.g., restore position)
//--------------------------------------------------------------------

/// Inject the restore-position script with the saved second baked in.
pub fn inject_restore_script(frame: &cef::Frame, position: f64) {
    if !position.is_finite() || position <= 0.0 {
        return;
    }
    let pos = ((position * 100.0).round() / 100.0).clamp(0.0, 86400.0);
    // The player appears a moment after the page loads: wait for it, seek, then stay paused.
    let script = format!(
        "(function(){{var pos={pos};var tries=0;var t=setInterval(function(){{var v=document.querySelector('video');tries++;if(v&&v.readyState>=1&&v.duration>0){{clearInterval(t);try{{v.currentTime=pos;v.pause();}}catch(e){{}}}}if(tries>100){{clearInterval(t);}}}},300);}})();"
    );
    inject_js(frame, &script);
}

//--------------------------------------------------------------------
// Process‑message sending from renderer to browser.
//--------------------------------------------------------------------

/// Send a process message from the renderer process to the browser process.
pub fn send_process_message_to_browser(_name: &str, _payload: &str) -> bool {
    false
}

//--------------------------------------------------------------------
// Exported init: called once at app start from main.rs
//--------------------------------------------------------------------

/// Register the `window.ytmHost` host object and inject static scripts
/// into the given browser instance. Call once the browser handle is ready.
pub fn init_host(_browser: &cef::Browser) {
    // The scripts are injected from the load handler on each main-frame load.
}
