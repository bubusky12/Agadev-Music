// A focused WebView child receives pointer and key events instead of egui.
// Relay just the two cinema actions and throttled activity, never key text or coordinates.
(() => {
    const host = "https://agadev.music.desktop";
    const main = window === top && location.origin === host;
    const embed = window !== top && parent === top &&
        location.origin === "https://www.youtube.com" && location.pathname.startsWith("/embed/");
    if (!main && !embed) return;
    const notify = action => {
        if (main) window.cinemaEvent?.(action);
        else parent.postMessage(action, host);
    };
    let last = -Infinity;
    const motion = () => {
        const now = performance.now();
        if (now - last < 120) return;
        last = now;
        notify("cinema:motion");
    };
    addEventListener("pointermove", motion, true);
    addEventListener("pointerdown", motion, true);
    addEventListener("keydown", e => {
        if (e.repeat || e.altKey || e.metaKey || e.shiftKey || e.ctrlKey) return;
        if (e.key === "Escape") notify("cinema:exit");
        if (e.key === "F11") {
            e.preventDefault();
            notify("cinema:toggle");
        }
    }, true);
})();
