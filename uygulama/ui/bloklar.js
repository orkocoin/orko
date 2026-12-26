/* Blocks page: the record gallery. Real chain data only; every block shows the record drawn from its hash.
   While mining, the next block's record is typed line by line. */
(() => {
  "use strict";
  const { $, $$, el, binlik, cagir } = WH;

  const kutu = $("#blKristal"), yazi = $("#blYazi"), ol = $("#blLevhalar");
  let sayfa = 0, ust = 0, durum = "", svg = null, tut = 0;

  const sayfaBoyu = () => {
    const sutun = getComputedStyle(ol).gridTemplateColumns.split(" ").filter(Boolean).length || 4;
    return sutun * (matchMedia("(max-width: 900px)").matches ? 2 : 3);
  };

  const ciz = async (yeniH) => {
    const n = sayfaBoyu();
    // the "blok" event arrives a moment before the next summary: never step back to an older height
    const o = WH.ozet;
    if (o && o.yukseklik > ust) ust = o.yukseklik;
    const son = Math.max(0, ust - sayfa * n);
    let l = [];
    if (ust > 0) {
      try { l = (await cagir("bloklar", { son, adet: n })).filter((b) => b.yukseklik > 0); } catch { l = []; }
    }
    const toplamSayfa = Math.max(1, Math.ceil(ust / n));
    $("#blSayfaNo").textContent = `${sayfa + 1} / ${toplamSayfa}`;
    $("#blSayfa [data-yon='-1']").disabled = sayfa === 0;
    $("#blSayfa [data-yon='1']").disabled = sayfa >= toplamSayfa - 1;
    if (!l.length) {
      const li = el("li", "bl-bos");
      li.append(el("b", null, "The chain is empty"), el("span", null, "Start mining and the first block is recorded here."));
      ol.replaceChildren(li);
      return;
    }
    ol.replaceChildren(...l.map((b) => {
      const li = WH.levhaKarti(b);
      const p = el("p", null, WH.once(b.zaman * 1000) + " · " + WH.boyut(b.boyut));
      $(".levha-kart", li).append(p);
      if (b.yukseklik === yeniH && !WH.sakinMi()) li.classList.add("yeni");
      return li;
    }));
  };

  const kahraman = (o) => {
    $("#blYuk").textContent = binlik(o.yukseklik);
    $("#blSonraki").textContent = WH.canliMi(o) ? "~" + o.blok_sn + " s" : "paused";
    $("#blHavuz").textContent = binlik(o.havuz);
    const canli = WH.canliMi(o);
    if (canli && Date.now() > tut) {
      if (durum !== "buyuyor-" + o.yukseklik) {
        durum = "buyuyor-" + o.yukseklik;
        svg = WH.kristal("growing-" + (o.yukseklik + 1));
        WH.buyut(svg, 0, 0);
        kutu.className = "bl-kristal buyuyor";
        WH.kristalKoy(kutu, svg);
        WH.buyumeSur(svg, () => WH.kazSaati() * 0.97);
      }
      yazi.replaceChildren("Mining block ", el("b", null, "#" + binlik(o.yukseklik + 1)));
      return;
    }
    if (canli) return;
    if (o.yukseklik === 0) {
      if (durum !== "bos") {
        durum = "bos";
        svg = WH.kristal("orko-genesis");
        kutu.className = "bl-kristal hayal";
        WH.buyut(svg, 0.42, 0);
        WH.kristalKoy(kutu, svg);
        yazi.textContent = "Nothing has grown yet.";
      }
      return;
    }
    if (durum !== "son-" + o.yukseklik) {
      durum = "son-" + o.yukseklik;
      cagir("bloklar", { son: null, adet: 1 }).catch(() => []).then(([b]) => {
        if (!b || durum !== "son-" + o.yukseklik) return;
        svg = WH.kristal(b.kimlik);
        kutu.className = "bl-kristal";
        WH.kristalKoy(kutu, svg);
        yazi.replaceChildren("Block ", el("b", null, "#" + binlik(b.yukseklik)), " · the newest block");
      });
    }
  };

  WH.on("ozet", (o) => { if (WH.sekme === "bloklar" && o.acik) kahraman(o); });
  WH.on("blok", (e) => {
    if (WH.sekme !== "bloklar" || !e.blok) return;
    const b = e.blok;
    durum = "son-" + b.yukseklik;
    tut = Date.now() + 2600;
    const eskiG = svg && svg._g > 0 ? svg._g : 0.6;
    svg = WH.kristal(b.kimlik);
    kutu.className = "bl-kristal";
    WH.kristalIndir(kutu, svg, { bas: Math.min(0.6, eskiG * 0.55) });
    yazi.replaceChildren("Block ", el("b", null, "#" + binlik(b.yukseklik)), " landed");
    if (sayfa === 0) { ust = b.yukseklik; ciz(b.yukseklik); }
  });
  WH.on("sekme", (ad) => {
    if (ad !== "bloklar") return;
    sayfa = 0; durum = "";
    ust = WH.ozet ? WH.ozet.yukseklik : 0;
    if (WH.ozet) kahraman(WH.ozet);
    ciz();
  });
  $$("#blSayfa [data-yon]").forEach((b) => b.addEventListener("click", () => { sayfa = Math.max(0, sayfa + +b.dataset.yon); ciz(); }));
  ol.addEventListener("wheel", (e) => {
    if (Math.abs(e.deltaY) < 30) return;
    e.preventDefault();
    clearTimeout(ol._t);
    ol._t = setTimeout(() => {
      const s = sayfa + (e.deltaY > 0 ? 1 : -1);
      if (s >= 0 && s * sayfaBoyu() < ust) { sayfa = s; ciz(); }
    }, 40);
  }, { passive: false });
  $("#blKaz").addEventListener("click", () => WH.kazDegistir());
  let sonBoy = 0;
  new ResizeObserver(() => {
    if (WH.sekme !== "bloklar") return;
    const n = sayfaBoyu();
    if (n !== sonBoy) { sonBoy = n; ciz(); }
  }).observe(ol);
})();
