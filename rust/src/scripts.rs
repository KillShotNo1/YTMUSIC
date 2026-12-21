//! JavaScript injection constants for the YTMusic CEF app.

/// Block print/save/conventional browser shortcuts that make no sense in an app.
pub const BLOCK_PRINT_SAVE: &str = r#"(function () {
    if (window.__ytmKeysBound) return;
    window.__ytmKeysBound = true;
    document.addEventListener('keydown', function (e) {
        var mod = e.ctrlKey || e.metaKey;
        if (!mod) return;
        var key = (e.key || '').toLowerCase();
        if (key === 'p' || key === 's') {
            e.preventDefault();
            e.stopPropagation();
        }
    }, true);
})();"#;

/// Keep the user's chosen volume across track changes.
///
/// YouTube Music sometimes starts a new media stream at full volume and only
/// applies the saved volume a few seconds later. That is audible as a short
/// blast. This script remembers the volume from YouTube's own player API and
/// clamps the `<video>` element immediately on every new track, so the audio
/// never jumps to 100%.
pub const VOLUME_KEEPER: &str = r#"(function () {
    if (window.__ytmVolumeKeeper) return;
    window.__ytmVolumeKeeper = true;

    var desiredVolume = null;   // 0.0 - 1.0 (HTMLMediaElement scale)
    var desiredMuted = null;
    var lastBarVolume = null;
    var lastBarMuted = null;
    var refreshToken = 0;
    // The player applies the user's own write synchronously in the same
    // click/key event, so the pass-through window stays short. Anything later
    // (for example YouTube's own volume ramp or a new-stream reset) is clamped.
    var userActionUntil = 0;

    // The player bar element is looked up once and reused until it is replaced.
    var cachedBar = null;
    function playerBar() {
        if (!cachedBar || !cachedBar.isConnected) {
            cachedBar = document.querySelector('ytmusic-player-bar');
        }
        return cachedBar;
    }

    function playerApi() {
        var bar = playerBar();
        try {
            var api = bar && bar.inst && bar.inst.playerApi;
            if (api && typeof api.getVolume === 'function') return api;
        } catch (e) {}
        return null;
    }

    function isAd() {
        var bar = playerBar();
        return !!(bar && bar.hasAttribute('is-ad'));
    }

    // YouTube's player API reports 0..100, while <video>.volume is 0..1.
    function readDesired() {
        var bar = playerBar();
        var api = playerApi();
        if (api) {
            try {
                var ready = typeof api.isReady !== 'function' || api.isReady();
                var value = Number(api.getVolume());
                if (ready && isFinite(value) && value >= 0 && value <= 100) {
                    desiredVolume = value / 100;
                }
            } catch (e) {}
        }
        if (bar) {
            try {
                if (typeof bar.isMuted === 'boolean') desiredMuted = bar.isMuted;
            } catch (e) {}
        }
    }

    function applyTo(video) {
        if (!video || !(video instanceof HTMLVideoElement) || isAd()) return;
        if (desiredVolume !== null && Math.abs(video.volume - desiredVolume) > 0.001) {
            try { video.volume = desiredVolume; } catch (e) {}
        }
        if (desiredMuted !== null && video.muted !== desiredMuted) {
            try { video.muted = desiredMuted; } catch (e) {}
        }
    }

    function applyNow() {
        var videos = document.querySelectorAll('video');
        for (var i = 0; i < videos.length; i++) applyTo(videos[i]);
    }

    // Re-read the player volume a few times after a user interaction. This
    // follows YouTube's own volume ramp instead of locking onto a single
    // intermediate value, so changing the slider takes effect immediately.
    function refresh() {
        var token = ++refreshToken;
        [0, 60, 160, 320, 640, 1000].forEach(function (delay) {
            setTimeout(function () {
                if (token !== refreshToken) return;
                readDesired();
                applyNow();
            }, delay);
        });
    }

    function beginUserChange() {
        userActionUntil = performance.now() + 400;
        refresh();
    }

    function isVolumeControl(node) {
        if (!node) return false;
        var id = node.id ? String(node.id) : '';
        if (id === 'volume-slider' || id === 'expand-volume-slider' ||
            id === 'volume' || id === 'expand-volume') {
            return true;
        }
        var cls = typeof node.className === 'string' ? node.className : '';
        return /(^|\s)(volume|expand-volume)(\s|$)/.test(cls);
    }

    function isTextEntry(target) {
        if (!target) return false;
        var tag = target.tagName ? String(target.tagName).toLowerCase() : '';
        return tag === 'input' || tag === 'textarea' || target.isContentEditable === true;
    }

    // Clamp direct writes from the page. This is what prevents the brief
    // 100% burst: the player may assign volume = 1 on a new stream, but the
    // element keeps the level the user selected.
    var proto = window.HTMLMediaElement && HTMLMediaElement.prototype;
    var volumeDesc = proto && Object.getOwnPropertyDescriptor(proto, 'volume');
    var mutedDesc = proto && Object.getOwnPropertyDescriptor(proto, 'muted');

    // Even after the short user-action window, a write that matches what the
    // player bar currently reports is YouTube's own delayed application of the
    // user's choice, not a track-change reset. Accept it so a slow machine never
    // sees a late `m` / volume change reverted.
    function matchesPlayerVolume(level) {
        var bar = playerBar();
        if (!bar || typeof bar.volume !== 'number') return false;
        return Math.abs(level - bar.volume / 100) <= 0.015;
    }

    function matchesPlayerMuted(wanted) {
        var bar = playerBar();
        if (!bar || typeof bar.isMuted !== 'boolean') return false;
        return bar.isMuted === wanted;
    }

    if (volumeDesc && volumeDesc.get && volumeDesc.set) {
        Object.defineProperty(proto, 'volume', {
            configurable: true,
            enumerable: volumeDesc.enumerable,
            get: function () { return volumeDesc.get.call(this); },
            set: function (value) {
                if (this instanceof HTMLVideoElement && desiredVolume !== null && !isAd() &&
                    typeof value === 'number' && isFinite(value)) {
                    var level = Math.max(0, Math.min(1, value));
                    if (Math.abs(level - desiredVolume) <= 0.001) {
                        volumeDesc.set.call(this, level);
                        return;
                    }
                    if (performance.now() < userActionUntil || matchesPlayerVolume(level)) {
                        desiredVolume = level;
                        volumeDesc.set.call(this, level);
                        return;
                    }
                    volumeDesc.set.call(this, desiredVolume);
                    return;
                }
                volumeDesc.set.call(this, value);
            }
        });
    }

    if (mutedDesc && mutedDesc.get && mutedDesc.set) {
        Object.defineProperty(proto, 'muted', {
            configurable: true,
            enumerable: mutedDesc.enumerable,
            get: function () { return mutedDesc.get.call(this); },
            set: function (value) {
                if (this instanceof HTMLVideoElement && desiredMuted !== null && !isAd()) {
                    var wanted = !!value;
                    if (wanted === desiredMuted) {
                        mutedDesc.set.call(this, wanted);
                        return;
                    }
                    if (performance.now() < userActionUntil || matchesPlayerMuted(wanted)) {
                        desiredMuted = wanted;
                        mutedDesc.set.call(this, wanted);
                        return;
                    }
                    mutedDesc.set.call(this, desiredMuted);
                    return;
                }
                mutedDesc.set.call(this, value);
            }
        });
    }

    // React to the user's own volume/mute changes right away instead of
    // waiting for the polling interval.
    document.addEventListener('input', function (event) {
        var path = event.composedPath ? event.composedPath() : [];
        for (var i = 0; i < path.length; i++) {
            if (isVolumeControl(path[i])) {
                beginUserChange();
                return;
            }
        }
    }, true);

    document.addEventListener('click', function (event) {
        var path = event.composedPath ? event.composedPath() : [];
        for (var i = 0; i < path.length; i++) {
            var node = path[i];
            if (!node || !node.tagName) continue;
            if (String(node.tagName).toLowerCase() === 'ytmusic-player-bar') return;
            if (isVolumeControl(node)) {
                beginUserChange();
                return;
            }
        }
    }, true);

    // YouTube Music's own keyboard shortcuts: M toggles mute and the arrow
    // keys change the volume. Let those writes through at once instead of
    // treating them as a track-change reset.
    document.addEventListener('keydown', function (event) {
        if (event.ctrlKey || event.metaKey || event.altKey) return;
        var target = event.target;
        if (isTextEntry(target) || isTextEntry(document.activeElement)) return;
        var key = (event.key || '').toLowerCase();
        if (key === 'm' || key === 'arrowup' || key === 'arrowdown') {
            beginUserChange();
        }
    }, true);

    // Any new stream gets the remembered level immediately.
    ['loadstart', 'emptied', 'loadedmetadata', 'canplay', 'playing', 'play'].forEach(function (name) {
        document.addEventListener(name, function (event) {
            var video = event.target;
            if (!(video instanceof HTMLVideoElement)) return;
            if (desiredVolume === null) readDesired();
            applyTo(video);
            // YouTube can apply its stored volume a little later; repeat a
            // few times to catch that delayed write as well.
            [50, 250, 750, 1500, 3000].forEach(function (delay) {
                setTimeout(function () {
                    applyTo(video);
                }, delay);
            });
        }, true);
    });

    // A write that happens outside a user action is a player reset, not an
    // instruction from the user. Put the chosen volume back.
    document.addEventListener('volumechange', function (event) {
        var video = event.target;
        if (!(video instanceof HTMLVideoElement)) return;
        applyTo(video);
    }, true);

    // Detect slider/mute changes (mouse, keyboard, OS media keys) through
    // YouTube's own state. This keeps the remembered value up to date without
    // treating a track-change reset as a user choice.
    setInterval(function () {
        var bar = playerBar();
        if (!bar) return;

        var changed = false;
        if (typeof bar.volume === 'number') {
            if (lastBarVolume === null) lastBarVolume = bar.volume;
            if (bar.volume !== lastBarVolume) {
                lastBarVolume = bar.volume;
                changed = true;
            }
        }
        if (typeof bar.isMuted === 'boolean') {
            if (lastBarMuted === null) lastBarMuted = bar.isMuted;
            if (bar.isMuted !== lastBarMuted) {
                lastBarMuted = bar.isMuted;
                changed = true;
            }
        }

        if (changed) {
            refresh();
        } else if (desiredVolume === null) {
            // Wait until the player API is ready, then remember its volume.
            readDesired();
            if (desiredVolume !== null) applyNow();
        }
    }, 1000);
})();"#;

