/* Client-side OS detection and first-visit locale routing for GitHub Pages.
 * Loaded synchronously in <head> (same-origin, zero external requests) so the
 * right download button and install note render without layout flash. */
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
  var LATAM = {
    "419": 1, ar: 1, bo: 1, cl: 1, co: 1, cr: 1, cu: 1, "do": 1, ec: 1,
    gt: 1, hn: 1, mx: 1, ni: 1, pa: 1, pe: 1, pr: 1, py: 1, sv: 1, us: 1, uy: 1, ve: 1
  };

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

  if (doc.dataset.root === "1" && (location.protocol === "http:" || location.protocol === "https:")) {
    var saved = "";
    try {
      saved = localStorage.getItem("storm_codex_lang") || "";
    } catch (_) {
      saved = "";
    }
    if (!saved) {
      try {
        saved = sessionStorage.getItem("storm_codex_lang") || "";
      } catch (_) {
        saved = "";
      }
    }
    if (!saved && /(?:^|[?&])lang=en(?:&|$)/.test(location.search || "")) {
      saved = "en";
    }
    if (!saved) {
      var prefs = Array.isArray(navigator.languages) && navigator.languages.length
        ? navigator.languages
        : [navigator.language];
      for (var k = 0; k < prefs.length; k++) {
        var matched = matchLocale(prefs[k]);
        if (matched) {
          if (matched !== "en" && Object.prototype.hasOwnProperty.call(ROUTES, matched)) {
            location.replace(ROUTES[matched] + (location.hash || ""));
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
      if (code) {
        var persisted = false;
        try {
          localStorage.setItem("storm_codex_lang", code);
          persisted = true;
        } catch (_) {}
        if (!persisted) {
          try {
            sessionStorage.setItem("storm_codex_lang", code);
            persisted = true;
          } catch (_) {}
        }
        if (!persisted && code === "en") {
          var href = link.getAttribute("href");
          if (href && href.indexOf("lang=en") === -1) {
            var parts = href.split("#");
            var sep = parts[0].indexOf("?") === -1 ? "?" : "&";
            link.setAttribute("href", parts[0] + sep + "lang=en" + (parts[1] ? "#" + parts[1] : ""));
          }
        }
      }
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
