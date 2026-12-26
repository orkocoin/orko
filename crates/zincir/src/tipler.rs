//! Başlık, işlem, adres kaydı, blok: biçimleri, kanonik kodlamaları ve kimlikleri.

use wh_kanit::ozet::{ozet_bayt, ozet_coz, ozet_turet, Ozet, OZET_BAYT};
use sha2::{Digest, Sha256};
use wh_kanit::ozet::{alim_sarti, iade_sarti};
use wh_kanit::{Acik, KosulAcik};
use wh_temel::kod::{KodHatasi, Okuyucu, Yazici};
use wh_temel::{kimlik, Kimlik};

/// 2: takas kilidi (kilitli girdiler, yeni harcama devresi). Sürüm 1 ağları ayrı ağlardır.
pub const BASLIK_SURUMU: u32 = 2;
pub const BASLIK_BAYT: usize = 120;
/// Zarf: ML-KEM-1024 şifreli metni (1568) + X25519 geçici anahtarı (32) +
/// şifreli not (tutar 8, rcm 28, not alanı 128, doğrulama etiketi 16). Zincir için opak.
pub const ZARF_BAYT: usize = 1568 + 32 + 8 + 28 + 128 + 16;
/// Kanıt baytlarının üst sınırı (ölçülen ~109 KB).
pub const AZAMI_KANIT: usize = 160_000;

pub const PAKET_SURUMU: u8 = 1;
pub const MLKEM_EK_BAYT: usize = 1568;
pub const PAKET_BAYT: usize = 1 + OZET_BAYT + 32 + MLKEM_EK_BAYT;

fn ozet_oku(o: &mut Okuyucu) -> Result<Ozet, KodHatasi> {
    ozet_coz(&o.dizi::<OZET_BAYT>()?).ok_or(KodHatasi::KanonikDegil)
}

// ------------------------------------------------------------------ başlık

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Baslik {
    pub surum: u32,
    pub onceki: Kimlik,
    /// Bloğun içeriğinin (ödül, kayıtlar, işlemler) Merkle kökü.
    pub icerik_kok: Kimlik,
    /// Bu bloktan sonraki durumun özeti.
    pub durum_kok: Kimlik,
    pub zaman: u64,
    /// Sıkıştırılmış hedef.
    pub hedef: u32,
    pub nonce: u64,
}

impl Baslik {
    pub fn kodla(&self) -> [u8; BASLIK_BAYT] {
        let mut y = Yazici::new();
        y.u32(self.surum)
            .bayt(&self.onceki)
            .bayt(&self.icerik_kok)
            .bayt(&self.durum_kok)
            .u64(self.zaman)
            .u32(self.hedef)
            .u64(self.nonce);
        y.bitir().try_into().expect("başlık 120 bayt")
    }

    pub fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        Ok(Self {
            surum: o.u32()?,
            onceki: o.dizi()?,
            icerik_kok: o.dizi()?,
            durum_kok: o.dizi()?,
            zaman: o.u64()?,
            hedef: o.u32()?,
            nonce: o.u64()?,
        })
    }

    pub fn kimlik(&self) -> Kimlik {
        kimlik("wh3/blok", &self.kodla())
    }
}

// ------------------------------------------------------------------ takas kilidi

/// Takas kilidi: `sha256(sir)`. Bitcoin tarafındaki HTLC de aynı kilidi kullanır.
pub fn takas_kilidi(sir: &[u8; 32]) -> [u8; 32] {
    let o = Sha256::digest(sir);
    let mut k = [0u8; 32];
    k.copy_from_slice(&o);
    k
}

/// Kilitli bir girdinin işlemde açıkça yazılan dalı.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kosul {
    /// Alım: sır açıklanır; şart onun SHA-256'sından türer.
    Alim { sir: [u8; 32] },
    /// İade: bu yükseklikten önce bloğa giremez.
    Iade { yukseklik: u64 },
}

impl Kosul {
    pub fn acik(&self) -> KosulAcik {
        match self {
            Kosul::Alim { sir } => KosulAcik { iade: false, sart: alim_sarti(&takas_kilidi(sir)) },
            Kosul::Iade { yukseklik } => KosulAcik { iade: true, sart: iade_sarti(*yukseklik) },
        }
    }