/// Navigate to the YouTube Music home page without a full reload when the
/// page's own SPA router is available. Already being home scrolls to the top.
pub const HOME: &str = r#"(function () {
    if (location.hostname !== 'music.youtube.com') {
        location.href = 'https://music.youtube.com/';
        return;
    }

    if (location.pathname === '/' || location.pathname === '') {
        window.scrollTo(0, 0);
        return;
    }

    var findLinks = function (root) {
        if (!root) return [];
        var links = root.querySelectorAll(
            'a[href="/"], a[href="https://music.youtube.com/"], a[href=""]'
        );
        return Array.prototype.filter.call(links, function (link) {
            return link && link.offsetParent !== null;
        });
    };

    var main = findLinks(document);
    if (main.length > 0) {
        main[0].click();
        return;
    }

    var hosts = document.querySelectorAll(
        'ytmusic-nav-bar, ytmusic-header, ytmusic-app, ytmusic-logo'
    );
    for (var i = 0; i < hosts.length; i++) {
        var shadow = hosts[i] && hosts[i].shadowRoot;
        if (!shadow) continue;
        var shadowLinks = findLinks(shadow);
        if (shadowLinks.length > 0) {
            shadowLinks[0].click();
            return;
        }
    }

    location.href = 'https://music.youtube.com/';
})();"#;

