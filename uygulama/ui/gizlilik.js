/* Privacy, made visible with redaction bars: what the owner reads, the network only sees as black.
   - WH.coz / WH.sakla       a value's bar lifts (coz) or comes down over it (sakla), in two hard steps
   - WH.muhurSahnesi(form)   the send sheet seals the payment, proves it, and shows what the chain keeps
   - WH.kalkanSahnesi(kutu)  the privacy sheet: an example payment on your device vs. on the network
   - WH.zarflarUcur          kept as a no-op for callers from the old design */
(() => {
  "use strict";
  const { el } = WH;
  const GLIF = "0123456789abcdef";
  const rastgele = (n) => Array.from({ length: n }, () => GLIF[(Math.random() * 16) | 0]).join("");
  const bekle = (ms) => new Promise((r) => setTimeout(r, WH.sakinMi() ? 0 : ms));
  const ADIM = 340; // how long a veil takes to settle over a value (see .kr in stil.css)

  /** The bar comes down over `e`; underneath, the text becomes `son` (still read by screen readers). */
  WH.sakla = (e, son = "Sealed", gecikme = 0) => new Promise((bitti) => {
    if (!e) return bitti();
    setTimeout(() => {
      e.classList.add("kr", "kara");
      setTimeout(() => { if (son != null) e.textContent = son; bitti(); }, WH.sakinMi() ? 0 : ADIM);
    }, WH.sakinMi() ? 0 : Math.min(gecikme, 600));
  });
  /** `e` shows `hedef` under a bar, then the bar lifts. */
  WH.coz = (e, hedef, sure = 600) => new Promise((bitti) => {
    if (!e) return bitti();
    e.textContent = hedef;
    if (WH.sakinMi()) { e.classList.remove("kara"); return bitti(); }
    e.classList.add("kr", "kara", "kara-anlik");
    void e.offsetWidth;
    e.classList.remove("kara-anlik");
    setTimeout(() => { e.classList.remove("kara"); setTimeout(bitti, 520); }, Math.min(500, sure * 0.6));
  });

  const satir = (dl, ad, deger) => {
    const d = el("div"), dd = el("dd", null, deger);
    d.append(el("dt", null, ad), dd);
    dl.append(d);
    return dd;
  };

  /* ======================= SEND: seal, prove, show what the chain keeps ======================= */
  WH.muhurSahnesi = (form, { tutar, kim, not }) => {
    const sahne = el("div", "ms");
    sahne.setAttribute("role", "status");
    sahne.setAttribute("aria-live", "polite");
    const baslik = el("h3", null, "Sealing your payment");
    const girdi = el("dl", "ms-girdiler");
    const degerler = [satir(girdi, "Amount", tutar), satir(girdi, "To", kim)];
    if (not) degerler.push(satir(girdi, "Note", "“" + not + "”"));
    const adim = el("p", "ms-adim", "Sealing it for the recipient…");
    const kanit = el("div", "ms-kanit");
    const kanitYazi = el("span", null, "Proof");
    kanit.append(kanitYazi, el("i", "ms-kanit-cizgi"));
    const zincir = el("dl", "ms-zincir");
    sahne.append(baslik, girdi, adim, kanit, zincir);
    form.append(sahne);

    const kurulum = (async () => {
      await bekle(260);
      // 1. what you typed goes under the bar: from here on it is sealed
      await Promise.all(degerler.map((d, i) => WH.sakla(d, null, i * 140)));
      await bekle(200);
      // 2. the proof
      adim.textContent = "Proving it follows every rule, without opening it…";
      kanit.classList.add("calisiyor");
      await bekle(500);
    })();

    return {
      /** the payment was accepted: show exactly what the network will store */
      async tamam(id, plan) {
        await kurulum;
        kanit.classList.remove("calisiyor"); kanit.classList.add("bitti");
        kanitYazi.textContent = "Proof checked";
        if (plan) {
          adim.textContent = "Your small coins are combined first. The payment then goes out by itself.";
          await bekle(1100);
          return;
        }
        let t = null;
        try { t = id ? await WH.cagir("islem_ayrinti", { id }) : null; } catch { t = null; }
        adim.textContent = "Sealed. This is all anyone else will ever see:";
        const g = t && t.genel;
        satir(zincir, "Spent tags", g ? WH.kisaHex(g.nf[0], 6, 4) + "  " + WH.kisaHex(g.nf[1], 6, 4) : rastgele(10));
        satir(zincir, "Sealed notes", g ? WH.kisaHex(g.cm[0], 6, 4) + "  " + WH.kisaHex(g.cm[1], 6, 4) : rastgele(10));
        satir(zincir, "Fee", WH.bicim(g ? g.ucret : (WH.ozet && WH.ozet.ucret) || 100000) + " · same for everyone");
        const kapali = [satir(zincir, "Amount", "not on the chain"), satir(zincir, "Recipient", "not on the chain")];
        if (not) kapali.push(satir(zincir, "Note", "only the recipient can open it"));
        kapali.forEach((d) => d.classList.add("kr", "kara", "kara-anlik"));
        zincir.classList.add("gorunur");
        // a click anywhere skips the rest
        await Promise.race([bekle(1700), new Promise((r) => sahne.addEventListener("click", r, { once: true }))]);
      },
      /** something went wrong: the scene steps aside so the form and the error are visible */
      iptal() { sahne.remove(); },
      kaldir() { sahne.remove(); },
    };
  };

  /* ======================= PRIVACY SHEET: an example payment, two points of view ======================= */
  WH.kalkanSahnesi = (kutu) => {
    const ORNEKLER = [
      { tutar: "2.50 ORKO", kim: "orko1q7x…k2fa", not: "rent share" },
      { tutar: "0.75 ORKO", kim: "orko1qm3…9dl0", not: "two teas" },
      { tutar: "18.00 ORKO", kim: "orko1qa8…tt5c", not: "concert tickets" },
    ];
    let sira = 0, calisiyor = true;
    const taraf = (sinif, ad, alt) => {
      const d = el("div", "ks-taraf " + sinif), h = el("h3");
      h.append(ad, el("small", null, alt));
      const dl = el("dl");
      d.append(h, dl);
      return [d, dl];
    };
    const [sol, solDl] = taraf("sen", "On your device", "example payment");
    const [sag, sagDl] = taraf("zincir", "On the network", "the same payment");
    const sTutar = satir(solDl, "Amount", ""), sKim = satir(solDl, "To", ""), sNot = satir(solDl, "Note", "");
    const zKapali = [satir(sagDl, "Amount", "sealed"), satir(sagDl, "To", "sealed"), satir(sagDl, "Note", "sealed")];
    zKapali.forEach((d) => d.classList.add("kr", "kara", "kara-anlik"));
    const zEt = satir(sagDl, "Spent tag", ""), zUcret = satir(sagDl, "Fee", WH.bicim((WH.ozet && WH.ozet.ucret) || 100000) + " · for all");
    kutu.replaceChildren(sol, sag);
    kutu.classList.add("ks");

    const tur = async () => {
      while (calisiyor && kutu.isConnected) {
        const o = ORNEKLER[sira++ % ORNEKLER.length];
        zEt.textContent = rastgele(6) + "…" + rastgele(4);
        await Promise.all([WH.coz(sTutar, o.tutar), WH.coz(sKim, o.kim), WH.coz(sNot, "“" + o.not + "”")]);
        if (WH.sakinMi()) return;
        await bekle(3600);
      }
    };
    tur();
    return () => { calisiyor = false; };
  };

  WH.zarflarUcur = () => {};
})();
