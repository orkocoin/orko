//! Gönderim defteri: cüzdanın kurduğu ve sonucu henüz kesinleşmemiş ödemeler.
//!
//! **Tek kural:** bir ödemenin bütün sürümleri (yeniden kurulan, iptal eden) aynı girdi
//! notlarını harcar. Nullifier'ları ortak olduğu için zincir bunların en çok birini kabul
//! eder; alıcıya iki kez ödenemez. Bu yüzden girdilerin kilidi süreyle **açılmaz**: ancak
//! sürümlerden biri (ya da aynı notu harcayan başka bir işlem) zincire girince çözülür.
//!
//! Boş girdi de sürümler arasında aynı kalır: para üstünün `rho`'su ondan türer. Böylece
//! ödeme yeniden kurulsa bile para üstünün nullifier'ı değişmez ve ona dayanan sonraki
//! ödemeler de aynı kuralla korunur.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use rand::RngExt;
use wh_kanit::ozet::{ozet_bayt, ozet_coz, Ozet, OZET_BAYT};
use wh_temel::kod::{KodHatasi, Okuyucu, Yazici};
use wh_temel::{kimlik_parcali, Kimlik};
use wh_zincir::tipler::Islem;

use crate::anahtar::Anahtarlar;
use crate::zarf::NOT_ALANI;
use crate::Hata;

pub(crate) type NfK = [u8; OZET_BAYT];

