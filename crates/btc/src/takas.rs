//! Takasın akışı: ORKO ↔ BTC.
//!
//! Sırrı BTC ödeyen taraf (Alıcı: ORKO alır) üretir ve önce o kilitler:
//!
//! 1. Alıcı BTC'yi HTLC'ye yatırır (iade: ~48 saat sonra).
//! 2. Satıcı ödemeyi blokta görünce (SPV ile denetlenmiş, 2 onay) ORKO'yu kilitler
//!    (iade: ~12 saat sonra). Bitcoin'in iadesine en az 24 saat kalmadıysa kilitlemez.
//! 3. Alıcı kilidi görür, yeterince onaylanınca sırla ORKO'yu alır; sır Orko zincirinde açılır.
//! 4. Satıcının cüzdanı sırrı zincirden öğrenir ve BTC'yi alır.
//!
//! Biri yarıda kalırsa: Satıcının ORKO'su süre dolunca kendiliğinden döner; Alıcının BTC'si
//! süre dolunca iade edilir. Hiçbir adımda karşı tarafa güvenmek gerekmez.
//!
//! Bu modül ağdan bağımsızdır: gözlemi (`Gozlem`) alır, yapılacakları (`Eylem`) verir.

use bitcoin::hashes::{sha256, Hash};
use bitcoin::{Address, Network, OutPoint, PublicKey, Transaction, Txid};
use wh_temel::kod::{KodHatasi, Okuyucu, Yazici};

use crate::electrum::Electrum;
use crate::htlc::{anahtar, Htlc};
use crate::{spv, takas_anahtari, takas_sirri, Hata};

/// Alıcının HTLC'si bu kadar Bitcoin bloğu sonra iade edilebilir (~48 saat).
pub const BTC_SURE: u32 = 288;
/// Satıcı, Bitcoin iadesine en az bu kadar blok kalmadıysa ORKO kilitlemez (~24 saat).
pub const BTC_ASGARI_KALAN: u32 = 144;
/// Alıcı, BTC'yi bu kadar blok kalmadan yatırmamalı (teklif eskidi).
pub const BTC_ODEME_KALAN: u32 = 200;
/// Satıcının ORKO kilidi bu kadar saniye sonra iade edilebilir (~12 saat).
pub const ORKO_SURE_SN: u64 = 12 * 3600;
/// Alıcı, ORKO kilidinin iadesine en az bu kadar saniye kalmadıysa sırrı açmaz.
pub const ORKO_ASGARI_KALAN_SN: u64 = 3600;
/// Satıcının ORKO kilitlemeden önce beklediği Bitcoin onayı.
pub const BTC_ONAY: u32 = 2;
/// Alım işlemi bu kadar Bitcoin bloğunda onaylanmazsa ücret iki katına çıkar.
const UCRET_ARTIS_BLOK: u32 = 3;

const TEKLIF_HRP: &str = "orkoteklif";
const KABUL_HRP: &str = "orkokabul";
const SURUM: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtcAg {
    Ana,
    Test,
    Regtest,
}

impl BtcAg {
    pub fn ag(self) -> Network {
        match self {
            BtcAg::Ana => Network::Bitcoin,
            BtcAg::Test => Network::Testnet,
            BtcAg::Regtest => Network::Regtest,
        }
    }
    fn kod(self) -> u8 {
        self as u8
    }
    fn koddan(k: u8) -> Option<Self> {
        [BtcAg::Ana, BtcAg::Test, BtcAg::Regtest].get(k as usize).copied()
    }
}

/// BTC ödeyip ORKO alan tarafın bilgisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AliciBilgisi {
    pub orko_adres: String,
    pub btc_pk: [u8; 33],
    pub kilit: [u8; 32],
    pub btc_iade: u32,
}

/// ORKO verip BTC alan tarafın bilgisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaticiBilgisi {
    pub btc_pk: [u8; 33],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taraf {
    Satici(SaticiBilgisi),
    Alici(AliciBilgisi),
}