    fn yaz(k: &Option<Kosul>, y: &mut Yazici) {
        match k {
            None => {
                y.u8(0);
            }
            Some(Kosul::Alim { sir }) => {
                y.u8(1).bayt(sir);
            }
            Some(Kosul::Iade { yukseklik }) => {
                y.u8(2).u64(*yukseklik);
            }
        }
    }

    fn oku(o: &mut Okuyucu) -> Result<Option<Kosul>, KodHatasi> {
        Ok(match o.u8()? {
            0 => None,
            1 => Some(Kosul::Alim { sir: o.dizi()? }),
            2 => Some(Kosul::Iade { yukseklik: o.u64()? }),
            _ => return Err(KodHatasi::KanonikDegil),
        })
    }
}

/// İşlem bu yükseklikteki bir bloğa girebilir mi (iade dalları süresi dolmuş mu).
pub fn kosullar_acik(kosul: &[Option<Kosul>; 2], yukseklik: u64) -> bool {
    kosul.iter().all(|k| !matches!(k, Some(Kosul::Iade { yukseklik: y }) if *y > yukseklik))
}

// ------------------------------------------------------------------ işlem

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Islem {
    /// Çapa: girdilerin ağaçta bulunduğu kök.
    pub kok: Ozet,
    pub nf: [Ozet; 2],
    pub cm: [Ozet; 2],
    pub ucret: u64,
    /// Kilitli girdilerin açık dalları (normal girdide `None`).
    pub kosul: [Option<Kosul>; 2],
    pub zarflar: [Box<[u8; ZARF_BAYT]>; 2],
    pub kanit: Vec<u8>,
}

impl Islem {
    /// Kanıtın bağlandığı bağlam: ağ kimliği ve zarflar. Kanıt başka ağa ya da başka
    /// zarflara taşınamaz.
    pub fn baglam(ag: &[u8; 4], zarflar: &[Box<[u8; ZARF_BAYT]>; 2]) -> Ozet {
        let mut v = Vec::with_capacity(4 + 2 * ZARF_BAYT);
        v.extend_from_slice(ag);
        v.extend_from_slice(&zarflar[0][..]);
        v.extend_from_slice(&zarflar[1][..]);
        ozet_turet("wh3/islem-baglam", &v)
    }

    pub fn acik(&self, ag: &[u8; 4]) -> Acik {
        Acik {
            kok: self.kok,
            nf: self.nf,
            cm: self.cm,
            ucret: self.ucret,
            islem: Self::baglam(ag, &self.zarflar),
            kosul: self.kosul.map(|k| k.map(|k| k.acik())),
        }
    }

    pub fn yaz(&self, y: &mut Yazici) {
        y.bayt(&ozet_bayt(&self.kok));
        for x in self.nf.iter().chain(self.cm.iter()) {
            y.bayt(&ozet_bayt(x));
        }
        y.u64(self.ucret);
        for k in &self.kosul {
            Kosul::yaz(k, y);
        }
        for z in &self.zarflar {
            y.bayt(&z[..]);
        }
        y.uzunluklu(&self.kanit);
    }

    pub fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        let kok = ozet_oku(o)?;
        let nf = [ozet_oku(o)?, ozet_oku(o)?];
        let cm = [ozet_oku(o)?, ozet_oku(o)?];
        let ucret = o.u64()?;
        let kosul = [Kosul::oku(o)?, Kosul::oku(o)?];
        let zarflar = [Box::new(o.dizi::<ZARF_BAYT>()?), Box::new(o.dizi::<ZARF_BAYT>()?)];
        let kanit = o.uzunluklu(AZAMI_KANIT)?.to_vec();
        Ok(Self { kok, nf, cm, ucret, kosul, zarflar, kanit })
    }

    pub fn kodla(&self) -> Vec<u8> {
        let mut y = Yazici::new();
        self.yaz(&mut y);
        y.bitir()
    }

    pub fn coz(b: &[u8]) -> Result<Self, KodHatasi> {
        let mut o = Okuyucu::new(b);
        let i = Self::oku(&mut o)?;
        o.bitti()?;
        Ok(i)
    }

    /// Kimlik üç parçanın özetinden oluşur: iz, zarflar, kanıt. Böylece kanıt ya da zarflar
    /// budandıktan sonra da (yerlerinde özetleri durur) kimlik ve blok içerik kökü hesaplanır.
    pub fn kimlik(&self) -> Kimlik {
        self.iz().kimlik()
    }

    pub fn zarf_ozeti(zarflar: &[Box<[u8; ZARF_BAYT]>; 2]) -> Kimlik {
        wh_temel::kimlik_parcali("wh3/zarflar", &[&zarflar[0][..], &zarflar[1][..]])
    }

    pub fn kanit_ozeti(kanit: &[u8]) -> Kimlik {
        kimlik("wh3/kanit", kanit)
    }

    pub fn iz(&self) -> IslemIzi {
        IslemIzi {
            kok: self.kok,
            nf: self.nf,
            cm: self.cm,
            ucret: self.ucret,
            kosul: self.kosul,
            zarf_ozeti: Self::zarf_ozeti(&self.zarflar),
            kanit_ozeti: Self::kanit_ozeti(&self.kanit),
        }
    }
}