/// Open YouTube Music's own settings menu from the title-bar gear button.
pub const OPEN_SETTINGS: &str = r#"(function () {
    var button = document.querySelector('ytmusic-nav-bar #menu-button');
    if (button) {
        button.click();
        return true;
    }
    var fallback = document.querySelector('ytmusic-settings-button');
    if (fallback) {
        fallback.click();
        return true;
    }
    return false;
})();"#;

/// Report YouTube Music's light/dark theme to the native shell.
///
/// The browser-process console handler understands the `__YTM_THEME__:`
/// prefix and repaints the custom title bar to match the page.
pub const THEME_REPORTER: &str = r#"(function () {
    if (location.hostname !== 'music.youtube.com') return;

    function report() {
        try {
            var dark = document.documentElement.hasAttribute('dark');
            console.log('__YTM_THEME__:' + (dark ? 'dark' : 'light'));
        } catch (e) {}
    }

    window.__ytmThemeReporter = report;
    report();

    try {
        if (window.__ytmThemeObserver) window.__ytmThemeObserver.disconnect();
        window.__ytmThemeObserver = new MutationObserver(report);
        window.__ytmThemeObserver.observe(document.documentElement, {
            attributes: true,
            attributeFilter: ['dark']
        });
    } catch (e) {}
})();"#;

