//! Takas akışının benzetimi: iki taraf, kod alışverişi, Bitcoin ve Orko tarafı elle
//! ilerletilir. Bütün Bitcoin işlemleri Bitcoin Core'un betik doğrulayıcısından geçer.

use std::collections::HashMap;

use wh_btc::bitcoin::absolute::LockTime;
use wh_btc::bitcoin::transaction::Version;
use wh_btc::bitcoin::{Amount, OutPoint, Transaction, TxOut};
use wh_btc::takas::*;

const ORKO_AG: [u8; 4] = *b"test";
const AYSE: &[u8] = b"ayse-tohum"; // ORKO satar
const ALI: &[u8] = b"ali-tohum"; // BTC ile ORKO alır

fn adres(t: &[u8], ag: wh_btc::bitcoin::Network) -> String {
    let (_, pk) = wh_btc::htlc::anahtar(&wh_btc::takas_anahtari(t, b"adres")).unwrap();
    wh_btc::bitcoin::Address::p2wpkh(&pk.try_into().unwrap(), ag).to_string()
}

/// Benzetilen dünya.
struct Dunya {
    btc_h: u32,
    orko_h: u64,
    /// HTLC'ye yatıran işlem.
    fon: Option<Transaction>,
    fon_h: u32,
    harcama: Option<(Transaction, u32)>,
    /// Orko kilidi (iki cüzdanın gördüğü aynı not).
    kilit: Option<(u64, u64, u64)>, // (tutar, iade, yükseklik)
    kilit_harcandi: Option<(bool, Option<[u8; 32]>)>, // (alıcı aldı mı, açılan sır)
    ali_sir: Option<[u8; 32]>,
}

impl Dunya {
    fn new() -> Self {
        Self { btc_h: 900_000, orko_h: 5_000, fon: None, fon_h: 0, harcama: None, kilit: None, kilit_harcandi: None, ali_sir: None }
    }

    fn btc(&self, t: &Takas) -> BtcGozlemi {
        let betik = t.htlc().unwrap().cikti_betigi();
        let fon = self.fon.as_ref().and_then(|f| {
            f.output.iter().position(|o| o.script_pubkey == betik).map(|i| (OutPoint { txid: f.compute_txid(), vout: i as u32 }, f.output[i].value.to_sat(), self.fon_h))
        });
        let harcama = self.harcama.as_ref().map(|(tx, h)| Harcama { txid: tx.compute_txid(), yukseklik: *h, sir: t.htlc().unwrap().sirri_bul(tx) });
        BtcGozlemi { yukseklik: self.btc_h, fon, harcama, ucret: 3 }
    }

    fn gozlem(&self, t: &Takas, rol: Rol) -> Gozlem {
        let kilit = self.kilit.map(|(tutar, iade, h)| {
            let (harcandi, sir, bizde) = match self.kilit_harcandi {
                None => (false, if rol == Rol::Alici { self.ali_sir } else { None }, None),
                Some((alici_aldi, sir)) => (true, sir, Some(alici_aldi == (rol == Rol::Alici))),
            };
            KilitGozlemi { tutar, iade_yuksekligi: iade, yukseklik: h, harcandi, sir, bizde }
        });
        Gozlem { orko_yukseklik: self.orko_h, orko_blok_suresi: 30, orko_onay: 3, kilit, btc: Some(self.btc(t)) }
    }

    /// Eylemleri uygular. BTC işlemleri doğrulanır ve "mempool"a girer.
    fn uygula(&mut self, t: &mut Takas, v: Vec<Eylem>) {
        for e in v {
            match e {
                Eylem::OrkoKilitle { tutar, iade_yuksekligi, kilit, .. } => {
                    assert_eq!(Some(kilit), t.kilit());
                    self.kilit = Some((tutar, iade_yuksekligi, self.orko_h + 1));
                    t.orko_kilitlendi(iade_yuksekligi);
                }
                Eylem::OrkoSir(s) => self.ali_sir = Some(s),
                Eylem::BtcYayinla(tx) => {
                    let fon = self.fon.clone().unwrap();
                    let mut m = HashMap::new();
                    for (i, o) in fon.output.iter().enumerate() {
                        m.insert(OutPoint { txid: fon.compute_txid(), vout: i as u32 }, o.clone());
                    }
                    tx.verify(|o| m.get(o).cloned()).expect("betik geçerli");
                    // Kilit süresi (CLTV) gelecekteyse ağ kabul etmez.
                    if tx.lock_time.is_block_height() && tx.lock_time.to_consensus_u32() > self.btc_h {
                        continue;
                    }
                    if self.harcama.is_none() {
                        self.harcama = Some((tx, 0));
                    }
                }
            }
        }
    }