/// İşlemin kalıcı kısmı: durumun ihtiyacı olan her şey ve budanabilir parçaların özetleri.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IslemIzi {
    pub kok: Ozet,
    pub nf: [Ozet; 2],
    pub cm: [Ozet; 2],
    pub ucret: u64,
    pub kosul: [Option<Kosul>; 2],
    pub zarf_ozeti: Kimlik,
    pub kanit_ozeti: Kimlik,
}

impl IslemIzi {
    pub fn yaz(&self, y: &mut Yazici) {
        y.bayt(&ozet_bayt(&self.kok));
        for x in self.nf.iter().chain(self.cm.iter()) {
            y.bayt(&ozet_bayt(x));
        }
        y.u64(self.ucret);
        for k in &self.kosul {
            Kosul::yaz(k, y);
        }
        y.bayt(&self.zarf_ozeti).bayt(&self.kanit_ozeti);
    }

    pub fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        Ok(Self {
            kok: ozet_oku(o)?,
            nf: [ozet_oku(o)?, ozet_oku(o)?],
            cm: [ozet_oku(o)?, ozet_oku(o)?],
            ucret: o.u64()?,
            kosul: [Kosul::oku(o)?, Kosul::oku(o)?],
            zarf_ozeti: o.dizi()?,
            kanit_ozeti: o.dizi()?,
        })
    }

    pub fn kimlik(&self) -> Kimlik {
        let mut y = Yazici::new();
        y.bayt(&ozet_bayt(&self.kok));
        for x in self.nf.iter().chain(self.cm.iter()) {
            y.bayt(&ozet_bayt(x));
        }
        y.u64(self.ucret);
        for k in &self.kosul {
            Kosul::yaz(k, &mut y);
        }
        wh_temel::kimlik_parcali("wh3/islem", &[&y.bitir(), &self.zarf_ozeti, &self.kanit_ozeti])
    }
}

/// Diskte ya da bellekte saklanan işlem: iz her zaman var, zarflar ve kanıt budanmış olabilir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SakliIslem {
    pub iz: IslemIzi,
    pub zarflar: Option<[Box<[u8; ZARF_BAYT]>; 2]>,
    pub kanit: Option<Vec<u8>>,
}

impl SakliIslem {
    pub fn tam(&self) -> Option<Islem> {
        Some(Islem {
            kok: self.iz.kok,
            nf: self.iz.nf,
            cm: self.iz.cm,
            ucret: self.iz.ucret,
            kosul: self.iz.kosul,
            zarflar: self.zarflar.clone()?,
            kanit: self.kanit.clone()?,
        })
    }
}

impl From<&Islem> for SakliIslem {
    fn from(i: &Islem) -> Self {
        Self { iz: i.iz(), zarflar: Some(i.zarflar.clone()), kanit: Some(i.kanit.clone()) }
    }
}

// ------------------------------------------------------------------ anahtar paketi ve kayıt

/// Adresin arkasındaki anahtarlar. Zincire bir kez yazılır; adres bunun parmak izidir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnahtarPaketi(pub Box<[u8; PAKET_BAYT]>);

impl AnahtarPaketi {
    pub fn yeni(apk: &Ozet, x25519: &[u8; 32], mlkem_ek: &[u8; MLKEM_EK_BAYT]) -> Self {
        let mut b = Box::new([0u8; PAKET_BAYT]);
        b[0] = PAKET_SURUMU;
        b[1..1 + OZET_BAYT].copy_from_slice(&ozet_bayt(apk));
        b[1 + OZET_BAYT..1 + OZET_BAYT + 32].copy_from_slice(x25519);
        b[1 + OZET_BAYT + 32..].copy_from_slice(mlkem_ek);
        Self(b)
    }

