// ==UserScript==
// @name ai35g-watch-toolbar-kb
// @match *://*/*
// ==/UserScript==
(function () {
  if (document.getElementById("ai35g-ui-root")) return;

  var isLocalCfg = location.hostname === "127.0.0.1" && location.port === "18080";
  var isYTWatch = /(^|\.)youtube\.com$|(^|\.)youtu\.be$/.test(location.hostname) &&
                  (location.pathname.indexOf("/watch") === 0 ||
                   location.pathname.indexOf("/shorts") === 0 ||
                   location.hostname.indexOf("youtu.be") >= 0);

  var activeInput = null;
  var kbOpen = false;
  var shifted = false;
  var numMode = false;
  var urlOpen = false;
  var extraOpen = false;

  var root = document.createElement("div");
  root.id = "ai35g-ui-root";
  root.style.cssText = "position:fixed;left:0;right:0;bottom:0;z-index:2147483647;font-family:sans-serif;pointer-events:none;color:#fff;";

  // URL / Google search overlay bar
  var urlBar = document.createElement("div");
  urlBar.style.cssText = "display:none;pointer-events:auto;background:#0e0e13;border-top:1px solid #2b2b35;padding:6px;gap:5px;align-items:center;";
  var urlInput = document.createElement("input");
  urlInput.type = "text";
  urlInput.placeholder = "URL ou busca no Google...";
  urlInput.setAttribute("data-ai35g-url", "1");
  urlInput.style.cssText = "flex:1;min-width:0;height:34px;background:#1a1a22;color:#fff;border:1px solid #3c3c4a;border-radius:8px;padding:0 8px;font-size:14px;";
  var urlGo = document.createElement("button");
  urlGo.type = "button";
  urlGo.textContent = "Ir";
  urlGo.style.cssText = "height:34px;padding:0 12px;background:#1a73e8;color:#fff;border:0;border-radius:8px;font-size:14px;font-weight:700;";
  var urlClose = document.createElement("button");
  urlClose.type = "button";
  urlClose.textContent = "x";
  urlClose.style.cssText = "height:34px;width:30px;background:#2a2a33;color:#fff;border:0;border-radius:8px;font-size:15px;";
  urlBar.appendChild(urlInput);
  urlBar.appendChild(urlGo);
  urlBar.appendChild(urlClose);

  // Built-in QWERTY touch keyboard
  var kb = document.createElement("div");
  kb.style.cssText = "display:none;pointer-events:auto;background:#0b0b0f;border-top:1px solid #2b2b35;padding:4px 3px 3px;user-select:none;";

  function isEditable(el) {
    if (!el || !el.tagName) return false;
    var tag = el.tagName.toUpperCase();
    if (tag === "TEXTAREA") return true;
    if (tag !== "INPUT") return false;
    var t = (el.getAttribute("type") || "text").toLowerCase();
    return ["text", "search", "url", "email", "password", "tel", "number"].indexOf(t) >= 0;
  }

  function setNativeValue(el, val) {
    try {
      var proto = el.tagName.toUpperCase() === "TEXTAREA"
        ? window.HTMLTextAreaElement.prototype
        : window.HTMLInputElement.prototype;
      var desc = Object.getOwnPropertyDescriptor(proto, "value");
      if (desc && desc.set) {
        desc.set.call(el, val);
      } else {
        el.value = val;
      }
    } catch (e) {
      el.value = val;
    }
    try { el.dispatchEvent(new Event("input", { bubbles: true })); } catch (e) {}
    try { el.dispatchEvent(new Event("change", { bubbles: true })); } catch (e) {}
  }

  function navigateSmart(raw) {
    var q = (raw || "").trim();
    if (!q) return;
    location.href = "http://127.0.0.1:18080/go?q=" + encodeURIComponent(q);
  }

  function submitActive() {
    if (!activeInput) return;
    if (activeInput === urlInput) {
      navigateSmart(urlInput.value);
      return;
    }
    var form = activeInput.form || (activeInput.closest ? activeInput.closest("form") : null);
    hideKB();
    if (form) {
      if (form.requestSubmit) {
        try { form.requestSubmit(); return; } catch (e) {}
      }
      try { form.submit(); return; } catch (e) {}
    }
    try {
      activeInput.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", keyCode: 13, which: 13, bubbles: true }));
      activeInput.dispatchEvent(new KeyboardEvent("keyup", { key: "Enter", keyCode: 13, which: 13, bubbles: true }));
    } catch (e) {}
  }

  function renderKB() {
    while (kb.firstChild) kb.removeChild(kb.firstChild);
    var rows = numMode
      ? [
          ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
          ["@", ":", "/", "?", "&", "=", "_", "-", "+", "."],
          ["#", "%", "!", "(", ")", ",", ";", "'", "\"", "BS"],
          ["ABC", ".com", "SPACE", "HIDE", "GO"]
        ]
      : [
          ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
          ["a", "s", "d", "f", "g", "h", "j", "k", "l"],
          ["SH", "z", "x", "c", "v", "b", "n", "m", "BS"],
          ["123", ".", "/", "SPACE", "HIDE", "GO"]
        ];

    rows.forEach(function (r) {
      var rowDiv = document.createElement("div");
      rowDiv.style.cssText = "display:flex;gap:3px;margin-bottom:3px;justify-content:center;";
      r.forEach(function (k) {
        var b = document.createElement("button");
        b.type = "button";
        var label = k;
        var flex = "1";
        var bg = "#23232c";
        if (k === "SH") { label = shifted ? "^" : "sh"; flex = "1.4"; bg = shifted ? "#1a73e8" : "#181820"; }
        else if (k === "BS") { label = "<-"; flex = "1.5"; bg = "#3a2528"; }
        else if (k === "123" || k === "ABC") { flex = "1.5"; bg = "#181820"; }
        else if (k === "SPACE") { label = "espaco"; flex = "3.2"; bg = "#2c2c38"; }
        else if (k === "HIDE") { label = "v"; flex = "1.1"; bg = "#181820"; }
        else if (k === "GO") { label = "Ir"; flex = "1.6"; bg = "#1a73e8"; }
        else if (k === ".com") { flex = "1.6"; bg = "#181820"; }
        else if (!numMode && k.length === 1 && shifted) { label = k.toUpperCase(); }

        b.textContent = label;
        b.style.cssText = "flex:" + flex + ";min-width:0;height:36px;background:" + bg + ";color:#fff;border:0;border-radius:6px;font-size:14px;font-weight:600;padding:0 2px;";
        b.addEventListener("mousedown", function (e) { e.preventDefault(); });
        b.addEventListener("touchstart", function (e) { e.preventDefault(); }, { passive: false });
        var handler = function (e) {
          e.preventDefault();
          e.stopPropagation();
          if (k === "HIDE") { hideKB(); return; }
          if (k === "SH") { shifted = !shifted; renderKB(); return; }
          if (k === "123") { numMode = true; renderKB(); return; }
          if (k === "ABC") { numMode = false; renderKB(); return; }
          if (k === "GO") { submitActive(); return; }
          if (!activeInput) {
            openURLBar();
            return;
          }
          var v = activeInput.value || "";
          if (k === "BS") {
            setNativeValue(activeInput, v.slice(0, -1));
          } else if (k === "SPACE") {
            setNativeValue(activeInput, v + " ");
          } else {
            var ch = (!numMode && k.length === 1 && shifted) ? k.toUpperCase() : k;
            setNativeValue(activeInput, v + ch);
            if (shifted) { shifted = false; renderKB(); }
          }
          try { activeInput.focus(); } catch (err) {}
        };
        b.addEventListener("click", handler);
        rowDiv.appendChild(b);
      });
      kb.appendChild(rowDiv);
    });
  }

  function showKB(el) {
    if (el) activeInput = el;
    kbOpen = true;
    renderKB();
    kb.style.display = "block";
  }

  function hideKB() {
    kbOpen = false;
    kb.style.display = "none";
  }

  function openURLBar() {
    urlOpen = true;
    urlInput.value = isLocalCfg ? "" : location.href;
    urlBar.style.display = "flex";
    activeInput = urlInput;
    try { urlInput.focus(); urlInput.select(); } catch (e) {}
    showKB(urlInput);
  }

  function closeURLBar() {
    urlOpen = false;
    urlBar.style.display = "none";
    if (activeInput === urlInput) activeInput = null;
    hideKB();
  }

  urlGo.addEventListener("click", function (e) { e.preventDefault(); navigateSmart(urlInput.value); });
  urlClose.addEventListener("click", function (e) { e.preventDefault(); closeURLBar(); });
  urlInput.addEventListener("keydown", function (e) { if (e.key === "Enter") { e.preventDefault(); navigateSmart(urlInput.value); } });

  // Secondary menu row (Reload, Config/GPU toggle, Exit)
  var extraBar = document.createElement("div");
  extraBar.style.cssText = "display:none;pointer-events:auto;background:#101016;border-top:1px solid #2b2b35;padding:5px 6px;gap:6px;justify-content:center;";
  function mkBtn(lbl, bg, flex, fn) {
    var b = document.createElement("button");
    b.type = "button";
    b.textContent = lbl;
    b.style.cssText = "flex:" + flex + ";height:34px;background:" + bg + ";color:#fff;border:0;border-radius:8px;font-size:13px;font-weight:700;padding:0 6px;";
    b.addEventListener("click", function (e) { e.preventDefault(); e.stopPropagation(); fn(); });
    return b;
  }
  extraBar.appendChild(mkBtn("Recarregar", "#252530", "1", function () { location.reload(); }));
  extraBar.appendChild(mkBtn("Ajustes", "#00838f", "1", function () { location.href = "http://127.0.0.1:18080/"; }));
  extraBar.appendChild(mkBtn("Sair", "#555", "0.8", function () { location.href = "http://127.0.0.1:18080/exit"; }));

  // Primary slim bottom bar
  var nav = document.createElement("div");
  nav.style.cssText = "display:flex;pointer-events:auto;background:rgba(12,12,16,0.95);border-top:1px solid #2b2b35;padding:4px 5px;gap:4px;align-items:center;";
  nav.appendChild(mkBtn("<", "#22222b", "0.75", function () { history.back(); }));
  nav.appendChild(mkBtn("G", "#1a73e8", "0.75", function () { location.href = "https://www.google.com/"; }));
  nav.appendChild(mkBtn("URL / Busca", "#262632", "2", function () { if (urlOpen) closeURLBar(); else openURLBar(); }));
  nav.appendChild(mkBtn(isYTWatch ? "YT 360p" : "YT", "#c62828", isYTWatch ? "1.35" : "0.8", function () {
    if (isYTWatch) {
      location.href = "http://127.0.0.1:18080/play?url=" + encodeURIComponent(location.href);
    } else {
      location.href = "http://127.0.0.1:18080/yt";
    }
  }));
  nav.appendChild(mkBtn("KB", "#2e7d32", "0.8", function () {
    if (kbOpen) hideKB(); else showKB(activeInput);
  }));
  nav.appendChild(mkBtn("...", "#22222b", "0.75", function () {
    extraOpen = !extraOpen;
    extraBar.style.display = extraOpen ? "flex" : "none";
  }));

  root.appendChild(extraBar);
  root.appendChild(urlBar);
  root.appendChild(kb);
  root.appendChild(nav);
  (document.body || document.documentElement).appendChild(root);

  // Auto-open built-in keyboard whenever any text/search input receives focus or tap
  document.addEventListener("focusin", function (e) {
    if (isEditable(e.target)) {
      activeInput = e.target;
      showKB(e.target);
    }
  }, true);
  document.addEventListener("click", function (e) {
    if (e.target && e.target.closest && e.target.closest("#ai35g-ui-root")) return;
    if (isEditable(e.target)) {
      activeInput = e.target;
      showKB(e.target);
    }
  }, true);
})();
