//! Arayüzün okuduğu bilgiler: bloklar, işlemler ve cüzdanın geçmişi. Yalnız bu cihazdaki
//! düğümden okunur; kimse neye bakıldığını öğrenmez. Hiçbir şey değiştirmez.

use std::collections::HashSet;
use std::sync::Mutex;

use serde::Serialize;
use wh_ag::Dugum;
use wh_cuzdan::GonderimDurumu as G;
use wh_kanit::ozet::{ozet_bayt, Ozet, OZET_BAYT};
use wh_temel::kod::Yazici;
use wh_temel::Kimlik;
use wh_zincir::ekonomi::blok_odulu;
use wh_zincir::is::{hedef_ac, is_miktari};
use wh_zincir::tipler::{IslemIzi, SakliBlok, SakliIslem, BASLIK_BAYT, PAKET_BAYT, ZARF_BAYT};
use wh_zincir::{genesis, Kurallar};

use crate::yer::Yer;

type Izler = HashSet<[u8; OZET_BAYT]>;

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Nottaki sıfırlar ve ekranı yönetecek karakterler atılır (notu gönderen yazar): denetim
/// karakterleri ve yazı yönünü çeviren görünmez işaretler.
fn not_metni(b: &[u8]) -> String {
    let gizli = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    String::from_utf8_lossy(b).trim_end_matches('\0').chars().filter(|c| !c.is_control() && !gizli(*c)).collect()
}

