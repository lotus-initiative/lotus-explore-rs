// Scholia bridge for the curation page.
//
// Wrapped in an IIFE on purpose. A classic <script> shares the global lexical
// scope, so a second copy of this file used to throw
// "Identifier 'CITATION_BASE_PATH' has already been declared" — a parse-time
// error, before any of the code below runs. The curation page does get two
// copies injected (measured: 4 bridge <script> tags on a direct load of
// /curation, 2 SyntaxErrors), and the redeclaration cost the page its
// best-practices score.
//
// The single-flight load cache lives on `window.__lotusCitation` rather than in
// a module-local `let`, so a second copy of this file reuses the in-flight load
// instead of starting a competing one and orphaning the first.
(function () {
  "use strict";

  const CITATION_SCRIPT_GLOBAL = "__lotusCitationJs";
  const CITATION_SCRIPT_SUFFIX = "assets/vendor/citation-js/citation.js";

  function safeSameOriginScriptSrc(candidate, fallbackSrc) {
    try {
      const resolved = new URL(candidate, window.location.href);
      if (
        (resolved.protocol === "http:" || resolved.protocol === "https:") &&
        resolved.origin === window.location.origin
      ) {
        return resolved.href;
      }
    } catch (_error) {
      // Ignore invalid URL and use fallback.
    }
    return fallbackSrc;
  }

  function safeBasePath(candidate) {
    if (typeof candidate !== "string") {
      return "/";
    }
    const trimmed = candidate.trim();
    if (
      !trimmed.startsWith("/") ||
      trimmed.startsWith("//") ||
      /[?#\\]/.test(trimmed)
    ) {
      return "/";
    }
    const rawSegments = trimmed
      .split("/")
      .filter((segment) => segment.length > 0);
    const encodedSegments = [];
    for (let i = 0; i < rawSegments.length; i += 1) {
      let decoded;
      try {
        decoded = decodeURIComponent(rawSegments[i]);
      } catch (_error) {
        return "/";
      }
      if (
        decoded === "." ||
        decoded === ".." ||
        decoded.includes("/") ||
        decoded.includes("\\")
      ) {
        return "/";
      }
      for (let j = 0; j < decoded.length; j += 1) {
        const code = decoded.charCodeAt(j);
        if (code < 0x20 || code === 0x7f) {
          return "/";
        }
      }
      encodedSegments.push(encodeURIComponent(decoded));
    }
    return encodedSegments.length > 0
      ? `/${encodedSegments.join("/")}/`
      : "/";
  }

  function citationJsSrc() {
    const baseAttr =
      document.documentElement &&
      document.documentElement.getAttribute("data-lotus-base-path");
    const base = safeBasePath(baseAttr);
    const fallback = `${base}${CITATION_SCRIPT_SUFFIX}`;
    const override = window[CITATION_SCRIPT_GLOBAL];
    if (typeof override === "string" && override.length > 0) {
      return safeSameOriginScriptSrc(override, fallback);
    }
    return fallback;
  }
  const bridge = (window.__lotusCitation = window.__lotusCitation || {});

  function loadCitationJs() {
    if (typeof globalThis.__Cite === "function") {
      return Promise.resolve(globalThis.__Cite);
    }
    if (bridge.loadPromise) {
      return bridge.loadPromise;
    }

    const SCRIPT_TIMEOUT_MS = 15000;

    bridge.loadPromise = new Promise((resolve, reject) => {
      const src = citationJsSrc();
      const existing = Array.from(document.scripts).find(
        (el) => el.getAttribute("src") === src || el.src === src,
      );
      let timer = null;
      const cleanup = () => {
        if (timer !== null) {
          clearTimeout(timer);
          timer = null;
        }
      };
      const fail = (err) => {
        cleanup();
        reject(err);
      };
      const complete = () => {
        cleanup();
        try {
          let CiteCtor = null;
          if (typeof globalThis.Cite === "function") {
            CiteCtor = globalThis.Cite;
          } else if (typeof require === "function") {
            CiteCtor = require("citation-js").Cite;
          }

          if (typeof CiteCtor === "function") {
            globalThis.__Cite = CiteCtor;
            resolve(CiteCtor);
          } else {
            reject(
              new Error(
                "citation.js loaded but did not expose a Cite constructor",
              ),
            );
          }
        } catch (_error) {
          reject(new Error("Scholia citation.js bundle failed to expose Cite"));
        }
      };

      timer = setTimeout(() => {
        fail(new Error("Timed out loading citation.js"));
      }, SCRIPT_TIMEOUT_MS);

      if (existing) {
        if (
          typeof globalThis.Cite === "function" ||
          typeof require === "function"
        ) {
          complete();
          return;
        }
        existing.addEventListener("load", complete, { once: true });
        existing.addEventListener(
          "error",
          () => fail(new Error("citation.js failed to load")),
          { once: true },
        );
        return;
      }

      const script = document.createElement("script");
      script.src = src;
      script.async = true;
      script.crossOrigin = "anonymous";
      script.addEventListener("load", complete, { once: true });
      script.addEventListener(
        "error",
        () => fail(new Error("citation.js failed to load")),
        { once: true },
      );
      document.head.appendChild(script);
    }).catch((error) => {
      bridge.loadPromise = null;
      throw error;
    });

    return bridge.loadPromise;
  }

  async function resolveCitationBridge() {
    if (typeof globalThis.__Cite === "function") {
      return globalThis.__Cite;
    }
    return await loadCitationJs();
  }

  async function fetchDoiCslJson(doi) {
    const controller =
      typeof AbortController === "function" ? new AbortController() : null;
    const timeoutId = controller
      ? setTimeout(() => controller.abort(), 15000)
      : null;
    try {
      const response = await fetch(
        `https://doi.org/${encodeURIComponent(doi)}`,
        {
          headers: {
            Accept:
              "application/vnd.citationstyles.csl+json, application/json;q=0.9",
          },
          signal: controller ? controller.signal : undefined,
        },
      );
      if (!response.ok) {
        throw new Error(`DOI metadata fetch failed: HTTP ${response.status}`);
      }
      return await response.json();
    } finally {
      if (timeoutId !== null) clearTimeout(timeoutId);
    }
  }

  bridge.quickStatements = async function quickStatements(doi) {
    const trimmed = String(doi || "").trim();
    if (!trimmed) {
      return "";
    }
    const CiteCtor = await resolveCitationBridge();
    const cslJson = await fetchDoiCslJson(trimmed);
    let cite;
    try {
      cite = new CiteCtor(cslJson);
    } catch (_ctorError) {
      cite = await CiteCtor.async(cslJson);
    }
    const output = cite.format("quickstatements");
    return typeof output === "string" ? output : "";
  };
})();