impl Taraf {
    fn yaz(&self, y: &mut Yazici) {
        match self {
            Taraf::Satici(s) => {
                y.u8(0).bayt(&s.btc_pk);
            }
            Taraf::Alici(a) => {
                y.u8(1).u8(a.orko_adres.len() as u8).bayt(a.orko_adres.as_bytes()).bayt(&a.btc_pk).bayt(&a.kilit).u32(a.btc_iade);
            }
        }
    }
    fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        Ok(match o.u8()? {
            0 => Taraf::Satici(SaticiBilgisi { btc_pk: o.dizi()? }),
            1 => {
                let n = o.u8()? as usize;
                let mut b = vec![0u8; n];
                for x in b.iter_mut() {
                    *x = o.u8()?;
                }
                let orko_adres = String::from_utf8(b).map_err(|_| KodHatasi::KanonikDegil)?;
                Taraf::Alici(AliciBilgisi { orko_adres, btc_pk: o.dizi()?, kilit: o.dizi()?, btc_iade: o.u32()? })
            }
            _ => return Err(KodHatasi::KanonikDegil),
        })
    }
    fn pk_gecerli(&self) -> bool {
        let pk = match self {
            Taraf::Satici(s) => &s.btc_pk,
            Taraf::Alici(a) => &a.btc_pk,
        };
        PublicKey::from_slice(pk).is_ok_and(|p| p.compressed)
    }
}

/// Teklif: yapan tarafın koşulları ve kendi bilgisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Teklif {
    pub kimlik: [u8; 16],
    pub btc_ag: BtcAg,
    pub orko_ag: [u8; 4],
    /// ORKO (en küçük birimle).
    pub orko: u64,
    /// BTC (satoshi).
    pub sat: u64,
    pub yapan: Taraf,
}

/// Kabul: teklifi alan tarafın bilgisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kabul {
    pub kimlik: [u8; 16],
    pub taraf: Taraf,
}

fn kodla(hrp: &str, b: &[u8]) -> String {
    bech32::encode::<bech32::Bech32m>(bech32::Hrp::parse(hrp).expect("hrp"), b).expect("uzunluk")
}

fn coz(hrp: &str, s: &str) -> Option<Vec<u8>> {
    let (h, b) = bech32::decode(&s.trim().to_lowercase()).ok()?;
    (h.as_str() == hrp).then_some(b)
}

impl Teklif {
    pub fn kodla(&self) -> String {
        let mut y = Yazici::new();
        y.u8(SURUM).bayt(&self.kimlik).u8(self.btc_ag.kod()).bayt(&self.orko_ag).u64(self.orko).u64(self.sat);
        self.yapan.yaz(&mut y);
        kodla(TEKLIF_HRP, &y.bitir())
    }

    pub fn coz(s: &str) -> Option<Self> {
        let b = coz(TEKLIF_HRP, s)?;
        let mut o = Okuyucu::new(&b);
        let mut oku = || -> Result<Self, KodHatasi> {
            if o.u8()? != SURUM {
                return Err(KodHatasi::KanonikDegil);
            }
            let t = Self {
                kimlik: o.dizi()?,
                btc_ag: BtcAg::koddan(o.u8()?).ok_or(KodHatasi::KanonikDegil)?,
                orko_ag: o.dizi()?,
                orko: o.u64()?,
                sat: o.u64()?,
                yapan: Taraf::oku(&mut o)?,
            };
            o.bitti()?;
            Ok(t)
        };
        oku().ok().filter(|t| t.orko > 0 && t.sat >= crate::htlc::ASGARI_CIKTI * 2 && t.yapan.pk_gecerli())
    }
}

impl Kabul {
    pub fn kodla(&self) -> String {
        let mut y = Yazici::new();
        y.u8(SURUM).bayt(&self.kimlik);
        self.taraf.yaz(&mut y);
        kodla(KABUL_HRP, &y.bitir())
    }

