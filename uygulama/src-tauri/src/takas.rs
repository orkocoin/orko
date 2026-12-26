//! Takas (ORKO ↔ BTC): kod alışverişi, arka planda izleme ve kendiliğinden ilerleme.
//!
//! Kural ve güvenlik `wh_btc::takas`tadır; burası yalnız gözlemi toplar (cüzdan + Electrum,
//! Tor üzerinden) ve eylemleri uygular. Kayıt cüzdanın anahtarıyla şifrelenip diske yazılır.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use wh_btc::electrum::Electrum;
use wh_btc::takas::{self as tk, BtcAg, Eylem, Gozlem, Hal, Kabul, KilitGozlemi, Rol, Takas, Teklif};
use wh_dugum::Program;

use crate::motor::{ingilizce, Motor};

/// Electrum sunucuları (Tor üzerinden, düz TCP). Ödeme SPV ile denetlendiğinden sunucuya
/// güvenmek gerekmez; yalnız ulaşılabilir olmaları yeter.
const ANA_SUNUCULAR: &[&str] = &["electrum.blockstream.info:50001", "bitcoin.lukechilds.co:50001"];
const TEST_SUNUCULAR: &[&str] = &["electrum.blockstream.info:60001"];

/// Arka plan turu.
const TUR: Duration = Duration::from_secs(30);

struct Akim(wh_ag::tcp::Baglanti);
impl Read for Akim {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.0.oku.read(b)
    }
}
impl Write for Akim {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.yaz.write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.yaz.flush()
    }
}
impl Drop for Akim {
    fn drop(&mut self) {
        (self.0.kapat)();
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct TakasAyari {
    /// Kullanıcının kendi Electrum sunucusu (ör. kendi düğümü, onion adresi).
    pub sunucu: Option<String>,
}

pub struct Takaslar {
    motor: Arc<Motor>,
    /// Liste okuma-yazma ve arka plan turu sıraya girer.
    kilit: Mutex<()>,
    ayar: Mutex<TakasAyari>,
    ayar_yolu: std::path::PathBuf,
    son_hata: Mutex<Option<String>>,
}

fn simdi() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn al<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize)]
pub struct TakasGorunum {
    pub kimlik: String,
    /// "satici" (ORKO verir) ya da "alici" (BTC verir).
    pub rol: &'static str,
    pub yapan: bool,
    pub orko: u64,
    pub sat: u64,
    pub btc_ag: &'static str,
    pub hal: &'static str,
    pub bitti: bool,
    pub not: String,
    /// Alıcı BTC'yi buraya yatırır.
    pub htlc_adresi: Option<String>,
    /// Paylaşılacak kod (teklif ya da kabul).
    pub kod: Option<String>,
    pub btc_hedef: String,
    pub btc_iade: Option<u32>,
    pub olusturma: u64,
    pub iptal_olur: bool,
}

#[derive(Serialize)]
pub struct TeklifOnizleme {
    /// Kabul edersek bizim rolümüz.
    pub rol: &'static str,
    pub orko: u64,
    pub sat: u64,
    pub btc_ag: &'static str,
}

fn ag_adi(a: BtcAg) -> &'static str {
    match a {
        BtcAg::Ana => "bitcoin",
        BtcAg::Test => "testnet",
        BtcAg::Regtest => "regtest",
    }
}

fn ag_coz(s: &str) -> Result<BtcAg, String> {
    match s {
        "bitcoin" => Ok(BtcAg::Ana),
        "testnet" => Ok(BtcAg::Test),
        _ => Err("Unknown Bitcoin network.".into()),
    }
}

fn hal_adi(h: Hal) -> &'static str {
    match h {
        Hal::KabulBekleniyor => "teklif",
        Hal::BtcBekleniyor => "btc-bekleniyor",
        Hal::OrkoBekleniyor => "orko-bekleniyor",
        Hal::OrkoKilitli => "orko-kilitli",
        Hal::Aliniyor => "aliniyor",
        Hal::Tamam => "tamam",
        Hal::IadeEdiliyor => "iade-ediliyor",
        Hal::Iade => "iade",
        Hal::Iptal => "iptal",
    }
}

