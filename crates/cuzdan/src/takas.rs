//! Takas kilitleri (cüzdan tarafı).
//!
//! Kilitli bir not iki taraflıdır: alıcı sırrı göstererek alır, iade eden süre dolunca geri
//! alır (bkz. `wh_kanit::ozet::kilitli_sahip`). Zincir biçimi değişmesin diye kilidin
//! bilgileri zarfların not alanında taşınır:
//!
//! - Alıcının zarfı (`OKA1`): iade edenin adres değeri, kilit, iade yüksekliği ve kısa bir
//!   metin. Alıcı bunlardan sahip alanını kendisi hesaplar; taahhütle tutmazsa kilit sayılmaz.
//! - İade edenin para üstü zarfı (`OKI1`): alıcının adres değeri, kilit, iade yüksekliği,
//!   tutar ve rcm. Böylece tohumdan geri yüklenen cüzdan da kilidini bulur ve iadeyi kaçırmaz.

use wh_kanit::ozet::{cm, kilitli_sahip, not_ic, ozet_bayt, ozet_coz, Ozet, Rcm, OZET_BAYT, RCM_N, SIFIR};
use wh_temel::kod::{KodHatasi, Okuyucu, Yazici};

use crate::zarf::{NotBilgisi, NOT_ALANI};

const ALICI_SIHIR: &[u8; 4] = b"OKA1";
const IADE_SIHIR: &[u8; 4] = b"OKI1";
/// Kilitli ödemede alıcının göreceği metnin en büyük boyu.
pub const KILIT_METNI: usize = NOT_ALANI - 80;

/// Cüzdanın taraf olduğu bir takas kilidi.
#[derive(Clone, Debug, PartialEq)]
pub struct Kilit {
    /// true: biz alıcıyız (sırla alırız). false: biz iade edeniz (süre dolunca geri alırız).
    pub alici: bool,
    /// Öbür tarafın adres değeri.
    pub karsi: Ozet,
    /// sha256(sır).
    pub kilit: [u8; 32],
    pub iade_yuksekligi: u64,
    pub tutar: u64,
    pub rho: Ozet,
    pub rcm: Rcm,
    pub konum: u32,
    pub cm: Ozet,
    pub nf: Ozet,
    /// Ağaca girdiği blok.
    pub yukseklik: u64,
    pub harcandi: Option<u64>,
    /// Sır: alıcıya verildiyse ya da zincirde açıklandıysa.
    pub sir: Option<[u8; 32]>,
    /// Alıcının gördüğü kısa metin (iade edende boş).
    pub metin: [u8; KILIT_METNI],
}

impl Kilit {
    /// Notun sahip alanı; `ben` bu cüzdanın adres değeri.
    pub fn sahip(&self, ben: &Ozet) -> Ozet {
        if self.alici {
            kilitli_sahip(ben, &self.karsi, &self.kilit, self.iade_yuksekligi)
        } else {
            kilitli_sahip(&self.karsi, ben, &self.kilit, self.iade_yuksekligi)
        }
    }

    /// Kilidi alıp almadığımız: harcandıysa ve harcayan bizsek (alıcıda sır açıklanmışsa
    /// alım, iade edende sır açıklanmamışsa iade).
    pub fn bizde_bitti(&self) -> Option<bool> {
        self.harcandi?;
        Some(self.alici == self.sir.is_some())
    }

    pub(crate) fn yaz(&self, y: &mut Yazici) {
        y.u8(self.alici as u8).bayt(&ozet_bayt(&self.karsi)).bayt(&self.kilit).u64(self.iade_yuksekligi);
        y.u64(self.tutar).bayt(&ozet_bayt(&self.rho)).bayt(&rcm_bayt(&self.rcm)).u32(self.konum);
        y.bayt(&ozet_bayt(&self.cm)).bayt(&ozet_bayt(&self.nf)).u64(self.yukseklik);
        y.u64(self.harcandi.unwrap_or(0)).u8(self.sir.is_some() as u8);
        if let Some(s) = &self.sir {
            y.bayt(s);
        }
        y.bayt(&self.metin);
    }

    pub(crate) fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        let alici = match o.u8()? {
            0 => false,
            1 => true,
            _ => return Err(KodHatasi::KanonikDegil),
        };
        let karsi = oz_oku(o)?;
        let (kilit, iade_yuksekligi) = (o.dizi()?, o.u64()?);
        let (tutar, rho, rcm, konum) = (o.u64()?, oz_oku(o)?, rcm_oku(o)?, o.u32()?);
        let (cm, nf, yukseklik) = (oz_oku(o)?, oz_oku(o)?, o.u64()?);
        let harcandi = Some(o.u64()?).filter(|h| *h != 0);
        let sir = match o.u8()? {
            0 => None,
            1 => Some(o.dizi()?),
            _ => return Err(KodHatasi::KanonikDegil),
        };
        let metin = o.dizi()?;
        Ok(Self { alici, karsi, kilit, iade_yuksekligi, tutar, rho, rcm, konum, cm, nf, yukseklik, harcandi, sir, metin })
    }
}

fn oz_oku(o: &mut Okuyucu) -> Result<Ozet, KodHatasi> {
    ozet_coz(&o.dizi::<OZET_BAYT>()?).ok_or(KodHatasi::KanonikDegil)
}

fn rcm_bayt(r: &Rcm) -> [u8; OZET_BAYT] {
    let mut o = SIFIR;
    o[..RCM_N].copy_from_slice(r);
    ozet_bayt(&o)
}

