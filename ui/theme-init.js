// Minimal CSP-safe ('self') theme bootstrap to prevent flash of wrong color scheme.
(function () {
  try {
    var meta = document.querySelector('meta[name="color-scheme"]');
    if (!meta) return;
    var saved = localStorage.getItem("ig-color-scheme");
    if (saved === "light" || saved === "dark") {
      meta.content = saved;
    } else {
      meta.content = "light dark";
    }
  } catch (_err) {
    // Storage access blocked; keep system `light dark` default.
  }
})();
