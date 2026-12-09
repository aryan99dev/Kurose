let animeId = null;
let epId = null;
let epNumber = null;
let isLoggedIn = user.is_logged_in || false;
// auth is resolved client-side (cache-identical pages) — refresh the snapshot
document.addEventListener('auth:ready', function (e) {
    isLoggedIn = !!(e.detail && e.detail.authenticated);
    // auth/state writes the account settings to localStorage just before this
    // fires; if it lost the race with the servers list, re-pick the track, and
    // show the toggles under the player the way the account has them.
    applyPreferredServer();
    syncQuickSettingToggles();
});
let currentVideoData = {
    currentTime: 0,
    duration: 0
};

// ── Watch progress ──────────────────────────────────────────────────────────
// Driven by the player's own progress messages, never by a clock. A save goes
// out while the video is PLAYING — the players post a timing message every
// second or so — at most once per PROGRESS_SAVE_EVERY and only when the
// position moved. A paused video posts nothing, so nothing is sent: the one
// exception is a single flush of the last unsaved position when the messages
// stop (the pause itself), and one when the tab is hidden or the page is left,
// so the point the viewer stopped at is the point they resume from.
//
// The previous version fired on a fixed 60s interval, playing or paused, and
// wrote whatever the last message said — which, for a server on a host the
// message listener did not accept, was always 0:00.
var PROGRESS_SAVE_EVERY = 15000;
var PROGRESS_PAUSE_AFTER = 4000;
var PROGRESS_FIRST_FALLBACK = 30000;
var progress = newProgressState();

function newProgressState() {
    return { dirty: false, heard: false, lastSavedAt: 0, lastSavedTime: -1, pauseTimer: null, fallbackTimer: null };
}

// Called when an episode's sources are loaded: forget the previous episode's
// position and arm the one fallback for a player that never reports progress
// (an embed we do not know the messages of) — it still puts the episode into
// Continue Watching once, 30s in, as it always has.
function resetProgressTracking() {
    clearTimeout(progress.pauseTimer);
    clearTimeout(progress.fallbackTimer);
    progress = newProgressState();
    currentVideoData = { currentTime: 0, duration: 0 };
    progress.fallbackTimer = setTimeout(function () {
        if (!progress.heard && !document.hidden) {
            saveProgress(true);
        }
    }, PROGRESS_FIRST_FALLBACK);
}

function onPlayerProgress(currentTime, duration) {
    var moved = Math.floor(currentTime) !== Math.floor(currentVideoData.currentTime);
    currentVideoData.currentTime = currentTime;
    currentVideoData.duration = duration;
    progress.heard = true;

    if (moved) {
        progress.dirty = true;
    }

    if (progress.dirty && Date.now() - progress.lastSavedAt >= PROGRESS_SAVE_EVERY) {
        saveProgress(false);
    }

    // No message for a few seconds means the video is paused (or ended):
    // write the position it stopped at, once, then stay quiet.
    clearTimeout(progress.pauseTimer);
    progress.pauseTimer = setTimeout(function () {
        saveProgress(false);
    }, PROGRESS_PAUSE_AFTER);
}

// `force` writes even when nothing moved (the fallback, the end of an episode);
// `keepalive` uses a request the browser lets finish after the page is gone.
function saveProgress(force, keepalive) {
    if (!isLoggedIn || !animeId || !epId) {
        return;
    }
    if (!force && !progress.dirty) {
        return;
    }

    var time = Math.floor(currentVideoData.currentTime || 0);
    var duration = Math.floor(currentVideoData.duration || 0);

    if (!force && time === progress.lastSavedTime) {
        return;
    }

    progress.dirty = false;
    progress.lastSavedAt = Date.now();
    progress.lastSavedTime = time;

    sendProgress(animeId, epNumber, epId, time, duration, !!keepalive);
}

function flushProgress(keepalive) {
    saveProgress(false, keepalive);
}

function xsrfToken() {
    var match = document.cookie.match(/(?:^|;\s*)XSRF-TOKEN=([^;]+)/);
    return match ? decodeURIComponent(match[1]) : '';
}

function sendProgress(anime, episodeNumber, episodeId, time, duration, keepalive) {
    var url = user.rest_url + 'continue-watching';
    var body = JSON.stringify({
        anime_id: anime,
        ep_id: episodeId,
        ep: episodeNumber,
        time: time,
        duration: duration
    });

    if (keepalive && window.fetch) {
        try {
            fetch(url, {
                method: 'POST',
                keepalive: true,
                credentials: 'same-origin',
                headers: { 'Content-Type': 'application/json', 'Accept': 'application/json', 'X-XSRF-TOKEN': xsrfToken() },
                body: body
            });
        } catch (err) {
            /* leaving the page anyway */
        }
        return;
    }

    $.ajax({
        url: url,
        type: 'POST',
        contentType: 'application/json',
        data: body,
        error: function (xhr, status, error) {
            console.error('Could not save watch progress:', error);
        }
    });
}