    pub fn parmak_izi(&self) -> Kimlik {
        kimlik("wh3/adres", &self.0[..])
    }

    pub fn apk(&self) -> Option<Ozet> {
        ozet_coz(&self.0[1..1 + OZET_BAYT].try_into().unwrap())
    }

    pub fn x25519(&self) -> [u8; 32] {
        self.0[1 + OZET_BAYT..1 + OZET_BAYT + 32].try_into().unwrap()
    }

    pub fn mlkem_ek(&self) -> &[u8] {
        &self.0[1 + OZET_BAYT + 32..]
    }

    /// Biçim denetimi: sürüm, kanonik apk, ML-KEM anahtarının katsayıları < 3329
    /// (FIPS 203 açık anahtar denetimi). Bozuk paket kayda giremez.
    pub fn gecerli(&self) -> bool {
        if self.0[0] != PAKET_SURUMU || self.apk().is_none() {
            return false;
        }
        // ML-KEM-1024 açık anahtarı: 4 × 256 katsayı, 12 bitlik paketli (1536 B) + 32 B tohum.
        let t = &self.mlkem_ek()[..1536];
        t.as_chunks::<3>().0.iter().all(|c| {
            let a = c[0] as u16 | ((c[1] as u16 & 0x0f) << 8);
            let b = (c[1] as u16 >> 4) | ((c[2] as u16) << 4);
            a < 3329 && b < 3329
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kayit {
    pub paket: AnahtarPaketi,
    /// Yakın zamandaki bir blok (son `capa_penceresi` blok içinde). Damga ona bağlıdır.
    pub capa: Kimlik,
    pub nonce: u64,
}

impl Kayit {
    /// Damga işinin girdisi.
    pub fn damga_verisi(parmak: &Kimlik, capa: &Kimlik, nonce: u64) -> Vec<u8> {
        let mut v = Vec::with_capacity(9 + 32 + 32 + 8);
        v.extend_from_slice(b"wh3/damga");
        v.extend_from_slice(parmak);
        v.extend_from_slice(capa);
        v.extend_from_slice(&nonce.to_le_bytes());
        v
    }

    pub fn yaz(&self, y: &mut Yazici) {
        y.bayt(&self.paket.0[..]).bayt(&self.capa).u64(self.nonce);
    }

    pub fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        Ok(Self { paket: AnahtarPaketi(Box::new(o.dizi()?)), capa: o.dizi()?, nonce: o.u64()? })
    }

    pub fn kimlik(&self) -> Kimlik {
        let mut y = Yazici::new();
        self.yaz(&mut y);
        kimlik("wh3/kayit", &y.bitir())
    }
}

// ------------------------------------------------------------------ blok

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blok {
    pub baslik: Baslik,
    /// Ödül notunun iç özeti. Başlangıç bloğunda sıfır ve ödülsüz.
    pub odul_ic: Ozet,
    pub kayitlar: Vec<Kayit>,
    pub islemler: Vec<Islem>,
}

/// İkili Merkle kökü (BLAKE3). Tek kalan düğüm bir üst seviyeye olduğu gibi çıkar
/// (çoğaltılmaz); böylece iki farklı liste aynı kökü veremez.
pub fn merkle(yapraklar: &[Kimlik]) -> Kimlik {
    if yapraklar.is_empty() {
        return kimlik("wh3/icerik-bos", &[]);
    }
    let mut sv: Vec<Kimlik> = yapraklar.iter().map(|y| kimlik("wh3/icerik-yaprak", y)).collect();
    while sv.len() > 1 {
        sv = sv
            .chunks(2)
            .map(|c| if c.len() == 2 { wh_temel::kimlik_parcali("wh3/icerik-dugum", &[&c[0], &c[1]]) } else { c[0] })
            .collect();
    }
    sv[0]
}

/// Durumun bir bloktan ihtiyacı olan her şey (kanıt ve zarf gerekmez).
pub struct Icerik<'a> {
    pub odul_ic: &'a Ozet,
    pub kayitlar: &'a [Kayit],
    pub izler: Vec<IslemIzi>,
}

fn icerik_koku(odul_ic: &Ozet, kayitlar: &[Kayit], izler: impl Iterator<Item = Kimlik>) -> Kimlik {
    let mut y = vec![kimlik("wh3/odul", &ozet_bayt(odul_ic))];
    y.extend(kayitlar.iter().map(|k| k.kimlik()));
    y.extend(izler);
    merkle(&y)
}

impl Blok {
    pub fn icerik_kok(&self) -> Kimlik {
        icerik_koku(&self.odul_ic, &self.kayitlar, self.islemler.iter().map(|i| i.kimlik()))
    }

    pub fn icerik(&self) -> Icerik<'_> {
        Icerik { odul_ic: &self.odul_ic, kayitlar: &self.kayitlar, izler: self.islemler.iter().map(|i| i.iz()).collect() }
    }

    pub fn kimlik(&self) -> Kimlik {
        self.baslik.kimlik()
    }

    /// Kodlama: başlık ‖ ödül ‖ kayıt sayısı ‖ kayıtlar ‖ işlem sayısı ‖ işlemler.
    /// Sayılar üst sınırları aşarsa okunmaz.
    pub fn kodla(&self) -> Vec<u8> {
        let mut y = Yazici::new();
        y.bayt(&self.baslik.kodla()).bayt(&ozet_bayt(&self.odul_ic));
        y.u32(self.kayitlar.len() as u32);
        for k in &self.kayitlar {
            k.yaz(&mut y);
        }
        y.u32(self.islemler.len() as u32);
        for i in &self.islemler {
            i.yaz(&mut y);
        }
        y.bitir()
    }

    pub fn coz(b: &[u8], azami_kayit: usize, azami_islem: usize) -> Result<Self, KodHatasi> {
        let mut o = Okuyucu::new(b);
        let baslik = Baslik::oku(&mut o)?;
        let odul_ic = ozet_oku(&mut o)?;
        let nk = o.u32()? as usize;
        if nk > azami_kayit {
            return Err(KodHatasi::CokUzun);
        }
        let kayitlar = (0..nk).map(|_| Kayit::oku(&mut o)).collect::<Result<_, _>>()?;
        let ni = o.u32()? as usize;
        if ni > azami_islem {
            return Err(KodHatasi::CokUzun);
        }
        let islemler = (0..ni).map(|_| Islem::oku(&mut o)).collect::<Result<_, _>>()?;
        o.bitti()?;
        Ok(Self { baslik, odul_ic, kayitlar, islemler })
    }
}

/// Saklanan blok: işlemlerin zarfları ve kanıtları budanmış olabilir. İçerik kökü yine
/// hesaplanır (işlem kimlikleri parçaların özetlerinden oluşur).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SakliBlok {
    pub baslik: Baslik,
    pub odul_ic: Ozet,
    pub kayitlar: Vec<Kayit>,
    pub islemler: Vec<SakliIslem>,
}