    /// Bloklar ilerler: mempool'daki harcama ve Orko alımı onaylanır.
    fn ilerle(&mut self, btc: u32, orko: u64) {
        self.btc_h += btc;
        self.orko_h += orko;
        if let Some((_, h)) = &mut self.harcama {
            if *h == 0 && btc > 0 {
                *h = self.btc_h;
            }
        }
        // Ali sırrı verdiyse cüzdanı alır (kilit süresi dolmadıysa).
        if let (Some(s), None, Some((_, iade, _))) = (self.ali_sir, self.kilit_harcandi, self.kilit) {
            if self.orko_h < iade {
                self.kilit_harcandi = Some((true, Some(s)));
            }
        }
    }

    fn yatir(&mut self, t: &Takas, sat: u64) {
        self.fon = Some(Transaction {
            version: Version::TWO,
            lock_time: LockTime::ZERO,
            input: vec![],
            output: vec![TxOut { value: Amount::from_sat(sat), script_pubkey: t.htlc().unwrap().cikti_betigi() }],
        });
        self.fon_h = self.btc_h + 1;
    }
}

fn anlas(d: &Dunya) -> (Takas, Takas) {
    use wh_btc::bitcoin::Network;
    let (ayse_btc, ali_btc) = (adres(AYSE, Network::Regtest), adres(ALI, Network::Regtest));
    #[allow(non_snake_case)]
    let (AYSE_BTC, ALI_BTC) = (ayse_btc.as_str(), ali_btc.as_str());
    // Ayşe teklif verir: 1000 ORKO'ya 0.01 BTC. Ali kabul eder.
    let (mut ayse, teklif) = Takas::teklif_ver(AYSE, [9; 16], Rol::Satici, BtcAg::Regtest, ORKO_AG, 1000, 1_000_000, "", AYSE_BTC, d.btc_h, 0).unwrap();
    let kod = teklif.kodla();
    assert!(kod.starts_with("orkoteklif1"));
    let t2 = Teklif::coz(&kod).unwrap();
    assert_eq!(t2, teklif);
    // Başka Orko ağındaki kabul reddedilir.
    assert!(Takas::kabul_et(ALI, &t2, *b"main", "orko1ali", ALI_BTC, d.btc_h, 0).is_err());
    // Yanlış ağın Bitcoin adresi reddedilir.
    assert!(Takas::kabul_et(ALI, &t2, ORKO_AG, "orko1ali", &adres(ALI, Network::Bitcoin), d.btc_h, 0).is_err());
    let (ali, kabul) = Takas::kabul_et(ALI, &t2, ORKO_AG, "orko1ali", ALI_BTC, d.btc_h, 0).unwrap();
    let kod = kabul.kodla();
    let k2 = Kabul::coz(&kod).unwrap();
    // Bozuk kod tutmaz.
    let mut bozuk = kod.clone();
    bozuk.replace_range(20..21, if &kod[20..21] == "q" { "p" } else { "q" });
    assert!(Kabul::coz(&bozuk).is_none());
    ayse.kabul_isle(&k2, d.btc_h).unwrap();
    assert_eq!(ayse.htlc_adresi(), ali.htlc_adresi());
    assert_eq!(ayse.hal, Hal::BtcBekleniyor);
    (ayse, ali)
}

fn tur(d: &mut Dunya, ayse: &mut Takas, ali: &mut Takas) {
    let v = ayse.adim(AYSE, &d.gozlem(ayse, Rol::Satici));
    d.uygula(ayse, v);
    let v = ali.adim(ALI, &d.gozlem(ali, Rol::Alici));
    d.uygula(ali, v);
}

#[test]
fn mutlu_yol_iki_taraf_da_alir() {
    let mut d = Dunya::new();
    let (mut ayse, mut ali) = anlas(&d);
    // Ali yatırmadan Ayşe kilitlemez.
    tur(&mut d, &mut ayse, &mut ali);
    assert_eq!(d.kilit, None);
    // Ali yatırır; 1 onayda Ayşe hâlâ bekler, 2'de kilitler.
    d.yatir(&ali, 1_000_000);
    d.ilerle(1, 20);
    tur(&mut d, &mut ayse, &mut ali);
    assert_eq!(ali.hal, Hal::OrkoBekleniyor);
    assert_eq!(d.kilit, None);
    d.ilerle(1, 20);
    tur(&mut d, &mut ayse, &mut ali);
    assert_eq!(ayse.hal, Hal::OrkoKilitli);
    // Ali onay bekler, sonra sırrı verir; cüzdanı alır, sır zincirde açılır.
    d.ilerle(0, 1);
    tur(&mut d, &mut ayse, &mut ali);
    assert_eq!(d.ali_sir, None, "onay yetmeden sır açılmamalı");
    d.ilerle(0, 3);
    tur(&mut d, &mut ayse, &mut ali);
    assert_eq!(ali.hal, Hal::Aliniyor);
    d.ilerle(0, 1);
    tur(&mut d, &mut ayse, &mut ali);
    assert_eq!(ali.hal, Hal::Tamam);
    // Ayşe sırrı öğrendi, BTC'yi aldı; onaylanınca biter.
    assert_eq!(ayse.hal, Hal::Aliniyor);
    let (tx, _) = d.harcama.clone().unwrap();
    assert!(tx.output[0].value.to_sat() > 990_000);
    d.ilerle(1, 20);
    tur(&mut d, &mut ayse, &mut ali);
    assert_eq!(ayse.hal, Hal::Tamam);

    // Kayıt yazılıp okunur.
    let b = liste_yaz(&[ayse.clone(), ali.clone()]);
    assert_eq!(liste_oku(&b).unwrap(), vec![ayse, ali]);
}

