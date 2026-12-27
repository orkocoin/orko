/* Orko wallet shell: window bar, rail and tabs, gate screens, home (privacy band, balance,
   recent activity), activity feed (paged), dialogs. */
(() => {
  "use strict";
  const { $, $$, el, ikon, bicim, binlik, cagir } = WH;
  const T = window.__TAURI__;
  const rastgeleHex = () => Array.from({ length: 64 }, () => "0123456789abcdef"[Math.floor(Math.random() * 16)]).join("");

  if (/Android|iPhone|iPad/i.test(navigator.userAgent)) document.body.classList.add("mobil");
  document.body.classList.toggle("sakin", WH.tercih.sakin);

  /* ---------------- window controls (frameless window) ---------------- */
  const pencere = T.window && T.window.getCurrentWindow ? T.window.getCurrentWindow() : null;
  if (!pencere) document.body.classList.add("mobil");
  else {
    $("#pKucult").addEventListener("click", () => pencere.minimize());
    $("#pBuyut").addEventListener("click", () => pencere.toggleMaximize());
    $("#pKapat").addEventListener("click", () => pencere.close());
    const buyukMu = async () => {
      const b = await pencere.isMaximized();
      $("#pBuyut use").setAttribute("href", b ? "#i-onar" : "#i-buyut");
      $("#pBuyut").setAttribute("aria-label", b ? "Restore" : "Maximize");
    };
    addEventListener("resize", buyukMu); buyukMu();
  }

  /* ---------------- tabs (rail on desktop, bottom bar on phones) ---------------- */
  const SEKMELER = ["cuzdan", "akis", "bloklar", "gezgin", "dugum"];
  let akisRozet = 0;
  const rozetYaz = () => { const r = $("#akisRozet"); r.hidden = !akisRozet; r.textContent = akisRozet > 9 ? "9+" : String(akisRozet); };
  const sekmeAc = (ad) => {
    if (!SEKMELER.includes(ad)) return;
    if ($("#islemLevha").open) $("#islemLevha").close();
    WH.sekme = ad;
    document.body.dataset.sekme = ad;
    $$(".sayfa").forEach((s) => s.classList.toggle("aktif", s.dataset.sayfa === ad));
    $$(".ray-nav [data-sekme], .alt-sekmeler [data-sekme]").forEach((b) => (b.dataset.sekme === ad ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current")));
    if (ad === "akis") { akisRozet = 0; rozetYaz(); requestAnimationFrame(sayfala); }
    WH.yay("sekme", ad);
  };
  WH.git = sekmeAc;
  addEventListener("keydown", (e) => {
    if (e.key === "Escape" && $("#islemLevha").open && !$("dialog[open]:modal")) { e.preventDefault(); $("#islemLevha").close(); }
  });
  WH.blokAc = (h, islem) => { sekmeAc("gezgin"); WH.yay("blokAc", { h, islem }); };
  $$("[data-sekme]").forEach((b) => { if (b.tagName === "BUTTON") b.addEventListener("click", () => sekmeAc(b.dataset.sekme)); });
  addEventListener("keydown", (e) => {
    if (document.body.dataset.ekran !== "cuzdan" || !(e.ctrlKey || e.metaKey)) return;
    const i = Number(e.key) - 1;
    if (i >= 0 && i < SEKMELER.length) { e.preventDefault(); sekmeAc(SEKMELER[i]); }
  });

  /* ======================= GATE ======================= */
  let kurulacak = "", parolaGeri = "karsilama";
  const kapiAna = () => (WH.bilgi && WH.bilgi.kasa_var ? "ac" : "karsilama");
  const kapiKristali = (kutu) => {
    const k = WH.kristal(rastgeleHex());
    kutu.replaceChildren(k);
    if (WH.sakinMi()) return;
    WH.buyut(k, 0, 0);
    requestAnimationFrame(() => requestAnimationFrame(() => WH.buyut(k, 1, 2.6, "cubic-bezier(.16,1,.3,1)")));
  };
  const git = (ad) => {
    if (ad === "kapi") ad = kapiAna();
    document.body.dataset.ekran = "kapi";
    $$(".kapi-ekran").forEach((s) => s.classList.toggle("aktif", s.dataset.ad === ad));
    $$(".test-agi").forEach((b) => (b.hidden = !!(WH.bilgi && WH.bilgi.test_aginda)));
    if (ad === "karsilama") { kapiKristali($("#kapiKristal")); $("#oncekiAg").hidden = !(WH.bilgi && WH.bilgi.onceki_var); }
    if (ad === "ac") kapiKristali($("#acKristal"));
    const ilk = $(`.kapi-ekran[data-ad="${ad}"] input, .kapi-ekran[data-ad="${ad}"] textarea`);
    if (ilk && matchMedia("(min-width: 640px)").matches) setTimeout(() => ilk.focus(), 60);
  };
  $$("[data-git]").forEach((b) => b.addEventListener("click", async () => {
    const ad = b.dataset.git;
    if (ad === "yeni") await yeniHazirla();
    if (ad === "geriyukle") { $("#geriKelimeler").value = ""; geriDenetle(); $(`[data-ad="geriyukle"] .geri`).dataset.git = "kapi"; }
    if (ad === "katil") { $("#katilKod").value = ""; $("#katilHata").textContent = ""; }
    if (ad === "yeniag") $("#yeniAgHata").textContent = "";
    git(ad);
  }));

  const yeniHazirla = async () => {
    kurulacak = await cagir("yeni_kelimeler");
    // every word starts under a bar; "Show the words" lifts them one by one
    $("#kelimeler").replaceChildren(...kurulacak.split(" ").map((k) => { const li = el("li"); li.append(el("span", "kr kara kara-anlik", k)); return li; }));
    $("#kelimeOrtu").classList.remove("acik");
    $("#kelimeGoster").hidden = false;
    $("#kelimeYazdim").disabled = true;
  };
  $("#kelimeGoster").addEventListener("click", () => {
    $("#kelimeOrtu").classList.add("acik");
    $$("#kelimeler .kr").forEach((w, i) => setTimeout(() => w.classList.remove("kara"), WH.sakinMi() ? 0 : i * 45));
    $("#kelimeGoster").hidden = true;
    setTimeout(() => { $("#kelimeYazdim").disabled = false; $("#kelimeYazdim").focus(); }, WH.sakinMi() ? 0 : 1300);
  });
  $("#kelimeYazdim").addEventListener("click", () => {
    const sec = new Set();
    while (sec.size < 3) sec.add(Math.floor(Math.random() * 24));
    $("#dogrulaForm").replaceChildren(...[...sec].sort((a, b) => a - b).map((i) => {
      const l = el("label", "alan");
      const g = el("input");
      g.dataset.i = i; g.autocapitalize = "off"; g.spellcheck = false; g.required = true;
      l.append(el("span", "alan-ad", `Word #${i + 1}`), g);
      return l;
    }));
    $("#dogrulaHata").textContent = "";
    git("dogrula");
  });
  $("#dogrulaForm").addEventListener("submit", (e) => {
    e.preventDefault();
    const kel = kurulacak.split(" ");
    const yanlis = $$("#dogrulaForm input").filter((g) => g.value.trim().toLowerCase() !== kel[+g.dataset.i]);
    if (yanlis.length) {
      $("#dogrulaHata").textContent = `Word ${yanlis.map((g) => "#" + (+g.dataset.i + 1)).join(", ")} does not match. Check your paper again.`;
      WH.sars($("#dogrulaForm")); yanlis[0].focus();
      return;
    }
    parolaGeri = "yeni"; parolaHazirla(); git("parola");
  });

  const kelimeAyir = (s) => s.toLowerCase().split(/\s+/).filter(Boolean);
  let geriSira = 0;
  const geriDenetle = async () => {
    const k = kelimeAyir($("#geriKelimeler").value), sira = ++geriSira;
    const sayac = $("#kelimeSayac");
    sayac.textContent = `${k.length} / 24`;
    sayac.classList.toggle("tamam", k.length === 24);
    $("#geriDevam").disabled = true; $("#geriHata").textContent = "";
    if (k.length === 24) {
      const iyi = await cagir("kelimeler_gecerli", { kelimeler: k.join(" ") });
      if (sira !== geriSira) return;
      $("#geriDevam").disabled = !iyi;
      if (!iyi) $("#geriHata").textContent = "One of the words is misspelled or out of order.";
    } else if (k.length > 24) $("#geriHata").textContent = "That is more than 24 words.";
  };
  $("#geriKelimeler").addEventListener("input", geriDenetle);
  $("#geriDevam").addEventListener("click", () => {
    kurulacak = kelimeAyir($("#geriKelimeler").value).join(" ");
    parolaGeri = "geriyukle"; parolaHazirla(); git("parola");
  });

  const parolaHazirla = () => { $("#parola1").value = ""; $("#parola2").value = ""; $("#parolaHata").textContent = ""; gucGoster(); };
  const gucGoster = () => {
    const p = $("#parola1").value, g = $("#parolaGuc");
    const cesit = [/[a-z]/, /[A-Z]/, /\d/, /[^\w]/].filter((r) => r.test(p)).length;
    const d = !p ? 0 : p.length < 8 ? 1 : p.length >= 14 && cesit >= 3 ? 4 : p.length >= 10 && cesit >= 2 ? 3 : 2;
    g.dataset.d = d;
    $("span", g).textContent = ["", "Too short", "Fair", "Good", "Strong"][d];
  };
  $("#parola1").addEventListener("input", gucGoster);
  $("#parolaGeri").addEventListener("click", () => git(parolaGeri));
  $("#parolaForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const p1 = $("#parola1").value, p2 = $("#parola2").value, h = $("#parolaHata");
    if ([...p1].length < 8) { h.textContent = "Password must be at least 8 characters."; WH.sars(e.target); return; }
    if (p1 !== p2) { h.textContent = "The two passwords are different."; WH.sars(e.target); return; }
    const d = $("#parolaKur");
    d.classList.add("calisiyor"); d.disabled = true; d.textContent = "Locking the vault…";
    try {
      await cagir("cuzdan_kur", { kelimeler: kurulacak, parola: p1 });
      WH.bilgi.kasa_var = true;
      $("#parola1").value = ""; $("#parola2").value = "";
      kurulacak = ""; $("#kelimeler").replaceChildren();
      await cuzdanaGir(true);
    } catch (err) { h.textContent = WH.hataMetni(err); WH.sars(e.target); }
    finally { d.classList.remove("calisiyor"); d.disabled = false; d.textContent = "Create wallet"; }
  });

  $("#acForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const d = $("#acDugme"), h = $("#acHata");
    d.classList.add("calisiyor"); d.disabled = true; d.textContent = "Unlocking…"; h.textContent = "";
    try {
      await cagir("cuzdan_ac", { parola: $("#acParola").value });
      $("#acParola").value = "";
      await cuzdanaGir(false);
    } catch (err) { h.textContent = WH.hataMetni(err); WH.sars(e.target); $("#acParola").select(); }
    finally { d.classList.remove("calisiyor"); d.disabled = false; d.textContent = "Unlock"; }
  });

  /* ======================= WALLET ======================= */
  let gosterilen = 0, oncekiOzet = null, adresBilgi = null, kapaliSay = 0, ipucuSirasi = 0, ipucuZamanlayici = 0;
  const toplam = (o) => o.harcanabilir + o.olgunlasan + o.kilitli;

  const cuzdanaGir = async (ilkKez) => {
    document.body.dataset.ekran = "cuzdan";
    sekmeAc("cuzdan");
    gizliAyarla(WH.tercih.gizle);
    akisTemizle();
    akisRozet = 0; rozetYaz();
    adresBilgi = null;
    const o = await cagir("ozet");
    WH.ozet = o; oncekiOzet = null;
    gosterilen = toplam(o); bakiyeYaz(gosterilen);
    gbImza = ""; evImza = "";
    kapaliSay = 0;
    ozetGuncelle(o);
    kart({ anahtar: "kalkan", tur: "kalkan", ik: "i-kalkan", tikla: kalkanAc,
      baslik: ilkKez ? "Your wallet is ready" : "Private by default",
      aciklama: "Amounts, senders and receivers never touch the chain. Tap for details." }, { sessiz: true, sona: !ilkKez });
    if (!o.hareketler.length) bosGoster();
    if (WH.tercih.kazOtomatik && !o.madencilik) cagir("madencilik", { acik: true }).catch(() => {});
    clearTimeout(ipucuZamanlayici);
    ipucuZamanlayici = setTimeout(ipucuVer, 20000);
    requestAnimationFrame(sayfala);
    bostaSor();
  };

  const bakiyeYaz = (b) => {
    $("#bakiyeTam").textContent = binlik(Math.floor(b / WH.BIRIM));
    $("#bakiyeKesir").textContent = "." + String(Math.floor((b % WH.BIRIM) / 10000)).padStart(4, "0");
  };
  let sayacKare = 0;
  const bakiyeSay = (hedef) => {
    cancelAnimationFrame(sayacKare);
    const bas = gosterilen, t0 = performance.now(), sure = WH.sakinMi() ? 0 : 1100;
    const adim = (t) => {
      const k = sure ? Math.min(1, (t - t0) / sure) : 1, e = 1 - Math.pow(2, -10 * k);
      gosterilen = Math.round(bas + (hedef - bas) * (k === 1 ? 1 : e));
      bakiyeYaz(gosterilen);
      if (k < 1) sayacKare = requestAnimationFrame(adim);
    };
    sayacKare = requestAnimationFrame(adim);
  };
  const gizliAyarla = (g) => {
    document.body.classList.toggle("gizli", g);
    $("#bakiye").setAttribute("aria-pressed", String(g));
    $("#bakiye use").setAttribute("href", g ? "#i-goz-yok" : "#i-goz");
    $("#gizleTel").setAttribute("aria-pressed", String(g));
    $("#gizleTel use").setAttribute("href", g ? "#i-goz-yok" : "#i-goz");
  };
  $("#bakiye").addEventListener("click", () => gizliAyarla(!document.body.classList.contains("gizli")));
  $("#gizleTel").addEventListener("click", () => gizliAyarla(!document.body.classList.contains("gizli")));
  document.addEventListener("visibilitychange", () => { if (document.hidden && WH.tercih.gizle) gizliAyarla(true); });

  /* ---------------- block record card (Blocks page) ---------------- */
  const levhaKarti = (b) => {
    const li = el("li");
    const d = el("button", "levha-kart" + (b.benim_islemler.length ? " sen" : ""));
    d.type = "button";
    d.setAttribute("aria-label", `Block ${b.yukseklik}`);
    const p = el("p");
    p.append(el("b", null, "#" + binlik(b.yukseklik)),
      el("span", null, b.benim_islemler.length ? "your payment" : b.islem_sayisi ? `${b.islem_sayisi} payment${b.islem_sayisi > 1 ? "s" : ""}` : b.benim ? "found by you" : "reward only"));
    d.append(WH.kristal(b.kimlik), p);
    d.addEventListener("click", () => WH.blokAc(b.yukseklik));
    li.append(d);
    return li;
  };
  WH.levhaKarti = levhaKarti;

  /* ---------------- privacy band: the first thing on Home ---------------- */
  let gbImza = "", gbHareket = null;
  const genislik = (id, i, az, cok) => {
    const n = id ? parseInt(id.slice(i * 2, i * 2 + 2), 16) / 255 : 0.5;
    return Math.round(az + (cok - az) * n) + "%";
  };
  const gbCiz = (o) => {
    const d = o.dugum, n = d.giden + d.gelen;
    const [hal, baslik, yazi] = d.cevrimdisi
      ? ["kapali", "You are offline.", "Nothing leaves this computer. Your balance may be out of date."]
      : o.uyari.tor ? ["bekliyor", "Tor is restarting.", "Nothing is sent until the private connection is back."]
      : !d.hazir ? ["bekliyor", n ? "Private, catching up." : "Private, looking for nodes.",
        "Every connection goes through Tor. " + (n ? `Reading blocks from ${n} node${n === 1 ? "" : "s"}.` : "Searching for other nodes.")]
      : ["acik", "You are private.", "Every connection goes through Tor. " + (n ? `${n} node${n === 1 ? "" : "s"} connected.` : "Nothing leaves this computer in the open.")];
    const h = o.hareketler.find((x) => (x.tur === "giden" || x.tur === "gelen") && x.id) || null;
    const imza = [hal, baslik, yazi, h && h.id, h && h.tur].join("|");
    gbHareket = h;
    if (imza === gbImza) return;
    gbImza = imza;
    const band = $("#gizlilikBand");
    band.dataset.hal = hal;
    $("#gbBaslik").textContent = baslik;
    $("#gbYazi").textContent = yazi;
    $("#gbFisBaslik").textContent = !h ? "What the network will see of a payment"
      : h.tur === "giden" ? "What the network saw of your last payment" : "What the network saw of the last payment to you";
    $$("#gbFis .r").forEach((r, i) => r.style.setProperty("--w", genislik(h && h.id, i, i < 2 ? 48 : 22, i < 2 ? 82 : 40)));
  };
  $("#gbAyrinti").addEventListener("click", () => kalkanAc());
  $("#gbFis").addEventListener("click", () => (gbHareket ? WH.islemAc(gbHareket.id, gbHareket.yukseklik) : kalkanAc()));

  /* ---------------- recent activity on Home: the newest five, each led by its state rule ---------------- */
  /** solid: settled. dashed: waiting. dotted: maturing reward. struck: cancelled or gone. red dashed: at risk */
  const halCizgi = (h) => {
    if (h.tur === "odul") return h.durum === "hazir" ? "kesin" : "olgun";
    if (["iptal", "baska", "dustu"].includes(h.durum)) return "iptal";
    if (h.durum === "tehlikede") return "tehlike";
    if (["odendi", "guvenli", "kesin"].includes(h.durum) || (h.tur === "kendine" && h.onay > 0)) return "kesin";
    return "bekliyor";
  };
  WH.halCizgi = halCizgi;
  let evImza = "";
  const evSatir = (h, o) => {
    const li = el("li", "ev-satir"), b = el("button", "ev-ic");
    b.type = "button";
    let baslik, alt, tutar = "", tikla = null, iptalEdilir = false, hal;
    if (h.plan) {
      const p = o.plan;
      baslik = "Preparing your payment"; hal = "bekliyor";
      alt = `To ${WH.kisaHex(p.adres, 10, 6)}. Small coins are combined first.`;
      tutar = "−" + bicim(p.tutar); tikla = () => sekmeAc("akis");
    } else if (h.tur === "odul") {
      const hazir = h.durum === "hazir", kalan = Math.max(1, o.olgunluk - (h.onay - 1));
      baslik = hazir ? "Block reward, spendable" : `You found block #${binlik(h.yukseklik)}`;
      alt = hazir ? `Block #${binlik(h.yukseklik)}. Ready to send.` : `Spendable in ${kalan} block${kalan === 1 ? "" : "s"}.`;
      tutar = "+" + bicim(h.tutar); tikla = () => WH.blokAc(h.yukseklik);
    } else if (h.tur === "kendine") {
      baslik = h.onay > 0 ? "Small coins combined" : "Combining small coins";
      alt = "Your wallet tidied up its own coins.";
      tikla = h.id ? () => WH.islemAc(h.id, h.yukseklik) : null;
    } else {
      const [bs, y] = HAL[h.tur][h.durum](h);
      baslik = bs; alt = (h.not_metni ? `“${h.not_metni}” · ` : "") + y;
      tutar = (h.tur === "gelen" ? "+" : "−") + bicim(h.tutar);
      tikla = h.id && h.durum !== "dustu" ? () => WH.islemAc(h.id, h.yukseklik) : null;
      iptalEdilir = ["bekliyor", "ucret_artti", "kaynak_yok"].includes(h.durum) && h.no != null;
    }
    li.dataset.hal = hal || halCizgi(h);
    const metin = el("span", "ev-metin");
    metin.append(el("span", "ev-baslik", baslik), el("small", null, alt));
    const sag = iptalEdilir ? el("span", "ev-iptal", "Cancel…") : el("span", "ev-zaman", h.zaman ? WH.once(h.zaman * 1000) : "waiting");
    b.append(el("i", "ev-cizgi"), metin, el("b", "ev-tutar tutar kr", tutar), sag);
    if (tikla) b.addEventListener("click", tikla); else b.disabled = true;
    li.append(b);
    return li;
  };
  const evCiz = (o) => {
    const l = o.plan ? [{ plan: true }] : [];
    for (const h of o.hareketler) { if (l.length >= 5) break; l.push(h); }
    const imza = JSON.stringify([l.map((h) => (h.plan ? o.plan : [h.anahtar, h.durum, h.onay, h.zaman])), Math.floor(Date.now() / 60000), WH.canliMi(o)]);
    if (imza === evImza) return;
    evImza = imza;
    const ol = $("#evSatirlar");
    if (!l.length) {
      const li = el("li", "ev-bos");
      li.append(el("b", null, "Nothing yet"), el("span", null, "Payments and mining rewards appear here as they happen."));
      ol.replaceChildren(li);
      return;
    }
    ol.replaceChildren(...l.map((h) => evSatir(h, o)));
  };

  const kazGuncelle = (o) => {
    const kaz = o.madencilik;
    for (const d of $$(".kaz-dugme")) {
      d.classList.toggle("calisiyor", kaz);
      $("span", d).textContent = kaz ? "Pause mining" : "Start mining";
      $("use", d).setAttribute("href", kaz ? "#i-durdur" : "#i-kaz");
    }
    $("#rayKaz").classList.toggle("calisiyor", kaz);
    const k = o.kazim || {}, bekler = kaz && !o.dugum.hazir;
    $("#rayKazDurum").textContent = k.hata ? "Mining stopped" : bekler ? "Mining waits" : kaz ? "Mining" : "Mining is off";
    $("#rayKazAlt").textContent = kaz
      ? (k.hata ? "It needs about 300 MB of free memory. Close other programs and start again."
        : bekler ? (o.dugum.cevrimdisi ? "It starts once you are connected again." : "It starts once this node is up to date with the network.")
        : `${o.cekirdek}\u00a0of\u00a0${o.azami_cekirdek}\u00a0cores · ${WH.hizYaz(o)}`)
      : "Every block you find pays you a reward.";
    rayKazAcik = kaz && !bekler;
    if (!kaz) $("#rayKazBar").style.transform = "scaleX(0)";
  };
  // the rail's progress rule follows the same smooth clock as the block record being typed
  let rayKazAcik = false;
  // 4 kez/sn yeter; aradaki akışı CSS geçişi yapar
  setInterval(() => {
    if (rayKazAcik && !document.hidden) $("#rayKazBar").style.transform = `scaleX(${WH.kazSaati().toFixed(4)})`;
  }, 250);
  WH.hizYaz = (o) => { const h = (o.kazim && o.kazim.hiz) || 0; return h ? `${binlik(Math.round(h))}\u00a0tries/s` : "warming up"; };
  WH.kazDegistir = async () => {
    const acik = !(WH.ozet && WH.ozet.madencilik);
    try { await WH.dene("madencilik", { acik }); } catch { return; }
  };

  const ozetGuncelle = (o) => {
    const onceki = oncekiOzet;
    oncekiOzet = o;
    const t = toplam(o);
    if (t !== gosterilen) {
      if (onceki && t > toplam(onceki)) WH.canlan($("#bakiye"), "parla");
      bakiyeSay(t);
    }
    $("#harcanabilir").textContent = bicim(o.harcanabilir);
    $("#olgunlasan").textContent = bicim(o.olgunlasan);
    $("#kilitli").textContent = bicim(o.kilitli);
    $("#olgunlasanSatir").hidden = !o.olgunlasan;
    $("#kilitliSatir").hidden = !o.kilitli;
    // spendable | waiting: two hard halves that always add up to the balance
    $(".y-harca").style.flexGrow = o.harcanabilir;
    $(".y-bekle").style.flexGrow = o.olgunlasan + o.kilitli;
    $("#yarilar").classList.toggle("bos", !t);
    // with nothing to spend yet, mining is the one thing to do: it gets the bright button
    const ilkAdim = !t && !o.madencilik;
    $("#kazEylem").classList.toggle("birincil", ilkAdim);
    $("#kazEylem").classList.toggle("ikincil", !ilkAdim);
    $("[data-ac='gonder']").classList.toggle("birincil", !ilkAdim);
    $("[data-ac='gonder']").classList.toggle("ikincil", ilkAdim);
    kazGuncelle(o);
    gbCiz(o);
    evCiz(o);
    const es = o.dugum.giden + o.dugum.gelen;
    $("#rayAg").textContent = "Test network · #" + binlik(o.yukseklik);
    $("#rayEs").textContent = es ? `${es} node${es === 1 ? "" : "s"}` : "";
    $("#kalkanAc").dataset.hal = $("#gizlilikBand").dataset.hal;
    $("#kalkanYazi").textContent = o.dugum.cevrimdisi ? "Offline" : o.uyari.tor ? "Tor is restarting" : (() => { const n = o.dugum.giden + o.dugum.gelen; return n ? `Tor · ${n} node${n === 1 ? "" : "s"} connected` : "Tor is on"; })();
    hareketleriIsle(o, !onceki);
    planIsle(o);
    uyariCiz(o);
    if ($("#alLevha").open) kayitCiz(o);
    if ($("#gonderLevha").open) gonderDenetle();
  };
  WH.on("ozet", (o) => {
    kapiDugumCiz(o.dugum);
    if (document.body.dataset.ekran !== "cuzdan") return;
    if (o.acik) { kapaliSay = 0; ozetGuncelle(o); }
    // one stale summary can arrive right after unlocking; two in a row mean it is really closed
    else if (++kapaliSay >= 2) kapiyaDon();
  });

  /* ---------------- node status on the gate ---------------- */
  let kapiImza = "";
  const dugmeYap = (yazi, f) => { const b = el("button", "dugme ikincil", yazi); b.type = "button"; b.addEventListener("click", f); return b; };
  const kapiDugumCiz = (d) => {
    const imza = d.hal + d.yuzde + d.hata + d.cevrimdisi;
    if (imza === kapiImza) return;
    kapiImza = imza;
    const kutu = $("#kapiDugum");
    kutu.dataset.hal = d.hal;
    if (d.hal === "aciliyor") {
      const ray = el("i", "kd-ray"); ray.style.setProperty("--p", d.yuzde / 100);
      kutu.replaceChildren(el("span", null, d.cevrimdisi || d.yuzde === 0 ? "Opening the node…" : d.yuzde < 100 ? `Connecting privately through Tor… ${d.yuzde}%` : "Almost there…"), ray);
      if (!d.cevrimdisi) kutu.append(dugmeYap("Open offline instead", () => WH.dene("dugum_yeniden", { cevrimdisi: true }).catch(() => {})));
    } else if (d.hal === "hata") {
      const eylem = el("span", "kd-eylem");
      eylem.append(dugmeYap("Try again", () => WH.dene("dugum_yeniden", { cevrimdisi: false }).catch(() => {})),
        dugmeYap("Open offline", () => WH.dene("dugum_yeniden", { cevrimdisi: true }).catch(() => {})));
      kutu.replaceChildren(el("span", "hata", d.hata), eylem);
    } else kutu.replaceChildren(el("span", null, d.cevrimdisi ? "Offline. Your balance is visible, but nothing is sent or received." : "Connected through Tor"));
  };
  $("#katilForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const h = $("#katilHata"); h.textContent = "";
    try {
      await cagir("aga_katil", { kod: $("#katilKod").value });
      WH.bilgi = await cagir("baslangic");
      git("kapi");
      WH.bildir("Joined. Now open or create your wallet for this network.");
    } catch (err) { h.textContent = WH.hataMetni(err); WH.sars(e.target); }
  });

  /** Switches to another network (a new one or the earlier one), then shows its gate. */
  const agDegistir = async (komut, dugme, hata, mesaj) => {
    if (hata) hata.textContent = "";
    dugme.disabled = true;
    try {
      await cagir(komut);
      WH.bilgi = await cagir("baslangic");
      git("kapi");
      WH.bildir(mesaj);
    } catch (err) {
      if (hata) { hata.textContent = WH.hataMetni(err); WH.sars(dugme); } else WH.bildir(WH.hataMetni(err));
    } finally { dugme.disabled = false; }
  };
  $("#yeniAgDugme").addEventListener("click", (e) => agDegistir("yeni_ag", e.currentTarget, $("#yeniAgHata"), "New test network started. Create a wallet for it."));
  $$(".test-agi").forEach((b) => b.addEventListener("click", (e) => agDegistir("test_agina_gec", e.currentTarget, null, "You are on the Orko test network. Create or restore a wallet for it.")));
  $("#oncekiAg").addEventListener("click", (e) => agDegistir("onceki_aga_don", e.currentTarget, null, "Back on your previous network. Unlock your wallet."));

  /* ---------------- warnings: shown on every page until the cause is gone ---------------- */
  let uyariImza = "";
  const uyariCiz = (o) => {
    const u = o.uyari, l = [];
    if (u.bolunme) l.push(["kirmizi", "The network looks split in two. New payments are paused. Don't accept payments right now."]);
    else if (u.catal != null) l.push(["kirmizi", `A strong competing chain exists. Payments after block #${binlik(u.catal)} could still be undone, so don't hand anything over yet.`]);
    if (u.yavas) l.push(["kirmizi", "Blocks are arriving far too slowly. Your connection may be cut off or surrounded by dishonest nodes. Don't trust new incoming payments."]);
    if (u.geri_alinan) l.push(["kirmizi", `${u.geri_alinan} payment${u.geri_alinan === 1 ? "" : "s"} you had received ${u.geri_alinan === 1 ? "is" : "are"} no longer on the chain. See Activity.`, "Activity", () => sekmeAc("akis")]);
    if (u.disk) l.push(["kirmizi", "The chain can't be saved to disk. Check that there is free space."]);
    if (u.cuzdan) l.push(["kirmizi", "The wallet can't save or read its data. Check that there is free disk space, then restart Orko."]);
    if (u.tor) l.push(["sari", "Tor has stopped and is being restarted. Nothing is sent over an open connection."]);
    if (o.dugum.cevrimdisi) l.push(["sari", "You are offline. The balance may be out of date.", "Connect", () => WH.dene("dugum_yeniden", { cevrimdisi: false }).then(kapiyaDon, () => {})]);
    const imza = JSON.stringify(l);
    if (imza === uyariImza) return;
    uyariImza = imza;
    if (!l.length) { $("#uyarilar").replaceChildren(); return; }
    const blok = el("div", "uyari-blok " + (l.some((x) => x[0] === "kirmizi") ? "kirmizi" : "sari"));
    blok.setAttribute("role", "alert");
    blok.append(ikon("i-uyari"));
    const ul = el("ul");
    l.forEach(([renk, yazi, ad, f]) => {
      const li = el("li", renk);
      li.append(el("span", null, yazi));
      if (ad) li.append(dugmeYap(ad, f));
      ul.append(li);
    });
    blok.append(ul);
    $("#uyarilar").replaceChildren(blok);
  };

  /* ---------------- activity feed (paged, never scrolls) ---------------- */
  const liste = $("#olaylar"), pencereKutu = $("#akisPencere");
  const kartlar = new Map();
  let aktifSayfa = 0, sayfaSayisi = 1, sayfaUstleri = [0], yeniSayisi = 0;

  const sayfala = () => {
    const H = pencereKutu.clientHeight;
    if (!H) return;
    const ogeler = [...liste.children];
    sayfaUstleri = [0];
    let s = 0;
    for (const o of ogeler) {
      const ust = o.offsetTop, alt = ust + o.offsetHeight;
      if (alt - sayfaUstleri[s] > H && ust > sayfaUstleri[s]) { s++; sayfaUstleri[s] = ust; }
      o.dataset.s = s;
    }
    sayfaSayisi = s + 1;
    aktifSayfa = Math.min(aktifSayfa, sayfaSayisi - 1);
    ogeler.forEach((o) => o.classList.toggle("disari", +o.dataset.s !== aktifSayfa));
    liste.style.transform = `translateY(${-sayfaUstleri[aktifSayfa]}px)`;
    $("#akisSayfaNo").textContent = `${aktifSayfa + 1} / ${sayfaSayisi}`;
    $("#akisSayfa [data-yon='-1']").disabled = aktifSayfa === 0;
    $("#akisSayfa [data-yon='1']").disabled = aktifSayfa >= sayfaSayisi - 1;
    if (aktifSayfa === 0) yeniSayisi = 0;
    const r = $("#akisYeni");
    r.hidden = !yeniSayisi;
    r.textContent = `${yeniSayisi} new`;
  };
  let sayfalaBekle = 0;
  const sayfalaSonra = () => { cancelAnimationFrame(sayfalaBekle); sayfalaBekle = requestAnimationFrame(sayfala); };
  new ResizeObserver(sayfalaSonra).observe(pencereKutu);
  const sayfayaGit = (n) => {
    n = Math.max(0, Math.min(sayfaSayisi - 1, n));
    if (n === aktifSayfa) return;
    const yon = n > aktifSayfa ? 1 : -1;
    aktifSayfa = n;
    sayfala();
    // a page turns in two hard frames, like the bars
    if (!WH.sakinMi()) pencereKutu.animate([{ opacity: 0, transform: `translateY(${yon * 10}px)` }, { opacity: 1, transform: "none" }], { duration: 320, easing: "cubic-bezier(.22, 1, .36, 1)" });
  };
  $$("#akisSayfa [data-yon]").forEach((b) => b.addEventListener("click", () => sayfayaGit(aktifSayfa + +b.dataset.yon)));
  $("#akisYeni").addEventListener("click", () => sayfayaGit(0));
  pencereKutu.addEventListener("wheel", (e) => {
    if (Math.abs(e.deltaY) < 30) return;
    e.preventDefault();
    clearTimeout(pencereKutu._t);
    pencereKutu._t = setTimeout(() => sayfayaGit(aktifSayfa + (e.deltaY > 0 ? 1 : -1)), 40);
  }, { passive: false });
  let dokunX = null;
  pencereKutu.addEventListener("pointerdown", (e) => { dokunX = [e.clientX, e.clientY]; });
  pencereKutu.addEventListener("pointerup", (e) => {
    if (!dokunX) return;
    const dx = e.clientX - dokunX[0], dy = e.clientY - dokunX[1];
    dokunX = null;
    if (Math.abs(dx) > 60 && Math.abs(dx) > Math.abs(dy)) sayfayaGit(aktifSayfa + (dx < 0 ? 1 : -1));
    else if (Math.abs(dy) > 60) sayfayaGit(aktifSayfa + (dy < 0 ? 1 : -1));
  });

  const YOL = {
    gelen: ["Incoming", "Confirming", "Safe", "Final"],
    giden: ["Sent", "Confirming", "Settled", "Final"],
    odul: ["Found", "Maturing", "Almost", "Spendable"],
  };
  /** stage 0..3 and how full the current stage is (0..1) */
  const asamaOnay = (h) => {
    const n = h.onay, k = WH.KESIN, esik = h.tur === "gelen" ? Math.max(1, h.onerilen_onay) : 10;
    if (n <= 0) return [0, 0.4];
    if (n >= k) return [3, 1];
    return n < esik ? [1, n / esik] : [2, (n - esik) / Math.max(1, k - esik)];
  };
  const asamaOdul = (gecen, olgun) => {
    const p = gecen / olgun;
    const a = p <= 0 ? 0 : p < 0.5 ? 1 : p < 1 ? 2 : 3;
    return [a, [0.5, p / 0.5, (p - 0.5) / 0.5, 1][a]];
  };
  const yolculukYap = (adlar, [a, dol]) => {
    const y = el("div", "yolculuk");
    adlar.forEach((ad, i) => {
      const d = el("span", "durak" + (i < a || (i === 3 && a === 3) ? " gecti" : i === a ? " simdi" : ""));
      const cubuk = el("i");
      if (i === a && a < 3) cubuk.style.setProperty("--dol", Math.max(0.12, Math.min(1, dol)));
      d.append(cubuk, ad);
      y.append(d);
    });
    return y;
  };
  WH.yolculukYap = yolculukYap; WH.asamaOnay = asamaOnay; WH.YOL = YOL;

  const bosGoster = () => {
    if ($(".bos", liste)) return;
    const li = el("li", "olay bos");
    const kk = el("div", "kristal-kutu");
    const k = WH.kristal("orko-empty"); WH.buyut(k, 0.4, 0); kk.append(k);
    const d = el("button", "dugme ikincil kaz-dugme", null);
    d.append(ikon("i-kaz"), el("span", null, "Start mining"));
    d.addEventListener("click", WH.kazDegistir);
    li.append(kk, el("b", null, "Nothing here yet"),
      el("span", null, "Payments and mining rewards show up here as they happen."), d);
    liste.append(li);
    if (WH.ozet) kazGuncelle(WH.ozet);
    sayfalaSonra();
  };

  /** Add a card to the feed, or update the card with the same key in place. */
  const kart = (k, { sessiz = false, sona = false } = {}) => {
    $(".bos", liste)?.remove();
    let li = kartlar.get(k.anahtar);
    const yeni = !li;
    if (yeni) {
      li = el("li", "olay");
      li.dataset.t = k.zaman || Date.now();
      kartlar.set(k.anahtar, li);
    }
    li.dataset.tur = k.tur;
    if (k.hal) li.dataset.hal = k.hal; else delete li.dataset.hal;
    const ic = el(k.tikla ? "button" : "div", "olay-ic");
    if (k.tikla) { ic.type = "button"; ic.addEventListener("click", k.tikla); }
    const ik = el("span", "olay-ik"); ik.append(ikon(k.ik));
    const ac = el("span", "olay-ac");
    if (k.not) ac.append(el("q", null, k.not), " · ");
    if (k.aciklama) ac.append(k.aciklama + " ");
    ac.append(el("span", "olay-zaman", "· " + WH.once(+li.dataset.t)));
    const parcalar = [ik, el("span", "olay-ba", k.baslik), el("span", "olay-tutar", k.tutar || ""), ac];
    if (k.kapatilir) {
      const x = el("button", "ikon-dugme kapat-x"); x.type = "button"; x.setAttribute("aria-label", k.kapat ? "Stop this payment" : "Dismiss"); x.append(ikon("i-kapat"));
      x.addEventListener("click", (e) => { e.stopPropagation(); if (k.kapat) k.kapat(); else kartSil(k.anahtar); });
      parcalar.splice(2, 1, x);
    }
    if (k.yol) parcalar.push(k.yol);
    ic.replaceChildren(...parcalar);
    li.replaceChildren(ic);
    if (yeni) {
      if (sona) liste.append(li); else liste.prepend(li);
      if (!sessiz) {
        li.classList.add("dus", "taze"); setTimeout(() => li.classList.remove("taze", "dus"), 4200);
        if (aktifSayfa > 0) yeniSayisi++;
        if (WH.sekme !== "akis") { akisRozet++; rozetYaz(); }
      }
      while (liste.children.length > 220) { const son = liste.lastElementChild; kartlar.forEach((v, a) => v === son && kartlar.delete(a)); son.remove(); }
    } else if (!sessiz) {
      li.classList.add("taze"); clearTimeout(li._t); li._t = setTimeout(() => li.classList.remove("taze"), 2600);
    }
    sayfalaSonra();
    return li;
  };
  const kartSil = (anahtar) => {
    const li = kartlar.get(anahtar);
    if (!li) return;
    kartlar.delete(anahtar);
    const bitir = () => { li.remove(); sayfalaSonra(); };
    if (WH.sakinMi()) return bitir();
    li.classList.add("cikiyor");
    setTimeout(bitir, 340);
  };
  setInterval(() => $$(".olay", liste).forEach((li) => { const z = $(".olay-zaman", li); if (z) z.textContent = "· " + WH.once(+li.dataset.t); }), 15000);

  /* ---------------- activity: drawn from the wallet's own history, so it can never drift from it ---------------- */
  const onayYaz = (n) => `${binlik(n)} confirmation${n === 1 ? "" : "s"}.`;
  const bekleYaz = () => (WH.canliMi(WH.ozet) ? `Waits for the next block, usually about ${WH.ozet.blok_sn} s.`
    : WH.ozet.dugum.ilk ? "Waits for the next block. Nobody is mining right now, so start mining to move it." : "Waits until this node is connected again.");
  const HAL = {
    gelen: {
      bekliyor: () => ["Payment incoming", "Not in a block yet, so don't rely on it."],
      onaylaniyor: (h) => ["Payment received", `${h.onay} of ${h.onerilen_onay} suggested confirmations.`],
      guvenli: (h) => ["Payment received", `Safe to rely on. ${onayYaz(h.onay)}`],
      kesin: () => ["Payment final", "Can no longer be reversed."],
      tehlikede: () => ["Payment at risk", "A competing chain could undo it. Don't hand anything over yet.", true],
      dustu: () => ["Payment disappeared", "The chain changed and this payment is no longer in it. If it doesn't come back, ask the sender to pay again.", true],
    },
    giden: {
      bekliyor: () => ["Payment on its way", bekleYaz()],
      iptal_bekliyor: () => ["Cancelling the payment", "The payment or its cancellation goes in, never both."],
      ucret_artti: () => ["Payment stuck", "The network fee has risen a lot. Wait for it to drop, or open this and cancel.", true],
      kaynak_yok: () => ["Payment on hold", "The coins it spends are not on the chain right now. It continues if they come back.", true],
      odendi: (h) => ["Payment delivered", onayYaz(h.onay)],
      kesin: () => ["Payment final", "Can no longer be reversed."],
      iptal: () => ["Payment cancelled", "It did not go out. The coins are yours again."],
      baska: () => ["Payment not made", "The same coins were spent by another device that uses your 24 words.", true],
    },
  };
  const DURAN = ["dustu", "tehlikede", "iptal", "baska", "iptal_bekliyor", "ucret_artti", "kaynak_yok"];
  let imzalar = new Map(); // key -> [state, everything that changes the card]

  const hareketKarti = (h, sessiz) => {
    const ortak = { anahtar: h.anahtar, zaman: h.zaman ? h.zaman * 1000 : undefined, hal: halCizgi(h) };
    if (h.tur === "odul") {
      const o = WH.ozet, gecen = h.onay - 1, hazir = h.durum === "hazir", kalan = Math.max(1, o.olgunluk - gecen);
      const y = yolculukYap(YOL.odul, hazir ? [3, 1] : asamaOdul(gecen, o.olgunluk));
      if (!hazir) y.classList.add("odul");
      return kart({ ...ortak, tur: hazir ? "olgunlasti" : "odul", ik: hazir ? "i-tamam" : "i-kaz",
        baslik: hazir ? "Block reward is spendable" : "You found a block", tutar: "+" + bicim(h.tutar),
        aciklama: `Block #${binlik(h.yukseklik)}. ` + (hazir ? "Ready to send." : `Spendable in ${kalan} block${kalan === 1 ? "" : "s"}.`),
        yol: y, tikla: () => WH.blokAc(h.yukseklik), aktif: !hazir }, { sessiz });
    }
    const tikla = h.id && h.durum !== "dustu" ? () => WH.islemAc(h.id, h.yukseklik) : null;
    if (h.tur === "kendine") {
      const bitti = h.onay > 0;
      return kart({ ...ortak, tur: "giden", ik: "i-kar", baslik: bitti ? "Small coins combined" : "Combining small coins",
        aciklama: bitti ? "Your wallet tidied up its own coins." : bekleYaz(), tikla }, { sessiz });
    }
    const gelen = h.tur === "gelen", [baslik, yazi, uyar] = HAL[h.tur][h.durum](h), a = asamaOnay(h);
    return kart({ ...ortak, tur: uyar ? "ipucu" : h.tur, ik: uyar ? "i-uyari" : gelen ? "i-al" : "i-gonder", baslik,
      tutar: (gelen ? "+" : "−") + bicim(h.tutar), not: h.not_metni,
      aciklama: (h.kim ? `To ${WH.kisaHex(h.kim, 10, 6)}. ` : "") + yazi,
      yol: DURAN.includes(h.durum) ? null : yolculukYap(YOL[h.tur], a), tikla,
      aktif: DURAN.includes(h.durum) ? !["iptal", "baska"].includes(h.durum) : a[0] < 2 }, { sessiz });
  };

  const hareketleriIsle = (o, ilk) => {
    // while old blocks are being read, the past comes in: no fanfare
    const sakin = ilk || o.taranan + 1 < o.yukseklik;
    let odul = 0;
    const l = o.hareketler.filter((h) => h.tur !== "odul" || ++odul <= 30);
    const yeni = new Map();
    for (const h of [...l].reverse()) {
      const imza = [h.onay, h.id, h.tutar, h.durum === "bekliyor" ? bekleYaz() : ""].join("|");
      const eski = imzalar.get(h.anahtar);
      yeni.set(h.anahtar, [h.durum, imza]);
      if (eski && eski[0] === h.durum && eski[1] === imza) continue;
      const duyur = !sakin && (!eski || eski[0] !== h.durum) && h.tur !== "kendine";
      const li = hareketKarti(h, !duyur);
      if (duyur && h.tur === "gelen" && !eski) {
        // only this wallet can open the sealed note: its bar lifts
        const t = $(".olay-tutar", li);
        if (t) WH.coz(t, t.textContent, 900);
      }
    }
    for (const a of imzalar.keys()) if (!yeni.has(a)) kartSil(a);
    imzalar = yeni;
    // what is still open stays on top; new rewards must not push it down
    const ust = l.filter((h) => h.yukseklik == null).map((h) => kartlar.get(h.anahtar)).filter(Boolean);
    if (ust.some((li, i) => liste.children[i] !== li)) { liste.prepend(...ust); sayfalaSonra(); }
  };

  /** a payment made of many small coins: they are combined first */
  let planImza = "";
  const planIsle = (o) => {
    const p = o.plan, imza = JSON.stringify(p);
    if (imza === planImza) return;
    planImza = imza;
    if (!p) { kartSil("plan"); return; }
    kart({
      anahtar: "plan", tur: "giden", ik: "i-kar", baslik: "Preparing your payment", hal: "bekliyor",
      tutar: "−" + bicim(p.tutar), not: p.not_metni,
      aciklama: `To ${WH.kisaHex(p.adres, 10, 6)}. Your wallet combines small coins first, then sends ${bicim(p.tutar)} by itself. Keep Orko open and unlocked.`,
      yol: yolculukYap(["Combining", "Sent", "Confirming", "Final"], [0, Math.min(0.95, p.tur / (p.toplam + 1))]),
      aktif: true, kapatilir: true, kapat: () => WH.dene("plan_iptal").then(() => WH.bildir("Stopped. Nothing was sent to the recipient."), () => {}),
    });
  };
  const akisTemizle = () => {
    liste.replaceChildren(); kartlar.clear(); imzalar = new Map(); planImza = "";
  };

  WH.on("olay", (o) => {
    if (document.body.dataset.ekran !== "cuzdan") return;
    if (o.tur === "plan_hata")
      kart({ anahtar: "plan-hata", tur: "ipucu", ik: "i-uyari", baslik: "Payment not sent", aciklama: (o.metin || "") + " Your coins are still yours.", kapatilir: true });
    if (o.tur === "kazim_bosta")
      kart({ anahtar: "kazim", tur: "kazim", ik: "i-kaz", baslik: "Mining while you're away", tikla: kazAyarAc,
        aciklama: "This computer is idle and plugged in. Mining stops when you come back." });
    if (o.tur === "kazim_dondun")
      kart({ anahtar: "kazim", tur: "kazim", ik: "i-kaz", baslik: "Welcome back", tikla: kazAyarAc,
        aciklama: "Idle mining paused so the computer is all yours. It resumes the next time you step away." });
  });

  const ipuclari = () => [
    "Each block's record is drawn from its own hash. No two look alike, and none shows what is inside.",
    "Your address never changes. Share it as often as you like; payments to it can't be linked from outside.",
    "Amounts and recipients are invisible on the chain. Only you and the other person know about a payment.",
    `A mining reward unlocks ${WH.ozet ? WH.ozet.olgunluk : 100} blocks after you find it.`,
    "Your 24 words are your wallet. Never share them and never photograph them.",
    `After ${WH.KESIN} confirmations no node takes a payment back.`,
    "Tap the balance to hide it.",
    "Only the recipient can read the note you attach to a payment.",
  ];
  const ipucuVer = () => {
    if (document.body.dataset.ekran !== "cuzdan") return;
    const l = ipuclari();
    $("#akisIpucu").textContent = l[ipucuSirasi++ % l.length];
    ipucuZamanlayici = setTimeout(ipucuVer, 120000);
  };

  /* ---------------- actions ---------------- */
  let kalkanDur = null;
  function kalkanAc() {
    const d = WH.ozet ? WH.ozet.dugum : {}, tor = $("#kalkanTor"), acik = !d.cevrimdisi && !(WH.ozet && WH.ozet.uyari.tor);
    tor.className = acik ? "acik" : "bekliyor";
    $("use", tor).setAttribute("href", acik ? "#i-tamam" : "#i-saat");
    $("span", tor).textContent = d.cevrimdisi ? "You are offline: nothing leaves this device." : acik ? "Every connection goes through Tor, so other nodes never see your IP address. If Tor stops, Orko stops too." : "Tor is being restarted. Nothing is sent until it is back.";
    $("#kalkanLevha").showModal();
    if (kalkanDur) kalkanDur();
    kalkanDur = WH.kalkanSahnesi($("#kalkanSahne"));
  }
  $("#kalkanLevha").addEventListener("close", () => { if (kalkanDur) kalkanDur(); kalkanDur = null; });
  $("#kalkanAc").addEventListener("click", kalkanAc);
  $("#kalkanAcTel").addEventListener("click", kalkanAc);
  $$("[data-ac]").forEach((b) => b.addEventListener("click", () => {
    const ne = b.dataset.ac;
    if (ne === "gonder") gonderAc();
    if (ne === "al") alAc();
    if (ne === "takas") WH.takasAc();
    if (ne === "kaz") WH.kazDegistir();
  }));

  /* ---------------- mining settings ---------------- */
  const kazTahmin = (n) => {
    const o = WH.ozet; if (!o) return;
    const azami = o.azami_cekirdek;
    $("#cekirdekYazi").textContent = `${n} of ${azami}`;
    const k = $("#cekirdekKaydir");
    k.style.setProperty("--p", ((n - 1) / Math.max(1, azami - 1)) * 100 + "%");
    $$("#cekirdekIzgara i").forEach((c, i) => c.classList.toggle("acik", i < n));
  };
  function kazAyarAc() {
    const o = WH.ozet; if (!o) return;
    const k = $("#cekirdekKaydir");
    k.max = o.azami_cekirdek; k.value = o.cekirdek;
    $("#cekirdekIzgara").replaceChildren(...Array.from({ length: o.azami_cekirdek }, () => el("i")));
    $("#kazOtomatik").checked = WH.tercih.kazOtomatik;
    $("#kazBosta").checked = !!o.oto_kaz;
    kazTahmin(o.cekirdek);
    $("#kazAyarLevha").showModal();
  }
  $("#kazAyarAc").addEventListener("click", kazAyarAc);
  let cekirdekZaman = 0;
  $("#cekirdekKaydir").addEventListener("input", (e) => {
    const n = +e.target.value;
    kazTahmin(n);
    clearTimeout(cekirdekZaman);
    cekirdekZaman = setTimeout(async () => {
      await WH.dene("cekirdek", { n }).catch(() => {});
    }, 150);
  });
  $("#kazBosta").addEventListener("change", (e) => { WH.dene("oto_kaz", { acik: e.target.checked }).catch(() => {}); if (WH.ozet) WH.ozet.oto_kaz = e.target.checked; });
  /* first run on desktop: ask once, recommend, never preselect */
  let bostaSoruldu = false;
  const bostaSor = () => {
    if (bostaSoruldu || !WH.bilgi.masaustu || !WH.ozet || WH.ozet.oto_soruldu) return;
    bostaSoruldu = true;
    setTimeout(() => { if (document.body.dataset.ekran === "cuzdan" && !$("dialog[open]")) $("#bostaLevha").showModal(); else bostaSoruldu = false; }, 2400);
  };
  const bostaCevap = (acik) => { WH.dene("oto_kaz", { acik }).catch(() => {}); if (WH.ozet) { WH.ozet.oto_kaz = acik; WH.ozet.oto_soruldu = true; } $("#bostaLevha").close(); };
  $("#bostaEvet").addEventListener("click", () => bostaCevap(true));
  $("#bostaHayir").addEventListener("click", () => bostaCevap(false));
  $("#bostaLevha").addEventListener("cancel", (e) => e.preventDefault());
  $("#kazOtomatik").addEventListener("change", (e) => { WH.tercih.kazOtomatik = e.target.checked; localStorage.setItem("wh.kazOtomatik", e.target.checked ? "1" : "0"); });

  /* ---------------- send ---------------- */
  let adresDurum = "bos", adresSira = 0, adresZaman = 0;
  // One fee for everyone in a fee period (set by the chain), so the fee never tells payments apart.
  const ucretSimdi = () => (WH.ozet && WH.ozet.ucret) || 100000;
  const gonderAc = () => {
    $("#gHata").textContent = "";
    gonderDenetle();
    $("#gonderLevha").showModal();
  };
  const adresDenetle = () => {
    clearTimeout(adresZaman);
    const s = $("#gAdres").value.trim(), d = $("#gAdresDurum");
    if (!s) { adresDurum = "bos"; d.className = "adres-durum"; d.textContent = ""; gonderDenetle(); return; }
    adresDurum = "bekliyor"; gonderDenetle();
    adresZaman = setTimeout(async () => {
      const sira = ++adresSira;
      let r;
      try { r = await cagir("adres_denetle", { adres: s }); } catch { r = { durum: "hata", kisa: "" }; }
      if (sira !== adresSira) return;
      adresDurum = r.durum;
      const iyi = r.durum === "gecerli" || r.durum === "kendin";
      d.className = "adres-durum " + (iyi ? "iyi" : "kotu");
      d.replaceChildren(ikon(iyi ? "i-tamam" : "i-uyari"));
      if (iyi) d.append(r.durum === "kendin" ? "This is your own address " : "Address checked ", el("span", "rakam", r.kisa));
      else d.append({
        kayitsiz: "This address can't receive yet. Its owner first has to open Receive and press “Turn on receiving”.",
        saglama: "There is a typo in this address, or part of it is missing. Copy it again.",
        bicim: "This is not an Orko address.",
      }[r.durum] || "Could not read this address.");
      gonderDenetle();
    }, 220);
  };
  const gonderDenetle = () => {
    const o = WH.ozet, b = WH.bilgi;
    if (!o || !b) return;
    const ucret = ucretSimdi();
    $("#gUcret").textContent = bicim(ucret);
    $("#gHarcanabilir").textContent = bicim(o.harcanabilir);
    const ham = $("#gTutar").value, t = WH.tutarCoz(ham), notB = WH.bayt($("#gNot").value);
    const ns = $("#gNotSayac"); ns.textContent = `${notB} / 128`; ns.style.color = notB > 128 ? "var(--hata)" : "";
    const azami = Math.max(0, (o.azami_gonderim ?? o.harcanabilir) - ucret);
    let sorun = "";
    if (ham && t === null) sorun = "Write the amount like 12.5, with at most 8 digits after the point.";
    else if (t !== null && t + ucret > o.harcanabilir) sorun = `You don't have that much to spend. With the fee, the most you can send is ${bicim(azami)}.`;
    else if (t !== null && t > azami) sorun = `Your balance is in many small coins, and combining them costs a small fee each. The most you can send is ${bicim(azami)}.`;
    else if (notB > 128) sorun = "The note is too long.";
    else if (!o.dugum.hazir) sorun = o.dugum.cevrimdisi ? "You are offline. Connect first to send." : "This node is not up to date yet. You can send as soon as it has caught up.";
    else if (o.uyari.bolunme) sorun = "The network looks split in two. New payments are paused to keep your coins safe.";
    else if (t && o.plan) sorun = "Another payment is still being prepared. Send this one after it goes out.";
    const oz = $("#gOzet");
    if (t && !sorun) {
      oz.replaceChildren("The recipient gets ", el("b", null, bicim(t)), ". Fee ", el("b", null, bicim(ucret)), ". Total ", el("b", null, bicim(t + ucret)), ".");
      if (t + ucret > (o.birlesmeden ?? Infinity)) oz.append(" Your wallet first combines small coins, each for one fee, then this goes out by itself within a few blocks. Keep Orko open.");
      if (!WH.canliMi(o)) oz.append(" Nobody is mining right now, so start mining to get the payment into a block.");
    } else oz.replaceChildren();
    if ($("#gHata").dataset.kaynak !== "sunucu") $("#gHata").textContent = sorun;
    $("#gGonder").disabled = !!sorun || !t || !(adresDurum === "gecerli" || adresDurum === "kendin");
  };
  $("#gonderLevha").addEventListener("close", () => $$(".ms", $("#gonderForm")).forEach((m) => m.remove()));
  /* ---------------- shop mode: one sale at a time, matched by its reference ---------------- */
  let kasa = null;
  const kasaRef = () => "Sale " + Array.from(crypto.getRandomValues(new Uint8Array(4)), (x) => "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"[x % 32]).join("");
  const kasaSifirla = () => {
    kasa = null;
    $("#kasaGiris").hidden = false; $("#kasaEkran").hidden = true; $("#kasaHata").textContent = "";
    $("#kasaTutar").value = ""; $("#kasaNot").value = kasaRef();
  };
  $("#kasaAc").addEventListener("click", () => { $("#alLevha").close(); kasaSifirla(); $("#kasaLevha").showModal(); $("#kasaTutar").focus(); });
  $("#kasaYeni").addEventListener("click", () => { kasaSifirla(); $("#kasaTutar").focus(); });
  $("#kasaGoster").addEventListener("click", async () => {
    const t = WH.tutarCoz($("#kasaTutar").value), ref = $("#kasaNot").value.trim();
    if (!t) { $("#kasaHata").textContent = "Enter the amount to charge."; return; }
    if (!ref) { $("#kasaHata").textContent = "Give this sale a reference."; return; }
    if (!adresBilgi) { try { adresBilgi = await cagir("adres"); } catch (err) { $("#kasaHata").textContent = WH.hataMetni(err); return; } }
    const baglanti = `orko:${adresBilgi.tam}?amount=${WH.bicim(t).replace(/,/g, "")}&note=${encodeURIComponent(ref)}`;
    let svg;
    try { svg = await cagir("istek_qr", { baglanti }); } catch (err) { $("#kasaHata").textContent = WH.hataMetni(err); return; }
    kasa = { tutar: t, ref, bitti: false };
    $("#kasaQr").innerHTML = svg;
    $("#kasaTutarYaz").textContent = WH.bicim(t); $("#kasaRefYaz").textContent = ref;
    $("#kasaGiris").hidden = true; $("#kasaEkran").hidden = false;
    kasaCiz(WH.ozet);
  });
  const kasaCiz = (o) => {
    if (!kasa || !o) return;
    const h = (o.hareketler || []).find((x) => x.tur === "gelen" && x.not_metni === kasa.ref);
    const d = $("#kasaDurum");
    let hal = "bekliyor", yazi = "Waiting for the payment…", ipucu = "Ask the customer to scan this code with the Orko app.";
    if (h && h.tutar < kasa.tutar) {
      hal = "eksik"; yazi = `Paid ${WH.bicim(h.tutar)}, which is less than asked.`; ipucu = "Ask for the rest as a new sale.";
    } else if (h && (h.durum === "guvenli" || h.durum === "kesin")) {
      hal = "odendi"; yazi = "Paid"; ipucu = `Confirmed with ${h.onay} block${h.onay === 1 ? "" : "s"}. You can hand over the goods.`;
      if (!kasa.bitti) { kasa.bitti = true; WH.bildir("Sale paid: " + kasa.ref); }
    } else if (h && h.onay > 0) {
      hal = "onay"; yazi = `Payment arrived, confirming (${h.onay} of ${h.onerilen_onay})`; ipucu = "Usually under a minute for small amounts.";
    } else if (h) {
      hal = "goruldu"; yazi = "Payment seen, waiting for the first block"; ipucu = "For a small amount with a customer you know, this is usually enough.";
    }
    d.dataset.hal = hal; d.textContent = yazi; $("#kasaIpucu").textContent = ipucu;
  };
  WH.on("ozet", kasaCiz);

  /* a pasted payment link fills in address, amount and note */
  WH.baglantiCoz = (s) => {
    const m = /^orko:(orko1[a-z0-9]{20,})(?:\?(.*))?$/i.exec(s.trim());
    if (!m) return null;
    const r = { adres: m[1].toLowerCase(), tutar: "", not: "" };
    for (const parca of (m[2] || "").split("&")) {
      const [k, v = ""] = parca.split("=");
      let d; try { d = decodeURIComponent(v.replace(/\+/g, " ")); } catch { return null; }
      if (k === "amount") { if (!WH.tutarCoz(d)) return null; r.tutar = d; }
      else if (k === "note") r.not = d.slice(0, 128);
    }
    return r;
  };
  $("#gAdres").addEventListener("input", () => {
    $("#gHata").dataset.kaynak = "";
    const b = WH.baglantiCoz($("#gAdres").value);
    if (b) {
      $("#gAdres").value = b.adres;
      if (b.tutar) $("#gTutar").value = b.tutar;
      if (b.not) $("#gNot").value = b.not;
      $("#gNot").dispatchEvent(new Event("input"));
      WH.bildir(b.tutar ? "Payment request filled in. Check it before sending." : "Address filled in from the link.");
    }
    adresDenetle();
  });
  $("#gTutar").addEventListener("input", () => { $("#gHata").dataset.kaynak = ""; gonderDenetle(); });
  $("#gNot").addEventListener("input", gonderDenetle);
  $("#gTumu").addEventListener("click", () => {
    const o = WH.ozet;
    const k = Math.max(0, (o.azami_gonderim ?? o.harcanabilir) - ucretSimdi());
    $("#gTutar").value = k ? bicim(k).replace(/,/g, "") : "";
    gonderDenetle();
  });
  $("#gonderForm").addEventListener("submit", async (e) => {
    if (e.submitter?.value === "iptal") return;
    e.preventDefault();
    const d = $("#gGonder"), et = $(".etiket", d), h = $("#gHata");
    d.classList.add("calisiyor"); d.disabled = true; et.textContent = "Sealing…"; h.textContent = "";
    const t = WH.tutarCoz($("#gTutar").value);
    const kisa = $("#gAdresDurum .rakam");
    // the scene plays while the wallet builds the proof; it never adds more than a moment
    const sahne = WH.muhurSahnesi($("#gonderForm"), {
      tutar: bicim(t || 0) + " ORKO",
      kim: kisa ? kisa.textContent : WH.kisaHex($("#gAdres").value.trim(), 8, 6),
      not: $("#gNot").value.trim(),
    });
    try {
      const sonuc = await cagir("gonder", { adres: $("#gAdres").value.trim(), tutar: t, notMetni: $("#gNot").value });
      await sahne.tamam(sonuc === "plan" ? null : sonuc, sonuc === "plan");
      $("#gonderLevha").close();
      sahne.kaldir();
      $("#gonderForm").reset(); $("#gAdresDurum").replaceChildren(); $("#gAdresDurum").className = "adres-durum"; adresDurum = "bos";
      d.classList.remove("calisiyor"); et.textContent = "Send"; gonderDenetle();
      sayfayaGit(0);
    } catch (err) {
      sahne.iptal();
      d.classList.remove("calisiyor"); et.textContent = "Send"; d.disabled = false;
      h.dataset.kaynak = "sunucu"; h.textContent = WH.hataMetni(err); WH.sars(d);
    }
  });

  /* ---------------- receive ---------------- */
  const alAc = async () => {
    $("#alLevha").showModal();
    if (!adresBilgi) {
      $("#alQr").replaceChildren(); $("#alKisa").textContent = "…"; $("#alHata").textContent = "";
      try { adresBilgi = await cagir("adres"); } catch (err) { $("#alKisa").textContent = WH.hataMetni(err); return; }
    }
    // The QR is an SVG string made by our own backend from our own address.
    $("#alQr").innerHTML = adresBilgi.qr;
    $("#alKisa").textContent = adresBilgi.tam;
    if (WH.ozet) kayitCiz(WH.ozet);
    istekCiz();
  };
  /* payment request: orko:<address>?amount=1.5&note=… (the payer's app fills the form in) */
  let istekZaman = 0, istekSira = 0;
  const istekBaglantisi = () => {
    if (!adresBilgi) return null;
    const t = WH.tutarCoz($("#alTutar").value), not = $("#alNot").value.trim(), p = [];
    if (t) p.push("amount=" + WH.bicim(t).replace(/,/g, ""));
    if (not) p.push("note=" + encodeURIComponent(not));
    return p.length ? `orko:${adresBilgi.tam}?${p.join("&")}` : null;
  };
  const istekCiz = () => {
    clearTimeout(istekZaman);
    const ham = $("#alTutar").value.trim(), notB = WH.bayt($("#alNot").value);
    const hata = (ham && !WH.tutarCoz(ham)) ? "Use digits, with up to 8 after the point." : notB > 128 ? "The note is too long." : "";
    $("#alNotSayac").textContent = `${notB} / 128`;
    $("#alIstekIpucu").textContent = hata || "The code and the copied link carry the amount and note. The payer's app fills them in.";
    $("#alIstekIpucu").classList.toggle("hata", !!hata);
    const b = hata ? null : istekBaglantisi();
    $("span", $("#alKopya")).textContent = b ? "Copy payment link" : "Copy address";
    $("#alQr").setAttribute("aria-label", b ? "QR code of your payment request" : "QR code of your address");
    const sira = ++istekSira;
    istekZaman = setTimeout(async () => {
      if (!adresBilgi) return;
      let svg = adresBilgi.qr;
      if (b) { try { svg = await cagir("istek_qr", { baglanti: b }); } catch { return; } }
      if (sira === istekSira) $("#alQr").innerHTML = svg;
    }, b ? 180 : 0);
  };
  $("#alTutar").addEventListener("input", istekCiz);
  $("#alNot").addEventListener("input", istekCiz);
  /** an address has to be on the chain once before anyone can pay it */
  const kayitCiz = (o) => {
    $("#alKayit").hidden = o.kayitli;
    $("#alLevha").classList.toggle("kayitsiz", !o.kayitli);
    // Receiving turns itself on: the node registers the address once it is up to date.
    $("#alKaydol").hidden = true;
    $("#alKayitYazi").textContent = o.kayit_suruyor
      ? "Turning on receiving… Your address goes into the next block. " + (WH.canliMi(o) ? "This usually takes under a minute." : "Nobody is mining right now, so start mining to move it.")
      : o.dugum.hazir ? "Turning on receiving. Your address is written to the chain once, for free, and shows no name, balance or payment."
      : "Receiving turns on by itself as soon as this node is up to date.";
  };
  $("#alKaydol").addEventListener("click", async () => {
    const b = $("#alKaydol"); b.disabled = true; $("#alHata").textContent = "";
    try { await cagir("kaydol"); if (WH.ozet) { WH.ozet.kayit_suruyor = true; kayitCiz(WH.ozet); } }
    catch (err) { $("#alHata").textContent = WH.hataMetni(err); b.disabled = false; }
  });
  $("#alKopya").addEventListener("click", async () => {
    if (!adresBilgi) return;
    const b = $("#alKopya");
    const baglanti = istekBaglantisi();
    if (await WH.kopyala(baglanti || adresBilgi.tam, baglanti ? "Payment link copied" : "Address copied")) {
      $("use", b).setAttribute("href", "#i-tamam"); $("span", b).textContent = "Copied";
      setTimeout(() => { $("use", b).setAttribute("href", "#i-kopya"); $("span", b).textContent = istekBaglantisi() ? "Copy payment link" : "Copy address"; }, 1800);
    }
  });

  /* ---------------- transaction detail ---------------- */
  WH.islemAc = async (id, yukseklik = null) => {
    const kutu = $("#islemIcerik");
    kutu.replaceChildren(el("p", "panel-not", "Loading…"));
    $("#islemBaslik").textContent = "Transaction";
    if (!$("#islemLevha").open) { $("#islemLevha").show(); $("#islemBaslik").focus(); }
    let t;
    try { t = await cagir("islem_ayrinti", { id, yukseklik }); } catch (err) { kutu.replaceChildren(el("p", "hata", WH.hataMetni(err))); return; }
    if (!t) { kutu.replaceChildren(el("p", "panel-not", "This transaction is no longer in the waiting room or on the chain.")); return; }
    const h = t.hareket, benim = !!h, tur = h ? h.tur : "yabanci";
    const bekliyor = t.yukseklik == null;
    const baslik = { gelen: "Payment received", giden: "Payment sent", kendine: "Moved inside your wallet", odul: "Block reward" }[tur] || "Transaction";
    $("#islemBaslik").textContent = baslik;

    const tepe = el("div", "is-tepe " + (tur === "gelen" ? "gelen" : ""));
    const ik = el("span", "olay-ik"); ik.append(ikon({ gelen: "i-al", giden: "i-gonder", kendine: "i-kar" }[tur] || "i-blok"));
    const sag = el("div");
    if (benim && tur !== "kendine") sag.append(el("div", "is-tutar", (tur === "gelen" ? "+" : "−") + bicim(h.tutar) + " ORKO"));
    else sag.append(el("div", "is-tutar gizli-tutar", benim ? "Internal move" : "Amount sealed"));
    const durumYazi = benim && HAL[tur] ? HAL[tur][h.durum](h).slice(0, 2).join(". ") : bekliyor ? "Waiting to be put in a block" : `${t.onay >= WH.KESIN ? "Final · " : ""}${onayYaz(t.onay)}`;
    sag.append(el("div", "is-alt", durumYazi));
    tepe.append(ik, sag);

    const yol = el("div", "is-yol");
    yol.append(yolculukYap(tur === "gelen" ? YOL.gelen : YOL.giden, asamaOnay(h || { tur: "giden", onay: t.onay })));

    const dl = el("dl", "bilgi-liste");
    if (t.yukseklik != null) {
      const b = el("button", "bag", "#" + binlik(t.yukseklik)); b.type = "button";
      b.addEventListener("click", () => { $("#islemLevha").close(); WH.blokAc(t.yukseklik, t.id); });
      WH.satir(dl, "Block", b);
      WH.satir(dl, "Time", new Date(t.zaman * 1000).toLocaleString("en-US"));
    } else WH.satir(dl, "Block", "Not in a block yet");
    WH.satir(dl, "Fee", bicim(t.genel.ucret) + " ORKO");
    // the parts only this wallet knows; "as anyone else sees it" seals them
    const ozel = [];
    if (benim && tur !== "kendine") ozel.push($(".is-tutar", tepe));
    if (benim && h.kim && tur === "giden") ozel.push(WH.satir(dl, "To", h.kim, "hex"));
    if (benim && h.not_metni) ozel.push(WH.satir(dl, "Note", h.not_metni));

    const iki = el("div", "iki-sutun");
    const zincir = el("div", "gorunum zincir");
    const zh = el("h3"); zh.append(ikon("i-blok"), "What the chain stores");
    const zl = el("ul");
    const madde = (ul, ad, deger, kapali) => {
      const li = el("li", kapali ? "kapali" : "");
      const b = el("b");
      if (kapali) b.append(ikon("i-kilit"), deger); else b.append(deger);
      li.append(el("span", null, ad), b); ul.append(li);
    };
    madde(zl, "Transaction ID", WH.hexDugme(t.id, 12, 10));
    madde(zl, "Spent tags (2)", WH.kisaHex(t.genel.nf[0], 10, 6) + "  " + WH.kisaHex(t.genel.nf[1], 10, 6));
    madde(zl, "New sealed notes (2)", WH.kisaHex(t.genel.cm[0], 10, 6) + "  " + WH.kisaHex(t.genel.cm[1], 10, 6));
    madde(zl, "Fee", bicim(t.genel.ucret));
    madde(zl, "Size", t.genel.kanit_silindi
      ? `${WH.boyut(t.genel.govde_boyutu)}. Its proof was checked, then deleted to keep the node small`
      : `${WH.boyut(t.genel.govde_boyutu)} + ${WH.boyut(t.genel.kanit_boyutu)} proof`);
    zincir.append(zh, zl);

    const sen = el("div", "gorunum sen");
    const sh = el("h3"); sh.append(ikon(benim ? "i-kilit-acik" : "i-kilit"), benim ? "Only on your device" : "Hidden from everyone");
    const sl = el("ul");
    if (benim) {
      madde(sl, "Amount", tur === "kendine" ? "Internal" : bicim(h.tutar) + " ORKO");
      madde(sl, "Direction", { gelen: "Received by you", giden: "Sent by you", kendine: "Within your wallet" }[tur] || "–");
      madde(sl, "Note", h.not_metni || "No note");
      madde(sl, "Other side", tur === "gelen" ? "Not known, even to you" : tur === "kendine" ? "Yourself" : WH.kisaHex(h.kim, 10, 6));
    } else {
      madde(sl, "Amount", "Sealed", true);
      madde(sl, "Sender", "Sealed", true);
      madde(sl, "Receiver", "Sealed", true);
      madde(sl, "Note", "Sealed", true);
    }
    sen.append(sh, sl);
    iki.append(zincir, sen);

    // flip your own payment to how everyone else sees it: the private parts seal themselves
    let gozAyar = null;
    if (benim) {
      gozAyar = el("div", "goz-ayar");
      gozAyar.setAttribute("role", "group");
      gozAyar.setAttribute("aria-label", "Point of view");
      const sec = (ad, baska) => {
        const b = el("button", null, ad); b.type = "button";
        b.setAttribute("aria-pressed", String(!baska));
        b.addEventListener("click", () => gorunumCevir(baska));
        return b;
      };
      gozAyar.append(sec("As you see it", false), sec("As anyone else sees it", true));
    }
    let baskaGozu = false;
    const gorunumCevir = (baska) => {
      if (baska === baskaGozu) return;
      baskaGozu = baska;
      $$("button", gozAyar).forEach((b, i) => b.setAttribute("aria-pressed", String((i === 1) === baska)));
      sen.classList.toggle("muhurlu", baska);
      $("use", sh).setAttribute("href", baska ? "#i-kilit" : "#i-kilit-acik");
      sh.lastChild.textContent = baska ? "Hidden from everyone" : "Only on your device";
      ozel.forEach((e, i) => {
        if (e._acik == null) e._acik = e.textContent;
        e.classList.toggle("muhurlu-deger", baska);
        setTimeout(() => (baska ? WH.sakla(e, "Sealed", 520) : WH.coz(e, e._acik, 520)), i * 70);
      });
      $$("li", sl).forEach((li, i) => {
        const b = $("b", li);
        if (!b._acik) b._acik = b.textContent;
        li.classList.toggle("kapali", baska);
        let y = $(".deger", b);
        if (!y) { y = el("span", "deger", b.textContent); b.replaceChildren(y); }
        if (baska) { if (!$("svg", b)) b.prepend(ikon("i-kilit")); setTimeout(() => WH.sakla(y, "Sealed", 520), i * 70); }
        else { $("svg", b)?.remove(); setTimeout(() => WH.coz(y, b._acik, 520), i * 70); }
      });
    };

    // still waiting: it can be called back
    let vazgec = null;
    if (benim && ["bekliyor", "ucret_artti", "kaynak_yok"].includes(h.durum) && h.no != null) {
      vazgec = el("div", "is-iptal");
      const b = el("button", "dugme ikincil", "Try to cancel this payment"); b.type = "button";
      b.addEventListener("click", async () => {
        b.disabled = true;
        try { await WH.dene("iptal", { no: h.no }); $("#islemLevha").close(); WH.bildir("Cancelling. Activity shows how it ends."); }
        catch { b.disabled = false; }
      });
      vazgec.append(b, el("p", "alan-ipucu", "Your coins are sent back to yourself for one fee. If the payment gets into a block first, it can't be undone."));
    }

    kutu.replaceChildren(tepe, yol, dl, ...(vazgec ? [vazgec] : []), ...(gozAyar ? [gozAyar] : []), iki,
      el("p", "alan-ipucu", "The proof shows that the payment follows every rule without revealing who, to whom or how much. The spent tags stop the same coins from being used twice."));
  };

  /* ---------------- settings and lock ---------------- */
  const ayarAc = () => {
    $("#ayarGizle").checked = WH.tercih.gizle;
    $("#ayarSakin").checked = WH.tercih.sakin;
    $("#ayarParola").value = ""; $("#ayarHata").textContent = "";
    $("#ayarKelimeler").hidden = true; $("#ayarKelimeler").replaceChildren();
    $("#ayarLevha").showModal();
  };
  $("#ayarAc").addEventListener("click", ayarAc);
  $("#ayarAcTel").addEventListener("click", ayarAc);
  $("#ayarLevha").addEventListener("close", () => { $("#ayarKelimeler").replaceChildren(); $("#ayarKelimeler").hidden = true; });
  $("#ayarGizle").addEventListener("change", (e) => { WH.tercih.gizle = e.target.checked; localStorage.setItem("wh.gizle", e.target.checked ? "1" : "0"); });
  $("#ayarSakin").addEventListener("change", (e) => {
    WH.tercih.sakin = e.target.checked; localStorage.setItem("wh.sakin", e.target.checked ? "1" : "0");
    document.body.classList.toggle("sakin", WH.tercih.sakin); WH.yay("sakin", WH.tercih.sakin);
  });
  $("#ayarKelimeGoster").addEventListener("click", async () => {
    try {
      const k = await cagir("kelimeleri_goster", { parola: $("#ayarParola").value });
      $("#ayarParola").value = ""; $("#ayarHata").textContent = "";
      const ol = $("#ayarKelimeler");
      ol.replaceChildren(...k.split(" ").map((w) => el("li", null, w)));
      ol.hidden = false;
      setTimeout(() => { ol.replaceChildren(); ol.hidden = true; }, 60000);
    } catch (err) { $("#ayarHata").textContent = WH.hataMetni(err); WH.sars($("#ayarParola")); }
  });
  const kilitle = async () => {
    try { await WH.dene("kilitle"); } catch { return; }
    kapiyaDon();
  };
  const kapiyaDon = () => {
    $$("dialog[open]").forEach((d) => d.close());
    clearTimeout(ipucuZamanlayici);
    akisTemizle(); uyariImza = ""; $("#uyarilar").replaceChildren();
    $("#gonderForm").reset(); $("#gAdresDurum").replaceChildren(); adresDurum = "bos"; $("#alQr").replaceChildren(); $("#alKisa").textContent = "…"; $("#islemIcerik").replaceChildren();
    adresBilgi = null; oncekiOzet = null; $("#alIstek").open = false; $("#alTutar").value = ""; $("#alNot").value = ""; gbImza = ""; evImza = "";
    git("ac");
  };
  $("#kilitleDugme").addEventListener("click", kilitle);
  $("#kilitleHizli").addEventListener("click", kilitle);
  $$("dialog.levha").forEach((d) => d.addEventListener("click", (e) => { if (e.target === d) d.close(); }));

  /* ---------------- start ---------------- */
  (async () => {
    WH.bilgi = await cagir("baslangic");
    document.body.classList.toggle("masaustu", !!WH.bilgi.masaustu);
    cagir("ozet").then((o) => kapiDugumCiz(o.dugum), () => {});
    if (WH.bilgi.acik) await cuzdanaGir(false);
    else git(WH.bilgi.kasa_var ? "ac" : "karsilama");
  })();
})();