/// Close the account menu after YouTube Music opens its in-page Help panel.
///
/// YouTube Music normally dismisses the menu itself, but in the embedded
/// browser the menu can stay open behind the panel. If the nested help frame
/// never gets a document, remove the blank panel instead of leaving it stuck.
pub const HELP_PANEL: &str = r#"(function () {
    if (location.hostname !== 'music.youtube.com') return;
    if (window.__ytmHelpPanelFix) return;
    window.__ytmHelpPanelFix = true;

    function closeMenu() {
        var dropdowns = document.querySelectorAll('tp-yt-iron-dropdown');
        for (var i = 0; i < dropdowns.length; i += 1) {
            var dropdown = dropdowns[i];
            if (dropdown.opened) {
                try { dropdown.close(); } catch (error) {}
            }
        }
    }

    function isHelpItem(item) {
        var text = (item.innerText || '').trim().toLowerCase();
        if (text === 'yardım' || text === 'help') return true;
        try {
            var renderer = item.closest('ytd-compact-link-renderer');
            var endpoint = renderer && renderer.data && renderer.data.serviceEndpoint;
            var actions = endpoint && endpoint.signalServiceEndpoint &&
                endpoint.signalServiceEndpoint.actions;
            if (!actions) return false;
            for (var i = 0; i < actions.length; i += 1) {
                var action = actions[i];
                if (action && action.signalAction && action.signalAction.signal === 'HELP') {
                    return true;
                }
            }
        } catch (error) {}
        return false;
    }

    function checkPanel(outer) {
        if (!outer || !outer.isConnected) return;
        var child = null;
        try {
            child = outer.contentDocument &&
                outer.contentDocument.getElementById('help_panel_content_frame');
        } catch (error) {
            return;
        }
        if (!child) return;
        try {
            var doc = child.contentDocument;
            if (doc && doc.location.href === 'about:blank') outer.remove();
        } catch (error) {
            // The help content loaded cross-origin, which is the normal case.
        }
    }

    var waiting = false;
    function waitForPanel() {
        if (waiting) return;
        waiting = true;
        var tries = 0;
        var timer = setInterval(function () {
            tries += 1;
            var outer = document.getElementById('help_panel_main_frame');
            if (outer) {
                clearInterval(timer);
                waiting = false;
                // The panel exists now; closing the menu cannot cancel it.
                closeMenu();
                setTimeout(function () { checkPanel(outer); }, 10000);
            } else if (tries >= 50) {
                clearInterval(timer);
                waiting = false;
            }
        }, 100);
    }

    document.addEventListener('click', function (event) {
        var target = event.target;
        if (!target || typeof target.closest !== 'function') return;
        var item = target.closest('tp-yt-paper-item');
        if (!item || !isHelpItem(item)) return;
        waitForPanel();
    }, true);
})();"#;

/// Mute helper placeholder (kept for parity with the desktop feature set).
pub const MUTE: &str = "(function () { /* muted via native media session */ })();";