document.addEventListener('visibilitychange', function () {
    if (document.hidden) {
        flushProgress(true);
    }
});
window.addEventListener('pagehide', function () {
    flushProgress(true);
});
// Auto-next fires at most once per loaded embed. The players keep emitting
// `watching-log` (and then a `complete`) after playback ends, and the iframe we
// just replaced stays alive long enough to post a few more — without this latch
// every one of those messages advanced an episode, so one "next" skipped
// several. Loading an embed disarms; the latch re-arms once that embed reports
// real progress from before the end (or, for a player that only ever reports
// completion, on the timer fallback).
var autoNextArmed = false;
var autoNextArmTimer = null;

function armAutoNext() {
    autoNextArmed = true;
    clearTimeout(autoNextArmTimer);
    autoNextArmTimer = null;
}

// Append/replace `time=<seconds>` on an embed URL, preserving any existing query
// string. seconds<=0 → bare URL. (Mirror of resources/js/lib/player.ts.)
function withStartTime(embedUrl, seconds) {
    var t = Math.max(0, Math.floor(seconds || 0));
    try {
        var url = new URL(embedUrl, window.location.origin);
        if (t > 0) url.searchParams.set('time', String(t));
        else url.searchParams.delete('time');
        return url.toString();
    } catch (err) {
        if (t <= 0) return embedUrl;
        return embedUrl + (embedUrl.indexOf('?') !== -1 ? '&' : '?') + 'time=' + t;
    }
}