#[derive(Clone, Debug, Serialize)]
pub struct BlokOzeti {
    pub yukseklik: u64,
    pub kimlik: String,
    pub zaman: u64,
    pub islem_sayisi: usize,
    pub kayit_sayisi: usize,
    pub islemler: Vec<String>,
    pub boyut: usize,
    /// Madencinin aldığı: yeni para ve ücretler.
    pub odul: u64,
    pub ucretler: u64,
    pub zorluk: f64,
    /// Yalnız bu cüzdanın bildiği.
    pub benim: bool,
    pub benim_islemler: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct IslemAyrinti {
    pub id: String,
    pub nf: [String; 2],
    pub cm: [String; 2],
    pub ucret: u64,
    pub govde_boyutu: usize,
    pub kanit_boyutu: usize,
    pub kanit_silindi: bool,
    pub benim: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlokAyrinti {
    pub ozet: BlokOzeti,
    pub onceki: String,
    pub icerik_kok: String,
    pub durum_kok: String,
    /// Metin: JavaScript 2^53'ten büyük sayıları yuvarlar.
    pub nonce: String,
    pub surum: u32,
    pub islemler: Vec<IslemAyrinti>,
    pub onay: u64,
}

/// İşlemin herkese açık kısmı ve yalnız bu cüzdanın bildiği kısmı.
#[derive(Clone, Debug, Serialize)]
pub struct IslemTam {
    pub id: String,
    pub yukseklik: Option<u64>,
    pub zaman: Option<u64>,
    pub onay: u64,
    pub genel: IslemAyrinti,
    pub hareket: Option<Hareket>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgBilgisi {
    pub yukseklik: u64,
    pub zorluk: f64,
    pub dagitilan: u64,
    pub ana_arz: u64,
    pub taban_odul: u64,
    pub sonraki_odul: u64,
    pub havuz: usize,
    pub toplam_islem: u64,
    pub adres_sayisi: usize,
    pub ort_blok_sn: f64,
    pub blok_sn: u64,
    pub olgunluk: u64,
    /// Bu kadar onaydan sonra hiçbir düğüm geri almaz.
    pub kesin: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hareket {
    /// Hareketin değişmeyen adı.
    pub anahtar: String,
    /// "odul", "gelen", "giden", "kendine" (birleştirme).
    pub tur: &'static str,
    /// odul: olgunlasiyor, hazir. gelen: bekliyor, onaylaniyor, guvenli, kesin, tehlikede,
    /// dustu. giden/kendine: bekliyor, iptal_bekliyor, ucret_artti, kaynak_yok, odendi,
    /// kesin, iptal, baska.
    pub durum: &'static str,
    pub tutar: u64,
    pub ucret: u64,
    pub yukseklik: Option<u64>,
    pub zaman: Option<u64>,
    pub onay: u64,
    pub onerilen_onay: u64,
    pub not_metni: String,
    pub kim: String,
    /// İşlem kimliği (ödülde boş).
    pub id: String,
    /// Gönderim numarası (iptal için).
    pub no: Option<u64>,
}

/// Bir bloğun cüzdan geçmişi için gereken kısmı. Kanıtlar tutulmaz.
#[derive(Default)]
pub struct BlokIzi {
    /// Blok bizimse ödülü.
    odul: Option<u64>,
    izler: Vec<IslemIzi>,
}

fn oku(d: &Dugum, h: u64) -> Option<SakliBlok> {
    let id = d.z.ana_kimlik(h)?;
    // Başlangıç bloğu diske yazılmaz; kurallardan kurulur.
    let ilk = (h == 0).then(|| genesis(&d.z.k));
    if let Some(b) = ilk.as_ref().or_else(|| d.z.blok(&id)) {
        return Some(SakliBlok {
            baslik: b.baslik.clone(),
            odul_ic: b.odul_ic,
            kayitlar: b.kayitlar.clone(),
            islemler: b.islemler.iter().map(SakliIslem::from).collect(),
        });
    }
    d.depo.as_ref()?.oku(h).ok()?.filter(|b| b.kimlik() == id)
}

/// `h` yüksekliğinin blok ödülü (ücretsiz). Yalnız yüksekliğe bağlıdır; hesap saklanır.
fn odul_of(k: &Kurallar, h: u64) -> u64 {
    type Takvim = ((u64, u32, u64), Vec<u64>);
    static DAGITILAN: Mutex<Option<Takvim>> = Mutex::new(None);
    if h == 0 {
        return 0;
    }
    let ad = (k.ana_arz, k.odul_kaydirma, k.taban_odul);
    let mut g = DAGITILAN.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|x| x.0 != ad) {
        *g = Some((ad, vec![0]));
    }
    let v = &mut g.as_mut().expect("dolu").1;
    while (v.len() as u64) < h {
        let son = *v.last().expect("dolu");
        v.push(son.saturating_add(blok_odulu(k, son)));
    }
    blok_odulu(k, v[(h - 1) as usize])
}

fn benim_mi(iz: &IslemIzi, ben: &Izler) -> bool {
    iz.nf.iter().chain(&iz.cm).any(|x| ben.contains(&ozet_bayt(x)))
}

fn zorluk(hedef: u32) -> f64 {
    is_miktari(&hedef_ac(hedef)).to_string().parse().unwrap_or(f64::MAX)
}

fn islem_ozeti(i: &SakliIslem, ben: &Izler) -> IslemAyrinti {
    let h2 = |x: &[Ozet; 2]| [hex(&ozet_bayt(&x[0])), hex(&ozet_bayt(&x[1]))];
    let mut y = Yazici::new();
    i.iz.yaz(&mut y);
    let zarf = if i.zarflar.is_some() { 2 * ZARF_BAYT } else { 0 };
    IslemAyrinti {
        id: hex(&i.iz.kimlik()),
        nf: h2(&i.iz.nf),
        cm: h2(&i.iz.cm),
        ucret: i.iz.ucret,
        govde_boyutu: y.bitir().len() + zarf,
        kanit_boyutu: i.kanit.as_ref().map_or(0, |k| k.len()),
        kanit_silindi: i.kanit.is_none(),
        benim: benim_mi(&i.iz, ben),
    }
}

fn blok_ozeti(d: &Dugum, y: Option<&Yer>, h: u64, b: &SakliBlok, islemler: &[IslemAyrinti]) -> BlokOzeti {
    let ucretler = islemler.iter().map(|i| i.ucret).sum::<u64>();
    let kayitlar = b.kayitlar.len() * (PAKET_BAYT + 40);
    BlokOzeti {
        yukseklik: h,
        kimlik: hex(&b.kimlik()),
        zaman: b.baslik.zaman,
        islem_sayisi: islemler.len(),
        kayit_sayisi: b.kayitlar.len(),
        islemler: islemler.iter().map(|i| i.id.clone()).collect(),
        boyut: BASLIK_BAYT + OZET_BAYT + kayitlar + islemler.iter().map(|i| i.govde_boyutu + i.kanit_boyutu).sum::<usize>(),
        odul: odul_of(&d.z.k, h) + ucretler,
        ucretler,
        zorluk: zorluk(b.baslik.hedef),
        benim: h > 0 && y.is_some_and(|y| y.c.odul_ic(&b.baslik.onceki) == b.odul_ic),
        benim_islemler: islemler.iter().filter(|i| i.benim).map(|i| i.id.clone()).collect(),
    }
}

fn izlerim(y: Option<&Yer>) -> Izler {
    y.map(|y| y.izlerim()).unwrap_or_default()
}

/// `son`dan (yoksa uçtan) geriye en çok `adet` blok.
pub fn bloklar(d: &Dugum, y: Option<&Yer>, son: Option<u64>, adet: usize) -> Vec<BlokOzeti> {
    let ust = son.unwrap_or(u64::MAX).min(d.z.yukseklik());
    let ben = izlerim(y);
    let bir = |h: u64| {
        let b = oku(d, h)?;
        let v: Vec<_> = b.islemler.iter().map(|i| islem_ozeti(i, &ben)).collect();
        Some(blok_ozeti(d, y, h, &b, &v))
    };
    (0..=ust).rev().take(adet).filter_map(bir).collect()
}

pub fn blok_ayrinti(d: &Dugum, y: Option<&Yer>, h: u64) -> Option<BlokAyrinti> {
    let b = oku(d, h)?;
    let ben = izlerim(y);
    let islemler: Vec<_> = b.islemler.iter().map(|i| islem_ozeti(i, &ben)).collect();
    Some(BlokAyrinti {
        ozet: blok_ozeti(d, y, h, &b, &islemler),
        onceki: hex(&b.baslik.onceki),
        icerik_kok: hex(&b.baslik.icerik_kok),
        durum_kok: hex(&b.baslik.durum_kok),
        nonce: b.baslik.nonce.to_string(),
        surum: b.baslik.surum,
        islemler,
        onay: d.z.yukseklik() + 1 - h,
    })
}

pub fn blok_ara(d: &Dugum, m: &str) -> Option<u64> {
    (0..=d.z.yukseklik()).rev().find(|&h| d.z.ana_kimlik(h).is_some_and(|k| hex(&k).starts_with(m)))
}

pub fn islem_ara(d: &Dugum, m: &str, ust: u64, adet: usize) -> Option<(u64, String)> {
    (0..=ust.min(d.z.yukseklik())).rev().take(adet).find_map(|h| {
        let b = oku(d, h)?;
        let id = b.islemler.iter().map(|i| hex(&i.iz.kimlik())).find(|k| k.starts_with(m))?;
        Some((h, id))
    })
}

pub fn ag_bilgisi(d: &Dugum) -> AgBilgisi {
    let (k, z) = (&d.z.k, &d.z);
    let h = z.yukseklik();
    // Başlangıç bloğu hesaba katılmaz: ondan sonraki ilk blok ne zaman kazılmaya başlandıysa
    // o zaman gelir.
    let ilk = h.saturating_sub(50).max(1);
    let zaman = |h: u64| z.ana_kimlik(h).and_then(|i| z.baslik(&i)).map_or(0, |b| b.zaman);
    let e = &z.durum().eko;
    AgBilgisi {
        yukseklik: h,
        zorluk: zorluk(z.uc_baslik().hedef),
        dagitilan: e.dagitilan,
        ana_arz: k.ana_arz,
        taban_odul: k.taban_odul,
        sonraki_odul: blok_odulu(k, e.dagitilan),
        havuz: d.havuz.islem_sayisi(),
        toplam_islem: z.durum().nf_sayisi() as u64 / 2,
        adres_sayisi: z.durum().kayit_sayisi(),
        ort_blok_sn: if h > ilk { zaman(h).saturating_sub(zaman(ilk)) as f64 / (h - ilk) as f64 } else { 0.0 },
        blok_sn: k.blok_suresi,
        olgunluk: k.olgunluk,
        kesin: k.geri_alma + 1,
    }
}

/// `h` bloğunun izi. Her blok bir kez okunur.
fn izi<'a>(y: &'a mut Yer, d: &Dugum, h: u64) -> Option<&'a BlokIzi> {
    let id = d.z.ana_kimlik(h)?;
    if y.iz_onbellek.len() > 2000 {
        y.iz_onbellek.clear();
    }
    if !y.iz_onbellek.contains_key(&id) {
        // Bellekteki blok kopyalanmaz: kanıtlarıyla megabaytlarca olabilir.
        let (onceki, ic, izler): (Kimlik, Ozet, Vec<IslemIzi>) = match d.z.blok(&id) {
            Some(b) => (b.baslik.onceki, b.odul_ic, b.islemler.iter().map(|i| i.iz()).collect()),
            None => {
                let b = oku(d, h)?;
                (b.baslik.onceki, b.odul_ic, b.islemler.into_iter().map(|i| i.iz).collect())
            }
        };
        let ucretler = izler.iter().map(|i| i.ucret).sum::<u64>();
        let odul = (y.c.odul_ic(&onceki) == ic).then(|| odul_of(&d.z.k, h) + ucretler);
        y.iz_onbellek.insert(id, BlokIzi { odul, izler });
    }
    y.iz_onbellek.get(&id)
}

/// Cüzdanın hareketleri, yeniden eskiye; bekleyenler üstte. Ödül, gelen ve gidenin her
/// birinden en çok `azami`: çok ödül ödemeleri listeden düşürmesin.
pub fn hareketler(y: &mut Yer, d: &Dugum, azami: usize) -> Vec<Hareket> {
    let k = &d.z.k;
    // Cüzdan zincirin gerisinde ya da (geri dönüşte) ilerisinde olabilir.
    let uc = y.c.yukseklik();
    let onay = |h: u64| (uc + 1).saturating_sub(h);
    let alarm = d.z.catal_alarmi();
    let zaman = |h: u64| d.z.ana_kimlik(h).and_then(|i| d.z.baslik(&i)).map(|b| b.zaman);
    let bos = |anahtar: String, tur, durum| Hareket {
        anahtar,
        tur,
        durum,
        tutar: 0,
        ucret: 0,
        yukseklik: None,
        zaman: None,
        onay: 0,
        onerilen_onay: 0,
        not_metni: String::new(),
        kim: String::new(),
        id: String::new(),
        no: None,
    };
    let mut v: Vec<Hareket> = vec![];

    // Ödüller: olgunlaşanlar cüzdanda not olarak durur, ötekiler son bloklardadır.
    let mut odul: Vec<(u64, u64)> =
        y.c.notlar().iter().filter(|n| n.odul).map(|n| (n.yukseklik - k.olgunluk, n.tutar)).collect();
    for h in (uc + 1).saturating_sub(k.olgunluk).max(1)..=uc {
        if let Some(t) = izi(y, d, h).and_then(|b| b.odul) {
            odul.push((h, t));
        }
    }
    odul.sort_unstable();
    for &(h, tutar) in odul.iter().rev().take(azami) {
        let durum = if uc >= h + k.olgunluk { "hazir" } else { "olgunlasiyor" };
        v.push(Hareket {
            tutar,
            yukseklik: Some(h),
            zaman: zaman(h),
            onay: onay(h),
            ..bos(format!("odul-{h}"), "odul", durum)
        });
    }

    // Bloktaki gelenler.
    let mut gelen: Vec<_> = (y.c.notlar().iter().filter(|n| !n.odul && !n.kendi))
        .map(|n| (n.yukseklik, n.tutar, not_metni(&n.not_alani), ozet_bayt(&n.cm)))
        .collect();
    gelen.sort_by_key(|g| std::cmp::Reverse(g.0));
    for (h, tutar, not_metni, c) in gelen.into_iter().take(azami) {
        let (n, onerilen_onay) = (onay(h), y.c.onerilen_onay(tutar));
        let durum = if alarm.is_some_and(|a| h > a.catal) {
            "tehlikede"
        } else if n > k.geri_alma {
            "kesin"
        } else if n >= onerilen_onay {
            "guvenli"
        } else {
            "onaylaniyor"
        };
        let iz = izi(y, d, h).and_then(|b| b.izler.iter().find(|i| i.cm.iter().any(|x| ozet_bayt(x) == c)));
        v.push(Hareket {
            tutar,
            ucret: iz.map_or(0, |i| i.ucret),
            yukseklik: Some(h),
            zaman: zaman(h),
            onay: n,
            onerilen_onay,
            not_metni,
            id: iz.map(|i| hex(&i.kimlik())).unwrap_or_default(),
            ..bos(format!("gelen-{}", hex(&c)), "gelen", durum)
        });
    }
    // Havuzdakiler. Anahtar notun taahhüdüdür: bloğa girince aynı hareket olarak sürer.
    for (id, j, g) in y.bekleyen_gelenler(d) {
        let Some(i) = d.havuz.islem(&id) else { continue };
        v.push(Hareket {
            tutar: g.tutar,
            ucret: i.ucret,
            onerilen_onay: g.onerilen_onay,
            not_metni: not_metni(&g.not_alani),
            id: hex(&id),
            ..bos(format!("gelen-{}", hex(&ozet_bayt(&i.cm[j]))), "gelen", "bekliyor")
        });
    }
    // Zincir geri dönünce düşenler. Yeniden havuzdaysa orada görünür.
    for n in y.c.geri_alinanlar() {
        let anahtar = format!("gelen-{}", hex(&ozet_bayt(&n.cm)));
        if v.iter().all(|h| h.anahtar != anahtar) {
            v.push(Hareket { tutar: n.tutar, not_metni: not_metni(&n.not_alani), ..bos(anahtar, "gelen", "dustu") });
        }
    }

    // Gönderimler ve birleştirmeler.
    let giden: Vec<_> = (y.c.gonderimler().iter().rev().take(azami))
        .map(|g| {
            let nf = g.nf().map(|n| ozet_bayt(&n));
            (g.no, g.birlestirme, wh_cuzdan::adres::kodla(&g.alici), g.tutar, not_metni(&g.not_alani), nf, g.islem().ucret, g.islem().kimlik())
        })
        .collect();
    for (no, birlestirme, kim, tutar, not_metni, nf, ucret, yayindaki) in giden {
        let Some(s) = y.c.gonderim_durumu(&d.z, no) else { continue };
        let (durum, n) = match s {
            G::Bekliyor => ("bekliyor", 0),
            G::IptalBekliyor => ("iptal_bekliyor", 0),
            G::UcretArtti => ("ucret_artti", 0),
            G::KaynakYok => ("kaynak_yok", 0),
            G::Odendi { onay } if onay > k.geri_alma => ("kesin", onay),
            G::Odendi { onay } => ("odendi", onay),
            G::IptalEdildi { onay } => ("iptal", onay),
            G::BaskaYerdeHarcandi { onay } => ("baska", onay),
        };
        let h = (n > 0).then(|| uc + 1 - n);
        let iz = h.and_then(|h| izi(y, d, h)).and_then(|b| b.izler.iter().find(|i| i.nf.iter().any(|x| nf.contains(&ozet_bayt(x)))));
        v.push(Hareket {
            tutar,
            ucret: iz.map_or(ucret, |i| i.ucret),
            yukseklik: h,
            zaman: h.and_then(zaman),
            onay: n,
            not_metni,
            kim,
            no: Some(no),
            id: hex(&iz.map_or(yayindaki, |i| i.kimlik())),
            ..bos(format!("giden-{no}"), if birlestirme { "kendine" } else { "giden" }, durum)
        });
    }
    // Düşenler de üstte: kullanıcı görmeli.
    v.sort_by_key(|h| std::cmp::Reverse(h.yukseklik.unwrap_or(u64::MAX)));
    v
}

/// `h`: işlemin bulunduğu blok; kendi işlemlerimizde bilinmesi gerekmez. Yoksa havuza ve kendi gönderimlerimize bakılır (gizli yolda
/// olan kendi ödememiz havuzda görünmez).
pub fn islem_ayrinti(d: &Dugum, mut y: Option<&mut Yer>, id: &str, h: Option<u64>) -> Option<IslemTam> {
    let ben = izlerim(y.as_deref());
    let ayni = |i: &SakliIslem| hex(&i.iz.kimlik()) == id;
    let hareket = y.as_mut().and_then(|y| hareketler(y, d, 1000).into_iter().find(|x| x.id == id));
    let h = h.or(hareket.as_ref().and_then(|x| x.yukseklik));
    let blokta = h.and_then(|h| {
        let b = oku(d, h)?;
        let z = b.baslik.zaman;
        b.islemler.into_iter().find(ayni).map(|i| (i, h, z))
    });
    let (i, yer) = match blokta {
        Some((i, h, z)) => (i, Some((h, z))),
        None => {
            let kendi = |y: &Yer| y.c.gonderimler().iter().map(|g| SakliIslem::from(g.islem())).find(ayni);
            let i = d.havuz.islemler().find(|i| hex(&i.kimlik()) == id).map(SakliIslem::from);
            (i.or_else(|| y.as_deref().and_then(kendi))?, None)
        }
    };
    Some(IslemTam {
        id: id.into(),
        yukseklik: yer.map(|y| y.0),
        zaman: yer.map(|y| y.1),
        onay: yer.map_or(0, |y| (d.z.yukseklik() + 1).saturating_sub(y.0)),
        genel: islem_ozeti(&i, &ben),
        hareket,
    })
}