/// Presence reporter placeholder (media metadata is read from the document title).
pub const PRESENCE: &str = "(function () { /* presence handled in the browser process */ })();";

/// Ad-detection helper.
pub const JS_IS_AD: &str = r#"(function () {
    var bar = document.querySelector('ytmusic-player-bar');
    return !!(bar && bar.hasAttribute('is-ad'));
})();"#;

/// Media transport actions. They click the player bar's own buttons so YouTube Music keeps its state.
pub const PLAY_PAUSE: &str = r#"(function () {
    var b = document.querySelector('ytmusic-player-bar #play-pause-button');
    if (b) b.click();
})();"#;

pub const NEXT: &str = r#"(function () {
    var b = document.querySelector('ytmusic-player-bar .next-button');
    if (b) b.click();
})();"#;

pub const PREVIOUS: &str = r#"(function () {
    var b = document.querySelector('ytmusic-player-bar .previous-button');
    if (b) b.click();
})();"#;

/// Reports the current track and position to the native side periodically.
/// The browser-process console handler reads the `__YTM_PLAYBACK__:` prefix.
pub const PLAYBACK_REPORTER: &str = r#"(function () {
    if (window.__ytmPlaybackReporter) return;
    window.__ytmPlaybackReporter = true;
    setInterval(function () {
        try {
            var v = document.querySelector('video');
            if (!v || v.paused || !(v.duration > 0)) return;
            console.log('__YTM_PLAYBACK__:' + JSON.stringify({ url: location.href, pos: v.currentTime }));
        } catch (e) {}
    }, 10000);
})();"#;

