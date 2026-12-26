/* Fake backend for browser previews only. Never runs inside the app (Tauri).
   ?demo : unlocked wallet with history in every state.   ?bos : unlocked, empty chain.
   ?uyari : with every warning.   ?hata : the node could not start.   ?mobil : no window buttons. */
(() => {
  if (window.__TAURI__) return;
  const B = 100000000, UCRET = 100000, BLOK = 12, OLGUN = 5, KESIN = 11, AZAMI = 12;
  const q = new URLSearchParams(location.search), demo = q.has("demo") || q.has("uyari");
  const dinleyiciler = {};
  const yay = (ad, veri) => (dinleyiciler[ad] || []).forEach((f) => f({ payload: veri }));
  const SOZ = "paper ink folder margin quiet forest road trace north wind star light shield seal seed creek stone sand hill sea cloud mist ledger".split(" ");
  const kel = () => Array.from({ length: 24 }, () => SOZ[Math.floor(Math.random() * SOZ.length)]).join(" ");
  const hex = (n = 64) => Array.from({ length: n }, () => "0123456789abcdef"[Math.floor(Math.random() * 16)]).join("");
  const adresYap = () => "orko1q" + Array.from({ length: 58 }, () => "qpzry9x8gf2tvdw0s3jn54khce6mua7l"[Math.floor(Math.random() * 32)]).join("");
  const bekle = (ms) => new Promise((r) => setTimeout(r, ms));
  const s = {
    kasa: demo || q.has("bos"), acik: demo || q.has("bos"), kelimeler: kel(), adres: adresYap(), kayitli: demo, kayit: false,
    hal: q.has("hata") ? "hata" : "aciliyor", yuzde: demo || q.has("bos") ? 100 : 0, cevrimdisi: false,
    kaz: demo, cekirdek: 6, oto: null, bloklar: [], havuz: [], h: [], no: 1, plan: null, sonBlok: Date.now(),
  };
  if (s.yuzde === 100) s.hal = "acik";
  const yuk = () => s.bloklar.length - 1;
  const odul = (h) => 429153442 - h * 1000;
  const islemYap = () => ({ id: hex(), nf: [hex(), hex()], cm: [hex(), hex()], ucret: UCRET, govde_boyutu: 3700, kanit_boyutu: 109000, kanit_silindi: false, benim: true });
  const blokEkle = (zaman) => {
    const h = s.bloklar.length, tx = s.havuz.splice(0);
    s.bloklar.push({ h, kimlik: hex(), zaman: Math.floor(zaman / 1000), tx, benim: h > 0 && h % 3 !== 0, onceki: h ? s.bloklar[h - 1].kimlik : "0".repeat(64) });
    for (const x of s.h) if (x.yukseklik == null && tx.some((t) => t.id === x.id)) x.yukseklik = h;
    if (h > 0 && h % 3) s.h.push({ tur: "odul", anahtar: "odul-" + h, tutar: odul(h), yukseklik: h });
    if (s.kayit) { s.kayit = false; s.kayitli = true; }
    if (s.plan && ++s.plan.tur > s.plan.toplam) { const p = s.plan; s.plan = null; ode(p.adres, p.tutar, p.not_metni); }
  };
  const ode = (kim, tutar, not, tur = "giden", durum) => {
    const t = islemYap(); s.havuz.push(t);
    s.h.push({ tur, anahtar: tur + "-" + s.no, tutar, ucret: UCRET, yukseklik: null, not_metni: not, kim: tur === "giden" ? kim : "", id: t.id, no: tur === "giden" ? s.no : null, zorla: durum });
    s.no++;
    return t.id;
  };
  blokEkle(Date.now() - 3600e3);
  if (demo) for (let i = 1; i <= 40; i++) {
    if (i === 20) ode(adresYap(), 6 * B, "rent share");
    if (i === 26) ode("", 12 * B, "concert tickets", "gelen");
    if (i === 37) ode("", 2.5 * B, "two teas", "gelen");
    if (i === 38) ode(adresYap(), 1 * B, "", "giden", "iptal");
    blokEkle(Date.now() - (41 - i) * 30e3);
  }
  if (demo) { ode(adresYap(), 0.75 * B, "coffee"); ode("", 3 * B, "thanks!", "gelen"); }
  if (q.has("uyari")) { ode("", 5 * B, "", "gelen", "dustu"); ode(adresYap(), 4 * B, "", "giden", "ucret_artti"); }
  const hareket = (x) => {
    const onay = x.yukseklik == null ? 0 : yuk() - x.yukseklik + 1, oner = Math.min(KESIN, 3);
    let durum = x.zorla;
    if (!durum) durum = x.tur === "odul" ? (onay > OLGUN ? "hazir" : "olgunlasiyor") : !onay ? "bekliyor" : onay >= KESIN ? "kesin" : x.tur === "gelen" ? (onay >= oner ? "guvenli" : "onaylaniyor") : "odendi";
    return { not_metni: "", kim: "", id: "", no: null, ucret: 0, ...x, onay, onerilen_onay: oner, durum, zaman: x.yukseklik == null ? null : s.bloklar[x.yukseklik].zaman };
  };
  const ozet = () => {
    if (s.acik && s.hal === "acik" && !s.kayitli) s.kayit = true; // receiving turns itself on
    const h = s.acik ? s.h.map(hareket).sort((a, b) => (b.yukseklik ?? 1e9) - (a.yukseklik ?? 1e9)) : [];
    const top = (f) => h.filter(f).reduce((a, x) => a + x.tutar, 0);
    const olgun = top((x) => x.durum === "olgunlasiyor"), giden = top((x) => x.tur === "giden" && x.durum !== "iptal");
    const harc = Math.max(0, top((x) => x.durum === "hazir" || (x.tur === "gelen" && x.onay)) - giden), ua = q.has("uyari");
    return {
      acik: s.acik, dugum: { hal: s.hal, hata: s.hal === "hata" ? "Could not connect through Tor. Check your internet connection. Orko never falls back to an open connection." : null, yuzde: s.yuzde, cevrimdisi: s.cevrimdisi, ilk: true, hazir: s.hal === "acik", giden: demo ? 3 : 0, gelen: demo ? 1 : 0, son_blok_yasi: Math.floor((Date.now() - s.sonBlok) / 1000) },
      uyari: { catal: ua ? 38 : null, bolunme: false, yavas: ua, disk: ua ? "x" : null, tor: ua ? "x" : null, cuzdan: null, geri_alinan: ua ? 1 : 0 },
      harcanabilir: harc, olgunlasan: olgun, kilitli: top((x) => x.tur === "giden" && x.durum === "bekliyor"), azami_gonderim: harc, birlesmeden: Math.min(harc, 9 * B), ucret: UCRET,
      yukseklik: yuk(), taranan: yuk(), kayitli: s.kayitli, kayit_suruyor: s.kayit, madencilik: s.kaz,
      kazim: s.kaz ? { hiz: 61 * s.cekirdek, tam_kip: false, bekliyor: false, oto: false, hata: null } : null, bulunan: 0, havuz: s.havuz.length, plan: s.plan, hareketler: h,
      blok_sn: BLOK, olgunluk: OLGUN, kesin: KESIN, cekirdek: s.cekirdek, azami_cekirdek: AZAMI, oto_kaz: !!s.oto, oto_soruldu: s.oto !== null || demo,
    };
  };
  const blokOzet = (b) => ({
    yukseklik: b.h, kimlik: b.kimlik, zaman: b.zaman, islem_sayisi: b.tx.length, kayit_sayisi: b.h === 12 ? 2 : 0, islemler: b.tx.map((t) => t.id), boyut: 160 + b.tx.length * 112700,
    odul: b.h ? odul(b.h) + b.tx.length * UCRET : 0, ucretler: b.tx.length * UCRET, zorluk: 4096 + b.h * 7, benim: b.benim, benim_islemler: b.tx.map((t) => t.id),
  });
  setInterval(() => {
    if (s.hal === "aciliyor") { s.yuzde = Math.min(100, s.yuzde + 20); if (s.yuzde === 100) s.hal = "acik"; }
    let yeni = false;
    if ((s.kaz || demo) && s.acik && Date.now() - s.sonBlok > BLOK * 1000) { s.sonBlok = Date.now(); blokEkle(Date.now()); yeni = true; }
    yay("ozet", ozet());
    if (yeni) yay("olay", { tur: "blok", blok: blokOzet(s.bloklar[yuk()]) });
  }, 1000);
  const qr = () => {
    let r = "";
    for (let y = 0; y < 33; y++) for (let x = 0; x < 33; x++) if ((x * 7 + y * 13 + ((x * y) % 5)) % 3 === 0) r += `<rect x="${x}" y="${y}" width="1" height="1"/>`;
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 33 33" shape-rendering="crispEdges" fill="#07090D">${r}</svg>`;
  };
  const parolaBak = (p) => { if (p.length < 8) throw "Wrong password."; };
  const basladi = Date.now();
  const komut = {
    baslangic: () => ({ kasa_var: s.kasa, acik: s.acik, masaustu: !q.has("mobil"), onceki_var: !!s.onceki }),
    yeni_ag: () => { s.onceki = { kasa: s.kasa }; s.kasa = false; },
    test_agina_gec: () => { throw "The Orko test network opens on 15 January 2027. Until then, use a test network of your own or a join code."; },
    onceki_aga_don: () => { if (!s.onceki) throw "There is no earlier network on this computer."; const k = s.kasa; s.kasa = s.onceki.kasa; s.onceki = { kasa: k }; },
    dugum_yeniden: ({ cevrimdisi }) => { s.hal = "aciliyor"; s.yuzde = 0; s.cevrimdisi = cevrimdisi; s.acik = false; s.kaz = false; },
    aga_katil: ({ kod }) => { if (!/^((orko|whitehush):)?\d+@.+\.onion:\d+$/.test(kod.trim())) throw "This is not a valid join code. Copy it again from the other computer."; s.kasa = false; },
    katilma_kodu: () => "orko:1797840000@" + "abcdefg2".repeat(7) + ".onion:9333",
    es_ekle: ({ adres }) => { if (!adres.includes(".onion:")) throw "Enter a Tor address like abc….onion:9333."; },
    yeni_kelimeler: () => (s.kelimeler = kel()),
    kelimeler_gecerli: ({ kelimeler }) => kelimeler.split(" ").length === 24,
    cuzdan_kur: async () => { await bekle(700); s.kasa = s.acik = true; },
    cuzdan_ac: async ({ parola }) => { await bekle(600); parolaBak(parola); s.acik = true; },
    kilitle: () => { s.acik = false; s.kaz = false; },
    kelimeleri_goster: async ({ parola }) => { await bekle(400); parolaBak(parola); return s.kelimeler; },
    ozet,
    adres: async () => { await bekle(200); return { tam: s.adres, qr: qr() }; },
    istek_qr: async ({ baglanti }) => { if (!baglanti.startsWith("orko:" + s.adres)) throw "This payment link is not for your address."; return qr(); },
    adres_denetle: ({ adres }) => /^orko1.{50,}$/.test(adres) ? { durum: adres === s.adres ? "kendin" : adres.endsWith("q") ? "kayitsiz" : "gecerli", kisa: adres.slice(0, 10) + "…" + adres.slice(-8) } : { durum: adres.startsWith("orko1") ? "saglama" : "bicim", kisa: "" },
    kaydol: () => { s.kayit = true; },
    gonder: async ({ adres, tutar, notMetni }) => {
      await bekle(900);
      if (tutar > 9 * B) { s.plan = { adres, tutar, not_metni: notMetni, tur: 1, toplam: 2 }; return "plan"; }
      return ode(adres, tutar, notMetni);
    },
    iptal: ({ no }) => { const x = s.h.find((y) => y.no === no); x.zorla = "iptal_bekliyor"; },
    plan_iptal: () => { s.plan = null; },
    madencilik: ({ acik }) => { s.kaz = acik; s.sonBlok = Date.now(); },
    cekirdek: ({ n }) => (s.cekirdek = n),
    oto_kaz: ({ acik }) => { s.oto = acik; },
    ag_durumu: () => ({ yukseklik: yuk(), zorluk: 4400, dagitilan: 171 * B, ana_arz: 18e6 * B, taban_odul: B / 10, sonraki_odul: odul(yuk() + 1), havuz: s.havuz.length, toplam_islem: 7, adres_sayisi: 5, ort_blok_sn: 31.2, blok_sn: 30, olgunluk: OLGUN, kesin: KESIN }),
    bloklar: ({ son, adet }) => { const r = []; for (let h = Math.min(son ?? yuk(), yuk()); h >= 0 && r.length < adet; h--) r.push(blokOzet(s.bloklar[h])); return r; },
    blok_ayrinti: ({ yukseklik }) => { const b = s.bloklar[yukseklik]; return b ? { ozet: blokOzet(b), onceki: b.onceki, icerik_kok: hex(), durum_kok: hex(), nonce: "9223372036854775807", surum: 1, islemler: b.tx, onay: yuk() - yukseklik + 1 } : null; },
    islem_ayrinti: ({ id }) => {
      const b = s.bloklar.find((x) => x.tx.some((t) => t.id === id)), t = (b ? b.tx : s.havuz).find((x) => x.id === id), h = s.h.find((x) => x.id === id);
      return t ? { id, yukseklik: b ? b.h : null, zaman: b ? b.zaman : null, onay: b ? yuk() - b.h + 1 : 0, genel: t, hareket: h ? hareket(h) : null } : null;
    },
    ara: ({ metin }) => (s.bloklar[+metin.replace("#", "")] ? { yukseklik: +metin.replace("#", ""), islem: null } : null),
    sistem: () => ({ isletim: "Windows 11 Pro", islemci: "Preview CPU", cekirdek: AZAMI, cpu_yuzde: 24, uygulama_cpu: s.kaz ? 7 : 0.4, bellek_toplam: 32 * 1024 ** 3, bellek_kullanilan: 14 * 1024 ** 3, uygulama_bellek: 410 * 1024 ** 2, disk_bos: 412 * 1024 ** 3, disk_toplam: 954 * 1024 ** 3, veri_boyutu: 2.4 * 1024 ** 2, veri_klasoru: "C:\\Users\\you\\AppData\\Roaming\\network.orko.app\\yerel", calisma_sn: Math.floor((Date.now() - basladi) / 1000), surum: "0.1.0" }),
  };
  /* swaps */
  const kodYap = (on) => on + "1" + Array.from({ length: 260 }, () => "qpzry9x8gf2tvdw0s3jn54khce6mua7l"[Math.floor(Math.random() * 32)]).join("");
  const tk = (o) => ({ kimlik: hex(32), yapan: true, orko: 1000 * B, sat: 1000000, btc_ag: "bitcoin", not: "", htlc_adresi: null, kod: null, btc_hedef: "bc1qexample", btc_iade: 900288, olusturma: Math.floor(Date.now() / 1000) - 3600, iptal_olur: false, bitti: false, ...o });
  s.takaslar = demo ? [
    tk({ rol: "satici", hal: "tamam", bitti: true, olusturma: Math.floor(Date.now() / 1000) - 86400 * 3 }),
    tk({ rol: "alici", hal: "iade", bitti: true, orko: 250 * B, sat: 240000, btc_ag: "testnet", olusturma: Math.floor(Date.now() / 1000) - 86400 }),
    tk({ rol: "satici", hal: "orko-kilitli", orko: 4200 * B, sat: 3900000, yapan: false }),
    tk({ rol: "alici", hal: "btc-bekleniyor", yapan: false, orko: 800 * B, sat: 760000, htlc_adresi: "bc1q" + "x8gf2tvdw0s3jn54khce6mua7lqpzry9x8gf2tvdw0s3jn54khce6", kod: kodYap("orkokabul"), iptal_olur: true }),
    tk({ rol: "satici", hal: "teklif", orko: 1500 * B, sat: 1420000, kod: kodYap("orkoteklif"), iptal_olur: true }),
  ] : [];
  Object.assign(komut, {
    takas_listesi: async () => { await bekle(120); return { takaslar: [...s.takaslar].reverse(), hata: q.has("uyari") ? "Could not reach a Bitcoin server (electrum.blockstream.info:50001): timed out" : null, sunucu: s.btcSunucu || null }; },
    takas_yenile: async () => { await bekle(800); },
    takas_teklif: async ({ rol, orko, sat, btcAg, btcHedef }) => {
      await bekle(700);
      if (!/^(bc1|tb1)/.test(btcHedef)) throw "That Bitcoin address is not valid for this network.";
      const kod = kodYap("orkoteklif");
      s.takaslar.push(tk({ rol, hal: "teklif", orko, sat, btc_ag: btcAg, btc_hedef: btcHedef, kod, iptal_olur: true, olusturma: Math.floor(Date.now() / 1000) }));
      return kod;
    },
    takas_teklif_oku: ({ kod }) => { if (kod.length < 60) throw "This is not a valid offer code. Check that it was copied whole."; return { rol: "alici", orko: 600 * B, sat: 580000, btc_ag: "bitcoin" }; },
    takas_kabul: async ({ btcHedef }) => {
      await bekle(700);
      if (!/^(bc1|tb1)/.test(btcHedef)) throw "That Bitcoin address is not valid for this network.";
      s.takaslar.push(tk({ rol: "alici", hal: "btc-bekleniyor", yapan: false, orko: 600 * B, sat: 580000, htlc_adresi: "bc1q" + hex(54), kod: kodYap("orkokabul"), iptal_olur: true, olusturma: Math.floor(Date.now() / 1000) }));
      return kodYap("orkokabul");
    },
    takas_kabul_isle: async ({ kod }) => {
      await bekle(500);
      const t = s.takaslar.find((x) => x.hal === "teklif");
      if (!t || !kod.startsWith("orkokabul1")) throw "This acceptance is for an offer you did not make here.";
      Object.assign(t, { hal: "btc-bekleniyor", kod: null });
    },
    takas_iptal: ({ kimlik }) => { Object.assign(s.takaslar.find((x) => x.kimlik === kimlik), { hal: "iptal", bitti: true, kod: null, iptal_olur: false, htlc_adresi: null }); },
    takas_sil: ({ kimlik }) => { s.takaslar = s.takaslar.filter((x) => x.kimlik !== kimlik); },
    takas_sunucu: ({ sunucu }) => { if (sunucu && !/:\d+$/.test(sunucu)) throw "Write the server as host:port."; s.btcSunucu = sunucu; },
  });
  const pencere = { minimize: async () => {}, toggleMaximize: async () => {}, close: async () => {}, isMaximized: async () => false };
  window.__TAURI__ = {
    core: { invoke: async (ad, arg = {}) => { const f = komut[ad]; if (!f) throw "unknown command " + ad; return f(arg); } },
    event: { listen: async (ad, f) => { (dinleyiciler[ad] ||= []).push(f); return () => {}; } },
    window: q.has("mobil") ? undefined : { getCurrentWindow: () => pencere },
  };
})();
