//! Tel protokolü: düğümler arası mesajlar ve bayt biçimleri.
//!
//! Her mesaj: tür (1 bayt) ‖ içerik. Bütün listelerin üst sınırı vardır; sınırı aşan ya da
//! fazla baytı olan mesaj çözülmez (gönderen cezalandırılır).

use primitive_types::U256;
use wh_kanit::ozet::{ozet_bayt, ozet_coz, Ozet, OZET_BAYT};
use wh_temel::kod::{KodHatasi, Okuyucu, Yazici};
use wh_temel::Kimlik;
use wh_zincir::tipler::{Baslik, Blok, Islem, Kayit};

pub const PROTOKOL_SURUMU: u32 = 1;
/// Bir mesajın en büyük boyu (4 MB blok + pay).
pub const AZAMI_MESAJ: usize = 5 * 1024 * 1024;
pub const AZAMI_BULUCU: usize = 64;
pub const AZAMI_BASLIK: usize = 500;
pub const AZAMI_BLOK_ISTEK: usize = 16;
pub const AZAMI_DUYURU: usize = 500;
pub const AZAMI_ADRES: usize = 100;
pub const AZAMI_ADRES_BOY: usize = 100;
/// Blokta en çok işlem ve kayıt (uzlaşma sınırından büyük; asıl denetim zincirde).
const AZAMI_BLOK_OGE: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merhaba {
    pub surum: u32,
    pub ag: [u8; 4],
    pub yukseklik: u64,
    pub toplam_is: U256,
    pub uc: Kimlik,
    /// Arşiv düğümü mü (eski zarfları ve kanıtları sunabilir).
    pub arsiv: bool,
}

/// Sıkıştırılmış yeni blok: işlemler yalnız kimlikleriyle (çoğu alıcının havuzunda zaten var).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YeniBlok {
    pub baslik: Baslik,
    pub odul_ic: Ozet,
    pub kayitlar: Vec<Kayit>,
    pub islemler: Vec<Kimlik>,
}

