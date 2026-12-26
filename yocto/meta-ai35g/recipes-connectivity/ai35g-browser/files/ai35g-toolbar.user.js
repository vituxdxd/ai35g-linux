// ==UserScript==
// @name ai35g-watch-toolbar
// @match *://*/*
// ==/UserScript==
(function () {
  if (location.hostname === "127.0.0.1" && location.port === "18080") return;
  if (document.getElementById("ai35g-bar-root")) return;

  var isYT = /(^|\.)youtube\.com$|(^|\.)youtu\.be$/.test(location.hostname) &&
             (location.pathname.indexOf("/watch") === 0 || location.pathname.indexOf("/shorts") === 0 || location.hostname.indexOf("youtu.be") >= 0);

  var root = document.createElement("div");
  root.id = "ai35g-bar-root";
  root.style.cssText = "position:fixed;right:10px;bottom:10px;z-index:2147483647;font-family:sans-serif;";

  var open = false;
  var panel = document.createElement("div");
  panel.style.cssText = "display:none;gap:6px;background:rgba(12,12,16,0.94);border:1px solid #333;border-radius:16px;padding:6px 8px;margin-bottom:6px;align-items:center;";

  function mkBtn(lbl, bg, fn) {
    var b = document.createElement("button");
    b.textContent = lbl;
    b.style.cssText = "background:" + bg + ";color:#fff;border:0;border-radius:10px;padding:8px 11px;font-size:14px;font-weight:700;";
    b.onclick = function (e) { e.stopPropagation(); e.preventDefault(); fn(); };
    return b;
  }

  panel.appendChild(mkBtn("<", "#222", function () { history.back(); }));
  panel.appendChild(mkBtn("H", "#00838f", function () { location.href = "http://127.0.0.1:18080/"; }));
  panel.appendChild(mkBtn("R", "#222", function () { location.reload(); }));
  if (isYT) {
    panel.appendChild(mkBtn("YT 360p", "#c62828", function () {
      location.href = "http://127.0.0.1:18080/play?url=" + encodeURIComponent(location.href);
    }));
  }
  panel.appendChild(mkBtn("X", "#444", function () {
    fetch("http://127.0.0.1:18080/exit").catch(function () {});
  }));

  var fab = document.createElement("button");
  fab.textContent = isYT ? "YT" : "...";
  fab.style.cssText = "background:" + (isYT ? "rgba(198,40,40,0.92)" : "rgba(0,131,143,0.88)") + ";color:#fff;border:0;border-radius:50%;width:42px;height:42px;font-size:14px;font-weight:700;float:right;";
  fab.onclick = function (e) {
    e.stopPropagation(); e.preventDefault();
    open = !open;
    panel.style.display = open ? "flex" : "none";
  };

  root.appendChild(panel);
  root.appendChild(fab);
  (document.body || document.documentElement).appendChild(root);
})();