    pub fn coz(s: &str) -> Option<Self> {
        let b = coz(KABUL_HRP, s)?;
        let mut o = Okuyucu::new(&b);
        let mut oku = || -> Result<Self, KodHatasi> {
            if o.u8()? != SURUM {
                return Err(KodHatasi::KanonikDegil);
            }
            let k = Self { kimlik: o.dizi()?, taraf: Taraf::oku(&mut o)? };
            o.bitti()?;
            Ok(k)
        };
        oku().ok().filter(|k| k.taraf.pk_gecerli())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rol {
    /// ORKO verir, BTC alır.
    Satici,
    /// BTC verir, ORKO alır (sırrı tutar).
    Alici,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hal {
    /// Teklif verildi, karşı tarafın kabul kodu bekleniyor.
    KabulBekleniyor,
    /// Alıcı BTC'yi HTLC'ye yatırmalı (Satıcı bunu bekler).
    BtcBekleniyor,
    /// BTC yatırıldı; Satıcının ORKO kilidi bekleniyor.
    OrkoBekleniyor,
    /// Satıcı ORKO'yu kilitledi; Alıcının alması bekleniyor.
    OrkoKilitli,
    /// Alıcı ORKO'yu, Satıcı BTC'yi alıyor.
    Aliniyor,
    Tamam,
    /// Süre dolunca iade ediliyor.
    IadeEdiliyor,
    Iade,
    /// Para kilitlenmeden bırakıldı.
    Iptal,
}

impl Hal {
    pub fn bitti(self) -> bool {
        matches!(self, Hal::Tamam | Hal::Iade | Hal::Iptal)
    }
    fn kod(self) -> u8 {
        self as u8
    }
    fn koddan(k: u8) -> Option<Self> {
        use Hal::*;
        [KabulBekleniyor, BtcBekleniyor, OrkoBekleniyor, OrkoKilitli, Aliniyor, Tamam, IadeEdiliyor, Iade, Iptal].get(k as usize).copied()
    }
}

/// Cüzdanın kilit hakkında gördüğü.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KilitGozlemi {
    pub tutar: u64,
    pub iade_yuksekligi: u64,
    /// Kilidin girdiği Orko bloğu.
    pub yukseklik: u64,
    pub harcandi: bool,
    pub sir: Option<[u8; 32]>,
    /// Harcandıysa: biz mi aldık.
    pub bizde: Option<bool>,
}

/// HTLC'yi harcayan işlem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Harcama {
    pub txid: Txid,
    /// 0: henüz blokta değil.
    pub yukseklik: u32,
    pub sir: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtcGozlemi {
    pub yukseklik: u32,
    /// HTLC'ye yatırılmış çıktı: (nokta, tutar, blok yüksekliği; 0: blokta değil). Blokta
    /// diyorsa SPV ile denetlenmiştir.
    pub fon: Option<(OutPoint, u64, u32)>,
    pub harcama: Option<Harcama>,
    /// Önerilen ücret (sat/vB).
    pub ucret: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gozlem {
    pub orko_yukseklik: u64,
    pub orko_blok_suresi: u64,
    /// Bu tutar için önerilen Orko onayı.
    pub orko_onay: u64,
    pub kilit: Option<KilitGozlemi>,
    /// Electrum'a ulaşılamadıysa yok.
    pub btc: Option<BtcGozlemi>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Eylem {
    /// ORKO'yu Alıcıya kilitle. Başarınca `orko_kilitlendi` çağrılmalı.
    OrkoKilitle { adres: String, tutar: u64, kilit: [u8; 32], iade_yuksekligi: u64 },
    /// Sırrı cüzdana ver (cüzdan alımı kendisi kurar).
    OrkoSir([u8; 32]),
    BtcYayinla(Transaction),
}

/// Bir takasın yerel kaydı.
#[derive(Clone, Debug, PartialEq)]
pub struct Takas {
    pub kimlik: [u8; 16],
    pub rol: Rol,
    /// Teklifi biz mi verdik.
    pub yapan: bool,
    pub btc_ag: BtcAg,
    pub orko_ag: [u8; 4],
    pub orko: u64,
    pub sat: u64,
    pub alici: Option<AliciBilgisi>,
    pub satici: Option<SaticiBilgisi>,
    /// Bitcoin'in gideceği adres: Satıcıda alım, Alıcıda iade adresi.
    pub btc_hedef: String,
    pub hal: Hal,
    pub fon: Option<(OutPoint, u64, u32)>,
    /// Satıcı: kilidin iade yüksekliği.
    pub orko_iade: u64,
    /// Yayınlanan alım ya da iade: (txid, sat/vB, yayın yüksekliği).
    pub btc_tx: Option<(Txid, u64, u32)>,
    pub sir: Option<[u8; 32]>,
    pub olusturma: u64,
    /// Kullanıcıya gösterilecek son not (İngilizce, arayüz dili).
    pub not: String,
}

impl Takas {
    /// Teklif verir. Alıcıysak `btc_yukseklik` HTLC süresini belirler.
    #[allow(clippy::too_many_arguments)]
    pub fn teklif_ver(
        tohum: &[u8],
        kimlik: [u8; 16],
        rol: Rol,
        btc_ag: BtcAg,
        orko_ag: [u8; 4],
        orko: u64,
        sat: u64,
        orko_adres: &str,
        btc_hedef: &str,
        btc_yukseklik: u32,
        simdi: u64,
    ) -> Result<(Self, Teklif), Hata> {
        let mut t = Self::bos(kimlik, rol, true, btc_ag, orko_ag, orko, sat, btc_hedef, simdi)?;
        let yapan = t.kendi_bilgim(tohum, orko_adres, btc_yukseklik)?;
        let teklif = Teklif { kimlik, btc_ag, orko_ag, orko, sat, yapan };
        Ok((t, teklif))
    }

    /// Teklifi kabul eder: kabul kodunu ve kaydı verir.
    pub fn kabul_et(
        tohum: &[u8],
        teklif: &Teklif,
        orko_ag: [u8; 4],
        orko_adres: &str,
        btc_hedef: &str,
        btc_yukseklik: u32,
        simdi: u64,
    ) -> Result<(Self, Kabul), Hata> {
        if teklif.orko_ag != orko_ag {
            return Err(Hata::Teklif("This offer is for a different Orko network.".into()));
        }
        let rol = match teklif.yapan {
            Taraf::Satici(_) => Rol::Alici,
            Taraf::Alici(_) => Rol::Satici,
        };
        let mut t = Self::bos(teklif.kimlik, rol, false, teklif.btc_ag, orko_ag, teklif.orko, teklif.sat, btc_hedef, simdi)?;
        t.karsi_ekle(&teklif.yapan)?;
        let taraf = t.kendi_bilgim(tohum, orko_adres, btc_yukseklik)?;
        t.hal = Hal::BtcBekleniyor;
        t.kontrol(btc_yukseklik)?;
        Ok((t, Kabul { kimlik: teklif.kimlik, taraf }))
    }

    /// Teklifi verenin, karşı tarafın kabul kodunu işlemesi.
    pub fn kabul_isle(&mut self, k: &Kabul, btc_yukseklik: u32) -> Result<(), Hata> {
        if !self.yapan || self.hal != Hal::KabulBekleniyor {
            return Err(Hata::Teklif("This swap is not waiting for an acceptance.".into()));
        }
        if k.kimlik != self.kimlik {
            return Err(Hata::Teklif("This acceptance code is for another offer.".into()));
        }
        let eski = self.clone();
        self.karsi_ekle(&k.taraf)?;
        self.hal = Hal::BtcBekleniyor;
        if let Err(e) = self.kontrol(btc_yukseklik) {
            *self = eski;
            return Err(e);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn bos(kimlik: [u8; 16], rol: Rol, yapan: bool, btc_ag: BtcAg, orko_ag: [u8; 4], orko: u64, sat: u64, btc_hedef: &str, simdi: u64) -> Result<Self, Hata> {
        let hedef = btc_hedef.trim();
        hedef
            .parse::<Address<_>>()
            .ok()
            .and_then(|a| a.require_network(btc_ag.ag()).ok())
            .ok_or_else(|| Hata::Teklif("That Bitcoin address is not valid for this network.".into()))?;
        if orko == 0 || sat < crate::htlc::ASGARI_CIKTI * 2 {
            return Err(Hata::Teklif("The amounts are too small.".into()));
        }
        Ok(Self {
            kimlik,
            rol,
            yapan,
            btc_ag,
            orko_ag,
            orko,
            sat,
            alici: None,
            satici: None,
            btc_hedef: hedef.into(),
            hal: Hal::KabulBekleniyor,
            fon: None,
            orko_iade: 0,
            btc_tx: None,
            sir: None,
            olusturma: simdi,
            not: String::new(),
        })
    }

    fn kendi_bilgim(&mut self, tohum: &[u8], orko_adres: &str, btc_yukseklik: u32) -> Result<Taraf, Hata> {
        let (_, pk) = anahtar(&takas_anahtari(tohum, &self.kimlik))?;
        let btc_pk = pk.inner.serialize();
        Ok(match self.rol {
            Rol::Satici => {
                let s = SaticiBilgisi { btc_pk };
                self.satici = Some(s.clone());
                Taraf::Satici(s)
            }
            Rol::Alici => {
                let sir = takas_sirri(tohum, &self.kimlik);
                let a = AliciBilgisi {
                    orko_adres: orko_adres.into(),
                    btc_pk,
                    kilit: sha256::Hash::hash(&sir).to_byte_array(),
                    btc_iade: btc_yukseklik + BTC_SURE,
                };
                self.sir = Some(sir);
                self.alici = Some(a.clone());
                Taraf::Alici(a)
            }
        })
    }

    fn karsi_ekle(&mut self, k: &Taraf) -> Result<(), Hata> {
        match (self.rol, k) {
            (Rol::Alici, Taraf::Satici(s)) => self.satici = Some(s.clone()),
            (Rol::Satici, Taraf::Alici(a)) => self.alici = Some(a.clone()),
            _ => return Err(Hata::Teklif("Both sides chose the same role.".into())),
        }
        Ok(())
    }

    /// İki taraf da belli olunca: süreler makul mü.
    fn kontrol(&self, btc_yukseklik: u32) -> Result<(), Hata> {
        let a = self.alici.as_ref().expect("alıcı belli");
        if a.btc_iade < btc_yukseklik + BTC_ODEME_KALAN || a.btc_iade > btc_yukseklik + BTC_SURE + 12 {
            return Err(Hata::Teklif("This offer has expired. Ask for a fresh one.".into()));
        }
        Ok(())
    }

    /// HTLC (iki taraf belli olunca).
    pub fn htlc(&self) -> Option<Htlc> {
        let (a, s) = (self.alici.as_ref()?, self.satici.as_ref()?);
        // Bitcoin'i Satıcı sırla alır, Alıcı süre dolunca geri alır.
        Some(Htlc {
            kilit: a.kilit,
            alici: PublicKey::from_slice(&s.btc_pk).ok()?,
            iade: PublicKey::from_slice(&a.btc_pk).ok()?,
            iade_yuksekligi: a.btc_iade,
        })
    }

    /// Alıcının BTC yatıracağı adres.
    pub fn htlc_adresi(&self) -> Option<String> {
        Some(self.htlc()?.adres(self.btc_ag.ag()).to_string())
    }

    pub fn kilit(&self) -> Option<[u8; 32]> {
        Some(self.alici.as_ref()?.kilit)
    }

    /// Kullanıcı vazgeçer: yalnız para kilitlenmeden.
    pub fn iptal(&mut self) -> Result<(), Hata> {
        let olur = match self.rol {
            Rol::Alici => matches!(self.hal, Hal::KabulBekleniyor | Hal::BtcBekleniyor) && self.fon.is_none(),
            Rol::Satici => matches!(self.hal, Hal::KabulBekleniyor | Hal::BtcBekleniyor),
        };
        if !olur {
            return Err(Hata::Teklif("Money is already locked; the swap finishes or refunds on its own.".into()));
        }
        self.hal = Hal::Iptal;
        Ok(())
    }

    /// Satıcı kilidi kurdu.
    pub fn orko_kilitlendi(&mut self, iade_yuksekligi: u64) {
        self.orko_iade = iade_yuksekligi;
        self.hal = Hal::OrkoKilitli;
        self.not.clear();
    }

    /// Kilitleme yapılamadı: geri al.
    pub fn orko_kilitlenemedi(&mut self, neden: String) {
        self.hal = Hal::BtcBekleniyor;
        self.orko_iade = 0;
        self.not = neden;
    }

    fn btc_yayinla(&mut self, tohum: &[u8], btc: &BtcGozlemi, alim: bool, sat_vb: u64) -> Option<Eylem> {
        let h = self.htlc()?;
        let (nokta, tutar, _) = self.fon?;
        let (sk, _) = anahtar(&takas_anahtari(tohum, &self.kimlik)).ok()?;
        let hedef = self.btc_hedef.parse::<Address<_>>().ok()?.require_network(self.btc_ag.ag()).ok()?;
        let tx = if alim { h.alim(nokta, tutar, &hedef, sat_vb, &sk, &self.sir?) } else { h.iade_et(nokta, tutar, &hedef, sat_vb, &sk) };
        match tx {
            Ok(tx) => {
                self.btc_tx = Some((tx.compute_txid(), sat_vb, btc.yukseklik));
                Some(Eylem::BtcYayinla(tx))
            }
            Err(e) => {
                self.not = format!("Could not build the Bitcoin transaction: {e}");
                None
            }
        }
    }

    /// Yayınlanmış alım/iade: onaylanmadıysa yeniden yayınla, uzun sürdüyse ücreti artır.
    fn btc_surdur(&mut self, tohum: &[u8], btc: &BtcGozlemi, alim: bool) -> Option<Eylem> {
        let (_, oran, yayin) = self.btc_tx.unwrap_or((Txid::all_zeros(), btc.ucret.max(1), btc.yukseklik));
        let oran = if self.btc_tx.is_some() && btc.yukseklik >= yayin + UCRET_ARTIS_BLOK { (oran * 2).min(1000) } else { oran.max(btc.ucret) };
        let yeni_yayin = if self.btc_tx.is_some_and(|(_, o, _)| o == oran) { yayin } else { btc.yukseklik };
        let e = self.btc_yayinla(tohum, btc, alim, oran);
        if let Some((txid, o, _)) = self.btc_tx {
            self.btc_tx = Some((txid, o, yeni_yayin));
        }
        e
    }

    /// Bir adım: gözleme göre hali ilerletir, yapılacakları verir.
    pub fn adim(&mut self, tohum: &[u8], g: &Gozlem) -> Vec<Eylem> {
        let mut v = vec![];
        if self.hal.bitti() || self.hal == Hal::KabulBekleniyor {
            return v;
        }
        if let Some(b) = &g.btc {
            if let Some(f) = b.fon {
                if f.1 >= self.sat {
                    self.fon = Some(f);
                }
            }
        }
        match self.rol {
            Rol::Alici => self.alici_adimi(tohum, g, &mut v),
            Rol::Satici => self.satici_adimi(tohum, g, &mut v),
        }
        v
    }

    fn alici_adimi(&mut self, tohum: &[u8], g: &Gozlem, v: &mut Vec<Eylem>) {
        let a = self.alici.clone().expect("alıcı");
        let orko_alindi = g.kilit.as_ref().is_some_and(|k| k.bizde == Some(true));
        if orko_alindi {
            self.hal = Hal::Tamam;
            self.not.clear();
            return;
        }
        let Some(btc) = g.btc.clone() else {
            // Bitcoin görülemiyor; ORKO tarafı yine de ilerleyebilir.
            if self.hal == Hal::Aliniyor {
                v.extend(self.sir.map(Eylem::OrkoSir));
            }
            return;
        };
        // BTC iadesi: süre dolduysa ve ORKO alınmadıysa.
        if let Some(hc) = &btc.harcama {
            if hc.sir.is_none() && hc.yukseklik > 0 {
                self.hal = Hal::Iade;
                self.not.clear();
                return;
            }
        }
        if self.fon.is_some() && btc.harcama.is_none() && btc.yukseklik >= a.btc_iade {
            self.hal = Hal::IadeEdiliyor;
            v.extend(self.btc_surdur(tohum, &btc, false));
            return;
        }
        match self.hal {
            Hal::BtcBekleniyor => {
                if self.fon.is_some() {
                    self.hal = Hal::OrkoBekleniyor;
                    self.not.clear();
                    self.alici_adimi(tohum, g, v);
                } else if let Some((_, t, _)) = btc.fon.filter(|f| f.1 < self.sat) {
                    self.not = format!("Received {t} sat at the swap address, less than the agreed amount. It will be refunded when the lock ends.");
                } else if btc.yukseklik + BTC_ODEME_KALAN > a.btc_iade {
                    self.hal = Hal::Iptal;
                    self.not = "The time to send bitcoin ran out. Make a fresh offer.".into();
                }
            }
            Hal::OrkoBekleniyor | Hal::IadeEdiliyor => {
                let Some(k) = &g.kilit else { return };
                let kalan_sn = k.iade_yuksekligi.saturating_sub(g.orko_yukseklik) * g.orko_blok_suresi;
                let onay = (g.orko_yukseklik + 1).saturating_sub(k.yukseklik);
                if k.harcandi {
                    self.not = "The seller took their ORKO back. Your bitcoin is refunded when its lock ends.".into();
                } else if k.tutar < self.orko {
                    self.not = "The seller locked less ORKO than agreed. Not taking it; your bitcoin is refunded when its lock ends.".into();
                } else if kalan_sn < ORKO_ASGARI_KALAN_SN {
                    self.not = "The seller's lock ends too soon to take safely. Your bitcoin is refunded when its lock ends.".into();
                } else if onay < g.orko_onay {
                    self.not = format!("ORKO locked for you. Waiting for {} more confirmations.", g.orko_onay - onay);
                } else if let Some(s) = self.sir {
                    self.hal = Hal::Aliniyor;
                    self.not.clear();
                    v.push(Eylem::OrkoSir(s));
                }
            }
            Hal::Aliniyor => {
                if g.kilit.as_ref().is_some_and(|k| k.bizde == Some(false)) {
                    self.hal = Hal::IadeEdiliyor;
                    self.not = "The seller took their ORKO back first. Your bitcoin is refunded when its lock ends.".into();
                } else {
                    v.extend(self.sir.map(Eylem::OrkoSir));
                }
            }
            _ => {}
        }
    }

    fn satici_adimi(&mut self, tohum: &[u8], g: &Gozlem, v: &mut Vec<Eylem>) {
        let a = self.alici.clone().expect("alıcı");
        // Sır zincirde açıldı: BTC'yi al.
        if let Some(s) = g.kilit.as_ref().and_then(|k| k.sir) {
            self.sir = Some(s);
        }
        if let Some(k) = &g.kilit {
            if k.bizde == Some(true) {
                self.hal = Hal::Iade;
                self.not.clear();
                return;
            }
        }
        let btc = g.btc.clone();
        match self.hal {
            Hal::BtcBekleniyor => {
                let Some(btc) = btc else { return };
                let Some((_, _, fh)) = self.fon else {
                    if btc.yukseklik + BTC_ASGARI_KALAN > a.btc_iade {
                        self.hal = Hal::Iptal;
                        self.not = "The buyer did not send bitcoin in time.".into();
                    }
                    return;
                };
                let onay = if fh == 0 { 0 } else { (btc.yukseklik + 1).saturating_sub(fh) };
                if btc.yukseklik + BTC_ASGARI_KALAN > a.btc_iade {
                    self.hal = Hal::Iptal;
                    self.not = "The bitcoin arrived too late to swap safely. The buyer gets it back when its lock ends.".into();
                } else if onay < BTC_ONAY {
                    self.not = format!("Bitcoin received. Waiting for {} more confirmations.", BTC_ONAY - onay);
                } else {
                    let sure = ORKO_SURE_SN.div_ceil(g.orko_blok_suresi.max(1));
                    v.push(Eylem::OrkoKilitle {
                        adres: a.orko_adres.clone(),
                        tutar: self.orko,
                        kilit: a.kilit,
                        iade_yuksekligi: g.orko_yukseklik + sure,
                    });
                }
            }
            Hal::OrkoKilitli | Hal::IadeEdiliyor => {
                if self.sir.is_some() {
                    if let Some(btc) = btc {
                        self.hal = Hal::Aliniyor;
                        self.not.clear();
                        v.extend(self.btc_surdur(tohum, &btc, true));
                    }
                } else if g.kilit.is_none() && g.orko_yukseklik > self.orko_iade + 20 {
                    // Kilit hiç zincire girmedi (ör. düğüm kapandı): kaybedilen bir şey yok.
                    self.hal = Hal::Iptal;
                    self.not = "The ORKO lock never reached the chain. Nothing was spent.".into();
                } else if self.orko_iade > 0 && g.orko_yukseklik + 1 >= self.orko_iade {
                    self.hal = Hal::IadeEdiliyor;
                    self.not = "The buyer did not take the ORKO. It is coming back to you.".into();
                }
            }
            Hal::Aliniyor => {
                let Some(btc) = btc else { return };
                match &btc.harcama {
                    Some(hc) if hc.sir.is_some() && hc.yukseklik > 0 => {
                        self.hal = Hal::Tamam;
                        self.not.clear();
                    }
                    Some(hc) if hc.sir.is_none() => {
                        self.hal = Hal::Tamam;
                        self.not = "The buyer refunded their bitcoin before your claim confirmed.".into();
                    }
                    _ => v.extend(self.btc_surdur(tohum, &btc, true)),
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ kayıt

    pub fn yaz(&self, y: &mut Yazici) {
        y.bayt(&self.kimlik).u8(matches!(self.rol, Rol::Alici) as u8).u8(self.yapan as u8).u8(self.btc_ag.kod());
        y.bayt(&self.orko_ag).u64(self.orko).u64(self.sat);
        for t in [self.alici.clone().map(Taraf::Alici), self.satici.clone().map(Taraf::Satici)] {
            match t {
                Some(t) => {
                    y.u8(1);
                    t.yaz(y);
                }
                None => {
                    y.u8(0);
                }
            }
        }
        y.u8(self.btc_hedef.len() as u8).bayt(self.btc_hedef.as_bytes()).u8(self.hal.kod());
        match self.fon {
            Some((n, t, h)) => {
                y.u8(1).bayt(&n.txid.to_byte_array()).u32(n.vout).u64(t).u32(h);
            }
            None => {
                y.u8(0);
            }
        }
        y.u64(self.orko_iade);
        match self.btc_tx {
            Some((t, o, h)) => {
                y.u8(1).bayt(&t.to_byte_array()).u64(o).u32(h);
            }
            None => {
                y.u8(0);
            }
        }
        match self.sir {
            Some(s) => {
                y.u8(1).bayt(&s);
            }
            None => {
                y.u8(0);
            }
        }
        let not = &self.not.as_bytes()[..self.not.len().min(250)];
        y.u64(self.olusturma).u8(not.len() as u8).bayt(not);
    }

    pub fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        let bayrak = |o: &mut Okuyucu| match o.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(KodHatasi::KanonikDegil),
        };
        let metin = |o: &mut Okuyucu| -> Result<String, KodHatasi> {
            let n = o.u8()? as usize;
            let b = (0..n).map(|_| o.u8()).collect::<Result<Vec<_>, _>>()?;
            String::from_utf8(b).map_err(|_| KodHatasi::KanonikDegil)
        };
        let kimlik = o.dizi()?;
        let rol = if bayrak(o)? { Rol::Alici } else { Rol::Satici };
        let yapan = bayrak(o)?;
        let btc_ag = BtcAg::koddan(o.u8()?).ok_or(KodHatasi::KanonikDegil)?;
        let (orko_ag, orko, sat) = (o.dizi()?, o.u64()?, o.u64()?);
        let alici = if bayrak(o)? {
            match Taraf::oku(o)? {
                Taraf::Alici(a) => Some(a),
                _ => return Err(KodHatasi::KanonikDegil),
            }
        } else {
            None
        };
        let satici = if bayrak(o)? {
            match Taraf::oku(o)? {
                Taraf::Satici(s) => Some(s),
                _ => return Err(KodHatasi::KanonikDegil),
            }
        } else {
            None
        };
        let btc_hedef = metin(o)?;
        let hal = Hal::koddan(o.u8()?).ok_or(KodHatasi::KanonikDegil)?;
        let fon = if bayrak(o)? {
            Some((OutPoint { txid: Txid::from_byte_array(o.dizi()?), vout: o.u32()? }, o.u64()?, o.u32()?))
        } else {
            None
        };
        let orko_iade = o.u64()?;
        let btc_tx = if bayrak(o)? { Some((Txid::from_byte_array(o.dizi()?), o.u64()?, o.u32()?)) } else { None };
        let sir = if bayrak(o)? { Some(o.dizi()?) } else { None };
        let olusturma = o.u64()?;
        let not = metin(o)?;
        Ok(Self { kimlik, rol, yapan, btc_ag, orko_ag, orko, sat, alici, satici, btc_hedef, hal, fon, orko_iade, btc_tx, sir, olusturma, not })
    }
}

/// HTLC'nin Bitcoin tarafındaki durumunu Electrum'dan okur. Yatırılan para blokta görünüyorsa
/// SPV ile denetlenir; denetim tutmazsa blokta sayılmaz.
pub fn btc_gozle<S: std::io::Read + std::io::Write>(e: &mut Electrum<S>, t: &Takas) -> Result<BtcGozlemi, Hata> {
    let h = t.htlc().ok_or_else(|| Hata::Teklif("eksik takas".into()))?;
    let ag = t.btc_ag.ag();
    let betik = h.cikti_betigi();
    let yukseklik = e.yukseklik()?;
    let ucret = e.ucret_orani(3).unwrap_or(2);
    let gecmis = e.gecmis(&betik)?;
    let mut fon: Option<(OutPoint, u64, u32)> = None;
    let mut harcama = None;
    for g in gecmis.iter().take(20) {
        let tx = e.islem(&g.txid)?;
        let gy = g.yukseklik.max(0) as u32;
        for (i, c) in tx.output.iter().enumerate() {
            if c.script_pubkey == betik && fon.is_none_or(|f| c.value.to_sat() > f.1) {
                let blokta = gy > 0 && spv::blokta_mi(e, &g.txid, gy, ag)?;
                fon = Some((OutPoint { txid: g.txid, vout: i as u32 }, c.value.to_sat(), if blokta { gy } else { 0 }));
            }
        }
    }
    if let Some((nokta, _, _)) = fon {
        for g in gecmis.iter().take(20) {
            let tx = e.islem(&g.txid)?;
            if tx.input.iter().any(|i| i.previous_output == nokta) {
                harcama = Some(Harcama { txid: g.txid, yukseklik: g.yukseklik.max(0) as u32, sir: h.sirri_bul(&tx) });
            }
        }
    }
    Ok(BtcGozlemi { yukseklik, fon, harcama, ucret })
}

/// Bir takaslar listesini kaydeder / okur.
pub fn liste_yaz(v: &[Takas]) -> Vec<u8> {
    let mut y = Yazici::new();
    y.u8(SURUM).u32(v.len() as u32);
    v.iter().for_each(|t| t.yaz(&mut y));
    y.bitir()
}

pub fn liste_oku(b: &[u8]) -> Result<Vec<Takas>, KodHatasi> {
    let mut o = Okuyucu::new(b);
    if o.u8()? != SURUM {
        return Err(KodHatasi::KanonikDegil);
    }
    let n = o.u32()?;
    let v = (0..n).map(|_| Takas::oku(&mut o)).collect::<Result<Vec<_>, _>>()?;
    o.bitti()?;
    Ok(v)
}