impl YeniBlok {
    pub fn blok(b: &Blok) -> Self {
        Self {
            baslik: b.baslik.clone(),
            odul_ic: b.odul_ic,
            kayitlar: b.kayitlar.clone(),
            islemler: b.islemler.iter().map(|i| i.kimlik()).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mesaj {
    Merhaba(Merhaba),
    /// "Bu kimliklerden ilk bildiğinden sonraki başlıkları gönder."
    BasliklarIste(Vec<Kimlik>),
    Basliklar(Vec<Baslik>),
    BloklarIste(Vec<Kimlik>),
    Blok(Box<Blok>),
    BlokYok(Kimlik),
    YeniBlok(Box<YeniBlok>),
    Duyur { islemler: Vec<Kimlik>, kayitlar: Vec<Kimlik> },
    Iste { islemler: Vec<Kimlik>, kayitlar: Vec<Kimlik> },
    Islem(Box<Islem>),
    Kayit(Box<Kayit>),
    AdresIste,
    Adresler(Vec<String>),
    Ping(u64),
    Pong(u64),
    /// Gizli yayın (Dandelion++ "sap" aşaması): duyurulmadan tek eşe aktarılan işlem.
    SapIslem(Box<Islem>),
    SapKayit(Box<Kayit>),
}

fn kimlikler_yaz(y: &mut Yazici, v: &[Kimlik]) {
    y.u32(v.len() as u32);
    for k in v {
        y.bayt(k);
    }
}

fn kimlikler_oku(o: &mut Okuyucu, azami: usize) -> Result<Vec<Kimlik>, KodHatasi> {
    let n = o.u32()? as usize;
    if n > azami {
        return Err(KodHatasi::CokUzun);
    }
    (0..n).map(|_| o.dizi()).collect()
}

fn ozet_oku(o: &mut Okuyucu) -> Result<Ozet, KodHatasi> {
    ozet_coz(&o.dizi::<OZET_BAYT>()?).ok_or(KodHatasi::KanonikDegil)
}

/// Adres: yazdırılabilir ASCII, boş değil, en çok 100 bayt.
pub fn adres_gecerli(a: &str) -> bool {
    !a.is_empty() && a.len() <= AZAMI_ADRES_BOY && a.bytes().all(|b| b.is_ascii_graphic())
}

/// Eşlerin yaydığı adres genel ağda kullanılabilir mi: onion ya da genel IP. İç ağ adresleri
/// (saldırgan düğümü ev ağındaki cihazlara bağlatmasın) ve alan adları (DNS sızmasın) alınmaz.
pub fn adres_genel(a: &str) -> bool {
    if let Some((h, p)) = a.rsplit_once(':') {
        if let Some(ad) = h.strip_suffix(".onion") {
            return ad.len() == 56 && ad.bytes().all(|b| matches!(b, b'a'..=b'z' | b'2'..=b'7')) && p.parse::<u16>().is_ok_and(|p| p != 0);
        }
    }
    let Ok(s) = a.parse::<std::net::SocketAddr>() else { return false };
    if s.port() == 0 {
        return false;
    }
    match s.ip() {
        std::net::IpAddr::V4(i) => {
            let o = i.octets();
            !(i.is_private() || i.is_loopback() || i.is_link_local() || i.is_multicast() || i.is_documentation()
                || o[0] == 0 || o[0] >= 240 || (o[0] == 100 && (64..128).contains(&o[1])))
        }
        // 2000::/3 genel adreslerdir; 2001:db8 belge, 2002 (6to4) içinde özel IPv4 taşıyabilir.
        std::net::IpAddr::V6(i) => {
            let s = i.segments();
            (0x2000..0x4000).contains(&s[0]) && s[0] != 0x2002 && !(s[0] == 0x2001 && s[1] == 0xdb8)
        }
    }
}

impl Mesaj {
    pub fn kodla(&self) -> Vec<u8> {
        let mut y = Yazici::new();
        match self {
            Mesaj::Merhaba(m) => {
                y.u8(0).u32(m.surum).bayt(&m.ag).u64(m.yukseklik).bayt(&m.toplam_is.to_big_endian()).bayt(&m.uc);
                y.u8(m.arsiv as u8);
            }
            Mesaj::BasliklarIste(v) => {
                y.u8(1);
                kimlikler_yaz(&mut y, v);
            }
            Mesaj::Basliklar(v) => {
                y.u8(2).u32(v.len() as u32);
                for b in v {
                    y.bayt(&b.kodla());
                }
            }
            Mesaj::BloklarIste(v) => {
                y.u8(3);
                kimlikler_yaz(&mut y, v);
            }
            Mesaj::Blok(b) => {
                y.u8(4).bayt(&b.kodla());
            }
            Mesaj::BlokYok(k) => {
                y.u8(5).bayt(k);
            }
            Mesaj::YeniBlok(b) => {
                y.u8(6).bayt(&b.baslik.kodla()).bayt(&ozet_bayt(&b.odul_ic)).u32(b.kayitlar.len() as u32);
                for r in &b.kayitlar {
                    r.yaz(&mut y);
                }
                kimlikler_yaz(&mut y, &b.islemler);
            }
            Mesaj::Duyur { islemler, kayitlar } => {
                y.u8(7);
                kimlikler_yaz(&mut y, islemler);
                kimlikler_yaz(&mut y, kayitlar);
            }
            Mesaj::Iste { islemler, kayitlar } => {
                y.u8(8);
                kimlikler_yaz(&mut y, islemler);
                kimlikler_yaz(&mut y, kayitlar);
            }
            Mesaj::Islem(i) => {
                y.u8(9);
                i.yaz(&mut y);
            }
            Mesaj::Kayit(r) => {
                y.u8(10);
                r.yaz(&mut y);
            }
            Mesaj::AdresIste => {
                y.u8(11);
            }
            Mesaj::Adresler(v) => {
                y.u8(12).u32(v.len() as u32);
                for a in v {
                    y.uzunluklu(a.as_bytes());
                }
            }
            Mesaj::Ping(n) => {
                y.u8(13).u64(*n);
            }
            Mesaj::Pong(n) => {
                y.u8(14).u64(*n);
            }
            Mesaj::SapIslem(i) => {
                y.u8(15);
                i.yaz(&mut y);
            }
            Mesaj::SapKayit(r) => {
                y.u8(16);
                r.yaz(&mut y);
            }
        }
        y.bitir()
    }

    pub fn coz(b: &[u8]) -> Result<Self, KodHatasi> {
        if b.len() > AZAMI_MESAJ {
            return Err(KodHatasi::CokUzun);
        }
        let mut o = Okuyucu::new(b);
        let m = match o.u8()? {
            0 => {
                let surum = o.u32()?;
                let ag = o.dizi()?;
                let yukseklik = o.u64()?;
                let toplam_is = U256::from_big_endian(&o.dizi::<32>()?);
                let uc = o.dizi()?;
                let arsiv = match o.u8()? {
                    0 => false,
                    1 => true,
                    _ => return Err(KodHatasi::KanonikDegil),
                };
                Mesaj::Merhaba(Merhaba { surum, ag, yukseklik, toplam_is, uc, arsiv })
            }
            1 => Mesaj::BasliklarIste(kimlikler_oku(&mut o, AZAMI_BULUCU)?),
            2 => {
                let n = o.u32()? as usize;
                if n > AZAMI_BASLIK {
                    return Err(KodHatasi::CokUzun);
                }
                Mesaj::Basliklar((0..n).map(|_| Baslik::oku(&mut o)).collect::<Result<_, _>>()?)
            }
            3 => Mesaj::BloklarIste(kimlikler_oku(&mut o, AZAMI_BLOK_ISTEK)?),
            4 => {
                let kalan = o.al(o.kalan())?;
                return Ok(Mesaj::Blok(Box::new(Blok::coz(kalan, AZAMI_BLOK_OGE, AZAMI_BLOK_OGE)?)));
            }
            5 => Mesaj::BlokYok(o.dizi()?),
            6 => {
                let baslik = Baslik::oku(&mut o)?;
                let odul_ic = ozet_oku(&mut o)?;
                let n = o.u32()? as usize;
                if n > AZAMI_BLOK_OGE {
                    return Err(KodHatasi::CokUzun);
                }
                let kayitlar = (0..n).map(|_| Kayit::oku(&mut o)).collect::<Result<_, _>>()?;
                let islemler = kimlikler_oku(&mut o, AZAMI_BLOK_OGE)?;
                Mesaj::YeniBlok(Box::new(YeniBlok { baslik, odul_ic, kayitlar, islemler }))
            }
            7 => Mesaj::Duyur {
                islemler: kimlikler_oku(&mut o, AZAMI_DUYURU)?,
                kayitlar: kimlikler_oku(&mut o, AZAMI_DUYURU)?,
            },
            8 => Mesaj::Iste {
                islemler: kimlikler_oku(&mut o, AZAMI_DUYURU)?,
                kayitlar: kimlikler_oku(&mut o, AZAMI_DUYURU)?,
            },
            9 => Mesaj::Islem(Box::new(Islem::oku(&mut o)?)),
            10 => Mesaj::Kayit(Box::new(Kayit::oku(&mut o)?)),
            11 => Mesaj::AdresIste,
            12 => {
                let n = o.u32()? as usize;
                if n > AZAMI_ADRES {
                    return Err(KodHatasi::CokUzun);
                }
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    let a = std::str::from_utf8(o.uzunluklu(AZAMI_ADRES_BOY)?).map_err(|_| KodHatasi::KanonikDegil)?;
                    if !adres_gecerli(a) {
                        return Err(KodHatasi::KanonikDegil);
                    }
                    v.push(a.to_string());
                }
                Mesaj::Adresler(v)
            }
            13 => Mesaj::Ping(o.u64()?),
            14 => Mesaj::Pong(o.u64()?),
            15 => Mesaj::SapIslem(Box::new(Islem::oku(&mut o)?)),
            16 => Mesaj::SapKayit(Box::new(Kayit::oku(&mut o)?)),
            _ => return Err(KodHatasi::KanonikDegil),
        };
        o.bitti()?;
        Ok(m)
    }
}
