/* Client-side OS detection and crawler-friendly locale helper for GitHub Pages.
 * Loaded synchronously in <head> (same-origin, zero external requests) so the
 * right download button and install note render without layout flash.
 * Never performs automatic redirects on / so search crawlers index every
 * canonical locale URL cleanly via hreflang and the manual language switcher. */
(function () {
  var doc = document.documentElement;

  function detectOs() {
    var uaData = navigator.userAgentData;
    if (uaData && typeof uaData.platform === "string" && uaData.platform) {
      var p = uaData.platform.toLowerCase();
      if (p === "macos" || p === "mac os") return "macos";
      if (p === "windows") return "windows";
      return "";
    }
    var ua = navigator.userAgent || "";
    var plat = navigator.platform || "";
    if (/iPhone|iPad|iPod|Android|Linux|CrOS/i.test(ua)) return "";
    if (/Macintosh|Mac OS X/i.test(ua) || /Mac/i.test(plat)) {
      if (navigator.maxTouchPoints > 1) return "";
      return "macos";
    }
    if (/Windows/i.test(ua) || /Win/i.test(plat)) return "windows";
    return "";
  }

  var os = detectOs();
  if (os) doc.dataset.os = os;

  var ROUTES = {
    fr: "./fr/",
    de: "./de/",
    es: "./es/",
    "es-MX": "./es-MX/",
    it: "./it/",
    pl: "./pl/",
    "pt-BR": "./pt-BR/",
    ru: "./ru/",
    ko: "./ko/",
    "zh-Hans": "./zh-Hans/",
    "zh-Hant": "./zh-Hant/"
  };
  var BANNER_COPY = {
    fr: ["Cette page est disponible en français.", "Voir en français", "Fermer"],
    de: ["Diese Seite ist auf Deutsch verfügbar.", "Auf Deutsch anzeigen", "Schließen"],
    es: ["Esta página está disponible en español.", "Ver en español", "Cerrar"],
    "es-MX": ["Esta página está disponible en español (Latinoamérica).", "Ver en español", "Cerrar"],
    it: ["Questa pagina è disponibile in italiano.", "Visualizza in italiano", "Chiudi"],
    pl: ["Ta strona jest dostępna po polsku.", "Zobacz po polsku", "Zamknij"],
    "pt-BR": ["Esta página está disponível em português.", "Ver em português", "Fechar"],
    ru: ["Эта страница доступна на русском языке.", "Открыть на русском", "Закрыть"],
    ko: ["이 페이지는 한국어로도 볼 수 있습니다.", "한국어로 보기", "닫기"],
    "zh-Hans": ["此页面提供简体中文版本。", "查看简体中文", "关闭"],
    "zh-Hant": ["此頁面提供繁體中文版本。", "查看繁體中文", "關閉"]
  };
  var LATAM = {
    "419": 1, ar: 1, bo: 1, cl: 1, co: 1, cr: 1, cu: 1, "do": 1, ec: 1,
    gt: 1, hn: 1, mx: 1, ni: 1, pa: 1, pe: 1, pr: 1, py: 1, sv: 1, us: 1, uy: 1, ve: 1
  };

  function readStorage(key) {
    try {
      var v = localStorage.getItem(key);
      if (v) return v;
    } catch (_) {}
    try {
      return sessionStorage.getItem(key) || "";
    } catch (_) {
      return "";
    }
  }

  function writeStorage(key, value) {
    try {
      localStorage.setItem(key, value);
      return;
    } catch (_) {}
    try {
      sessionStorage.setItem(key, value);
    } catch (_) {}
  }

  function matchLocale(tag) {
    if (!tag || typeof tag !== "string") return null;
    var parts = tag.toLowerCase().replace(/_/g, "-").split("-");
    var base = parts[0];
    if (base === "en") return "en";
    if (base === "fr" || base === "de" || base === "it" || base === "pl" || base === "ru" || base === "ko") {
      return base;
    }
    if (base === "pt") return "pt-BR";
    if (base === "es") {
      for (var i = 1; i < parts.length; i++) {
        if (LATAM[parts[i]]) return "es-MX";
      }
      return "es";
    }
    if (base === "zh") {
      for (var j = 1; j < parts.length; j++) {
        if (parts[j] === "hant" || parts[j] === "tw" || parts[j] === "hk" || parts[j] === "mo") {
          return "zh-Hant";
        }
      }
      return "zh-Hans";
    }
    return null;
  }

  function mountLocaleBanner(code) {
    var header = document.querySelector(".site-top");
    var copy = BANNER_COPY[code];
    if (!header || !copy || !header.parentNode) return;

    var aside = document.createElement("aside");
    aside.className = "lang-banner";
    aside.setAttribute("lang", code);
    aside.setAttribute("aria-label", copy[1]);

    var inner = document.createElement("div");
    inner.className = "lang-banner-inner";

    var text = document.createElement("span");
    text.textContent = copy[0];

    var actions = document.createElement("span");
    actions.className = "lang-banner-actions";

    var link = document.createElement("a");
    link.href = ROUTES[code] + (location.hash || "");
    link.setAttribute("lang", code);
    link.setAttribute("data-lang-pick", code);
    link.textContent = copy[1];

    var dismiss = document.createElement("button");
    dismiss.type = "button";
    dismiss.className = "lang-banner-close";
    dismiss.setAttribute("aria-label", copy[2]);
    dismiss.textContent = "×";
    dismiss.addEventListener("click", function () {
      writeStorage("storm_codex_lang_dismissed", "1");
      if (aside.parentNode) aside.parentNode.removeChild(aside);
    });

    actions.appendChild(link);
    actions.appendChild(dismiss);
    inner.appendChild(text);
    inner.appendChild(actions);
    aside.appendChild(inner);
    header.parentNode.insertBefore(aside, header.nextSibling);
  }

  if (
    doc.dataset.root === "1" &&
    !navigator.webdriver &&
    (location.protocol === "http:" || location.protocol === "https:")
  ) {
    var saved = readStorage("storm_codex_lang");
    var dismissed = readStorage("storm_codex_lang_dismissed");
    if (!saved && !dismissed) {
      var prefs = Array.isArray(navigator.languages) && navigator.languages.length
        ? navigator.languages
        : [navigator.language];
      for (var k = 0; k < prefs.length; k++) {
        var matched = matchLocale(prefs[k]);
        if (matched) {
          if (matched !== "en" && Object.prototype.hasOwnProperty.call(ROUTES, matched)) {
            if (document.readyState === "loading") {
              document.addEventListener("DOMContentLoaded", function () {
                mountLocaleBanner(matched);
              });
            } else {
              mountLocaleBanner(matched);
            }
          }
          break;
        }
      }
    }
  }

  document.addEventListener("click", function (event) {
    var target = event.target;
    if (!target || typeof target.closest !== "function") return;
    var link = target.closest("a[data-lang-pick]");
    if (link) {
      var code = link.getAttribute("data-lang-pick");
      if (code) writeStorage("storm_codex_lang", code);
      return;
    }
    var menu = document.querySelector(".lang-menu[open]");
    if (menu && !menu.contains(target)) menu.removeAttribute("open");
  });

  document.addEventListener("keydown", function (event) {
    if (event.key === "Escape") {
      var menu = document.querySelector(".lang-menu[open]");
      if (menu) {
        var hadFocus = menu.contains(document.activeElement);
        menu.removeAttribute("open");
        if (hadFocus) {
          var summary = menu.querySelector("summary");
          if (summary && typeof summary.focus === "function") summary.focus();
        }
      }
    }
  });
})();