/// When the current list ends, continue with a playlist card from the home page.
/// Pressing Previous on the first track of that auto-continued list returns to
/// the last track of the list that ended before it.
/// State lives in sessionStorage so it survives the navigation back to the home page.
pub const AUTO_CONTINUE: &str = r#"(function () {
    if (window.__ytmAutoContinue) return;
    window.__ytmAutoContinue = true;

    var KEY_PENDING = 'ytm_continue_pending';
    var KEY_LAST = 'ytm_last_list';
    var KEY_TRIES = 'ytm_continue_tries';
    var KEY_PREV_URL = 'ytm_continue_prev_url';
    var KEY_PREV_LIST = 'ytm_continue_prev_list';
    var KEY_PREV_VIDEO = 'ytm_continue_prev_video';
    var KEY_AUTO_LIST = 'ytm_continue_auto_list';
    var KEY_AUTO_FIRST = 'ytm_continue_auto_first';
    var KEY_AUTO_SINCE = 'ytm_continue_auto_since';
    var KEY_LAST_TRACK = 'ytm_continue_last_track';
    var HOME = 'https://music.youtube.com/';

    function listIdFromUrl(url) {
        var m = /[?&]list=([^&#]+)/.exec(url || '');
        return m ? decodeURIComponent(m[1]) : null;
    }

    function videoIdFromUrl(url) {
        var m = /[?&]v=([^&#]+)/.exec(url || '');
        return m ? decodeURIComponent(m[1]) : null;
    }

    var cachedBar = null;
    function playerApi() {
        if (!cachedBar || !cachedBar.isConnected) {
            cachedBar = document.querySelector('ytmusic-player-bar');
        }
        try {
            var api = cachedBar && cachedBar.inst && cachedBar.inst.playerApi;
            if (api && typeof api.getVideoData === 'function') return api;
        } catch (e) {}
        return null;
    }

    // Current track/list from YouTube's player (works even when the URL stays
    // on the home page, e.g. after starting a card or auto-continue).
    function readPlayerState() {
        var api = playerApi();
        if (api) {
            try {
                var data = api.getVideoData();
                var video = data && data.video_id ? String(data.video_id) : null;
                var list = null;
                if (typeof api.getPlaylistId === 'function') list = api.getPlaylistId();
                if (!list && data && data.list) list = data.list;
                list = list ? String(list) : null;
                if (video || list) return { video: video, list: list };
            } catch (e) {}
        }
        var fromUrlVideo = videoIdFromUrl(location.href);
        var fromUrlList = listIdFromUrl(location.href);
        if (fromUrlVideo || fromUrlList) return { video: fromUrlVideo, list: fromUrlList };
        return null;
    }

    function currentTrackUrl(state) {
        if (!state || !state.video) return null;
        var here = location.href;
        if (location.hostname === 'music.youtube.com' &&
            videoIdFromUrl(here) === state.video &&
            listIdFromUrl(here) === state.list) {
            return here;
        }
        var url = 'https://music.youtube.com/watch?v=' + encodeURIComponent(state.video);
        if (state.list) url += '&list=' + encodeURIComponent(state.list);
        return url;
    }

    function clearAutoState() {
        sessionStorage.removeItem(KEY_AUTO_LIST);
        sessionStorage.removeItem(KEY_AUTO_FIRST);
        sessionStorage.removeItem(KEY_AUTO_SINCE);
        sessionStorage.removeItem(KEY_PREV_URL);
        sessionStorage.removeItem(KEY_PREV_LIST);
        sessionStorage.removeItem(KEY_PREV_VIDEO);
    }

    function rememberTrack(state) {
        var url = currentTrackUrl(state);
        if (!url) return;
        if (sessionStorage.getItem(KEY_LAST_TRACK) !== url) {
            sessionStorage.setItem(KEY_LAST_TRACK, url);
        }
    }

    // Keep track of the current track URL and the list chosen by auto-continue.
    // Its first track is the point where "previous" goes back to the previous list.
    function syncAutoState() {
        if (location.hostname !== 'music.youtube.com') return;
        var state = readPlayerState();
        if (!state) return;
        rememberTrack(state);
        var chosen = sessionStorage.getItem(KEY_AUTO_LIST);
        if (!chosen) return;
        var list = state.list;
        var video = state.video;
        if (list === chosen) {
            if (video && !sessionStorage.getItem(KEY_AUTO_FIRST)) {
                sessionStorage.setItem(KEY_AUTO_FIRST, video);
            }
            return;
        }
        // The player may still report the track/list that ended until the
        // chosen card actually starts. Wait for it instead of cancelling.
        var prevList = sessionStorage.getItem(KEY_PREV_LIST);
        var prevVideo = sessionStorage.getItem(KEY_PREV_VIDEO);
        if ((list && list === prevList) || (video && video === prevVideo)) {
            var since = Number(sessionStorage.getItem(KEY_AUTO_SINCE) || 0);
            if (!since) {
                sessionStorage.setItem(KEY_AUTO_SINCE, String(Date.now()));
            } else if (Date.now() - since > 20000) {
                clearAutoState();
            }
            return;
        }
        // Something else is playing: the user took over manually.
        if (video || list) {
            clearAutoState();
        }
    }

    function returnToPreviousList() {
        syncAutoState();
        var chosen = sessionStorage.getItem(KEY_AUTO_LIST);
        var prevUrl = sessionStorage.getItem(KEY_PREV_URL);
        var first = sessionStorage.getItem(KEY_AUTO_FIRST);
        if (!chosen || !prevUrl || !first) return false;
        var state = readPlayerState();
        if (!state || state.list !== chosen || state.video !== first) return false;
        // Consume the state: in the restored list Previous behaves normally again.
        clearAutoState();
        location.href = prevUrl;
        return true;
    }

    function cardListId(card) {
        var a = card.querySelector('a[href*="list="]');
        return a ? listIdFromUrl(a.getAttribute('href')) : null;
    }

    function playCard(card) {
        var button = card.querySelector('ytmusic-play-button-renderer');
        if (!button) return false;
        (button.querySelector('#play-button') || button).click();
        return true;
    }

    function continueOnHome() {
        var tries = Number(sessionStorage.getItem(KEY_TRIES) || 0);
        var cards = Array.prototype.filter.call(
            document.querySelectorAll('ytmusic-two-row-item-renderer'),
            function (c) { return cardListId(c) && c.querySelector('ytmusic-play-button-renderer'); }
        );
        if (cards.length === 0) {
            // Shelves are still loading, or the page has none. Try a few times, then give up.
            if (tries < 20) {
                sessionStorage.setItem(KEY_TRIES, String(tries + 1));
                setTimeout(continueOnHome, 1000);
            } else {
                sessionStorage.removeItem(KEY_PENDING);
                sessionStorage.removeItem(KEY_TRIES);
            }
            return;
        }

        var last = sessionStorage.getItem(KEY_LAST);
        var pick = cards.filter(function (c) { return cardListId(c) !== last; })[0] || cards[0];
        var pickedList = cardListId(pick);
        sessionStorage.removeItem(KEY_PENDING);
        sessionStorage.removeItem(KEY_TRIES);
        sessionStorage.setItem(KEY_LAST, pickedList);
        if (sessionStorage.getItem(KEY_PREV_URL)) {
            sessionStorage.setItem(KEY_AUTO_LIST, pickedList);
            sessionStorage.removeItem(KEY_AUTO_FIRST);
            sessionStorage.setItem(KEY_AUTO_SINCE, String(Date.now()));
        }
        playCard(pick);
    }

    function onQueueEnded() {
        var state = readPlayerState();
        if (state) {
            rememberTrack(state);
            if (state.list) {
                sessionStorage.setItem(KEY_LAST, state.list);
                sessionStorage.setItem(KEY_PREV_LIST, state.list);
            } else {
                sessionStorage.setItem(KEY_PREV_LIST, '');
            }
            sessionStorage.setItem(KEY_PREV_VIDEO, state.video || '');
            var url = currentTrackUrl(state);
            if (url) sessionStorage.setItem(KEY_PREV_URL, url);
        } else {
            var list = listIdFromUrl(location.href);
            if (list) sessionStorage.setItem(KEY_LAST, list);
            var track = sessionStorage.getItem(KEY_LAST_TRACK);
            if (track) sessionStorage.setItem(KEY_PREV_URL, track);
        }
        sessionStorage.removeItem(KEY_AUTO_LIST);
        sessionStorage.removeItem(KEY_AUTO_FIRST);
        sessionStorage.removeItem(KEY_AUTO_SINCE);
        sessionStorage.setItem(KEY_PENDING, '1');
        sessionStorage.setItem(KEY_TRIES, '0');
        if (location.hostname === 'music.youtube.com' && (location.pathname === '/' || location.pathname === '')) {
            continueOnHome();
        } else {
            location.href = HOME;
        }
    }

    document.addEventListener('ended', function (event) {
        if (window.__ytmAutoContinueEnabled === false) return;
        if (!(event.target instanceof HTMLVideoElement)) return;
        setTimeout(function () {
            var now = document.querySelector('video');
            // The player started the next track by itself: nothing to do.
            if (now && !now.paused && !now.ended) return;
            onQueueEnded();
        }, 2500);
    }, true);

    // Pressing Previous on the first track of an auto-continued list returns to
    // the last track of the list that ended before it (page button, hotkey, tray).
    document.addEventListener('click', function (event) {
        var path = event.composedPath ? event.composedPath() : [];
        for (var i = 0; i < path.length; i++) {
            var node = path[i];
            if (!node || !node.classList || !node.classList.contains('previous-button')) continue;
            if (returnToPreviousList()) {
                event.preventDefault();
                event.stopImmediatePropagation();
                event.stopPropagation();
            }
            return;
        }
    }, true);

    ['yt-navigate-finish', 'yt-page-data-updated', 'loadedmetadata', 'playing', 'loadstart'].forEach(function (name) {
        document.addEventListener(name, syncAutoState, true);
    });
    window.addEventListener('popstate', syncAutoState);
    setInterval(syncAutoState, 1000);
    syncAutoState();

    if (sessionStorage.getItem(KEY_PENDING) === '1') {
        if (window.__ytmAutoContinueEnabled === false) {
            sessionStorage.removeItem(KEY_PENDING);
        } else {
            setTimeout(continueOnHome, 1500);
        }
    }
})();"#;
