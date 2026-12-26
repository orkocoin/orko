/* Explorer and Node pages. Everything here reads the node on this device only. */
(() => {
  "use strict";
  const { $, $$, el, ikon, bicim, binlik, cagir } = WH;
  const kucuk = (yazi) => el("small", null, yazi);

  /* ======================= EXPLORER ======================= */
  let gzSayfa = 0, gzSatir = 8, gzUst = 0, gzSecili = null, gzYuk = 0;

  const istatistik = async () => {
    let a;
    try { a = await cagir("ag_durumu"); } catch { return; }
    gzUst = a.yukseklik;
    const dl = $("#gzIstatistik"), eski = new Map($$("div", dl).map((d) => [$("dt", d).textContent, $("dd", d).textContent]));
    dl.replaceChildren();
    const ekle = (ad, deger, ek) => {
      const dd = WH.satir(dl, ad, deger);
      if (ek) dd.append(kucuk(ek));
      if (eski.size && eski.get(ad) !== dd.textContent) WH.canlan(dd, "cevir");
    };
    ekle("Height", "#" + binlik(a.yukseklik));
    ekle("Block time", a.ort_blok_sn ? a.ort_blok_sn.toFixed(1) + " s" : "–", "avg");
    ekle("Next reward", WH.kisaBicim(a.sonraki_odul), "ORKO");
    ekle("Waiting", binlik(a.havuz), a.havuz === 1 ? "tx" : "txs");
    ekle("Transactions", binlik(a.toplam_islem));
    ekle("Coins mined", WH.kisaBicim(a.dagitilan), `of ${WH.kisaBicim(a.ana_arz)}`);
    ekle("Addresses", binlik(a.adres_sayisi));
  };

  const satirSay = () => {
    const h = $("#gzTabloKutu").clientHeight;
    return Math.max(3, Math.floor((h - 36) / 46));
  };

  const tablo = async (canlan = false) => {
    gzSatir = satirSay();
    const ust = gzUst || (WH.ozet ? WH.ozet.yukseklik : 0);
    const son = Math.max(0, ust - gzSayfa * gzSatir);
    let l;
    try { l = await cagir("bloklar", { son, adet: gzSatir }); } catch { return; }
    const toplamSayfa = Math.max(1, Math.ceil((ust + 1) / gzSatir));
    $("#gzSayfaNo").textContent = `${gzSayfa + 1} / ${toplamSayfa}`;
    $("#gzSayfa [data-yon='-1']").disabled = gzSayfa === 0;
    $("#gzSayfa [data-yon='1']").disabled = gzSayfa >= toplamSayfa - 1;
    const tb = $("#gzSatirlar");
    tb.replaceChildren(...l.map((b, i) => {
      const tr = el("tr");
      tr.tabIndex = 0;
      tr.dataset.h = b.yukseklik;
      if (b.yukseklik === gzSecili) tr.classList.add("secili");
      if (canlan && i === 0 && gzSayfa === 0) tr.classList.add("yeni");
      const ilk = el("td", "rakam", "#" + binlik(b.yukseklik));
      if (b.benim_islemler.length) ilk.append(el("span", "cip sen", "Your tx"));
      tr.append(ilk,
        el("td", null, WH.once(b.zaman * 1000)),
        el("td", "sag rakam", String(b.islem_sayisi)),
        el("td", "sag rakam", WH.boyut(b.boyut)),
        el("td", "sag rakam", bicim(b.odul)),
        el("td", "rakam", WH.kisaHex(b.kimlik, 6, 4)));
      const ac = () => blokGoster(b.yukseklik);
      tr.addEventListener("click", ac);
      tr.addEventListener("keydown", (e) => { if (e.key === "Enter") ac(); });
      return tr;
    }));
  };

  const ayrintiKutu = $("#gzAyrinti");
  const ayrintiKapat = () => ayrintiKutu.classList.remove("acik");
  const bos = (baslik, yazi, ik = "i-blok") => {
    const d = el("div", "gz-bos");
    d.append(ikon(ik), el("b", null, baslik), el("span", null, yazi));
    return d;
  };

  const blokGoster = async (h, vurguTx) => {
    gzSecili = h;
    $$("#gzSatirlar tr").forEach((tr) => tr.classList.toggle("secili", +tr.dataset.h === h));
    ayrintiKutu.classList.add("acik");
    let a;
    try { a = await cagir("blok_ayrinti", { yukseklik: h }); } catch (e) { ayrintiKutu.replaceChildren(bos("Could not read the block", WH.hataMetni(e), "i-uyari")); return; }
    if (!a) { ayrintiKutu.replaceChildren(bos("No such block", `The chain is at #${binlik(gzUst)}.`, "i-uyari")); return; }
    const o = a.ozet;

    const ust = el("div", "ay-ust");
    const h3 = el("h3", null, "Block #" + binlik(o.yukseklik));
    h3.append(kucuk(a.onay >= WH.KESIN ? "Final" : `${a.onay} confirmation${a.onay === 1 ? "" : "s"}`));
    const geri = el("button", "ikon-dugme kucuk ay-geri"); geri.type = "button"; geri.setAttribute("aria-label", "Back to list"); geri.append(ikon("i-sol"));
    geri.addEventListener("click", ayrintiKapat);
    ust.append(h3, geri);
    const etiket = el("div");
    if (o.benim) etiket.append(el("span", "cip blok", "You found this block"));
    if (o.benim_islemler.length) etiket.append(el("span", "cip sen", `Your transaction${o.benim_islemler.length > 1 ? "s" : ""} inside`));
    if (etiket.children.length) etiket.firstChild.style.marginLeft = "0";

    const dl = el("dl", "bilgi-liste");
    WH.satir(dl, "Hash", WH.hexDugme(o.kimlik, 14, 10), "hex");
    if (o.yukseklik > 0) {
      const onceki = el("button", "bag", "#" + binlik(o.yukseklik - 1)); onceki.type = "button";
      onceki.addEventListener("click", () => blokGoster(o.yukseklik - 1));
      const dd = WH.satir(dl, "Previous", onceki);
      dd.append(" ", kucuk(WH.kisaHex(a.onceki, 8, 6)));
    }
    WH.satir(dl, "Time", new Date(o.zaman * 1000).toLocaleString("en-US"));
    WH.satir(dl, "Transactions", String(o.islem_sayisi));
    if (o.kayit_sayisi) WH.satir(dl, "Addresses turned on", String(o.kayit_sayisi));
    WH.satir(dl, "Size", WH.boyut(o.boyut));
    const odul = WH.satir(dl, "Miner received", bicim(o.odul) + " ORKO");
    odul.append(" ", kucuk(`of which fees ${bicim(o.ucretler)}`));
    WH.satir(dl, "Difficulty", binlik(Math.round(o.zorluk)));
    WH.satir(dl, "Nonce", a.nonce, "hex");
    WH.satir(dl, "Version", String(a.surum));
    WH.satir(dl, "Content root", WH.kisaHex(a.icerik_kok, 14, 10), "hex");
    WH.satir(dl, "State root", WH.kisaHex(a.durum_kok, 14, 10), "hex");

    const parcalar = [ust, etiket, dl];
    const txBaslik = el("div", "ay-bolum");
    txBaslik.append(el("span", null, `Transactions (${a.islemler.length})`));
    parcalar.push(txBaslik);
    if (!a.islemler.length) parcalar.push(el("p", "alan-ipucu", "No payments in this block. Only the miner's reward."));
    else {
      const ul = el("ul", "tx-liste");
      a.islemler.forEach((t) => {
        const li = el("li"), b = el("button" , t.benim ? "benim" : "");
        b.type = "button";
        const id = el("span", "hex", t.id);
        const sag = el("span", "rakam", bicim(t.ucret) + " fee");
        sag.style.fontSize = "12px"; sag.style.color = "var(--ayaz)";
        b.append(id, sag, kucuk(`2 spent tags · 2 sealed notes · ${WH.boyut(t.govde_boyutu + t.kanit_boyutu)}${t.kanit_silindi ? " · proof deleted" : ""}`));
        if (t.benim) $("small", b).prepend(el("span", "cip sen", "Yours"), " ");
        if (t.benim) $("small .cip", b).style.marginLeft = "0";
        b.addEventListener("click", () => WH.islemAc(t.id, o.yukseklik));
        li.append(b); ul.append(li);
        if (vurguTx && t.id === vurguTx) setTimeout(() => { b.scrollIntoView({ block: "nearest" }); WH.canlan(b, "vurgu"); }, 60);
      });
      parcalar.push(ul);
    }
    parcalar.push(el("p", "alan-ipucu", "The reward and the fees are the only public amounts. Who received them stays sealed."));
    ayrintiKutu.replaceChildren(...parcalar);
    ayrintiKutu.scrollTop = 0;
  };

  $$("#gzSayfa [data-yon]").forEach((b) => b.addEventListener("click", () => { gzSayfa = Math.max(0, gzSayfa + +b.dataset.yon); tablo(); }));
  $("#gzTabloKutu").addEventListener("wheel", (e) => {
    if (Math.abs(e.deltaY) < 30) return;
    e.preventDefault();
    clearTimeout(gzYuk);
    gzYuk = setTimeout(() => { const s = gzSayfa + (e.deltaY > 0 ? 1 : -1); if (s >= 0 && s * gzSatir <= gzUst) { gzSayfa = s; tablo(); } }, 40);
  }, { passive: false });
  new ResizeObserver(() => { if (WH.sekme === "gezgin" && satirSay() !== gzSatir) tablo(); }).observe($("#gzTabloKutu"));

  $("#gzAra").addEventListener("submit", async (e) => {
    e.preventDefault();
    const m = $("#gzAraGirdi").value.trim();
    if (!m) return;
    let r;
    try { r = await cagir("ara", { metin: m }); } catch (err) { WH.bildir(WH.hataMetni(err), "i-uyari"); return; }
    if (!r) {
      ayrintiKutu.classList.add("acik");
      ayrintiKutu.replaceChildren(bos("Nothing found", "Try a block number, or at least 6 characters of a block hash or transaction ID.", "i-ara"));
      WH.sars($("#gzAra"));
      return;
    }
    await blokGoster(r.yukseklik, r.islem);
    if (r.islem) WH.islemAc(r.islem, r.yukseklik);
  });

  WH.on("blokAc", ({ h, islem }) => {
    gzSayfa = Math.max(0, Math.floor(((gzUst || h) - h) / Math.max(1, gzSatir)));
    tablo();
    blokGoster(h, islem);
  });
  WH.on("sekme", async (ad) => {
    if (ad !== "gezgin") { ayrintiKapat(); return; }
    await istatistik();
    tablo();
  });
  WH.on("blok", () => {
    if (WH.sekme !== "gezgin") return;
    istatistik().then(() => { if (gzSayfa === 0) tablo(true); });
  });

  /* ======================= NODE ======================= */
  let dugumZaman = 0, kodVar = "";
  const olcum = (kutu, yazi, tum, biz, alt) => {
    $(".olcum-ust b", kutu).textContent = yazi;
    $(".tum", kutu).style.width = Math.min(100, tum) + "%";
    $(".biz", kutu).style.width = Math.min(100, biz) + "%";
    const s = $("small", kutu);
    s.replaceChildren();
    s.append(alt[0], el("b", null, alt[1]), alt[2] || "");
  };
  const dugumYaz = async () => {
    let s, a;
    try { [s, a] = await Promise.all([cagir("sistem"), cagir("ag_durumu")]); } catch { return; }
    const o = WH.ozet || {};

    const dg = $("#dgListe"); dg.replaceChildren();
    const d = o.dugum || {};
    WH.satir(dg, "Network", "Test network").append(" ", kucuk(d.ilk ? "started on this device" : "joined"));
    WH.satir(dg, "Mode", "Full node. Checks the proof of every payment itself.");
    WH.satir(dg, "Height", "#" + binlik(a.yukseklik));
    WH.satir(dg, "Latest block", WH.once(Date.now() - (d.son_blok_yasi || 0) * 1000));
    WH.satir(dg, "Waiting room", `${a.havuz} transaction${a.havuz === 1 ? "" : "s"}`);
    WH.satir(dg, "Running for", WH.sure(s.calisma_sn));
    WH.satir(dg, "Data on disk", WH.boyut(s.veri_boyutu));
    WH.satir(dg, "Data folder", s.veri_klasoru, "hex");
    WH.satir(dg, "Version", "Orko " + s.surum);
    const hap = $("#dgDurum");
    hap.textContent = d.cevrimdisi ? "Offline" : d.hazir ? "Up to date" : d.giden + d.gelen ? "Catching up" : "Looking for nodes";
    hap.className = "durum-hap " + (d.hazir && !d.cevrimdisi ? "iyi" : "bekliyor");

    const ag = $("#agListe"); ag.replaceChildren();
    const es = d.giden + d.gelen;
    WH.satir(ag, "Connected nodes", String(es || 0)).append(" ", kucuk(es ? `${d.giden} outgoing, ${d.gelen} incoming` : d.ilk ? "not needed: this device started the network" : "searching"));
    WH.satir(ag, "Private connection", d.cevrimdisi ? "Off (offline)" : o.uyari && o.uyari.tor ? "Tor stopped; restarting" : "Tor");
    WH.satir(ag, "Block time", `${a.blok_sn} s`).append(" ", kucuk("on average; each one is a surprise"));
    WH.satir(ag, "Difficulty", binlik(Math.round(a.zorluk)));
    WH.satir(ag, "Next block reward", bicim(a.sonraki_odul) + " ORKO");
    WH.satir(ag, "Reward unlocks after", `${a.olgunluk} blocks`);
    WH.satir(ag, "Payments are final after", `${a.kesin} confirmations`);
    WH.satir(ag, "Proofs", "One STARK proof per payment, quantum-resistant");

    if (!kodVar) {
      try { kodVar = (await cagir("katilma_kodu")) || ""; } catch { kodVar = ""; }
      $("#dgKod").value = kodVar; $("#dgKodKopya").disabled = !kodVar;
    }

    const ch = $("#cihazListe"); ch.replaceChildren();
    WH.satir(ch, "System", s.isletim);
    WH.satir(ch, "Processor", s.islemci || "Unknown");
    WH.satir(ch, "Cores", String(s.cekirdek));
    WH.satir(ch, "Mining", o.madencilik ? `On, ${o.cekirdek} of ${o.azami_cekirdek} cores, ${WH.hizYaz(o)}` : "Off");
    // Expected time to a block: difficulty is the average number of tries per block.
    const hiz = (o.kazim && o.kazim.hiz) || 0, agHizi = a.zorluk / Math.max(1, a.ort_blok_sn || a.blok_sn);
    if (o.madencilik && hiz > 0 && a.zorluk > 0) {
      const sn = a.zorluk / hiz, pay = Math.min(100, (hiz / Math.max(hiz, agHizi)) * 100);
      WH.satir(ch, "Your blocks", "About one every " + WH.uzunSure(sn)).append(" ", kucuk(`on average, if the network stays as it is. You do about ${pay < 1 ? pay.toFixed(2) : Math.round(pay)}% of all mining.`));
    }

    olcum($("#olcCpu"), Math.round(s.cpu_yuzde) + "%", s.cpu_yuzde, s.uygulama_cpu, ["Orko uses ", s.uygulama_cpu.toFixed(1) + "%", " of the processor"]);
    const bt = s.bellek_toplam || 1;
    olcum($("#olcBellek"), `${WH.boyut(s.bellek_kullanilan)} / ${WH.boyut(bt)}`, (s.bellek_kullanilan / bt) * 100, (s.uygulama_bellek / bt) * 100, ["Orko uses ", WH.boyut(s.uygulama_bellek), ""]);
    const dt = s.disk_toplam || 1, dk = dt - s.disk_bos;
    olcum($("#olcDisk"), `${WH.boyut(s.disk_bos)} free`, (dk / dt) * 100, (s.veri_boyutu / dt) * 100, ["Wallet and chain data take ", WH.boyut(s.veri_boyutu), ""]);
  };
  WH.on("sekme", (ad) => {
    clearInterval(dugumZaman);
    if (ad === "dugum") { kodVar = ""; dugumYaz(); dugumZaman = setInterval(() => { if (!document.hidden) dugumYaz(); }, 2000); }
  });
  $("#dgKodKopya").addEventListener("click", () => WH.kopyala(kodVar, "Join code copied"));
  $("#dgEsForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const h = $("#dgEsHata"); h.textContent = "";
    try { await cagir("es_ekle", { adres: $("#dgEs").value }); $("#dgEs").value = ""; WH.bildir("Node added. Connecting can take a minute."); }
    catch (err) { h.textContent = WH.hataMetni(err); WH.sars(e.target); }
  });
})();