impl SakliBlok {
    pub fn kimlik(&self) -> Kimlik {
        self.baslik.kimlik()
    }

    pub fn icerik_kok(&self) -> Kimlik {
        icerik_koku(&self.odul_ic, &self.kayitlar, self.islemler.iter().map(|i| i.iz.kimlik()))
    }

    pub fn icerik(&self) -> Icerik<'_> {
        Icerik { odul_ic: &self.odul_ic, kayitlar: &self.kayitlar, izler: self.islemler.iter().map(|i| i.iz.clone()).collect() }
    }

    /// Bütün parçaları duruyorsa tam blok.
    pub fn tam(&self) -> Option<Blok> {
        Some(Blok {
            baslik: self.baslik.clone(),
            odul_ic: self.odul_ic,
            kayitlar: self.kayitlar.clone(),
            islemler: self.islemler.iter().map(|i| i.tam()).collect::<Option<_>>()?,
        })
    }

    /// Kanıtları atar (zarflar kalır).
    pub fn kanitsiz(&self) -> Self {
        let mut b = self.clone();
        for i in b.islemler.iter_mut() {
            i.kanit = None;
        }
        b
    }
}

impl From<&Blok> for SakliBlok {
    fn from(b: &Blok) -> Self {
        Self {
            baslik: b.baslik.clone(),
            odul_ic: b.odul_ic,
            kayitlar: b.kayitlar.clone(),
            islemler: b.islemler.iter().map(SakliIslem::from).collect(),
        }
    }
}
