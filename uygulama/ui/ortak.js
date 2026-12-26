/* Shared helpers for every page: backend calls, one event bus, formatting, small DOM tools. */
(() => {
  "use strict";
  const T = window.__TAURI__;
  const BIRIM = 100000000;
  const dinleyiciler = {};

  const WH = {
    BIRIM,
    /** confirmations after which no node takes a block back */
    get KESIN() { return (WH.ozet && WH.ozet.kesin) || 121; },
    /** are blocks being made right now: by us, or by the nodes we are connected to */
    canliMi: (o) => !!o && o.dugum.hazir && (o.madencilik || o.dugum.giden + o.dugum.gelen > 0),
    cagir: (komut, arg) => T.core.invoke(komut, arg),
    $: (s, k = document) => k.querySelector(s),
    $$: (s, k = document) => [...k.querySelectorAll(s)],

    /* event bus: "ozet" each second, "olay" for feed events, "blok" for each new block, "sekme" on tab change */
    on(ad, f) { (dinleyiciler[ad] ||= []).push(f); },
    yay(ad, veri) { (dinleyiciler[ad] || []).forEach((f) => { try { f(veri); } catch (e) { console.error(e); } }); },

    ozet: null,
    bilgi: null,
    sekme: "cuzdan",
    /** run a command from a button; a failure becomes a toast */
    dene: (komut, arg) => WH.cagir(komut, arg).catch((e) => { WH.bildir(WH.hataMetni(e), "i-uyari"); throw e; }),

    tercih: {
      gizle: localStorage.getItem("wh.gizle") === "1",
      sakin: localStorage.getItem("wh.sakin") === null
        ? matchMedia("(prefers-reduced-motion: reduce)").matches
        : localStorage.getItem("wh.sakin") === "1",
      kazOtomatik: localStorage.getItem("wh.kazOtomatik") === "1",
      cekirdek: Number(localStorage.getItem("wh.cekirdek")) || 0,
    },
    sakinMi: () => WH.tercih.sakin || matchMedia("(prefers-reduced-motion: reduce)").matches,

    /* formatting (English) */
    binlik: (n) => n.toLocaleString("en-US"),
    bicim(b) {
      const tam = Math.floor(b / BIRIM);
      let kes = String(b % BIRIM).padStart(8, "0");
      while (kes.length > 2 && kes.endsWith("0")) kes = kes.slice(0, -1);
      return WH.binlik(tam) + "." + kes;
    },
    kisaBicim(b) {
      const v = b / BIRIM;
      if (v >= 1e6) return (v / 1e6).toFixed(2) + "M";
      if (v >= 1e4) return (v / 1e3).toFixed(1) + "k";
      return v.toLocaleString("en-US", { maximumFractionDigits: 2 });
    },
    tutarCoz(s) {
      s = s.trim().replace(/\s/g, "");
      s = s.includes(".") ? s.replace(/,/g, "") : s.replace(/,/g, ".");
      if (!/^\d*(\.\d{0,8})?$/.test(s) || s === "" || s === ".") return null;
      const [tam, kes = ""] = s.split(".");
      return Number(tam || 0) * BIRIM + Number((kes + "00000000").slice(0, 8));
    },
    boyut(b) {
      if (b < 1024) return b + " B";
      if (b < 1024 * 1024) return (b / 1024).toFixed(1) + " KB";
      if (b < 1024 ** 3) return (b / 1024 / 1024).toFixed(1) + " MB";
      return (b / 1024 ** 3).toFixed(1) + " GB";
    },
    once(t) {
      const s = Math.round((Date.now() - t) / 1000);
      if (s < 45) return "now";
      if (s < 3600) return Math.max(1, Math.round(s / 60)) + " min ago";
      if (s < 86400) return Math.round(s / 3600) + " h ago";
      return Math.round(s / 86400) + " d ago";
    },
    sure(sn) {
      if (sn < 60) return sn + " s";
      if (sn < 3600) return Math.floor(sn / 60) + " min " + (sn % 60) + " s";
      return Math.floor(sn / 3600) + " h " + Math.floor((sn % 3600) / 60) + " min";
    },
    /** a rough duration in words: "40 seconds", "12 minutes", "3 hours", "5 days" */
    uzunSure(sn) {
      const b = (n, t) => `${n} ${t}${n === 1 ? "" : "s"}`;
      if (sn < 90) return b(Math.max(1, Math.round(sn)), "second");
      if (sn < 5400) return b(Math.round(sn / 60), "minute");
      if (sn < 129600) return b(Math.round(sn / 3600), "hour");
      if (sn < 86400 * 400) return b(Math.round(sn / 86400), "day");
      return "over a year";
    },
    kisaHex: (h, bas = 8, son = 6) => (h && h.length > bas + son + 1 ? h.slice(0, bas) + "…" + h.slice(-son) : h || ""),
    bayt: (s) => new TextEncoder().encode(s).length,

    /* DOM */
    el(etiket, sinif, yazi) {
      const e = document.createElement(etiket);
      if (sinif) e.className = sinif;
      if (yazi != null) e.textContent = yazi;
      return e;
    },
    ikon(ad, sinif = "ik") {
      const ns = "http://www.w3.org/2000/svg";
      const s = document.createElementNS(ns, "svg");
      s.setAttribute("class", sinif);
      s.setAttribute("aria-hidden", "true");
      const u = document.createElementNS(ns, "use");
      u.setAttribute("href", "#" + ad);
      s.append(u);
      return s;
    },
    /** A definition list row: dt + dd (dd may be text or a node). */
    satir(dl, ad, deger, sinif) {
      const d = WH.el("div");
      const dd = WH.el("dd", sinif);
      if (deger instanceof Node) dd.append(deger); else dd.textContent = deger;
      d.append(WH.el("dt", null, ad), dd);
      dl.append(d);
      return dd;
    },
    sars(e) { e.classList.remove("sars"); void e.offsetWidth; e.classList.add("sars"); },
    canlan(e, sinif) { e.classList.remove(sinif); void e.offsetWidth; e.classList.add(sinif); },
    bildir(yazi, ik = "i-tamam") {
      WH.$$(".bildirim").forEach((b) => b.remove());
      const b = WH.el("div", "bildirim");
      b.setAttribute("role", "status");
      b.append(WH.ikon(ik), WH.el("span", null, yazi));
      document.body.append(b);
      setTimeout(() => b.remove(), Math.max(2500, yazi.length * 65));
    },
    hataMetni: (e) => (typeof e === "string" ? e : (e && e.message) || "Something went wrong."),
    async kopyala(metin, mesaj = "Copied") {
      try { await navigator.clipboard.writeText(metin); WH.bildir(mesaj); return true; }
      catch { WH.bildir("Could not copy. Select it by hand.", "i-uyari"); return false; }
    },
    /** A copyable hex value: short form, full value in title, click copies. */
    hexDugme(hex, bas = 10, son = 8) {
      const b = WH.el("button", "bag hex-bag", WH.kisaHex(hex, bas, son));
      b.type = "button"; b.title = hex;
      b.style.fontFamily = "var(--rakam)"; b.style.fontSize = "12.5px";
      b.addEventListener("click", () => WH.kopyala(hex, "Copied to clipboard"));
      return b;
    },
  };

  /* one Tauri listener per channel, fanned out over the bus */
  T.event.listen("ozet", (e) => { WH.ozet = e.payload; WH.yay("ozet", e.payload); });
  T.event.listen("olay", (e) => {
    WH.yay("olay", e.payload);
    if (e.payload.tur === "blok") WH.yay("blok", e.payload);
  });

  window.WH = WH;
})();