#[test]
fn satici_kilitlemezse_alici_btcsini_geri_alir() {
    let mut d = Dunya::new();
    let (mut ayse, mut ali) = anlas(&d);
    d.yatir(&ali, 1_000_000);
    d.ilerle(3, 0);
    // Ayşe hiç çalışmıyor. Süre dolana dek Ali iade etmez.
    while d.btc_h + 1 < ali.alici.as_ref().unwrap().btc_iade {
        let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
        d.uygula(&mut ali, v);
        assert!(d.harcama.is_none());
        d.ilerle(10, 0);
    }
    d.btc_h = ali.alici.as_ref().unwrap().btc_iade;
    let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
    d.uygula(&mut ali, v);
    assert_eq!(ali.hal, Hal::IadeEdiliyor);
    assert!(d.harcama.is_some());
    d.ilerle(1, 0);
    let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
    d.uygula(&mut ali, v);
    assert_eq!(ali.hal, Hal::Iade);
    // Ayşe sonra açılırsa: süre kısaldığı için kilitlemez.
    let v = ayse.adim(AYSE, &d.gozlem(&ayse, Rol::Satici));
    assert!(v.is_empty());
    assert_eq!(ayse.hal, Hal::Iptal);
}

#[test]
fn alici_almazsa_orko_saticiya_doner_btc_aliciya() {
    let mut d = Dunya::new();
    let (mut ayse, mut ali) = anlas(&d);
    d.yatir(&ali, 1_000_000);
    d.ilerle(2, 0);
    let v = ayse.adim(AYSE, &d.gozlem(&ayse, Rol::Satici));
    d.uygula(&mut ayse, v);
    assert_eq!(ayse.hal, Hal::OrkoKilitli);
    // Ali çevrimdışı; Orko kilidi dolar, Ayşe'nin cüzdanı iade eder.
    let (_, iade, _) = d.kilit.unwrap();
    d.orko_h = iade;
    let v = ayse.adim(AYSE, &d.gozlem(&ayse, Rol::Satici));
    assert!(v.is_empty());
    assert_eq!(ayse.hal, Hal::IadeEdiliyor);
    d.kilit_harcandi = Some((false, None));
    let v = ayse.adim(AYSE, &d.gozlem(&ayse, Rol::Satici));
    assert!(v.is_empty());
    assert_eq!(ayse.hal, Hal::Iade);
    // Ali geri gelir: kilit gitmiş; sırrı açmaz, süre dolunca BTC'sini alır.
    let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
    assert!(!v.iter().any(|e| matches!(e, Eylem::OrkoSir(_))));
    d.btc_h = ali.alici.as_ref().unwrap().btc_iade;
    let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
    d.uygula(&mut ali, v);
    d.ilerle(1, 0);
    let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
    d.uygula(&mut ali, v);
    assert_eq!(ali.hal, Hal::Iade);
}

#[test]
fn eksik_kilit_ve_eksik_odeme_kabul_edilmez() {
    let mut d = Dunya::new();
    let (mut ayse, mut ali) = anlas(&d);
    // Ali eksik yatırır: Ayşe kilitlemez.
    d.yatir(&ali, 999_999);
    d.ilerle(3, 0);
    let v = ayse.adim(AYSE, &d.gozlem(&ayse, Rol::Satici));
    assert!(v.is_empty());
    let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
    assert!(v.is_empty());
    assert!(ali.not.contains("less than the agreed"));
    // Doğru yatırım; ama Ayşe (kötü niyetli) eksik ORKO kilitler: Ali sırrı vermez.
    d.yatir(&ali, 1_000_000);
    d.ilerle(3, 0);
    d.kilit = Some((999, d.orko_h + 1440, d.orko_h));
    d.ilerle(0, 10);
    let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
    assert!(v.is_empty());
    assert!(ali.not.contains("less ORKO"));
    // Süresi bitmek üzere olan kilit de alınmaz.
    d.kilit = Some((1000, d.orko_h + 10, d.orko_h - 5));
    let v = ali.adim(ALI, &d.gozlem(&ali, Rol::Alici));
    assert!(v.is_empty());
    assert!(ali.not.contains("too soon"));
    let _ = &mut ayse;
}