impl Takaslar {
    pub fn new(motor: Arc<Motor>, kok: &std::path::Path) -> Arc<Self> {
        let ayar_yolu = kok.join("takas.json");
        let ayar = std::fs::read(&ayar_yolu).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Arc::new(Self { motor, kilit: Mutex::new(()), ayar: Mutex::new(ayar), ayar_yolu, son_hata: Mutex::new(None) })
    }

    /// Arka planda düzenli tur.
    pub fn baslat(self: &Arc<Self>) {
        let t = self.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(TUR);
            t.tur();
        });
    }

    fn program(&self) -> Result<Arc<Program>, String> {
        self.motor.program()
    }

    fn oku(p: &Program) -> Result<Vec<Takas>, String> {
        match p.takas_oku().map_err(|e| ingilizce(&e))? {
            Some(b) => tk::liste_oku(&b).map_err(|_| "The swap list could not be read.".to_string()),
            None => Ok(vec![]),
        }
    }

    fn yaz(p: &Program, v: &[Takas]) -> Result<(), String> {
        p.takas_yaz(tk::liste_yaz(v)).map_err(|e| ingilizce(&e))
    }

    fn sunucular(&self, ag: BtcAg) -> Vec<String> {
        let mut v: Vec<String> = al(&self.ayar).sunucu.iter().cloned().collect();
        let varsayilan = if ag == BtcAg::Ana { ANA_SUNUCULAR } else { TEST_SUNUCULAR };
        v.extend(varsayilan.iter().map(|s| s.to_string()));
        v
    }

    fn electrum(&self, p: &Program, ag: BtcAg) -> Result<Electrum<Akim>, String> {
        let mut son = String::from("No Bitcoin server answered.");
        for s in self.sunucular(ag) {
            match p.disari_baglan(&s).map_err(|e| e.to_string()).and_then(|b| Electrum::new(Akim(b)).map_err(|e| e.to_string())) {
                Ok(e) => return Ok(e),
                Err(e) => son = format!("Could not reach a Bitcoin server ({s}): {e}"),
            }
        }
        Err(son)
    }

    pub fn ayar(&self) -> TakasAyari {
        al(&self.ayar).clone()
    }

    pub fn ayar_degistir(&self, sunucu: Option<String>) -> Result<(), String> {
        let sunucu = sunucu.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        if let Some(s) = &sunucu {
            if s.rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok()).is_none() {
                return Err("Write the server as host:port.".into());
            }
        }
        let mut a = al(&self.ayar);
        a.sunucu = sunucu;
        std::fs::write(&self.ayar_yolu, serde_json::to_vec(&*a).expect("json")).map_err(|e| e.to_string())
    }

    fn gorunum(t: &Takas) -> TakasGorunum {
        let kendi = match t.rol {
            Rol::Satici => t.satici.clone().map(tk::Taraf::Satici),
            Rol::Alici => t.alici.clone().map(tk::Taraf::Alici),
        };
        let kod = kendi.and_then(|taraf| match (t.yapan, t.hal) {
            (true, Hal::KabulBekleniyor) => Some(Teklif { kimlik: t.kimlik, btc_ag: t.btc_ag, orko_ag: t.orko_ag, orko: t.orko, sat: t.sat, yapan: taraf }.kodla()),
            (false, h) if !h.bitti() && t.fon.is_none() => Some(Kabul { kimlik: t.kimlik, taraf }.kodla()),
            _ => None,
        });
        let iptal_olur = t.clone().iptal().is_ok();
        TakasGorunum {
            kimlik: hex(&t.kimlik),
            rol: if t.rol == Rol::Satici { "satici" } else { "alici" },
            yapan: t.yapan,
            orko: t.orko,
            sat: t.sat,
            btc_ag: ag_adi(t.btc_ag),
            hal: hal_adi(t.hal),
            bitti: t.hal.bitti(),
            not: t.not.clone(),
            htlc_adresi: (t.rol == Rol::Alici && !t.hal.bitti()).then(|| t.htlc_adresi()).flatten(),
            kod,
            btc_hedef: t.btc_hedef.clone(),
            btc_iade: t.alici.as_ref().map(|a| a.btc_iade),
            olusturma: t.olusturma,
            iptal_olur,
        }
    }

    pub fn liste(&self) -> Result<(Vec<TakasGorunum>, Option<String>), String> {
        let p = self.program()?;
        let _k = al(&self.kilit);
        let v = Self::oku(&p)?;
        let mut g: Vec<_> = v.iter().map(Self::gorunum).collect();
        g.reverse();
        Ok((g, al(&self.son_hata).clone()))
    }

    fn rastgele_kimlik() -> [u8; 16] {
        let mut k = [0u8; 16];
        // Zaman + adres + süreç: çakışma olasılığı yok denecek kadar az; gizli olması gerekmez.
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let h = wh_temel::kimlik_parcali("wh3/takas-kimlik", &[&t.to_le_bytes(), &std::process::id().to_le_bytes(), &(&k as *const _ as usize).to_le_bytes()]);
        k.copy_from_slice(&h[..16]);
        k
    }

    pub fn teklif_ver(&self, rol: &str, orko: u64, sat: u64, btc_ag: &str, btc_hedef: &str) -> Result<String, String> {
        let p = self.program()?;
        let b = p.takas_bilgisi().map_err(|e| ingilizce(&e))?;
        let ag = ag_coz(btc_ag)?;
        let rol = if rol == "alici" { Rol::Alici } else { Rol::Satici };
        let btc_h = if rol == Rol::Alici { self.electrum(&p, ag)?.yukseklik().map_err(|e| e.to_string())? } else { 0 };
        let (t, teklif) = Takas::teklif_ver(&b.tohum, Self::rastgele_kimlik(), rol, ag, b.ag, orko, sat, &b.adres, btc_hedef, btc_h, simdi())
            .map_err(|e| e.to_string())?;
        let _k = al(&self.kilit);
        let mut v = Self::oku(&p)?;
        v.push(t);
        Self::yaz(&p, &v)?;
        Ok(teklif.kodla())
    }

    pub fn teklif_oku(&self, kod: &str) -> Result<TeklifOnizleme, String> {
        let t = Teklif::coz(kod).ok_or("This is not a valid offer code. Check that it was copied whole.")?;
        Ok(TeklifOnizleme {
            rol: if matches!(t.yapan, tk::Taraf::Satici(_)) { "alici" } else { "satici" },
            orko: t.orko,
            sat: t.sat,
            btc_ag: ag_adi(t.btc_ag),
        })
    }

    pub fn kabul_et(&self, kod: &str, btc_hedef: &str) -> Result<String, String> {
        let teklif = Teklif::coz(kod).ok_or("This is not a valid offer code. Check that it was copied whole.")?;
        let p = self.program()?;
        let b = p.takas_bilgisi().map_err(|e| ingilizce(&e))?;
        let _k = al(&self.kilit);
        let mut v = Self::oku(&p)?;
        if v.iter().any(|t| t.kimlik == teklif.kimlik) {
            return Err("This offer is already in your swaps.".into());
        }
        let btc_h = self.electrum(&p, teklif.btc_ag)?.yukseklik().map_err(|e| e.to_string())?;
        let (t, kabul) = Takas::kabul_et(&b.tohum, &teklif, b.ag, &b.adres, btc_hedef, btc_h, simdi()).map_err(|e| e.to_string())?;
        v.push(t);
        Self::yaz(&p, &v)?;
        Ok(kabul.kodla())
    }

    pub fn kabul_isle(&self, kod: &str) -> Result<(), String> {
        let k = Kabul::coz(kod).ok_or("This is not a valid acceptance code. Check that it was copied whole.")?;
        let p = self.program()?;
        let _k = al(&self.kilit);
        let mut v = Self::oku(&p)?;
        let t = v.iter_mut().find(|t| t.kimlik == k.kimlik).ok_or("This acceptance is for an offer you did not make here.")?;
        let btc_h = self.electrum(&p, t.btc_ag)?.yukseklik().map_err(|e| e.to_string())?;
        t.kabul_isle(&k, btc_h).map_err(|e| e.to_string())?;
        Self::yaz(&p, &v)
    }

    pub fn iptal(&self, kimlik: &str) -> Result<(), String> {
        let p = self.program()?;
        let _k = al(&self.kilit);
        let mut v = Self::oku(&p)?;
        let t = v.iter_mut().find(|t| hex(&t.kimlik) == kimlik).ok_or("No such swap.")?;
        t.iptal().map_err(|e| e.to_string())?;
        Self::yaz(&p, &v)
    }

    /// Bitmiş takası listeden kaldırır.
    pub fn sil(&self, kimlik: &str) -> Result<(), String> {
        let p = self.program()?;
        let _k = al(&self.kilit);
        let mut v = Self::oku(&p)?;
        let once = v.len();
        v.retain(|t| !(hex(&t.kimlik) == kimlik && t.hal.bitti()));
        if v.len() == once {
            return Err("Only finished swaps can be removed.".into());
        }
        Self::yaz(&p, &v)
    }

    /// Bir tur: her süren takas için gözlem topla, adım at, eylemleri uygula.
    pub fn tur(&self) {
        let Ok(p) = self.program() else { return };
        let Ok(b) = p.takas_bilgisi() else { return };
        let _k = al(&self.kilit);
        let Ok(mut v) = Self::oku(&p) else { return };
        if !v.iter().any(|t| !t.hal.bitti() && t.hal != Hal::KabulBekleniyor) {
            *al(&self.son_hata) = None;
            return;
        }
        let kilitler = p.kilitler().unwrap_or_default();
        let mut baglantilar: Vec<(BtcAg, Option<Electrum<Akim>>)> = vec![];
        let mut hata = None;
        let once = v.clone();
        for i in 0..v.len() {
            if v[i].hal.bitti() || v[i].hal == Hal::KabulBekleniyor {
                continue;
            }
            let t = &v[i];
            let Some(kilit) = t.kilit() else { continue };
            let biz_alici = t.rol == Rol::Alici;
            let k = kilitler
                .iter()
                .filter(|k| k.kilit == kilit && k.alici == biz_alici)
                .max_by_key(|k| (k.harcandi.is_none(), k.tutar))
                .map(|k| KilitGozlemi {
                    tutar: k.tutar,
                    iade_yuksekligi: k.iade_yuksekligi,
                    yukseklik: k.yukseklik,
                    harcandi: k.harcandi.is_some(),
                    sir: k.sir,
                    bizde: k.bizde_bitti(),
                });
            if !baglantilar.iter().any(|(a, _)| *a == t.btc_ag) {
                let e = match self.electrum(&p, t.btc_ag) {
                    Ok(e) => Some(e),
                    Err(e) => {
                        hata = Some(e);
                        None
                    }
                };
                baglantilar.push((t.btc_ag, e));
            }
            let e = &mut baglantilar.iter_mut().find(|(a, _)| *a == t.btc_ag).expect("eklendi").1;
            let btc = match e.as_mut().map(|e| tk::btc_gozle(e, &v[i])) {
                Some(Ok(g)) => Some(g),
                Some(Err(x)) => {
                    hata = Some(x.to_string());
                    *e = None;
                    None
                }
                None => None,
            };
            let g = Gozlem {
                orko_yukseklik: b.yukseklik,
                orko_blok_suresi: b.blok_suresi,
                orko_onay: p.onerilen_onay(v[i].orko).unwrap_or(10),
                kilit: k,
                btc,
            };
            let eylemler = v[i].adim(&b.tohum, &g);
            for eylem in eylemler {
                match eylem {
                    Eylem::OrkoKilitle { adres, tutar, kilit, iade_yuksekligi } => {
                        // Önce kayıt: program kilitten sonra kapansa da ikinci kez kilitlenmez.
                        v[i].orko_kilitlendi(iade_yuksekligi);
                        if Self::yaz(&p, &v).is_err() {
                            v[i].orko_kilitlenemedi("The swap could not be saved; ORKO was not locked.".into());
                            continue;
                        }
                        if let Err(x) = p.kilitle(&adres, tutar, kilit, iade_yuksekligi) {
                            v[i].orko_kilitlenemedi(format!("Could not lock ORKO: {}", ingilizce(&x)));
                            let _ = Self::yaz(&p, &v);
                        }
                    }
                    Eylem::OrkoSir(s) => {
                        let _ = p.kilit_sirri(s);
                    }
                    Eylem::BtcYayinla(tx) => {
                        if let Some(e) = e.as_mut() {
                            if let Err(x) = e.yayinla(&tx) {
                                let m = x.to_string();
                                // Zaten havuzda ya da blokta: sorun değil.
                                if !m.contains("already") && !m.contains("txn-mempool-conflict") {
                                    v[i].not = format!("Bitcoin broadcast failed, retrying: {m}");
                                }
                            }
                        }
                    }
                }
            }
        }
        if v != once {
            let _ = Self::yaz(&p, &v);
        }
        *al(&self.son_hata) = hata;
    }
}