/// Bu kadar blokta zincire girmeyen işlem yeniden yayınlanır (~2 dk).
pub const YENIDEN_YAYIN: u64 = 4;
/// Ücret ilk onaylanandan bu kattan fazla arttıysa kendiliğinden yeniden kurulmaz.
pub const AZAMI_UCRET_KATI: u64 = 2;
const SIHIR: &[u8; 5] = b"WH3G\x01";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Durum {
    /// Zincire girmeyi bekliyor.
    Bekliyor,
    /// İptal istendi; henüz ikisi de zincire girmedi. Asıl ödeme hâlâ girebilir.
    IptalBekliyor,
    /// Ücret çok arttı; kullanıcı `iptal` etmeli ya da ücretin düşmesini beklemeli.
    UcretArtti,
    /// Harcanan not zincirde yok (onu getiren ödeme geri alındı). Not dönerse sürer.
    KaynakYok,
    Odendi { onay: u64 },
    IptalEdildi { onay: u64 },
    /// Aynı notu başka bir işlem harcadı (aynı tohumla başka cihaz). Bu ödeme yapılmadı.
    BaskaYerdeHarcandi { onay: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Varis {
    Odendi,
    Iptal,
    Baska,
}

impl Varis {
    pub(crate) fn kod(self) -> u8 {
        self as u8
    }
    pub(crate) fn koddan(k: u8) -> Option<Self> {
        [Varis::Odendi, Varis::Iptal, Varis::Baska].into_iter().find(|v| v.kod() == k)
    }
}

#[derive(Clone, Debug)]
pub struct Gonderim {
    pub no: u64,
    /// Kendi notlarını birleştirme (alıcı kendisi, tutar ücrete göre değişir).
    pub birlestirme: bool,
    pub alici: Kimlik,
    pub tutar: u64,
    pub not_alani: [u8; NOT_ALANI],
    pub ilk_ucret: u64,
    pub iptal_istendi: bool,
    /// Gerçek girdiler, sırasıyla. Hiç değişmez.
    pub(crate) girdi: Vec<NfK>,
    /// Boş girdinin (sk, rho) değeri. Hiç değişmez.
    pub(crate) bos: (Ozet, Ozet),
    /// Kurulmuş bütün sürümlerin taahhütleri ve iptal olup olmadıkları.
    pub(crate) surumler: Vec<([Ozet; 2], bool)>,
    /// Yayındaki sürüm.
    pub(crate) guncel: Islem,
    pub(crate) guncel_iptal: bool,
    pub(crate) son_yayin: u64,
    pub(crate) sonuc: Option<(u64, Varis)>,
}

impl Gonderim {
    /// Ödemenin harcadığı notların etiketleri. Bütün sürümlerinde aynıdır.
    pub fn nf(&self) -> [Ozet; 2] {
        self.guncel.nf
    }

    /// Yayındaki sürümün işlemi.
    pub fn islem(&self) -> &Islem {
        &self.guncel
    }

    pub(crate) fn harcar(&self, nf: &NfK) -> bool {
        self.girdi.contains(nf)
    }

    /// Zincire giren işlem bu gönderimin girdisini harcıyorsa sonucu yazar.
    pub(crate) fn zincire_girdi(&mut self, h: u64, nf: &[Ozet; 2], cm: &[Ozet; 2]) {
        if self.sonuc.is_some() || !nf.iter().any(|n| self.harcar(&ozet_bayt(n))) {
            return;
        }
        let v = match self.surumler.iter().find(|(c, _)| c == cm) {
            Some((_, false)) => Varis::Odendi,
            Some((_, true)) => Varis::Iptal,
            None => Varis::Baska,
        };
        self.sonuc = Some((h, v));
    }

    fn yaz(&self, y: &mut Yazici) {
        y.u64(self.no).u8(self.birlestirme as u8).bayt(&self.alici).u64(self.tutar).bayt(&self.not_alani);
        y.u64(self.ilk_ucret).u8(self.iptal_istendi as u8);
        y.u32(self.girdi.len() as u32);
        for g in &self.girdi {
            y.bayt(g);
        }
        y.bayt(&ozet_bayt(&self.bos.0)).bayt(&ozet_bayt(&self.bos.1));
        y.u32(self.surumler.len() as u32);
        for (c, i) in &self.surumler {
            y.bayt(&ozet_bayt(&c[0])).bayt(&ozet_bayt(&c[1])).u8(*i as u8);
        }
        self.guncel.yaz(y);
        y.u8(self.guncel_iptal as u8);
    }

    fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        let mant = |x: u8| if x > 1 { Err(KodHatasi::KanonikDegil) } else { Ok(x == 1) };
        let oz = |o: &mut Okuyucu| ozet_coz(&o.dizi::<OZET_BAYT>()?).ok_or(KodHatasi::KanonikDegil);
        let no = o.u64()?;
        let birlestirme = mant(o.u8()?)?;
        let alici = o.dizi()?;
        let tutar = o.u64()?;
        let not_alani = o.dizi()?;
        let ilk_ucret = o.u64()?;
        let iptal_istendi = mant(o.u8()?)?;
        let n = o.u32()?;
        if n == 0 || n > 2 {
            return Err(KodHatasi::KanonikDegil);
        }
        let girdi = (0..n).map(|_| o.dizi()).collect::<Result<_, _>>()?;
        let bos = (oz(o)?, oz(o)?);
        let n = o.u32()?;
        let surumler =
            (0..n).map(|_| Ok(([oz(o)?, oz(o)?], mant(o.u8()?)?))).collect::<Result<_, KodHatasi>>()?;
        let guncel = Islem::oku(o)?;
        let guncel_iptal = mant(o.u8()?)?;
        Ok(Self {
            no, birlestirme, alici, tutar, not_alani, ilk_ucret, iptal_istendi, girdi, bos, surumler, guncel,
            guncel_iptal,
            // Sonuç dosyaya yazılmaz: zincir yeniden taranınca bulunur.
            son_yayin: 0,
            sonuc: None,
        })
    }
}

fn sifre(a: &Anahtarlar, alan: &str) -> ChaCha20Poly1305 {
    let k = kimlik_parcali(alan, &[&ozet_bayt(&a.sk)]);
    ChaCha20Poly1305::new_from_slice(&k).expect("32 bayt")
}

/// Cüzdan dosyalarının ortak şifresi: sihir ‖ rastgele nonce ‖ şifreli içerik.
pub(crate) fn sifrele(a: &Anahtarlar, alan: &str, sihir: &[u8; 5], duz: &[u8]) -> Result<Vec<u8>, Hata> {
    let mut n = [0u8; 12];
    rand::rng().fill(&mut n);
    let c = sifre(a, alan).encrypt(&Nonce::from(n), Payload { msg: duz, aad: sihir }).map_err(|_| Hata::Sifreleme)?;
    Ok([&sihir[..], &n, &c].concat())
}

pub(crate) fn coz(a: &Anahtarlar, alan: &str, sihir: &[u8; 5], b: &[u8]) -> Result<Vec<u8>, Hata> {
    if b.len() < sihir.len() + 12 || &b[..sihir.len()] != sihir {
        return Err(Hata::DefterBozuk);
    }
    let (n, c) = b[sihir.len()..].split_at(12);
    let n: [u8; 12] = n.try_into().expect("12 bayt");
    sifre(a, alan).decrypt(&Nonce::from(n), Payload { msg: c, aad: sihir }).map_err(|_| Hata::DefterBozuk)
}

/// Defteri şifreler (alıcı ve tutar bilgisi diskte açık durmaz).
pub(crate) fn kilitle(a: &Anahtarlar, v: &[Gonderim]) -> Result<Vec<u8>, Hata> {
    let mut y = Yazici::new();
    y.u32(v.len() as u32);
    v.iter().for_each(|g| g.yaz(&mut y));
    sifrele(a, "wh3/gonderim-defteri", SIHIR, &y.bitir())
}

pub(crate) fn ac(a: &Anahtarlar, b: &[u8]) -> Result<Vec<Gonderim>, Hata> {
    let d = coz(a, "wh3/gonderim-defteri", SIHIR, b)?;
    let mut o = Okuyucu::new(&d);
    let mut oku = || {
        let n = o.u32()?;
        let v = (0..n).map(|_| Gonderim::oku(&mut o)).collect::<Result<Vec<_>, _>>()?;
        o.bitti()?;
        Ok::<_, KodHatasi>(v)
    };
    oku().map_err(|_| Hata::DefterBozuk)
}
