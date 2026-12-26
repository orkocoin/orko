/* Swap with bitcoin: make or use a code, then follow each swap until it completes or refunds.
   The backend does the work in the background; this sheet only shows it and takes the codes. */
(() => {
  "use strict";
  const { $, $$ } = WH;
  const lv = $("#takasLevha");
  let liste = [], yon = "satici", ag = "bitcoin", zaman = 0, sonGoruldu = new Set();

  const btcBicim = (s) => (s / 1e8).toFixed(8);
  const ADIMLAR = ["Agreed", "Bitcoin locked", "ORKO locked", "Claimed"];
  const ADIM = { teklif: 0, "btc-bekleniyor": 1, "orko-bekleniyor": 2, "orko-kilitli": 2, aliniyor: 3, tamam: 4 };
  const DURUM = {
    teklif: () => "Waiting for the other person to accept your offer.",
    "btc-bekleniyor": (t) => (t.rol === "alici" ? "Send the bitcoin to start the swap." : "Waiting for the buyer's bitcoin. Your ORKO is locked only after it confirms."),
    "orko-bekleniyor": () => "Your bitcoin is locked. Waiting for the seller to lock the ORKO.",
    "orko-kilitli": () => "Your ORKO is locked for the buyer. When they take it, your wallet claims the bitcoin.",
    aliniyor: (t) => (t.rol === "alici" ? "Taking your ORKO…" : "Claiming your bitcoin…"),
    tamam: () => "Swap complete.",
    "iade-ediliyor": (t) => (t.rol === "alici" ? "Refunding your bitcoin when its lock ends." : "Your ORKO is coming back to you."),
    iade: (t) => (t.rol === "alici" ? "Your bitcoin came back to you." : "Your ORKO came back to you."),
    iptal: () => "Cancelled. Nothing was locked.",
  };

  /* ---------------- tabs ---------------- */
  const sekme = (ad) => {
    $$("[data-tk]", lv).forEach((b) => { const s = b.dataset.tk === ad; b.setAttribute("aria-pressed", s); b.setAttribute("aria-selected", s); });
    $$("[data-tk-bolum]", lv).forEach((b) => { b.hidden = b.dataset.tkBolum !== ad; });
    if (ad === "yap") $("#tkOrko").focus();
    if (ad === "kod") $("#tkKodGir").focus();
  };
  $$("[data-tk]", lv).forEach((b) => b.addEventListener("click", () => sekme(b.dataset.tk)));
  $$("[data-tk-git]", lv).forEach((b) => b.addEventListener("click", () => sekme(b.dataset.tkGit)));

  /* ---------------- list ---------------- */
  const kopyaDugme = (metin, yazi, bildirim) => {
    const b = WH.el("button", "dugme ikincil");
    b.type = "button";
    b.append(WH.ikon("i-kopya"), WH.el("span", null, yazi));
    b.addEventListener("click", async () => {
      if (await WH.kopyala(metin, bildirim)) {
        $("use", b).setAttribute("href", "#i-tamam"); $("span", b).textContent = "Copied";
        setTimeout(() => { $("use", b).setAttribute("href", "#i-kopya"); $("span", b).textContent = yazi; }, 1800);
      }
    });
    return b;
  };
  const yol = (t) => {
    const o = WH.el("ol", "yolculuk tk-yol");
    o.setAttribute("aria-label", "Swap progress");
    const n = ADIM[t.hal];
    ADIMLAR.forEach((ad, i) => {
      const d = WH.el("li", "durak" + (n === undefined ? "" : i < n ? " gecti" : i === n ? " simdi" : ""));
      d.append(WH.el("i"), WH.el("span", null, ad));
      o.append(d);
    });
    return o;
  };
  const kart = (t) => {
    const li = WH.el("li", "tk-kart" + (t.bitti ? " bitti" : ""));
    if (!sonGoruldu.has(t.kimlik + t.hal) && sonGoruldu.size) li.classList.add("yeni");
    const ust = WH.el("div", "tk-ust");
    const s = WH.el("p", "tk-takas");
    const ver = t.rol === "satici" ? [WH.bicim(t.orko), "ORKO"] : [btcBicim(t.sat), "BTC"];
    const al = t.rol === "satici" ? [btcBicim(t.sat), "BTC"] : [WH.bicim(t.orko), "ORKO"];
    s.append("You give ", WH.el("b", null, ver[0]), ` ${ver[1]}`, WH.el("span", "ok", "→"), "get ", WH.el("b", null, al[0]), ` ${al[1]}`);
    const m = WH.el("span", "tk-meta");
    if (t.btc_ag !== "bitcoin") m.append(WH.el("span", "test", "Bitcoin testnet"), " · ");
    m.append(new Date(t.olusturma * 1000).toLocaleString("en-GB", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }));
    ust.append(s, m);
    li.append(ust);
    if (!["iade-ediliyor", "iade", "iptal"].includes(t.hal)) li.append(yol(t));
    const d = WH.el("p", "tk-durum", (DURUM[t.hal] || (() => t.hal))(t));
    d.dataset.hal = t.hal;
    li.append(d);
    if (t.not) li.append(WH.el("p", "tk-not", t.not));

    // The buyer pays the swap address from their own Bitcoin wallet.
    if (t.htlc_adresi && t.hal === "btc-bekleniyor") {
      const k = WH.el("div", "tk-kutu");
      const p = WH.el("p");
      p.append("From your Bitcoin wallet, send exactly ", WH.el("b", null, btcBicim(t.sat) + " BTC"), " to this swap address. If the swap stops, it comes back to your own Bitcoin address after about two days.");
      k.append(p, WH.el("p", "tk-kod", t.htlc_adresi));
      const e = WH.el("div", "tk-eylem");
      e.append(kopyaDugme(t.htlc_adresi, "Copy swap address", "Swap address copied"));
      k.append(e);
      li.append(k);
    }
    // The code the other person needs.
    if (t.kod) {
      const k = WH.el("div", "tk-kutu");
      k.append(WH.el("p", null, t.yapan ? "Send this offer code to the person you are trading with." : "Send this reply code back to the person who made the offer."));
      k.append(WH.el("p", "tk-kod", t.kod));
      const e = WH.el("div", "tk-eylem");
      e.append(kopyaDugme(t.kod, t.yapan ? "Copy offer code" : "Copy reply code", "Code copied"));
      k.append(e);
      if (t.yapan && t.hal === "teklif") {
        const y = WH.el("label", "alan tk-yanit");
        y.append(WH.el("span", "alan-ad", "Their reply code"));
        const g = WH.el("textarea");
        g.rows = 2; g.spellcheck = false; g.placeholder = "orkokabul1…";
        const h = WH.el("p", "hata");
        h.setAttribute("role", "alert");
        const b = WH.el("button", "dugme birincil", "Finish setting up");
        b.type = "button";
        b.addEventListener("click", async () => {
          h.textContent = ""; b.disabled = true;
          try { await WH.cagir("takas_kabul_isle", { kod: g.value.trim() }); WH.bildir("Swap set up"); yenile(); }
          catch (err) { h.textContent = WH.hataMetni(err); b.disabled = false; WH.sars(b); }
        });
        y.append(g, h, b);
        k.append(y);
      }
      li.append(k);
    }
    const e = WH.el("div", "tk-eylem");
    if (t.iptal_olur) {
      const b = WH.el("button", "dugme ikincil iptal-dugme", "Cancel swap");
      b.type = "button";
      b.addEventListener("click", async () => { b.disabled = true; try { await WH.dene("takas_iptal", { kimlik: t.kimlik }); yenile(); } catch { b.disabled = false; } });
      e.append(b);
    }
    if (t.bitti) {
      const b = WH.el("button", "bag kucuk", "Remove from list");
      b.type = "button";
      b.addEventListener("click", async () => { try { await WH.dene("takas_sil", { kimlik: t.kimlik }); yenile(); } catch {} });
      e.append(b);
    }
    if (e.childElementCount) li.append(e);
    return li;
  };
  const ciz = (v) => {
    // Don't rebuild while the user is typing a reply code inside a card.
    if (lv.contains(document.activeElement) && document.activeElement.closest(".tk-liste")) return;
    liste = v.takaslar;
    const suren = liste.filter((t) => !t.bitti).length;
    $("#tkSayi").textContent = suren ? `(${suren})` : "";
    $("#tkListe").replaceChildren(...liste.map(kart));
    $("#tkBos").hidden = liste.length > 0;
    const u = $("#tkUyari");
    u.hidden = !(v.hata && liste.some((t) => !t.bitti && t.hal !== "teklif"));
    if (!u.hidden) u.replaceChildren(WH.ikon("i-uyari"), WH.el("span", null, v.hata + " Retrying every half minute; your coins stay safe in the meantime."));
    if (document.activeElement !== $("#tkSunucu")) $("#tkSunucu").value = v.sunucu || "";
    sonGoruldu = new Set(liste.map((t) => t.kimlik + t.hal));
  };
  const yenile = async () => {
    try { ciz(await WH.cagir("takas_listesi")); }
    catch (err) { $("#tkListe").replaceChildren(WH.el("li", "tk-not", WH.hataMetni(err))); $("#tkBos").hidden = true; }
  };

  WH.takasAc = () => {
    lv.showModal();
    sekme("liste");
    yenile();
    // Look at both chains now instead of waiting for the next background round.
    WH.cagir("takas_yenile").then(yenile).catch(() => {});
    clearInterval(zaman);
    zaman = setInterval(() => { if (lv.open) yenile(); else clearInterval(zaman); }, 4000);
  };

  $("#tkSunucuKaydet").addEventListener("click", async () => {
    const i = $("#tkSunucuIpucu");
    try {
      await WH.cagir("takas_sunucu", { sunucu: $("#tkSunucu").value.trim() || null });
      WH.bildir($("#tkSunucu").value.trim() ? "Bitcoin server saved" : "Using the default Bitcoin servers");
      i.classList.remove("hata");
    } catch (err) { i.textContent = WH.hataMetni(err); i.classList.add("hata"); }
  });

  /* ---------------- make an offer ---------------- */
  const secim = (kutu, ozellik, f) => $$("button", kutu).forEach((b) => b.addEventListener("click", () => {
    $$("button", kutu).forEach((x) => x.setAttribute("aria-pressed", x === b));
    f(b.dataset[ozellik]);
  }));
  const hedefIpucu = (rol) => (rol === "satici" ? "The bitcoin you get arrives here." : "If the swap stops, your bitcoin comes back here.");
  const yapCiz = () => {
    $("#tkOrkoAd").textContent = yon === "satici" ? "You give" : "You get";
    $("#tkBtcAd").textContent = yon === "satici" ? "You get" : "You give";
    $("#tkHedefIpucu").textContent = hedefIpucu(yon);
    $("#tkHedef").placeholder = ag === "bitcoin" ? "bc1…" : "tb1…";
    const o = WH.tutarCoz($("#tkOrko").value), b = WH.tutarCoz($("#tkBtc").value);
    const oz = $("#tkOzet");
    oz.replaceChildren();
    if (o && b) {
      oz.append("1 ORKO = ", WH.el("b", null, (b / o).toFixed(8)), " BTC. ");
      oz.append(yon === "satici"
        ? "Your ORKO is locked only after the buyer's bitcoin has two confirmations, and comes back to you after about 12 hours if they never take it."
        : "You send the bitcoin first, to a swap address only the two of you can open. If the seller never locks the ORKO, it comes back to you after about two days.");
    }
  };
  secim($("#tkYon"), "yon", (v) => { yon = v; yapCiz(); });
  secim($("#tkAg"), "ag", (v) => { ag = v; yapCiz(); });
  ["#tkOrko", "#tkBtc"].forEach((s) => $(s).addEventListener("input", yapCiz));
  $("#tkYapDugme").addEventListener("click", async (e) => {
    e.preventDefault();
    const h = $("#tkYapHata"), d = $("#tkYapDugme");
    const o = WH.tutarCoz($("#tkOrko").value), b = WH.tutarCoz($("#tkBtc").value), hedef = $("#tkHedef").value.trim();
    h.textContent = !o ? "Enter the ORKO amount." : !b ? "Enter the bitcoin amount." : b < 2000 ? "The bitcoin amount is too small to cover its fees." : !hedef ? "Enter your Bitcoin address." : "";
    if (h.textContent) { WH.sars(d); return; }
    d.disabled = true; d.classList.add("calisiyor"); $(".etiket", d).textContent = "Creating…";
    try {
      await WH.cagir("takas_teklif", { rol: yon, orko: o, sat: b, btcAg: ag, btcHedef: hedef });
      ["#tkOrko", "#tkBtc"].forEach((s) => { $(s).value = ""; });
      yapCiz();
      sekme("liste");
      await yenile();
    } catch (err) { h.textContent = WH.hataMetni(err); WH.sars(d); }
    d.disabled = false; d.classList.remove("calisiyor"); $(".etiket", d).textContent = "Create the offer code";
  });

  /* ---------------- use a code ---------------- */
  let kodTur = null, kodSira = 0;
  const kodCiz = async () => {
    const k = $("#tkKodGir").value.trim().toLowerCase(), dur = $("#tkKodDurum"), dg = $("#tkKodDugme");
    $("#tkKodHata").textContent = "";
    $("#tkKabul").hidden = true; dg.disabled = true; kodTur = null; dur.replaceChildren(); dur.className = "adres-durum";
    if (!k) return;
    const sira = ++kodSira;
    if (k.startsWith("orkokabul1")) {
      kodTur = "kabul"; dg.disabled = false; $(".etiket", dg).textContent = "Finish setting up";
      dur.append("A reply to one of your offers.");
      return;
    }
    if (!k.startsWith("orkoteklif1")) { dur.classList.add("kotu"); dur.append(WH.ikon("i-uyari"), "This is not an Orko swap code."); return; }
    try {
      const t = await WH.cagir("takas_teklif_oku", { kod: k });
      if (sira !== kodSira) return;
      kodTur = "teklif"; dg.disabled = false; $(".etiket", dg).textContent = "Accept and get your reply code";
      dur.classList.add("iyi"); dur.append(WH.ikon("i-tamam"), "A valid offer.");
      const oz = $("#tkKabulOzet");
      oz.replaceChildren();
      const [ver, al] = t.rol === "satici" ? [[WH.bicim(t.orko), "ORKO"], [btcBicim(t.sat), "BTC"]] : [[btcBicim(t.sat), "BTC"], [WH.bicim(t.orko), "ORKO"]];
      oz.append("You give ", WH.el("b", null, ver[0]), ` ${ver[1]} and get `, WH.el("b", null, al[0]), ` ${al[1]}`, t.btc_ag === "bitcoin" ? "." : " (Bitcoin testnet).");
      $("#tkKabulIpucu").textContent = hedefIpucu(t.rol);
      $("#tkKabulHedef").placeholder = t.btc_ag === "bitcoin" ? "bc1…" : "tb1…";
      $("#tkKabul").hidden = false;
    } catch (err) {
      if (sira !== kodSira) return;
      dur.classList.add("kotu"); dur.append(WH.ikon("i-uyari"), WH.hataMetni(err));
    }
  };
  $("#tkKodGir").addEventListener("input", kodCiz);
  $("#tkKodDugme").addEventListener("click", async (e) => {
    e.preventDefault();
    const h = $("#tkKodHata"), d = $("#tkKodDugme"), kod = $("#tkKodGir").value.trim(), et = $(".etiket", d).textContent;
    if (kodTur === "teklif" && !$("#tkKabulHedef").value.trim()) { h.textContent = "Enter your Bitcoin address."; WH.sars(d); return; }
    d.disabled = true; d.classList.add("calisiyor"); $(".etiket", d).textContent = "Working…";
    try {
      if (kodTur === "teklif") await WH.cagir("takas_kabul", { kod, btcHedef: $("#tkKabulHedef").value.trim() });
      else await WH.cagir("takas_kabul_isle", { kod });
      $("#tkKodGir").value = ""; $("#tkKabulHedef").value = "";
      await kodCiz();
      sekme("liste");
      await yenile();
    } catch (err) { h.textContent = WH.hataMetni(err); WH.sars(d); d.disabled = false; }
    d.classList.remove("calisiyor"); $(".etiket", d).textContent = et;
  });

  lv.addEventListener("close", () => clearInterval(zaman));
  yapCiz();
})();