fn rcm_oku(o: &mut Okuyucu) -> Result<Rcm, KodHatasi> {
    let x = oz_oku(o)?;
    if x[RCM_N..] != SIFIR[RCM_N..] {
        return Err(KodHatasi::KanonikDegil);
    }
    Ok(x[..RCM_N].try_into().expect("uzunluk"))
}

/// Kilitli ödemenin alıcıya giden not alanı.
pub(crate) fn alici_alani(iade_eden: &Ozet, kilit: &[u8; 32], iade_yuksekligi: u64, metin: &[u8]) -> [u8; NOT_ALANI] {
    let mut a = [0u8; NOT_ALANI];
    a[..4].copy_from_slice(ALICI_SIHIR);
    a[4..40].copy_from_slice(&ozet_bayt(iade_eden));
    a[40..72].copy_from_slice(kilit);
    a[72..80].copy_from_slice(&iade_yuksekligi.to_le_bytes());
    a[80..80 + metin.len()].copy_from_slice(metin);
    a
}

/// Alıcı alanını çözer: (iade eden, kilit, iade yüksekliği, metin).
pub(crate) fn alici_alani_coz(a: &[u8; NOT_ALANI]) -> Option<(Ozet, [u8; 32], u64, [u8; KILIT_METNI])> {
    if &a[..4] != ALICI_SIHIR {
        return None;
    }
    let iade_eden = ozet_coz(a[4..40].try_into().ok()?)?;
    Some((iade_eden, a[40..72].try_into().ok()?, u64::from_le_bytes(a[72..80].try_into().ok()?), a[80..].try_into().ok()?))
}

/// İade edenin para üstü notuna yazılan kayıt.
pub(crate) fn iade_alani(alici: &Ozet, kilit: &[u8; 32], iade_yuksekligi: u64, tutar: u64, rcm: &Rcm) -> [u8; NOT_ALANI] {
    let mut a = [0u8; NOT_ALANI];
    a[..4].copy_from_slice(IADE_SIHIR);
    a[4..40].copy_from_slice(&ozet_bayt(alici));
    a[40..72].copy_from_slice(kilit);
    a[72..80].copy_from_slice(&iade_yuksekligi.to_le_bytes());
    a[80..88].copy_from_slice(&tutar.to_le_bytes());
    a[88..124].copy_from_slice(&rcm_bayt(rcm));
    a
}

/// Kilitli ödemede kullanıcının yazdığı metin (sihir ve kilit bilgisi olmadan). Normal
/// ödemede alanın kendisi.
pub fn gorunen_metin(a: &[u8; NOT_ALANI]) -> &[u8] {
    if &a[..4] == ALICI_SIHIR {
        &a[80..]
    } else if &a[..4] == IADE_SIHIR {
        &[]
    } else {
        &a[..]
    }
}

/// Bizim alıcı olduğumuz kilitli not mu: zarf alanından sahibi hesaplar, taahhütle denetler.
pub(crate) fn alici_kilidi(ben: &Ozet, nb: &NotBilgisi, rho: Ozet, c: Ozet, konum: u32, h: u64) -> Option<Kilit> {
    let (karsi, kilit, iade_yuksekligi, metin) = alici_alani_coz(&nb.not_alani)?;
    let sahip = kilitli_sahip(ben, &karsi, &kilit, iade_yuksekligi);
    (nb.tutar > 0 && cm(&not_ic(&sahip, &rho), nb.tutar, &nb.rcm) == c).then(|| Kilit {
        alici: true,
        karsi,
        kilit,
        iade_yuksekligi,
        tutar: nb.tutar,
        rho,
        rcm: nb.rcm,
        konum,
        cm: c,
        nf: wh_kanit::ozet::nf(&sahip, &rho),
        yukseklik: h,
        harcandi: None,
        sir: None,
        metin,
    })
}

/// Bizim iade eden olduğumuz kilit: para üstü zarfındaki kayıttan, işlemin 0. çıktısıyla denetlenir.
pub(crate) fn iade_kilidi(ben: &Ozet, nb: &NotBilgisi, rho0: Ozet, cm0: Ozet, konum0: u32, h: u64) -> Option<Kilit> {
    let a = &nb.not_alani;
    if &a[..4] != IADE_SIHIR {
        return None;
    }
    let karsi = ozet_coz(a[4..40].try_into().ok()?)?;
    let kilit: [u8; 32] = a[40..72].try_into().ok()?;
    let iade_yuksekligi = u64::from_le_bytes(a[72..80].try_into().ok()?);
    let tutar = u64::from_le_bytes(a[80..88].try_into().ok()?);
    let rcm_o = ozet_coz(a[88..124].try_into().ok()?)?;
    if rcm_o[RCM_N..] != SIFIR[RCM_N..] || a[124..].iter().any(|&x| x != 0) {
        return None;
    }
    let rcm: Rcm = rcm_o[..RCM_N].try_into().ok()?;
    let sahip = kilitli_sahip(&karsi, ben, &kilit, iade_yuksekligi);
    (tutar > 0 && cm(&not_ic(&sahip, &rho0), tutar, &rcm) == cm0).then(|| Kilit {
        alici: false,
        karsi,
        kilit,
        iade_yuksekligi,
        tutar,
        rho: rho0,
        rcm,
        konum: konum0,
        cm: cm0,
        nf: wh_kanit::ozet::nf(&sahip, &rho0),
        yukseklik: h,
        harcandi: None,
        sir: None,
        metin: [0; KILIT_METNI],
    })
}
