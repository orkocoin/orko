/* Block records drawn from block hashes. Same hash, same record; no two blocks alike.
   A record is a small filed sheet: a heading, ruled lines of ink, and black redaction bars
   standing for the sealed contents. While a block is being mined its record is typed line by line.
   WH.kristal(hex) -> <svg>          (name kept from the old design; every caller uses it)
   WH.buyut(svg, g, sure, egri)      fill to g in [0,1] over `sure` seconds (0 = instant)
   WH.buyumeSur(svg, fn)             follow fn() -> g every frame (live typing while mining)
   WH.kristalKoy(kutu, svg)          swap the record shown in a box
   WH.kristalIndir(kutu, svg)        the block landed: the finished record replaces the draft
   WH.kazSaati()                     0..1, how far the current block has come (smoothed clock) */
(() => {
  "use strict";
  const NS = "http://www.w3.org/2000/svg";
  const W = 200, H = 140;

  /** mulberry32, seeded by folding the whole hash */
  const tohum = (hex) => {
    let s = 0x9e3779b9;
    const h = (hex || "").replace(/[^0-9a-f]/gi, "") || "0";
    for (let i = 0; i < h.length; i += 8) s = (Math.imul(s ^ parseInt(h.slice(i, i + 8), 16), 2654435761) + i) >>> 0;
    for (let i = 0; i < (hex || "").length; i++) s = Math.imul(s ^ hex.charCodeAt(i), 2246822519) >>> 0;
    return () => {
      s = (s + 0x6d2b79f5) | 0;
      let t = Math.imul(s ^ (s >>> 15), 1 | s);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  };
  const f = (n) => Math.round(n * 10) / 10;

  WH.kristal = (hex, { sinif = "" } = {}) => {
    const r = tohum(hex);
    const svg = document.createElementNS(NS, "svg");
    svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
    svg.setAttribute("class", ("kayit " + sinif).trim());
    svg.setAttribute("aria-hidden", "true");
    svg.dataset.hex = hex || "";
    const parca = [];
    const rect = (x, y, w, h, sinif) => {
      const e = document.createElementNS(NS, "rect");
      e.setAttribute("x", f(x)); e.setAttribute("y", f(y)); e.setAttribute("width", f(w)); e.setAttribute("height", f(h));
      e.setAttribute("class", sinif);
      svg.append(e);
      return e;
    };
    // the sheet and its heading never change; only the lines are typed
    rect(0.75, 0.75, W - 1.5, H - 1.5, "kenar");
    parca.push(rect(14, 13, 34 + r() * 30, 6, "baslik"));
    rect(14, 26, W - 28, 1.2, "cizgi");
    const satirSay = 6 + Math.floor(r() * 2);
    for (let i = 0; i < satirSay; i++) {
      const y = 36 + i * 13;
      let x = 14;
      const sag = i === satirSay - 1 ? 14 + (W - 28) * (0.35 + r() * 0.3) : W - 14;
      while (x < sag - 8) {
        const kara = r() < 0.34;
        const w = Math.min(sag - x, kara ? 18 + r() * 46 : 10 + r() * 26);
        if (w < 6) break;
        parca.push(kara ? rect(x, y - 1.5, w, 8.5, "kara") : rect(x, y + 1.5, w, 2.6, "yazi"));
        x += w + 4 + r() * 3;
      }
    }
    parca.forEach((p, i) => { p._r = i / parca.length; });
    svg._parca = parca;
    svg._g = -1;
    uygula(svg, 1);
    return svg;
  };

  /** Show the record at fill g (0..1): a piece is either typed or not, never half drawn. */
  const uygula = (svg, g) => {
    if (Math.abs(svg._g - g) < 0.0005) return;
    svg._g = g;
    for (const p of svg._parca) {
      const gor = g >= 1 || p._r < g;
      if (p._gor !== gor) { p._gor = gor; p.style.visibility = gor ? "" : "hidden"; }
    }
  };

  const EGRI = {
    linear: (t) => t,
    "cubic-bezier(.16,1,.3,1)": (t) => 1 - Math.pow(1 - t, 4),
  };
  // _kare is either an animation frame or a timer: both are cleared
  const durdur = (svg) => { cancelAnimationFrame(svg._kare); clearTimeout(svg._kare); svg._kare = 0; svg._sur = null; };

  WH.buyut = (svg, g, sure = 1, egri = "linear") => {
    if (!svg || !svg._parca) return;
    durdur(svg);
    if (!sure || WH.sakinMi()) { uygula(svg, g); return; }
    const bas = Math.max(0, svg._g), t0 = performance.now(), e = EGRI[egri] || EGRI["cubic-bezier(.16,1,.3,1)"];
    const adim = (t) => {
      const k = Math.min(1, (t - t0) / (sure * 1000));
      uygula(svg, bas + (g - bas) * e(k));
      if (k < 1 && svg.isConnected !== false) svg._kare = requestAnimationFrame(adim);
    };
    svg._kare = requestAnimationFrame(adim);
  };

  /** Follow a live value until the record leaves the page. Hidden records are not touched. */
  WH.buyumeSur = (svg, fn) => {
    if (!svg || !svg._parca) return;
    durdur(svg);
    svg._sur = fn;
    let kare = 0;
    const adim = () => {
      if (svg._sur !== fn) return;
      if (!svg.isConnected && kare++ > 2) { durdur(svg); return; }
      if (svg.getClientRects().length) uygula(svg, fn());
      // a line is typed every few seconds at most: four looks a second are plenty
      svg._kare = setTimeout(() => requestAnimationFrame(adim), 250);
    };
    svg._kare = requestAnimationFrame(adim);
  };

  WH.kristalKoy = (kutu, yeni) => {
    kutu.querySelectorAll("svg.kayit").forEach(durdur);
    kutu.replaceChildren(yeni);
  };

  /** The block landed: the draft gives way to the finished record, typed out from where it stood. */
  WH.kristalIndir = (kutu, yeni, { bas = 0.45, sure = 0.6 } = {}) => {
    kutu.querySelectorAll("svg.kayit").forEach(durdur);
    kutu.replaceChildren(yeni);
    if (WH.sakinMi()) { WH.buyut(yeni, 1, 0); return; }
    WH.buyut(yeni, bas, 0);
    yeni.classList.add("dogan");
    WH.buyut(yeni, 1, sure, "linear");
    setTimeout(() => yeni.classList.remove("dogan"), 1400);
  };

  /* ---------------- the mining clock ----------------
     Nobody knows when the next block comes; on average it takes `blok_sn`. The draft therefore
     fills fast at first and ever slower after that, and only a real block completes it. */
  let bas = 0, blokMs = 30000;
  WH.on("ozet", (o) => {
    if (!WH.canliMi(o)) { bas = 0; return; }
    blokMs = (o.blok_sn || 30) * 1000;
    const aday = performance.now() - o.dugum.son_blok_yasi * 1000;
    if (!bas || Math.abs(aday - bas) > 2500) bas = aday;
  });
  WH.on("blok", () => { bas = performance.now(); });
  WH.kazSaati = () => (bas ? 1 - Math.exp(-Math.max(0, performance.now() - bas) / blokMs) : 0);
})();