// The third-party players (zokoanime.video / megaplay.buzz) both report playback
// via postMessage and read their playback prefs off the query string:
//   autostart=true|false → begin playing as soon as the embed loads
//   asi=1|0              → auto-skip the intro (zokoanime also reads autoskip=)
//   autonext=1|0         → zokoanime only: whether an "up next" follows the end
// The prefs are read when the embed boots, so they get baked into the src every
// time we (re)render the iframe. Unknown hosts are left untouched. Once the
// zokoanime player has said `ready` the toggles reach it live over postMessage
// instead (see the player bridge below) — the params are the first-load path.
var PLAYER_ORIGINS = ['https://zokoanime.video', 'https://megaplay.buzz'];
var PLAYER_HOSTS = PLAYER_ORIGINS.map(function (origin) { return origin.replace(/^https?:\/\//, ''); });

function isPlayerHost(hostname) {
    for (var i = 0; i < PLAYER_HOSTS.length; i++) {
        if (hostname === PLAYER_HOSTS[i] || hostname.slice(-(PLAYER_HOSTS[i].length + 1)) === '.' + PLAYER_HOSTS[i]) {
            return true;
        }
    }
    return false;
}

function withPlayerPrefs(embedUrl) {
    try {
        var url = new URL(embedUrl, window.location.origin);
        if (!isPlayerHost(url.hostname)) return embedUrl;
        // settingOn(), not parseInt(): the account's value arrives as a real
        // boolean and parseInt(true) is NaN — that read as autostart=false for
        // every member while the toggle beside the player said "On".
        url.searchParams.set('autostart', settingOn('auto_play', true) ? 'true' : 'false');
        url.searchParams.set('asi', settingOn('auto_skip_intro', false) ? '1' : '0');
        url.searchParams.set('autonext', settingOn('auto_next', false) ? '1' : '0');
        return url.toString();
    } catch (err) {
        return embedUrl;
    }
}

// The origin the current embed was loaded from, so a player on a host outside
// PLAYER_ORIGINS is still listened to — the message is parsed strictly, and a
// progress message can only move a counter.
function currentEmbedOrigin() {
    try {
        return currentEmbed.url ? new URL(currentEmbed.url, window.location.origin).origin : '';
    } catch (err) {
        return '';
    }
}

// The toggles under the player, from the settings (localStorage, which
// auth/state keeps in step with the account). Runs at load and again when
// auth/state answers, so a member sees what their account says.
function syncQuickSettingToggles() {
    $('.quick-settings[data-option="auto_play"]').toggleClass('off', !settingOn('auto_play', true));
    $('.quick-settings[data-option="auto_next"]').toggleClass('off', !settingOn('auto_next', false));
    $('.quick-settings[data-option="auto_skip_intro"]').toggleClass('off', !settingOn('auto_skip_intro', false));
}

// Audio track preference. The visitor's last explicit server pick (localStorage,
// per device) wins over the account's "Enable DUB" setting, which arrives from
// auth/state as a real boolean but from the settings form as "1"/"0".
var AUDIO_TYPES = ['sub', 'hsub', 'dub', 'adub', 'raw'];
// Server blocks now carry the full language matrix (sub, hsub, dub, adub, raw),
// so a preference has to fall back inside its own group before giving up:
// a "dub" preference is satisfied by an adub-only episode, and "sub" by a
// hardsub-only one. Mirrors App\Services\WatchService::SUB_LANGUAGES /
// DUB_LANGUAGES on the PHP side.
var AUDIO_FALLBACKS = {
    sub: ['sub', 'hsub', 'raw'],
    hsub: ['hsub', 'sub', 'raw'],
    dub: ['dub', 'adub'],
    adub: ['adub', 'dub'],
    raw: ['raw', 'sub', 'hsub']
};
// Set once the visitor picks a server by hand, so a late auth/state can't
// override the choice they just made.
var audioPickedByUser = false;

function preferredAudioType() {
    var picked = getUserSetting('preferred_audio');
    if (AUDIO_TYPES.indexOf(picked) !== -1) return picked;
    var dub = getUserSetting('enable_dub');
    return (dub === true || dub === 1 || dub === '1' || dub === 'true') ? 'dub' : 'sub';
}

function rememberAudioType(type) {
    if (AUDIO_TYPES.indexOf(type) === -1) return;
    audioPickedByUser = true;
    try {
        var settings = JSON.parse(window.localStorage.getItem('settings')) || {};
        settings.preferred_audio = type;
        window.localStorage.setItem('settings', JSON.stringify(settings));
    } catch (err) {
        /* private mode / quota — the pick just doesn't stick */
    }
}

// First server on the preferred track, falling back to the episode's first
// server when it has nothing in that language (a sub-only episode must not
// rewrite a dub preference — only a real click does that).
function defaultServerItem() {
    var $items = $('#servers-content .server-item');
    var chain = AUDIO_FALLBACKS[preferredAudioType()] || ['sub'];
    for (var i = 0; i < chain.length; i++) {
        var $preferred = $items.filter('[data-type="' + chain[i] + '"]');
        if ($preferred.length) return $preferred.first();
    }
    return $items.first();
}

function activateServer($item) {
    var hash = $item.data('hash');
    if (!hash) return false;
    $('#servers-content .server-item .btn').removeClass('active');
    $item.find('.btn').addClass('active');
    loadPlayer(atob(hash), $item.data('server-name') || '', 0);
    return true;
}

function applyPreferredServer() {
    if (audioPickedByUser) return;
    var $items = $('#servers-content .server-item');
    if (!$items.length) return;
    var $active = $items.filter(function () {
        return $(this).find('.btn').hasClass('active');
    }).first();
    var $target = defaultServerItem();
    if (!$target.length || $target.is($active)) return;
    activateServer($target);
}

// The embed currently on screen, so a settings toggle can re-render it in place.
var currentEmbed = { url: null, title: '' };

// Render the player iframe for a given embed URL, optionally seeked to `timeSecs`.
function loadPlayer(embedUrl, title, timeSecs) {
    var src = withPlayerPrefs(withStartTime(embedUrl, timeSecs || 0));
    var safeTitle = (title || '').replace(/"/g, '&quot;');
    currentEmbed = { url: embedUrl, title: title || '' };
    playerBridged = false;
    autoNextArmed = false;
    clearTimeout(autoNextArmTimer);
    autoNextArmTimer = setTimeout(armAutoNext, 15000);
    // `allow="autoplay"` is required or the browser blocks the embed's autostart
    // outright, whatever the query string says (same grant as watch2gether).
    $('.player-frame').html(
        '<iframe src="' + src + '" title="' + safeTitle + '" frameborder="0"' +
        ' allow="autoplay; fullscreen; encrypted-media; picture-in-picture" allowfullscreen></iframe>'
    );
    // The new embed needs to know whether it is already fullscreen (auto-next
    // from a fullscreen episode) — see the fullscreen bridge below.
    var iframe = document.querySelector('.player-frame iframe');
    if (iframe) iframe.addEventListener('load', tellPlayerFullscreen);
}

// ── Fullscreen across auto-next ─────────────────────────────────────────────
// Fullscreen taken inside the embed dies with it the moment the iframe is
// swapped to the next episode, and the new one can't take it back without a
// click. So the zokoanime player asks us to do it instead: its fullscreen
// button posts {type:'fullscreen', request:'enter'|'exit'} (the click inside
// the iframe grants this page the activation), we put .player-frame into
// fullscreen — which survives a src swap — and report
// {type:'fullscreen', active} back on load, on 'ready' and whenever it changes,
// so the player's button shows the right state.
function playerFrame() {
    return document.querySelector('.player-frame');
}

function playerWindow() {
    var iframe = document.querySelector('.player-frame iframe');
    return iframe ? iframe.contentWindow : null;
}

// ── Player bridge (zokoanime channel) ───────────────────────────────────────
// The ZokoAnime embed takes commands over postMessage — `{channel:'zokoanime',
// type, …}` posted to its window from ours: seek {time}, play, pause,
// autoplay|autoskip|autonext {on}, state. It announces itself with `ready`, and
// only from then on is it driven this way (`playerBridged`): a comment
// timestamp seeks it in place and the toolbar toggles reach it live, instead of
// the iframe being reloaded with fresh query params. Loading an embed clears
// the flag, so any other player (megaplay, an unknown host) keeps the reload
// path — its prefs are only ever read off the URL.
var playerBridged = false;

function postToPlayer(type, extra) {
    if (!playerBridged) return false;
    var win = playerWindow();
    if (!win) return false;
    var msg = { channel: 'zokoanime', type: type };
    if (extra) {
        for (var key in extra) {
            if (Object.prototype.hasOwnProperty.call(extra, key)) msg[key] = extra[key];
        }
    }
    try {
        win.postMessage(msg, currentEmbedOrigin() || '*');
        return true;
    } catch (err) {
        return false;
    }
}

// The toggles as the settings have them, pushed on `ready` so the player agrees
// with the toolbar even when the URL it booted from was built before auth/state
// answered (the account's values arrive after the first embed is on screen).
function pushPlayerPrefs() {
    postToPlayer('autoplay', { on: settingOn('auto_play', true) });
    postToPlayer('autoskip', { on: settingOn('auto_skip_intro', false) });
    postToPlayer('autonext', { on: settingOn('auto_next', false) });
}

function frameIsFullscreen() {
    var fs = document.fullscreenElement || document.webkitFullscreenElement;
    return !!fs && fs === playerFrame();
}

function tellPlayerFullscreen() {
    var win = playerWindow();
    if (!win) return;
    try {
        win.postMessage({ channel: 'zokoanime', type: 'fullscreen', active: frameIsFullscreen() }, currentEmbedOrigin() || '*');
    } catch (err) {}
}

function onPlayerFullscreenRequest(request) {
    var frame = playerFrame();
    if (!frame) return;
    var result;
    try {
        if (request === 'enter' && !frameIsFullscreen()) {
            var req = frame.requestFullscreen || frame.webkitRequestFullscreen;
            if (req) result = req.call(frame);
        } else if (request === 'exit' && frameIsFullscreen()) {
            var exit = document.exitFullscreen || document.webkitExitFullscreen;
            if (exit) result = exit.call(document);
        }
    } catch (err) {}
    // Answer either way: on a refusal the player takes fullscreen itself.
    if (result && result.then) result.then(tellPlayerFullscreen, tellPlayerFullscreen);
    else setTimeout(tellPlayerFullscreen, 100);
}

document.addEventListener('fullscreenchange', tellPlayerFullscreen);
document.addEventListener('webkitfullscreenchange', tellPlayerFullscreen);
// Main initialization
$(document).ready(() => {
    initializeAnimeId();

    $(document).on('click', '.ep-item', function (e) {
        e.preventDefault();
        const episodeId = $(this).data('id');
        if (!episodeId) {
            console.error('Episode ID not found');
            return;
        }
        // The episode being left keeps the position it was left at.
        flushProgress(false);
        // Clear across every page, not just siblings: when auto-next crosses a
        // page boundary the item on the previous page would otherwise stay
        // `.active`, and nextEpisode() would then advance from both at once.
        $('.ep-item.active').removeClass('active');
        $(this).addClass('active');
        loadSources(episodeId);
        epId = episodeId;
        epNumber = $(this).data('number');
        // Keep the React comments widget in sync: it reloads the thread for the
        // new episode (window.hiEpisode covers a switch before its lazy mount).
        window.hiEpisode = { id: epId, number: epNumber };
        document.dispatchEvent(new CustomEvent('episode:changed', { detail: { episodeId: epId, episodeNumber: epNumber } }));
        // Watch2gether button targets the create form for the current episode
        $('.btn-watch2gether').attr('href', '/watch2gather/create/' + epId);
        const episodeUrl = $(this).attr('href');
        if (episodeUrl) {
            history.pushState(null, '', episodeUrl);
        }
        $('#wp-admin-bar-edit a').attr("href", "/wp-admin/post.php?post=" + epId + "&action=edit");
    });

    $(document).on('click', '#servers-content .server-item', function (e) {
        e.preventDefault();
        if (!activateServer($(this))) {
            console.error('Server hash not found');
            return;
        }
        rememberAudioType($(this).data('type'));
    });

    // Comment timestamp click ("12:34") → seek the active player to that point.
    // A bridged zokoanime player is seeked in place over postMessage; any other
    // player honors `?time=`, so the active server's embed is reloaded with the
    // requested time.
    document.addEventListener('player:seek', function (e) {
        const seconds = e.detail && e.detail.seconds;
        if (typeof seconds !== 'number' || seconds < 0) return;
        if (!postToPlayer('seek', { time: Math.floor(seconds) })) {
            const $active = $('#servers-content .server-item').filter(function () {
                return $(this).find('.btn').hasClass('active');
            }).first();
            const $server = $active.length ? $active : defaultServerItem();
            const hash = $server.data('hash');
            if (!hash) return;
            loadPlayer(atob(hash), $server.data('server-name') || '', seconds);
        }
        // Bring the player into view so the jump is visible.
        var frame = document.querySelector('.player-frame');
        if (frame) frame.scrollIntoView({ behavior: 'smooth', block: 'center' });
    });

    $(document).on("click", ".ep-page-item", function (e) {
        e.preventDefault();
        const $episodes = $(this).closest("#episodes-content");
        const page = $(this).data("page");
        $episodes.find(".ep-page-item").removeClass("active");
        $episodes.find(".ep-page-item .ic-active").hide();
        $(this).addClass("active").find(".ic-active").show();
        $episodes.find(".ss-list").hide().removeClass("active");
        var $activePage = $episodes.find("#episodes-page-" + page).show().addClass("active");
        $episodes.find("#current-page").text($(this).text().trim());
        var activeFilter = String($(".aniwave-episode-filter-option.active").attr("data-filter") || $(".aniwave-episode-filter-option.active").data("filter") || "all");
        $activePage.find(".ssl-item").each(function () {
            var el = this;
            var hasSub = String($(el).attr("data-has-sub") || $(el).data("has-sub") || "") === "1";
            var hasDub = String($(el).attr("data-has-dub") || $(el).data("has-dub") || "") === "1";
            var show = activeFilter === "all" || (activeFilter === "sub" && hasSub) || (activeFilter === "dub" && hasDub);
            if (show) {
                $(el).removeClass("ep-filter-hidden");
                el.style.removeProperty("display");
            } else {
                $(el).addClass("ep-filter-hidden");
                el.style.setProperty("display", "none", "important");
            }
        });
    });
    // Aniwave episode sub/dub filter
    $(document).on("click", ".aniwave-episode-filter-option", function (e) {
        e.preventDefault();
        var filter = String($(this).attr("data-filter") || $(this).data("filter") || "all");
        var label = $(this).text().trim();
        var $filterWrap = $(this).closest(".aniwave-episode-filter");
        $filterWrap.find(".dropdown-toggle").html(label);
        $filterWrap.find(".aniwave-episode-filter-option").removeClass("active");
        $(this).addClass("active");
        var $detailList = $("#detail-ss-list");
        if (filter === "sub") {
            $detailList.attr("data-ep-filter", "sub");
        } else if (filter === "dub") {
            $detailList.attr("data-ep-filter", "dub");
        } else {
            $detailList.removeAttr("data-ep-filter");
        }
        $("#episodes-content .ssl-item, #detail-ss-list .ssl-item").each(function () {
            var el = this;
            var hasSub = String($(el).attr("data-has-sub") || $(el).data("has-sub") || "") === "1";
            var hasDub = String($(el).attr("data-has-dub") || $(el).data("has-dub") || "") === "1";
            var show = filter === "all" || (filter === "sub" && hasSub) || (filter === "dub" && hasDub);
            if (show) {
                $(el).removeClass("ep-filter-hidden");
                el.style.removeProperty("display");
            } else {
                $(el).addClass("ep-filter-hidden");
                el.style.setProperty("display", "none", "important");
            }
        });
    });
    // Search episode functionality
    $(document).on("keyup", "#search-ep", function (e) {
        e.preventDefault();

        var targetElement, inputValue = e.target.value;

        // Remove highlight from all episode items
        $(".ep-item").removeClass("highlight");

        if (inputValue) {
            // Find episode item with matching data-number
            var episodeItem = $(".ep-item[data-number=" + inputValue + "]");

            if (episodeItem.length > 0) {
                // Get the parent container
                targetElement = episodeItem.parent();

                // Click on the corresponding page item
                $(".ep-page-item[data-page=" + targetElement.data("page") + "]").click();

                // If Enter key was pressed (keyCode 13)
                if (e.keyCode === 13) {
                    // Clear the input and click the episode item
                    $(e.target).val("");
                    episodeItem.click();
                } else {
                    // Just highlight the episode item
                    episodeItem.addClass("highlight");
                }
            }
        } else {
            // If input is empty, go to the page containing the active episode
            targetElement = $(".ep-item.active").parent().data("page");
            $(".ep-page-item[data-page=" + targetElement + "]").click();
        }
    });

    $("#media-resize").click(function (e) {
        $(".anis-watch-wrap").toggleClass("extend");
        if ($(".anis-watch-wrap").hasClass("extend")) {
            $(this).html('<i class="fas fa-compress mr-1"></i>Collapse');
        } else {
            $(this).html('<i class="fas fa-expand mr-1"></i>Expand');
        }
    });
    $("#turn-off-light").click(function (e) {
        $("#mask-overlay, .anis-watch-wrap").toggleClass("active");
    });
    $("#mask-overlay").click(function (e) {
        $("#mask-overlay, .anis-watch-wrap").removeClass("active");
        $("#turn-off-light").removeClass("off");
    });
    $(".dt-comment").click(function () {
        window.scrollTo({
            top: document.getElementById("comment-block").offsetTop,
            behavior: 'smooth'
        });
    });

    // Auto play defaults to on (SETTING_DEFAULTS), so the markup ships without
    // `off`; the other two ship with it. The settings decide from here.
    syncQuickSettingToggles();

    // Quick settings click handler
    $(".quick-settings").click(function () {
        const option = $(this).data("option");
        const isOff = $(this).hasClass("off");
        updateLocalStorageSetting(option, isOff ? '0' : '1');
        // A bridged zokoanime player takes the new value live. Any other player
        // only reads `asi` when the embed boots, so toggling auto-skip-intro
        // mid-episode does nothing until we re-render — reload in place, seeked
        // back to where playback was. (`autostart` is meaningless once the video
        // is already running, so it doesn't get the same treatment.)
        if (option === 'auto_play') {
            postToPlayer('autoplay', { on: !isOff });
        } else if (option === 'auto_next') {
            postToPlayer('autonext', { on: !isOff });
        } else if (option === 'auto_skip_intro') {
            if (!postToPlayer('autoskip', { on: !isOff }) && currentEmbed.url) {
                loadPlayer(currentEmbed.url, currentEmbed.title, currentVideoData.currentTime);
            }
        }
    });

    $(".btn-emo").click(function (){
        $(this).closest('.block-rating').addClass('rated');
        $(this).siblings().removeClass('emo-rated');
        $(this).addClass('emo-rated');
        let ratings = window.localStorage.getItem('emo-ratings') || '{}';
        window.localStorage.setItem('emo-ratings', JSON.stringify({...JSON.parse(ratings), [`${$(this).data('id')}`]: $(this).data('mark')}));
    })

      // If user has rated this anime, auto-select the rating button
    let animeId = $('#ani_detail').data('anime-id');
    const ratings = JSON.parse(window.localStorage.getItem('emo-ratings') || '{}');
    if (ratings && ratings[animeId]) {
        $(`.btn-emo[data-id="${animeId}"][data-mark="${ratings[animeId]}"]`).click();
    }

    // Quick settings toggle handler
    $(".quick-settings-toggle").click(function () {
        $(this).toggleClass("active");
        const option = $(this).data("option");
        const isActive = $(this).hasClass("active");
        updateUserSetting(option, isActive ? 1 : 0);
    });

    updateScheduleDate();

    // Comment deep link (?c_id= / ?cm_id=): jump to the comments section — the
    // scroll also triggers the lazy viewport mount of the React comments widget,
    // which then loads, highlights and scrolls to the exact comment.
    var deepLinkParams = new URLSearchParams(window.location.search);
    if (deepLinkParams.get('c_id') || deepLinkParams.get('cm_id')) {
        setTimeout(function () {
            var commentBlock = document.getElementById('comment-block');
            if (commentBlock) {
                commentBlock.scrollIntoView({ behavior: 'smooth' });
            }
        }, 300);
    }

});

function updateScheduleDate() {
    const $scheduleAlert = $(".schedule-alert");
    
    if ($scheduleAlert.length === 0) {
        return;
    }
    
    const $scheduleDate = $("#schedule-date");
    const dateValue = $scheduleDate.data("value");
    
    if (!dateValue) {
        return;
    }
    
    const isoDateString = dateValue.split(" ").join("T") + "Z";
    const date = new Date(isoDateString);
    
    if (!isNaN(date.getTime())) {
        const localizedDate = date.toLocaleString("en-US");
        $scheduleDate.text(localizedDate);
    }
}

function initializeAnimeId() {

    if (animeId) return;

    // Try to get anime ID from detail link // id="ani_detail" data-anime-id
    const animeDetail = $('#ani_detail');
    if (animeDetail.length) {
        animeId = animeDetail.data('anime-id');
        epId = animeDetail.data('id');
    }



    // Fallback: data attribute
    if (!animeId) {
        return;
    }
    if (animeId) {
        loadEpisodeList();
    }
}

function loadEpisodeList() {
    if (!animeId) {
        console.error('Anime ID not found');
        return;
    }

    $('#episodes-content').html(`
        <div class="loading-relative loading-box loading-box-episodes">
            <div class="loading">
                <div class="span1"></div>
                <div class="span2"></div>
                <div class="span3"></div>
            </div>
        </div>
    `);

    $.ajax({
        url: hianime_ep_ajax.rest_url + 'episode/list/' + animeId,
        type: 'GET',
        success: (response) => {
            if (!response?.status) {
                console.error('Failed to load episode list');
                $('#episodes-content').html('<div class="alert alert-warning">Failed to load episodes. Please refresh the page.</div>');
                return;
            }

            if (response.totalItems > 1) {
                $('.block-prev, .block-next').show();
            }

            $('#episodes-content').html(response.html);

            if ($('.toggle-lang').hasClass('off')) {
                toggleAnimeName();
            }


            // Determine which episode element to select
            let selectedEpisode = document.querySelector('.ep-item[data-id="' + epId + '"]');
            if (selectedEpisode) {
                selectedEpisode.click();
            } else {
                let firstEp = document.querySelector('.ep-item');
                if (firstEp) firstEp.click();
            }

            if ($(".ep-page-item").length > 0) {
                // Click on the appropriate page item
                const activePage = $(".ep-item.active").parent().data("page") || 1;
                $(".ep-page-item[data-page=" + activePage + "]").click();
            } else {
                // Show the appropriate episodes page
                const activePage = $(".ep-item.active").parent().data("page") || 1;
                $("#episodes-content .ss-list").hide().removeClass("active");
                const $targetPage = $("#episodes-page-" + activePage);
                if ($targetPage.length > 0) {
                    $targetPage.show().addClass("active");
                } else {
                    $("#episodes-content .ss-list").first().show().addClass("active");
                }
            }
            const activeList = document.querySelector(".ep-item.active")?.closest(".ss-list");
            if (document.body.classList.contains("aniwave-watch") && activeList) activeList.scrollTop = 0;
        },
        error: (xhr, status, error) => {
            console.error('AJAX error loading episode list:', error);
            $('#episodes-content').html(`<div class="alert alert-danger">Error loading episodes: ${error}</div>`);
        }
    });


}

// The episode whose servers/downloads are wanted right now. Switching episodes
// quickly leaves the previous episode's requests in flight; a reply for any
// other episode is dropped instead of overwriting the one on screen.
var currentSourcesEpisodeId = null;

function loadSources(episodeId) {
    if (!episodeId) {
        console.error('Episode ID not found');
        return;
    }
    currentSourcesEpisodeId = String(episodeId);

    // The DL row belongs to the episode being left: clear it together with the
    // server list, not after the new servers arrive.
    $('#downloads-content').empty();

    $('#servers-content, .player-frame').html(`
        <div class="loading-relative loading-box">
            <div class="loading">
                <div class="span1"></div>
                <div class="span2"></div>
                <div class="span3"></div>
            </div>
        </div>
    `);
    $.ajax({
        url: hianime_ep_ajax.rest_url + 'episode/servers?episodeId=' + episodeId,
        type: 'GET',
        success: (response) => {
            if (String(episodeId) !== currentSourcesEpisodeId) {
                return;
            }
            if (!response?.status || !response?.html) {
                console.error('Failed to load sources');
                $('#servers-content').html('<div class="alert alert-warning">Failed to load sources. Please refresh the page.</div>');
                return;
            }

            $('#servers-content').html(response.html);
            $('#servers-content .loading-relative').remove();

            loadEpisodeDownloads(episodeId);

            // Start on the visitor's preferred audio track, not just the first server
            const defaultServer = defaultServerItem();
            if (defaultServer.length && activateServer(defaultServer)) {
                resetProgressTracking();
            }
        },
        error: (xhr, status, error) => {
            if (String(episodeId) !== currentSourcesEpisodeId) {
                return;
            }
            console.error('AJAX error loading sources:', error);
            $('#servers-content').html(`<div class="alert alert-danger">Error loading sources: ${error}</div>`);
        }
    });
}

// Download links arrive as their own fragment rather than in the CDN-cached
// watch HTML, so a scraper cannot lift every URL out of one page. The mount
// point only exists while Settings → Features → Downloads is on; with it off
// the endpoint answers `status: false` and nothing is rendered.
function loadEpisodeDownloads(episodeId) {
    var $panel = $('#downloads-content');

    if (!$panel.length || !episodeId) {
        return;
    }

    $panel.empty();

    $.ajax({
        url: hianime_ep_ajax.rest_url + 'episode/downloads?episodeId=' + episodeId,
        type: 'GET',
        success: function (response) {
            if (String(episodeId) !== currentSourcesEpisodeId) {
                return;
            }
            if (response && response.status && response.html) {
                $panel.html(response.html);
            }
        },
    });
}

function toggleAnimeName() {
    $(".dynamic-name").each(function () {
        var currentName = $(this).text(),
            jName = $(this).data("jname"),
            _this = $(this);
        _this.animate(
            {
                opacity: 0,
            },
            200,
            function () {
                if (jName.length > 0) {
                    _this.text(jName).animate(
                        {
                            opacity: 1,
                        },
                        200
                    );
                    _this.data("jname", currentName);
                }
            }
        );
    });
}

function nextEpisode() {
    var e, t;
    $(".ep-item.active").is(":last-child") ? (e = (t = $(".ep-page-item.active").next()).data("page"),
        0 < t.length && (t.click(),
            $("#episodes-page-" + e + " .ep-item").first().click())) : 0 < (t = $(".ep-item.active").next()).length && t.click()
}

function prevEpisode() {
    var e, t;
    $(".ep-item.active").is(":first-child") ? (e = (t = $(".ep-page-item.active").prev()).data("page"),
        0 < t.length && (t.click(),
            $("#episodes-page-" + e + " .ep-item").last().click())) : 0 < (t = $(".ep-item.active").prev()).length && t.click()
}

// ── Download row ────────────────────────────────────────────────────────────
// A group with one link is a plain chip; a group with several ("Kiwi Sub" →
// 720p / 1080p) opens a panel above its chip on click, closed by a click
// anywhere else or by opening another group. The panel is nudged back inside
// the viewport when the chip sits near an edge.
var DL_EDGE_GAP = 10;

function dlGroupReset(items) {
    if (!items) return;
    items.style.transform = '';
    items.style.removeProperty('--dl-arrow-x');
}

function dlGroupPosition(group) {
    var items = group && group.querySelector('.dl-grp-items');
    if (!items) return;
    dlGroupReset(items);
    var box = items.getBoundingClientRect();
    var width = window.innerWidth || document.documentElement.clientWidth;
    var shift = 0;
    if (box.left < DL_EDGE_GAP) shift = DL_EDGE_GAP - box.left;
    else if (box.right > width - DL_EDGE_GAP) shift = width - DL_EDGE_GAP - box.right;
    if (!shift) return;
    shift = Math.round(shift);
    items.style.transform = 'translateX(calc(-50% + ' + shift + 'px))';
    items.style.setProperty('--dl-arrow-x', 'calc(50% - ' + shift + 'px)');
}

function dlGroupCloseAll() {
    $('.dl-grp.is-open').each(function () {
        $(this).removeClass('is-open').find('.dl-grp-toggle').attr('aria-expanded', 'false');
        dlGroupReset(this.querySelector('.dl-grp-items'));
    });
}

function dlGroupToggle(toggle) {
    var $group = $(toggle).closest('.dl-grp');
    var wasOpen = $group.hasClass('is-open');
    dlGroupCloseAll();
    if (wasOpen) return;
    $group.addClass('is-open').find('.dl-grp-toggle').attr('aria-expanded', 'true');
    requestAnimationFrame(function () { dlGroupPosition($group[0]); });
}

$(document).on('click', function (event) {
    if (!$(event.target).closest('.dl-grp').length) dlGroupCloseAll();
});
$(window).on('resize orientationchange', function () {
    $('.dl-grp.is-open').each(function () { dlGroupPosition(this); });
});

// The two players report playback in slightly different shapes — normalize both.
// (Only messages from a known PLAYER_ORIGINS origin are ever passed in here.)
function parsePlayerMessage(raw) {
    var data = raw;
    if (typeof data === 'string') {
        try { data = JSON.parse(data); } catch (e) { return null; }
    }
    if (!data || typeof data !== 'object') return null;

    // Completion / error (either shape). zokoanime also posts `ended` (with
    // auto_next as it has it stored) at the end — same thing to us.
    if (data.type === 'complete' || data.type === 'ended' || data.event === 'complete') return { kind: 'complete' };
    if (data.type === 'error' || data.event === 'error') return { kind: 'error' };

    // Progress — zokoanime `progress` payload
    if (data.type === 'progress' && data.payload) {
        return { kind: 'progress', currentTime: +data.payload.currentTime || 0, duration: +data.payload.duration || 0 };
    }
    // Progress — megaplay/megacloud `watching-log`
    if (data.type === 'watching-log') {
        return { kind: 'progress', currentTime: +data.currentTime || 0, duration: +data.duration || 0 };
    }
    // Progress — megaplay/megacloud `time` event
    if (data.event === 'time') {
        return { kind: 'progress', currentTime: +data.time || 0, duration: +data.duration || 0 };
    }
    return null;
}

// Advance at most once per loaded embed — see `autoNextArmed`.
function autoAdvanceEpisode() {
    if (!autoNextArmed) return;
    if (!settingOn('auto_next', false)) return;
    autoNextArmed = false;
    nextEpisode();
}

window.addEventListener('message', function (event) {
    if (PLAYER_ORIGINS.indexOf(event.origin) === -1 && event.origin !== currentEmbedOrigin()) return;

    // Fullscreen bridge and ready — only from the embed on screen.
    var data = event.data;
    if (data && typeof data === 'object' && data.channel === 'zokoanime' && event.source === playerWindow()) {
        if (data.type === 'fullscreen' && data.request) {
            onPlayerFullscreenRequest(data.request);
            return;
        }
        if (data.type === 'ready') {
            playerBridged = true;
            pushPlayerPrefs();
            tellPlayerFullscreen();
            return;
        }
    }

    var msg = parsePlayerMessage(event.data);
    if (!msg) return;

    if (msg.kind === 'progress') {
        onPlayerProgress(msg.currentTime, msg.duration);
        if (msg.duration > 0 && msg.currentTime >= msg.duration) {
            autoAdvanceEpisode();
        } else if (msg.duration > 0 && msg.currentTime < msg.duration - 5) {
            // Playback is genuinely mid-episode, so this is the embed we just
            // loaded rather than a straggler from the one it replaced.
            armAutoNext();
        }
        return;
    }

    if (msg.kind === 'complete') {
        // Watched to the end: record it as such before moving on. zokoanime
        // posts `ended` and then `complete` for the same end — one write.
        if (currentVideoData.duration > 0) {
            currentVideoData.currentTime = currentVideoData.duration;
        }
        if (progress.lastSavedTime !== Math.floor(currentVideoData.currentTime || 0) || currentVideoData.duration <= 0) {
            progress.dirty = true;
            saveProgress(true);
        }
        autoAdvanceEpisode();
        return;
    }
});
