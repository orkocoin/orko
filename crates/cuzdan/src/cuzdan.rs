//! Cüzdan: blokları tarayıp kendi notlarını bulur, bakiyeyi tutar, işlem kurar.
//!
//! Tarama düğümün yaptığını aynen izler: her blokta önce olgunlaşan ödül ağaca girer, sonra
//! işlemlerin taahhütleri sırayla. Böylece cüzdan her notunun ağaçtaki yerini bilir.
//! Zincir geri dönerse cüzdan da son ortak bloğa geri sarılır.

use std::collections::{HashMap, VecDeque};

use rand::RngExt;
use wh_kanit::agac::DERINLIK;
use wh_kanit::ozet::{
    alim_sarti, cm, iade_sarti, kilitli_sahip, kosul_dali, not_ic, ozet_bayt, ozet_coz, ozet_turet, Ozet, Rcm, OZET_BAYT,
    RCM_N, SIFIR,
};
use wh_kanit::{odul_notu, Cikti, Girdi, KosulTanik, Tanik};
use wh_temel::kod::{KodHatasi, Okuyucu, Yazici};
use wh_temel::Kimlik;
use wh_zincir::ekonomi::blok_odulu;
use wh_zincir::is::IsKaniti;
use wh_zincir::kazici::{damga_kaz, damga_tutar};
use wh_zincir::tipler::{takas_kilidi, AnahtarPaketi, Islem, Kayit, Kosul, SakliBlok};
use wh_zincir::{genesis, Kurallar, Zincir};

use crate::anahtar::{Anahtarlar, Tohum};
use crate::gonderim::{self, Durum as GDurum, Gonderim, NfK, Varis, AZAMI_UCRET_KATI, YENIDEN_YAYIN};
use crate::takas::{self, Kilit, KILIT_METNI};
use crate::zarf::{self, NotBilgisi, NOT_ALANI};
use crate::{adres, Hata};

const TARAMA_SIHIR: &[u8; 5] = b"WH3S\x02";

const KAYIT_SIHIR: &[u8; 5] = b"WH3K\x01";

/// İade yüksekliği en çok bu kadar blok ileride olabilir (~2 hafta).
const AZAMI_KILIT_SURESI: u64 = 40_320;

/// Bu kadar onaylı not doğal çatallardan pratikte etkilenmez.
const OTURMUS: u64 = 10;

/// Cüzdanın bir notu.
#[derive(Clone, Debug, PartialEq)]
pub struct Not {
    pub tutar: u64,
    pub rho: Ozet,
    pub rcm: Rcm,
    pub konum: u32,
    pub cm: Ozet,
    pub nf: Ozet,
    /// Ağaca girdiği blok.
    pub yukseklik: u64,
    pub odul: bool,
    pub not_alani: [u8; NOT_ALANI],
    /// Harcandığı blok.
    pub harcandi: Option<u64>,
    /// Kendi gönderimimizin çıktısı (para üstü, birleştirme, iptal).
    pub kendi: bool,
}

/// Gelen bir ödemeye ne kadar güvenilebilir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Guven {
    /// Blokta, ama güçlü bir rakip zincir bu ödemeden önce ayrılmış: geri alınabilir.
    /// Onay sayısı ne olursa olsun mal teslim edilmemeli.
    Tehlikede,
    /// Henüz blokta değil: gönderen vazgeçebilir. Mal teslim edilmemeli.
    Bekliyor,
    /// Blokta ama tutara göre yeterli onay yok.
    Onaylaniyor,
    /// Bu tutar için önerilen onay tamam.
    Guvenli,
    /// Geri alma sınırını geçti: bu düğüm artık geri almaz.
    Kesin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gelen {
    pub tutar: u64,
    pub not_alani: [u8; NOT_ALANI],
    pub onay: u64,
    pub onerilen_onay: u64,
    pub guven: Guven,
}

#[derive(Clone, Debug, PartialEq)]
struct BekleyenOdul {
    tutar: u64,
    rho: Ozet,
    rcm: Rcm,
    cm: Ozet,
}

/// Taramanın bir bloktan sonraki hâli. Geri sarmak için son birkaç tanesi saklanır.
#[derive(Clone, Debug, PartialEq)]
struct Tarama {
    yukseklik: u64,
    blok: Kimlik,
    /// Ağaçtaki bir sonraki yaprağın yeri.
    konum: u64,
    dagitilan: u64,
    /// Her bloğun ödülü (bizimse bilgisiyle), olgunlaşınca ağaca girer.
    kuyruk: VecDeque<(u64, Option<BekleyenOdul>)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bakiye {
    pub harcanabilir: u64,
    /// Kazılmış ama henüz olgunlaşmamış ödüller.
    pub olgunlasmamis: u64,
    /// Gönderilmiş, zincire girmeyi bekleyen notlar.
    pub gonderimde: u64,
    /// Henüz çözülmemiş takas kilitlerindeki para (alıcı ya da iade eden olarak).
    pub takasta: u64,
}

/// Gönderim defterinin bir andaki hâli (`defter_ani`).
pub struct DefterAni(Vec<Gonderim>);

/// Adres kaydı için yapılacak küçük iş. Zincirden ayrı bir iş parçacığında kazılabilir:
/// uzun sürebilir ve düğümü bekletmemeli.
pub struct KayitIsi {
    paket: AnahtarPaketi,
    parmak: Kimlik,
    capa: Kimlik,
    anahtar: Kimlik,
    damga: u64,
}

impl KayitIsi {
    pub fn kaz(self, pow: &dyn IsKaniti) -> Kayit {
        let nonce = damga_kaz(pow, &self.anahtar, &self.parmak, &self.capa, self.damga);
        self.bitir(nonce)
    }

    /// Bu nonce tutuyor mu. İşi parçacıklara bölmek ve yarıda kesebilmek için.
    pub fn dene(&self, pow: &dyn IsKaniti, nonce: u64) -> bool {
        damga_tutar(pow, &self.anahtar, &self.parmak, &self.capa, self.damga, nonce)
    }

    pub fn bitir(self, nonce: u64) -> Kayit {
        Kayit { paket: self.paket, capa: self.capa, nonce }
    }
}

pub struct Cuzdan {
    pub a: Anahtarlar,
    k: Kurallar,
    notlar: Vec<Not>,
    nf: HashMap<[u8; OZET_BAYT], usize>,
    tarama: Tarama,
    gecmis: VecDeque<Tarama>,
    gonderimler: Vec<Gonderim>,
    /// Zincir geri dönünce düşen ve henüz geri gelmeyen dış ödemeler (uyarı için).
    geri_alinan: Vec<Not>,
    /// Taraf olduğumuz takas kilitleri.
    kilitler: Vec<Kilit>,
    /// Bilinen sırlar (kilit görülmeden önce verilmiş olabilir).
    sirlar: Vec<[u8; 32]>,
    /// Kilit çözen (alım ya da iade) işlemler: kilidin nf'si → (işlem, son yayın yüksekliği).
    kilit_islem: HashMap<[u8; OZET_BAYT], (Islem, u64)>,
}

fn oz_oku(o: &mut Okuyucu) -> Result<Ozet, KodHatasi> {
    ozet_coz(&o.dizi::<OZET_BAYT>()?).ok_or(KodHatasi::KanonikDegil)
}

/// `rcm` özetten kısadır; sıfırla doldurulup özet gibi yazılır.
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

fn mantik(o: &mut Okuyucu) -> Result<bool, KodHatasi> {
    match o.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(KodHatasi::KanonikDegil),
    }
}

impl Not {
    fn yaz(&self, y: &mut Yazici) {
        y.u64(self.tutar).bayt(&ozet_bayt(&self.rho)).bayt(&rcm_bayt(&self.rcm)).u32(self.konum);
        y.bayt(&ozet_bayt(&self.cm)).bayt(&ozet_bayt(&self.nf)).u64(self.yukseklik).u8(self.odul as u8);
        // Harcanmadıysa 0: başlangıç bloğunda harcama olamaz.
        y.bayt(&self.not_alani).u64(self.harcandi.unwrap_or(0)).u8(self.kendi as u8);
    }

    fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        Ok(Self {
            tutar: o.u64()?,
            rho: oz_oku(o)?,
            rcm: rcm_oku(o)?,
            konum: o.u32()?,
            cm: oz_oku(o)?,
            nf: oz_oku(o)?,
            yukseklik: o.u64()?,
            odul: mantik(o)?,
            not_alani: o.dizi()?,
            harcandi: Some(o.u64()?).filter(|h| *h != 0),
            kendi: mantik(o)?,
        })
    }
}

impl Tarama {
    fn yaz(&self, y: &mut Yazici) {
        y.u64(self.yukseklik).bayt(&self.blok).u64(self.konum).u64(self.dagitilan).u32(self.kuyruk.len() as u32);
        for (h, o) in &self.kuyruk {
            y.u64(*h).u8(o.is_some() as u8);
            if let Some(o) = o {
                y.u64(o.tutar).bayt(&ozet_bayt(&o.rho)).bayt(&rcm_bayt(&o.rcm)).bayt(&ozet_bayt(&o.cm));
            }
        }
    }

    fn oku(o: &mut Okuyucu) -> Result<Self, KodHatasi> {
        let (yukseklik, blok, konum, dagitilan) = (o.u64()?, o.dizi()?, o.u64()?, o.u64()?);
        let n = o.u32()?;
        let kuyruk = (0..n)
            .map(|_| {
                let h = o.u64()?;
                let odul = if mantik(o)? {
                    Some(BekleyenOdul { tutar: o.u64()?, rho: oz_oku(o)?, rcm: rcm_oku(o)?, cm: oz_oku(o)? })
                } else {
                    None
                };
                Ok((h, odul))
            })
            .collect::<Result<_, KodHatasi>>()?;
        Ok(Self { yukseklik, blok, konum, dagitilan, kuyruk })
    }
}

fn rastgele_ozet() -> Ozet {
    let mut b = [0u8; 32];
    rand::rng().fill(&mut b);
    ozet_turet("wh3/cuzdan-rastgele", &b)
}

fn rastgele_rcm() -> Rcm {
    rastgele_ozet()[..RCM_N].try_into().unwrap()
}

impl Cuzdan {
    pub fn new(t: &Tohum, k: Kurallar) -> Self {
        let g = genesis(&k);
        let tarama = Tarama { yukseklik: 0, blok: g.kimlik(), konum: 0, dagitilan: 0, kuyruk: VecDeque::new() };
        Self {
            a: Anahtarlar::turet(t, 0),
            k,
            notlar: vec![],
            nf: HashMap::new(),
            gecmis: VecDeque::from([tarama.clone()]),
            gonderimler: vec![],
            geri_alinan: vec![],
            kilitler: vec![],
            sirlar: vec![],
            kilit_islem: HashMap::new(),
            tarama,
        }
    }

    pub fn adres(&self) -> String {
        adres::kodla(&self.a.parmak)
    }

    pub fn yukseklik(&self) -> u64 {
        self.tarama.yukseklik
    }

    pub fn notlar(&self) -> &[Not] {
        &self.notlar
    }

    /// Kazım için: `onceki` bloğunun çocuğunda bizim ödül notumuzun iç özeti.
    pub fn odul_ic(&self, onceki: &Kimlik) -> Ozet {
        not_ic(&self.a.apk, &odul_notu(onceki).rho)
    }

    pub fn bakiye(&self) -> Bakiye {
        let mut b = Bakiye::default();
        for n in self.notlar.iter().filter(|n| n.harcandi.is_none()) {
            if self.kilitli(n) {
                b.gonderimde += n.tutar;
            } else {
                b.harcanabilir += n.tutar;
            }
        }
        b.takasta = self.kilitler.iter().filter(|k| k.harcandi.is_none()).map(|k| k.tutar).sum();
        b.olgunlasmamis = self.tarama.kuyruk.iter().filter_map(|(_, o)| o.as_ref()).map(|o| o.tutar).sum();
        b
    }

    fn not_ekle(&mut self, n: Not) {
        let a = ozet_bayt(&n.nf);
        self.geri_alinan.retain(|g| ozet_bayt(&g.nf) != a);
        self.nf.insert(a, self.notlar.len());
        self.notlar.push(n);
    }

    /// Ana zincirdeki bir sonraki bloğu işler.
    pub fn blok_isle(&mut self, blok: &SakliBlok) -> Result<(), Hata> {
        if blok.baslik.onceki != self.tarama.blok {
            return Err(Hata::SirasizBlok);
        }
        if blok.islemler.iter().any(|i| i.zarflar.is_none()) {
            return Err(Hata::ZarfBudanmis);
        }
        let h = self.tarama.yukseklik + 1;
        // 1. Olgunlaşan ödül ağaca girer.
        if let Some(&(oh, _)) = self.tarama.kuyruk.front() {
            if oh + self.k.olgunluk <= h {
                let (_, o) = self.tarama.kuyruk.pop_front().unwrap();
                let konum = self.tarama.konum as u32;
                self.tarama.konum += 1;
                if let Some(o) = o {
                    let nf = wh_kanit::ozet::nf(&self.a.nk, &o.rho);
                    self.not_ekle(Not {
                        tutar: o.tutar,
                        rho: o.rho,
                        rcm: o.rcm,
                        konum,
                        cm: o.cm,
                        nf,
                        yukseklik: h,
                        odul: true,
                        not_alani: [0; NOT_ALANI],
                        harcandi: None,
                        kendi: false,
                    });
                }
            }
        }
        // 2. İşlemler.
        let mut ucretler = 0u64;
        for si in &blok.islemler {
            let i = &si.iz;
            let zarflar = si.zarflar.as_ref().expect("denetlendi");
            ucretler = ucretler.saturating_add(i.ucret);
            let kendi = self.kendi_islemi(&i.nf);
            for g in self.gonderimler.iter_mut() {
                g.zincire_girdi(h, &i.nf, &i.cm);
            }
            for (j, z) in zarflar.iter().enumerate() {
                let konum = self.tarama.konum as u32;
                self.tarama.konum += 1;
                if let Some(nb) = zarf::ac(&self.a, z) {
                    if let Some(k) = takas::alici_kilidi(&self.a.apk, &nb, i.nf[j], i.cm[j], konum, h) {
                        self.kilit_ekle(k);
                    }
                    if j == 1 {
                        if let Some(k) = takas::iade_kilidi(&self.a.apk, &nb, i.nf[0], i.cm[0], konum - 1, h) {
                            self.kilit_ekle(k);
                        }
                    }
                    let rho = i.nf[j];
                    let c = cm(&not_ic(&self.a.apk, &rho), nb.tutar, &nb.rcm);
                    // Zarf taahhütle tutmuyorsa (bozuk ya da kandırma) not sayılmaz.
                    if c == i.cm[j] && nb.tutar > 0 {
                        let nf = wh_kanit::ozet::nf(&self.a.nk, &rho);
                        self.not_ekle(Not {
                            tutar: nb.tutar,
                            rho,
                            rcm: nb.rcm,
                            konum,
                            cm: c,
                            nf,
                            yukseklik: h,
                            odul: false,
                            not_alani: nb.not_alani,
                            harcandi: None,
                            kendi,
                        });
                    }
                }
            }
            for (j, n) in i.nf.iter().enumerate() {
                if let Some(&ix) = self.nf.get(&ozet_bayt(n)) {
                    self.notlar[ix].harcandi = Some(h);
                }
                for k in self.kilitler.iter_mut().filter(|k| k.nf == *n) {
                    k.harcandi = Some(h);
                    if let Some(Kosul::Alim { sir }) = i.kosul[j] {
                        k.sir = Some(sir);
                    }
                }
            }
        }
        // 3. Bu bloğun ödülü: bizimse kuyrukta bilgisiyle bekler.
        let odul = blok_odulu(&self.k, self.tarama.dagitilan);
        let bizim = (blok.odul_ic == self.odul_ic(&blok.baslik.onceki)).then(|| {
            let on = odul_notu(&blok.baslik.onceki);
            let tutar = odul + ucretler;
            BekleyenOdul { tutar, rho: on.rho, rcm: on.rcm, cm: cm(&blok.odul_ic, tutar, &on.rcm) }
        });
        self.tarama.kuyruk.push_back((h, bizim));
        self.tarama.dagitilan = self.tarama.dagitilan.saturating_add(odul);
        self.tarama.yukseklik = h;
        self.tarama.blok = blok.kimlik();
        self.gecmis.push_back(self.tarama.clone());
        while self.gecmis.len() as u64 > self.k.geri_alma + 2 {
            self.gecmis.pop_front();
        }
        Ok(())
    }

    /// `h` yüksekliğine geri sarar (zincir geri döndü).
    fn geri_sar(&mut self, h: u64) -> Result<(), Hata> {
        while self.gecmis.back().map(|t| t.yukseklik) > Some(h) {
            self.gecmis.pop_back();
        }
        let t = self.gecmis.back().filter(|t| t.yukseklik == h).ok_or(Hata::DerinGeriDonus)?.clone();
        self.tarama = t;
        let (kalan, dusen): (Vec<Not>, Vec<Not>) = self.notlar.drain(..).partition(|n| n.yukseklik <= h);
        self.notlar = kalan;
        self.geri_alinan.extend(dusen.into_iter().filter(|n| !n.odul && !n.kendi));
        for g in self.gonderimler.iter_mut() {
            if g.sonuc.is_some_and(|(x, _)| x > h) {
                g.sonuc = None;
                g.son_yayin = 0;
            }
        }
        for n in self.notlar.iter_mut() {
            if n.harcandi.is_some_and(|x| x > h) {
                n.harcandi = None;
            }
        }
        self.nf = self.notlar.iter().enumerate().map(|(i, n)| (ozet_bayt(&n.nf), i)).collect();
        self.kilitler.retain(|k| k.yukseklik <= h);
        for k in self.kilitler.iter_mut() {
            if k.harcandi.is_some_and(|x| x > h) {
                k.harcandi = None;
            }
        }
        self.kilit_islem.clear();
        Ok(())
    }

    /// Cüzdanı düğümün ana zinciriyle eşitler (bloklar bellekte olmalı).
    pub fn esitle(&mut self, z: &Zincir) -> Result<(), Hata> {
        self.esitle_kaynakla(z, &|_| None)
    }

    /// Eşitler; bellekte olmayan eski bloklar `kaynak`tan (disk) okunur.
    /// Zincir geri döndüyse önce geri sarar.
    pub fn esitle_kaynakla(&mut self, z: &Zincir, kaynak: &dyn Fn(u64) -> Option<SakliBlok>) -> Result<(), Hata> {
        self.esitle_parca(z, kaynak, u64::MAX).map(|_| ())
    }

    /// En çok `azami` blok işler (uzun taramada düğüm beklemesin). Uca vardıysa `true`.
    pub fn esitle_parca(&mut self, z: &Zincir, kaynak: &dyn Fn(u64) -> Option<SakliBlok>, azami: u64) -> Result<bool, Hata> {
        if z.ana_kimlik(self.tarama.yukseklik) != Some(self.tarama.blok) {
            let ortak = self
                .gecmis
                .iter()
                .rev()
                .find(|t| z.ana_kimlik(t.yukseklik) == Some(t.blok))
                .map(|t| t.yukseklik)
                .ok_or(Hata::DerinGeriDonus)?;
            self.geri_sar(ortak)?;
        }
        for h in self.tarama.yukseklik + 1..=z.yukseklik().min(self.tarama.yukseklik.saturating_add(azami)) {
            let id = z.ana_kimlik(h).expect("ana zincir");
            let b = match z.blok(&id) {
                Some(b) => SakliBlok::from(b),
                None => kaynak(h).filter(|b| b.kimlik() == id).ok_or(Hata::BlokYok)?,
            };
            self.blok_isle(&b)?;
        }
        Ok(self.tarama.yukseklik == z.yukseklik())
    }

    /// Taramayı sıfırlar: cüzdan zinciri baştan okur. Gönderim defteri (kilitler) korunur.
    pub fn bastan(&mut self) {
        let g = genesis(&self.k);
        self.tarama = Tarama { yukseklik: 0, blok: g.kimlik(), konum: 0, dagitilan: 0, kuyruk: VecDeque::new() };
        self.gecmis = VecDeque::from([self.tarama.clone()]);
        self.notlar.clear();
        self.nf.clear();
        self.geri_alinan.clear();
        for g in self.gonderimler.iter_mut() {
            g.sonuc = None;
            g.son_yayin = 0;
        }
    }

    /// Adres kaydı (bir kez). Zincirde zaten varsa `None`.
    pub fn kayit(&self, z: &Zincir) -> Option<Kayit> {
        Some(self.kayit_isi(z)?.kaz(z.pow()))
    }

    /// Adres kaydının kazılacak işi. Zincirde zaten varsa `None`.
    pub fn kayit_isi(&self, z: &Zincir) -> Option<KayitIsi> {
        if z.durum().kayitli(&self.a.parmak).is_some() {
            return None;
        }
        let capa = z.uc();
        let anahtar = z.capa_anahtari(&capa)?;
        Some(KayitIsi { paket: self.a.paket.clone(), parmak: self.a.parmak, capa, anahtar, damga: z.durum().eko.damga })
    }

    fn harcanabilir(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.notlar.len())
            .filter(|&i| self.notlar[i].harcandi.is_none() && !self.kilitli(&self.notlar[i]))
            .collect();
        v.sort_by_key(|&i| std::cmp::Reverse(self.notlar[i].tutar));
        v
    }

    /// En çok iki not seç. Önce oturmuş (≥10 onaylı) notlarla dener: taze notla yapılan
    /// ödeme, küçük bir çatalda yeniden kurulmak zorunda kalır.
    fn not_sec(&self, gereken: u64) -> Result<Vec<usize>, Hata> {
        let v = self.harcanabilir();
        let oturmus = v.iter().copied().filter(|&i| self.onay(self.notlar[i].yukseklik) >= OTURMUS).collect();
        Self::not_sec_ic(&self.notlar, oturmus, gereken).or_else(|_| Self::not_sec_ic(&self.notlar, v, gereken))
    }

    /// Tek başına yetenlerin en küçüğü, yoksa en büyük iki not.
    fn not_sec_ic(notlar: &[Not], v: Vec<usize>, gereken: u64) -> Result<Vec<usize>, Hata> {
        if let Some(&i) = v.iter().rev().find(|&&i| notlar[i].tutar >= gereken) {
            return Ok(vec![i]);
        }
        let toplam: u64 = v.iter().map(|&i| notlar[i].tutar).sum();
        if toplam < gereken {
            return Err(Hata::Yetersiz { gereken, var: toplam });
        }
        if v.len() >= 2 && notlar[v[0]].tutar + notlar[v[1]].tutar >= gereken {
            return Ok(vec![v[0], v[1]]);
        }
        Err(Hata::BirlestirmeGerekli)
    }

    fn girdi(&self, z: &Zincir, i: usize) -> Result<Girdi, Hata> {
        let n = &self.notlar[i];
        let agac = &z.durum().agac;
        if agac.yaprak(n.konum) != Some(n.cm) {
            return Err(Hata::EsitlenmemisCuzdan);
        }
        Ok(Girdi {
            sk: self.a.sk,
            tutar: n.tutar,
            rho: n.rho,
            rcm: n.rcm,
            konum: n.konum,
            yol: agac.yol(n.konum).expect("yaprak var"),
            bos: false,
            kosul: None,
        })
    }

    fn bos_girdi((sk, rho): (Ozet, Ozet)) -> Girdi {
        Girdi { sk, tutar: 0, rho, rcm: rastgele_rcm(), konum: 0, yol: [SIFIR; DERINLIK], bos: true, kosul: None }
    }

    /// Ağ bölünmüşken yeni ödeme kurulmaz. Var olanların bakımı ve iptali sürer (aynı notlar).
    fn bolunme_denetle(z: &Zincir) -> Result<(), Hata> {
        if z.catal_alarmi().is_some_and(|a| a.derin) { Err(Hata::AgBolunmus) } else { Ok(()) }
    }

    /// Cüzdan düğümün ucuyla aynı yerde mi.
    fn esit_mi(&self, z: &Zincir) -> Result<(), Hata> {
        if self.tarama.yukseklik != z.yukseklik() || z.uc() != self.tarama.blok {
            return Err(Hata::EsitlenmemisCuzdan);
        }
        Ok(())
    }

    /// Kanıtlı işlemi kurar. Durumu değiştirmez.
    fn islem_kur(
        &self,
        z: &Zincir,
        secilen: &[usize],
        bos: (Ozet, Ozet),
        cikti0: (Ozet, &AnahtarPaketi, u64, [u8; NOT_ALANI]),
        ucret: u64,
    ) -> Result<Islem, Hata> {
        self.esit_mi(z)?;
        let mut girdiler = vec![];
        for &i in secilen {
            girdiler.push(self.girdi(z, i)?);
        }
        while girdiler.len() < 2 {
            girdiler.push(Self::bos_girdi(bos));
        }
        let toplam: u64 = girdiler.iter().map(|g| g.tutar).sum();
        let (mut apk0, paket0, tutar0, alan0) = cikti0;
        let gereken = tutar0.checked_add(ucret).ok_or(Hata::TutarSifir)?;
        let ustu = toplam.checked_sub(gereken).ok_or(Hata::Yetersiz { gereken, var: toplam })?;
        let (rcm0, rcm1) = (rastgele_rcm(), rastgele_rcm());
        // Takas kilidi: çıktı alıcıya değil koşula ait; para üstüne kilidin kaydı yazılır.
        let mut alan1 = [0; NOT_ALANI];
        if let Some((iade_eden, kilit, ih, _)) = takas::alici_alani_coz(&alan0) {
            if iade_eden != self.a.apk {
                return Err(Hata::PaketBozuk);
            }
            alan1 = takas::iade_alani(&apk0, &kilit, ih, tutar0, &rcm0);
            apk0 = kilitli_sahip(&apk0, &self.a.apk, &kilit, ih);
        }
        let zarflar = [
            zarf::kapat(paket0, &NotBilgisi { tutar: tutar0, rcm: rcm0, not_alani: alan0 })?,
            zarf::kapat(&self.a.paket, &NotBilgisi { tutar: ustu, rcm: rcm1, not_alani: alan1 })?,
        ];
        let t = Tanik {
            girdiler: [girdiler[0].clone(), girdiler[1].clone()],
            ciktilar: [Cikti { apk: apk0, tutar: tutar0, rcm: rcm0 }, Cikti { apk: self.a.apk, tutar: ustu, rcm: rcm1 }],
            ucret,
            kok: z.durum().agac.kok(),
            islem: Islem::baglam(&self.k.ag_kimligi, &zarflar),
        };
        let a = t.acik();
        let kanit = z.kanitci().kanitla(&t).map_err(Hata::Kanit)?;
        Ok(Islem { kok: a.kok, nf: a.nf, cm: a.cm, ucret, kosul: [None, None], zarflar, kanit })
    }

    /// Alıcının paketini kayıttan bulur; adresin parmak iziyle tutmayan paket kullanılmaz.
    fn alici_paketi(z: &Zincir, parmak: &Kimlik) -> Result<(Ozet, AnahtarPaketi), Hata> {
        let paket = z.durum().kayitli(parmak).ok_or(Hata::AdresKayitsiz)?.clone();
        if paket.parmak_izi() != *parmak || !paket.gecerli() {
            return Err(Hata::PaketBozuk);
        }
        Ok((paket.apk().ok_or(Hata::PaketBozuk)?, paket))
    }

    /// Yeni gönderimi deftere yazar.
    #[allow(clippy::too_many_arguments)]
    fn deftere(&mut self, secilen: &[usize], bos: (Ozet, Ozet), i: &Islem, birlestirme: bool, alici: Kimlik, tutar: u64, not_alani: [u8; NOT_ALANI]) {
        self.gonderimler.push(Gonderim {
            no: self.gonderimler.last().map_or(1, |g| g.no + 1),
            birlestirme,
            alici,
            tutar,
            not_alani,
            ilk_ucret: i.ucret,
            iptal_istendi: false,
            girdi: secilen.iter().map(|&x| ozet_bayt(&self.notlar[x].nf)).collect(),
            bos,
            surumler: vec![(i.cm, false)],
            guncel: i.clone(),
            guncel_iptal: false,
            son_yayin: self.tarama.yukseklik,
            sonuc: None,
        });
    }

    /// `adres`e `tutar` gönderen işlemi kurar ve gönderim defterine yazar. `not_metni`
    /// alıcının göreceği kısa not (en çok 128 bayt).
    ///
    /// Uygulama işlemi yayınlamadan **önce** `defter_kaydet` çıktısını diske yazmalıdır.
    pub fn gonder(&mut self, z: &Zincir, adres_metni: &str, tutar: u64, not_metni: &str) -> Result<Islem, Hata> {
        Self::bolunme_denetle(z)?;
        if tutar == 0 {
            return Err(Hata::TutarSifir);
        }
        let parmak = adres::coz(adres_metni)?;
        let (apk, paket) = Self::alici_paketi(z, &parmak)?;
        let nb = not_metni.as_bytes();
        if nb.len() > NOT_ALANI {
            return Err(Hata::NotUzun);
        }
        let mut alan = [0u8; NOT_ALANI];
        alan[..nb.len()].copy_from_slice(nb);
        let ucret = z.durum().eko.ucret;
        let secilen = self.not_sec(tutar.checked_add(ucret).ok_or(Hata::TutarSifir)?)?;
        let bos = (rastgele_ozet(), rastgele_ozet());
        let i = self.islem_kur(z, &secilen, bos, (apk, &paket, tutar, alan), ucret)?;
        self.deftere(&secilen, bos, &i, false, parmak, tutar, alan);
        Ok(i)
    }

    /// Bütün seçilen notları (ücret düşülmüş) tek notla kendine yollayan işlem.
    fn kendine(&self, z: &Zincir, secilen: &[usize], bos: (Ozet, Ozet), ucret: u64) -> Result<Islem, Hata> {
        let toplam: u64 = secilen.iter().map(|&i| self.notlar[i].tutar).sum();
        if toplam <= ucret {
            return Err(Hata::Yetersiz { gereken: ucret.saturating_add(1), var: toplam });
        }
        self.islem_kur(z, secilen, bos, (self.a.apk, &self.a.paket, toplam - ucret, [0; NOT_ALANI]), ucret)
    }

    /// En küçük iki notu tek nota birleştirir (kendine gönderir). Çok sayıda küçük not
    /// biriktiğinde büyük bir ödeme için gerekir.
    pub fn birlestir(&mut self, z: &Zincir) -> Result<Islem, Hata> {
        Self::bolunme_denetle(z)?;
        let v = self.harcanabilir();
        if v.len() < 2 {
            return Err(Hata::BirlestirmeGerekli);
        }
        let secilen = [v[v.len() - 1], v[v.len() - 2]];
        let ucret = z.durum().eko.ucret;
        let bos = (rastgele_ozet(), rastgele_ozet());
        let i = self.kendine(z, &secilen, bos, ucret)?;
        let tutar = secilen.iter().map(|&x| self.notlar[x].tutar).sum::<u64>() - ucret;
        let parmak = self.a.parmak;
        self.deftere(&secilen, bos, &i, true, parmak, tutar, [0; NOT_ALANI]);
        Ok(i)
    }

    /// `gereken`i (ücret dahil) karşılayan en az sayıda büyük not. İkiden fazlaysa önce
    /// birleştirmek gerekir; her birleştirmenin ücreti de hesaba katılır.
    fn hedef_notlar(&self, gereken: u64, ucret: u64) -> Result<Vec<usize>, Hata> {
        let v = self.harcanabilir();
        let mut toplam = 0u64;
        for (i, &n) in v.iter().enumerate() {
            toplam += self.notlar[n].tutar;
            let birlestirme = (i as u64 + 1).saturating_sub(2).saturating_mul(ucret);
            if toplam >= gereken.saturating_add(birlestirme) {
                return Ok(v[..=i].to_vec());
            }
        }
        Err(Hata::Yetersiz { gereken, var: toplam })
    }

    /// `tutar`ı ödeyebilmek için kaç not gerekir (2 ve altı: birleştirme gerekmez).
    pub fn gereken_not(&self, tutar: u64, ucret: u64) -> Result<usize, Hata> {
        self.hedef_notlar(tutar.checked_add(ucret).ok_or(Hata::TutarSifir)?, ucret).map(|v| v.len())
    }

    /// `tutar`lık bir ödemenin yolunu açan birleştirmeler: yalnız gereken notları, gerektiği
    /// kadar birleştirir. En çok `azami` işlem kurar; sonrası için zincire girmeleri beklenir.
    pub fn birlestir_hedefli(&mut self, z: &Zincir, tutar: u64, azami: usize) -> Result<Vec<Islem>, Hata> {
        Self::bolunme_denetle(z)?;
        let ucret = z.durum().eko.ucret;
        let v = self.hedef_notlar(tutar.checked_add(ucret).ok_or(Hata::TutarSifir)?, ucret)?;
        let n = (v.len() / 2).min(v.len().saturating_sub(2)).min(azami);
        let mut cikti = vec![];
        for cift in v.rchunks_exact(2).take(n) {
            let bos = (rastgele_ozet(), rastgele_ozet());
            let i = self.kendine(z, cift, bos, ucret)?;
            let toplam = cift.iter().map(|&x| self.notlar[x].tutar).sum::<u64>() - ucret;
            let parmak = self.a.parmak;
            self.deftere(cift, bos, &i, true, parmak, toplam, [0; NOT_ALANI]);
            cikti.push(i);
        }
        Ok(cikti)
    }

    /// Bir ödemeye ayrılabilecek en büyük toplam (kendi ücreti dahil): birleştirme
    /// ücretleri düşülmüş; ve hiç birleştirmeden.
    pub fn azami_gonderim(&self, ucret: u64) -> (u64, u64) {
        let (mut toplam, mut azami, mut birlesmeden) = (0u64, 0u64, 0u64);
        for (i, n) in self.harcanabilir().into_iter().enumerate() {
            toplam += self.notlar[n].tutar;
            azami = azami.max(toplam.saturating_sub((i as u64 + 1).saturating_sub(2).saturating_mul(ucret)));
            if i < 2 {
                birlesmeden = toplam;
            }
        }
        (azami, birlesmeden)
    }

    // ------------------------------------------------------------------ takas kilitleri

    fn kilit_ekle(&mut self, mut k: Kilit) {
        if self.kilitler.iter().any(|x| x.nf == k.nf) {
            return;
        }
        if k.alici {
            k.sir = self.sirlar.iter().copied().find(|s| takas_kilidi(s) == k.kilit);
        }
        self.kilitler.push(k);
    }

    pub fn kilitler(&self) -> &[Kilit] {
        &self.kilitler
    }

    /// Takasların Bitcoin anahtarları ve sırları bundan türetilir (tohuma bağlı, gizli).
    pub fn takas_tohumu(&self) -> [u8; 32] {
        wh_temel::kimlik("wh3/takas-tohum", &ozet_bayt(&self.a.sk))
    }

    pub fn ag_kimligi(&self) -> [u8; 4] {
        self.k.ag_kimligi
    }

    /// Cüzdana özel şifreli kayıt (ör. takas listesi).
    pub fn kayit_sifrele(&self, alan: &str, b: &[u8]) -> Result<Vec<u8>, Hata> {
        gonderim::sifrele(&self.a, alan, KAYIT_SIHIR, b)
    }

    pub fn kayit_coz(&self, alan: &str, b: &[u8]) -> Result<Vec<u8>, Hata> {
        gonderim::coz(&self.a, alan, KAYIT_SIHIR, b)
    }

    /// `adres`e `tutar`ı takas kilidiyle gönderir: alıcı `sha256(sır) = kilit` olan sırrı
    /// göstererek alır; göstermezse `iade_yuksekligi`nden itibaren para bize döner (bakım
    /// iadeyi kendisi kurar). Defterde normal bir gönderim gibi durur (yeniden yayın, iptal).
    pub fn kilitle(
        &mut self,
        z: &Zincir,
        adres_metni: &str,
        tutar: u64,
        kilit: [u8; 32],
        iade_yuksekligi: u64,
        metin: &str,
    ) -> Result<Islem, Hata> {
        Self::bolunme_denetle(z)?;
        let ucret = z.durum().eko.ucret;
        if tutar <= ucret {
            return Err(Hata::Yetersiz { gereken: ucret.saturating_add(1), var: tutar });
        }
        let h = z.yukseklik();
        if iade_yuksekligi <= h + 1 || iade_yuksekligi > h + AZAMI_KILIT_SURESI {
            return Err(Hata::IadeGecersiz);
        }
        if metin.len() > KILIT_METNI {
            return Err(Hata::NotUzun);
        }
        let parmak = adres::coz(adres_metni)?;
        let (apk, paket) = Self::alici_paketi(z, &parmak)?;
        let alan = takas::alici_alani(&self.a.apk, &kilit, iade_yuksekligi, metin.as_bytes());
        let secilen = self.not_sec(tutar.checked_add(ucret).ok_or(Hata::TutarSifir)?)?;
        let bos = (rastgele_ozet(), rastgele_ozet());
        let i = self.islem_kur(z, &secilen, bos, (apk, &paket, tutar, alan), ucret)?;
        self.deftere(&secilen, bos, &i, false, parmak, tutar, alan);
        Ok(i)
    }

    /// Bir kilidin sırrını verir (ör. Bitcoin zincirinde açıklandı). Alıcısı olduğumuz kilit
    /// zaten görüldüyse ya da sonra görülürse bakım alımı kendisi kurar.
    pub fn kilit_sirri(&mut self, sir: [u8; 32]) -> Result<(), Hata> {
        let kilit = takas_kilidi(&sir);
        if !self.sirlar.contains(&sir) {
            self.sirlar.push(sir);
        }
        let mut var = false;
        for k in self.kilitler.iter_mut().filter(|k| k.alici && k.kilit == kilit) {
            k.sir = Some(sir);
            var = true;
        }
        if var { Ok(()) } else { Err(Hata::KilitYok) }
    }

    /// Kilidi çözen işlemi kurar: alıcıysak sırla alım, iade edensek iade. Para bize döner.
    fn kilit_cozumu_kur(&self, z: &Zincir, x: usize) -> Result<Islem, Hata> {
        self.esit_mi(z)?;
        let k = &self.kilitler[x];
        let agac = &z.durum().agac;
        if agac.yaprak(k.konum) != Some(k.cm) {
            return Err(Hata::EsitlenmemisCuzdan);
        }
        let ucret = z.durum().eko.ucret;
        let tutar = k.tutar.checked_sub(ucret).filter(|t| *t > 0).ok_or(Hata::Yetersiz { gereken: ucret + 1, var: k.tutar })?;
        let (dal, kosul) = if k.alici {
            let sir = k.sir.ok_or(Hata::SirYanlis)?;
            (
                KosulTanik { iade: false, sart: alim_sarti(&k.kilit), kardes: kosul_dali(&k.karsi, &iade_sarti(k.iade_yuksekligi)) },
                Kosul::Alim { sir },
            )
        } else {
            (
                KosulTanik { iade: true, sart: iade_sarti(k.iade_yuksekligi), kardes: kosul_dali(&k.karsi, &alim_sarti(&k.kilit)) },
                Kosul::Iade { yukseklik: k.iade_yuksekligi },
            )
        };
        let g = Girdi {
            sk: self.a.sk,
            tutar: k.tutar,
            rho: k.rho,
            rcm: k.rcm,
            konum: k.konum,
            yol: agac.yol(k.konum).expect("yaprak var"),
            bos: false,
            kosul: Some(dal),
        };
        let bos = Self::bos_girdi((rastgele_ozet(), rastgele_ozet()));
        let (rcm0, rcm1) = (rastgele_rcm(), rastgele_rcm());
        let zarflar = [
            zarf::kapat(&self.a.paket, &NotBilgisi { tutar, rcm: rcm0, not_alani: [0; NOT_ALANI] })?,
            zarf::kapat(&self.a.paket, &NotBilgisi { tutar: 0, rcm: rcm1, not_alani: [0; NOT_ALANI] })?,
        ];
        let t = Tanik {
            girdiler: [g, bos],
            ciktilar: [Cikti { apk: self.a.apk, tutar, rcm: rcm0 }, Cikti { apk: self.a.apk, tutar: 0, rcm: rcm1 }],
            ucret,
            kok: agac.kok(),
            islem: Islem::baglam(&self.k.ag_kimligi, &zarflar),
        };
        let a = t.acik();
        let kanit = z.kanitci().kanitla(&t).map_err(Hata::Kanit)?;
        Ok(Islem { kok: a.kok, nf: a.nf, cm: a.cm, ucret, kosul: [Some(kosul), None], zarflar, kanit })
    }

    /// Çözülebilir kilitler için alım ve iade işlemleri (kurulur ya da yeniden yayınlanır).
    fn kilit_bakimi(&mut self, z: &Zincir) -> Vec<Islem> {
        let h = self.tarama.yukseklik;
        let mut v = vec![];
        for x in 0..self.kilitler.len() {
            let k = &self.kilitler[x];
            let hazir = k.harcandi.is_none() && if k.alici { k.sir.is_some() } else { h + 1 >= k.iade_yuksekligi };
            let anahtar = ozet_bayt(&k.nf);
            if !hazir {
                self.kilit_islem.remove(&anahtar);
                continue;
            }
            if let Some((i, son)) = self.kilit_islem.get(&anahtar) {
                if self.gecerli(z, i) {
                    if h < *son || h >= son + YENIDEN_YAYIN {
                        v.push(i.clone());
                        self.kilit_islem.insert(anahtar, (i.clone(), h));
                    }
                    continue;
                }
            }
            if let Ok(i) = self.kilit_cozumu_kur(z, x) {
                v.push(i.clone());
                self.kilit_islem.insert(anahtar, (i, h));
            }
        }
        v
    }

    // ------------------------------------------------------------------ gönderim defteri

    /// Not, sonucu belli olmamış bir gönderimde kullanılıyor mu.
    fn kilitli(&self, n: &Not) -> bool {
        let a = ozet_bayt(&n.nf);
        self.gonderimler.iter().any(|g| g.sonuc.is_none() && g.harcar(&a))
    }

    fn kendi_islemi(&self, nf: &[Ozet; 2]) -> bool {
        nf.iter().map(ozet_bayt).any(|a| {
            self.nf.contains_key(&a)
                || self.gonderimler.iter().any(|g| g.harcar(&a))
                || self.kilitler.iter().any(|k| ozet_bayt(&k.nf) == a)
        })
    }

    /// Gönderimin zincirde duran, harcanmamış girdileri.
    fn eldeki_girdiler(&self, girdi: &[NfK]) -> Vec<usize> {
        girdi.iter().filter_map(|a| self.nf.get(a).copied()).filter(|&i| self.notlar[i].harcandi.is_none()).collect()
    }

    /// `h` yüksekliğindeki bloğun onay sayısı (kendisi dahil).
    fn onay(&self, h: u64) -> u64 {
        (self.tarama.yukseklik + 1).saturating_sub(h)
    }

    pub fn gonderimler(&self) -> &[Gonderim] {
        &self.gonderimler
    }

    pub fn gonderim_durumu(&self, z: &Zincir, no: u64) -> Option<GDurum> {
        let g = self.gonderimler.iter().find(|g| g.no == no)?;
        Some(match g.sonuc {
            Some((h, Varis::Odendi)) => GDurum::Odendi { onay: self.onay(h) },
            Some((h, Varis::Iptal)) => GDurum::IptalEdildi { onay: self.onay(h) },
            Some((h, Varis::Baska)) => GDurum::BaskaYerdeHarcandi { onay: self.onay(h) },
            None if self.eldeki_girdiler(&g.girdi).len() < g.girdi.len() => GDurum::KaynakYok,
            None if g.iptal_istendi => GDurum::IptalBekliyor,
            None if !self.gecerli(z, &g.guncel) && Self::ucret_asti(g, z.durum().eko.ucret) => GDurum::UcretArtti,
            None => GDurum::Bekliyor,
        })
    }

    fn ucret_asti(g: &Gonderim, ucret: u64) -> bool {
        ucret > g.ilk_ucret.saturating_mul(AZAMI_UCRET_KATI)
    }

    /// İşlem sıradaki bloğa hâlâ girebilir mi (çapa ve ücret).
    fn gecerli(&self, z: &Zincir, i: &Islem) -> bool {
        let d = z.durum();
        d.capa_gecerli(&i.kok) && d.eko.ucret_gecerli(d.yukseklik + 1, i.ucret)
    }

    /// Ödemeyi iptal etmeyi dener: aynı notları kendine yollayan işlemi kurar. Asıl ödeme
    /// ile iptalden en çok biri zincire girer; hangisinin girdiğini `gonderim_durumu` söyler.
    /// `IptalEdildi` görülmeden ödeme iptal olmuş sayılmamalıdır.
    pub fn iptal(&mut self, z: &Zincir, no: u64) -> Result<Islem, Hata> {
        self.esit_mi(z)?;
        let x = self.gonderimler.iter().position(|g| g.no == no).ok_or(Hata::GonderimYok)?;
        if self.gonderimler[x].sonuc.is_some() {
            return Err(Hata::ZatenZincirde);
        }
        if self.gonderimler[x].guncel_iptal && self.gecerli(z, &self.gonderimler[x].guncel) {
            return Ok(self.gonderimler[x].guncel.clone());
        }
        let i = self.surum_kur(z, x, true)?;
        self.gonderimler[x].iptal_istendi = true;
        Ok(i)
    }

    /// Gönderimin yeni sürümünü aynı girdilerle kurar ve yayındaki sürüm yapar.
    fn surum_kur(&mut self, z: &Zincir, x: usize, iptal: bool) -> Result<Islem, Hata> {
        let g = &self.gonderimler[x];
        let secilen = self.eldeki_girdiler(&g.girdi);
        // Ödeme bütün girdilerini ister. İptale ortak tek girdi yeter.
        if secilen.is_empty() || (!iptal && secilen.len() < g.girdi.len()) {
            return Err(Hata::KaynakYok);
        }
        let ucret = z.durum().eko.ucret;
        let i = if iptal || g.birlestirme {
            self.kendine(z, &secilen, g.bos, ucret)?
        } else {
            let (apk, paket) = Self::alici_paketi(z, &g.alici)?;
            self.islem_kur(z, &secilen, g.bos, (apk, &paket, g.tutar, g.not_alani), ucret)?
        };
        let h = self.tarama.yukseklik;
        let g = &mut self.gonderimler[x];
        g.surumler.push((i.cm, iptal));
        g.guncel = i.clone();
        g.guncel_iptal = iptal;
        g.son_yayin = h;
        Ok(i)
    }

    /// Her yeni bloktan sonra çağrılır; yayınlanması gereken işlemleri verir.
    /// - Hâlâ geçerli ama zincire girmemiş işlem birkaç blokta bir yeniden yayınlanır.
    /// - Çapası düşmüş (süre ya da çatal) ya da ücreti değişmiş işlem **aynı notlarla**
    ///   yeniden kurulur; eskisiyle yenisinden en çok biri zincire girebilir.
    ///
    /// Bir işlem kurulamazsa (kaynak yok, ücret arttı) sessizce atlanmaz: `gonderim_durumu`
    /// nedenini gösterir ve sonraki çağrıda yeniden denenir. Dönen işlemler yayınlanmadan
    /// önce defter yine kaydedilmelidir.
    pub fn bakim(&mut self, z: &Zincir) -> Result<Vec<Islem>, Hata> {
        self.esit_mi(z)?;
        let h = self.tarama.yukseklik;
        let mut v = vec![];
        for x in 0..self.gonderimler.len() {
            let g = &self.gonderimler[x];
            if g.sonuc.is_some() {
                continue;
            }
            if g.guncel_iptal == g.iptal_istendi && self.gecerli(z, &g.guncel) {
                if h < g.son_yayin || h >= g.son_yayin + YENIDEN_YAYIN {
                    v.push(g.guncel.clone());
                    self.gonderimler[x].son_yayin = h;
                }
                continue;
            }
            let iptal = g.iptal_istendi;
            if !iptal && Self::ucret_asti(g, z.durum().eko.ucret) {
                continue;
            }
            match self.surum_kur(z, x, iptal) {
                Ok(i) => v.push(i),
                Err(Hata::KaynakYok | Hata::AdresKayitsiz | Hata::Yetersiz { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        v.extend(self.kilit_bakimi(z));
        Ok(v)
    }

    /// Gönderim defterinin şifreli hâli. Diske, işlem yayınlanmadan önce yazılmalı.
    pub fn defter_kaydet(&self) -> Result<Vec<u8>, Hata> {
        gonderim::kilitle(&self.a, &self.gonderimler)
    }

    /// Defteri yeni açılmış cüzdana yükler; sonuçlar tarama sırasında zincirden bulunur.
    pub fn defter_yukle(&mut self, b: &[u8]) -> Result<(), Hata> {
        if self.tarama.yukseklik != 0 || !self.gonderimler.is_empty() {
            return Err(Hata::DefterGec);
        }
        self.gonderimler = gonderim::ac(&self.a, b)?;
        Ok(())
    }

    /// Defterin şimdiki hâli. Yeni ödeme ya da iptal diske yazılamazsa `defter_don` ile
    /// geri dönülür. Yalnız **yayınlanmamış** değişiklik için kullanılmalı.
    pub fn defter_ani(&self) -> DefterAni {
        DefterAni(self.gonderimler.clone())
    }

    pub fn defter_don(&mut self, d: DefterAni) {
        self.gonderimler = d.0;
    }

    // ------------------------------------------------------------------ tarama kaydı

    /// Taramanın şifreli hâli: cüzdan her açılışta zinciri baştan okumasın (1 yıldan eski
    /// zarflar budandığı için okuyamaz da). Kaybolursa para kaybolmaz; baştan taranır.
    pub fn tarama_kaydet(&self) -> Result<Vec<u8>, Hata> {
        let mut y = Yazici::new();
        y.bayt(&self.k.ag_kimligi).bayt(&genesis(&self.k).kimlik());
        y.u32(self.gecmis.len() as u32);
        self.gecmis.iter().for_each(|t| t.yaz(&mut y));
        for v in [&self.notlar, &self.geri_alinan] {
            y.u32(v.len() as u32);
            v.iter().for_each(|n| n.yaz(&mut y));
        }
        let s: Vec<_> = self.gonderimler.iter().filter_map(|g| Some((g.no, g.sonuc?))).collect();
        y.u32(s.len() as u32);
        for (no, (h, v)) in s {
            y.u64(no).u64(h).u8(v.kod());
        }
        y.u32(self.kilitler.len() as u32);
        self.kilitler.iter().for_each(|k| k.yaz(&mut y));
        y.u32(self.sirlar.len() as u32);
        self.sirlar.iter().for_each(|s| {
            y.bayt(s);
        });
        gonderim::sifrele(&self.a, "wh3/cuzdan-tarama", TARAMA_SIHIR, &y.bitir())
    }

    /// Yeni açılmış cüzdana taramayı yükler. Gönderim defteri **önce** yüklenmiş olmalı.
    /// Hata verirse cüzdan değişmez; baştan taranmalıdır.
    pub fn tarama_yukle(&mut self, b: &[u8]) -> Result<(), Hata> {
        if self.tarama.yukseklik != 0 {
            return Err(Hata::DefterGec);
        }
        let d = gonderim::coz(&self.a, "wh3/cuzdan-tarama", TARAMA_SIHIR, b)?;
        let mut o = Okuyucu::new(&d);
        let mut oku = || {
            if o.dizi::<4>()? != self.k.ag_kimligi || o.dizi::<32>()? != genesis(&self.k).kimlik() {
                return Err(KodHatasi::KanonikDegil);
            }
            let n = o.u32()?;
            let gecmis = (0..n).map(|_| Tarama::oku(&mut o)).collect::<Result<VecDeque<_>, _>>()?;
            let mut liste = || {
                let n = o.u32()?;
                (0..n).map(|_| Not::oku(&mut o)).collect::<Result<Vec<_>, _>>()
            };
            let (notlar, geri_alinan) = (liste()?, liste()?);
            let n = o.u32()?;
            let sonuclar = (0..n)
                .map(|_| Ok((o.u64()?, (o.u64()?, Varis::koddan(o.u8()?).ok_or(KodHatasi::KanonikDegil)?))))
                .collect::<Result<Vec<_>, KodHatasi>>()?;
            let n = o.u32()?;
            let kilitler = (0..n).map(|_| Kilit::oku(&mut o)).collect::<Result<Vec<_>, _>>()?;
            let n = o.u32()?;
            let sirlar = (0..n).map(|_| o.dizi::<32>()).collect::<Result<Vec<_>, _>>()?;
            o.bitti()?;
            Ok((gecmis, notlar, geri_alinan, sonuclar, kilitler, sirlar))
        };
        let (gecmis, notlar, geri_alinan, sonuclar, kilitler, sirlar) = oku().map_err(|_| Hata::DefterBozuk)?;
        self.kilitler = kilitler;
        self.sirlar = sirlar;
        self.tarama = gecmis.back().ok_or(Hata::DefterBozuk)?.clone();
        self.gecmis = gecmis;
        self.nf = notlar.iter().enumerate().map(|(i, n)| (ozet_bayt(&n.nf), i)).collect();
        self.notlar = notlar;
        self.geri_alinan = geri_alinan;
        for (no, s) in sonuclar {
            if let Some(g) = self.gonderimler.iter_mut().find(|g| g.no == no) {
                g.sonuc = Some(s);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ gelen ödemeler

    /// Bu tutar için beklenmesi önerilen onay. Saldırganın o kadar bloğu gizlice kazma
    /// masrafı (≈ blok ödülleri) tutarın en az iki katı olsun diye tutarla büyür.
    pub fn onerilen_onay(&self, tutar: u64) -> u64 {
        let odul = blok_odulu(&self.k, self.tarama.dagitilan).max(1);
        let kesin = self.k.geri_alma + 1;
        if tutar <= odul / 10 {
            return 2.min(kesin);
        }
        tutar.saturating_mul(2).div_ceil(odul).max(OTURMUS).min(kesin)
    }

    fn gelen(&self, tutar: u64, not_alani: [u8; NOT_ALANI], onay: u64) -> Gelen {
        let onerilen_onay = self.onerilen_onay(tutar);
        let guven = match onay {
            0 => Guven::Bekliyor,
            o if o > self.k.geri_alma => Guven::Kesin,
            o if o >= onerilen_onay => Guven::Guvenli,
            _ => Guven::Onaylaniyor,
        };
        Gelen { tutar, not_alani, onay, onerilen_onay, guven }
    }

    /// Zincirdeki dış ödemeler (eskiden yeniye). Çatal alarmı varsa çataldan sonrakiler
    /// `Tehlikede` görünür.
    pub fn gelenler(&self, z: &Zincir) -> Vec<Gelen> {
        let alarm = z.catal_alarmi();
        self.notlar
            .iter()
            .filter(|n| !n.odul && !n.kendi)
            .map(|n| {
                let mut g = self.gelen(n.tutar, n.not_alani, self.onay(n.yukseklik));
                if alarm.is_some_and(|a| n.yukseklik > a.catal) {
                    g.guven = Guven::Tehlikede;
                }
                g
            })
            .collect()
    }

    /// Bekleme havuzundaki (kanıtı doğrulanmış) işlemde bize gelen ödeme var mı.
    /// Yalnız bilgi içindir; bakiyeye girmez.
    pub fn bekleyen_gelen(&self, i: &Islem) -> Vec<Gelen> {
        self.bekleyen_gelen_yerleri(i).into_iter().map(|(_, g)| g).collect()
    }

    /// `bekleyen_gelen`, işlemin kaçıncı çıktısı olduğuyla.
    pub fn bekleyen_gelen_yerleri(&self, i: &Islem) -> Vec<(usize, Gelen)> {
        if self.kendi_islemi(&i.nf) {
            return vec![];
        }
        (0..2)
            .filter_map(|j| {
                let nb = zarf::ac(&self.a, &i.zarflar[j])?;
                let c = cm(&not_ic(&self.a.apk, &i.nf[j]), nb.tutar, &nb.rcm);
                (c == i.cm[j] && nb.tutar > 0).then(|| (j, self.gelen(nb.tutar, nb.not_alani, 0)))
            })
            .collect()
    }

    /// Daha önce blokta görünen ama zincir geri dönünce düşen dış ödemeler. Yeniden bloğa
    /// girerse listeden çıkar. Doluysa kullanıcı uyarılmalı.
    pub fn geri_alinanlar(&self) -> &[Not] {
        &self.geri_alinan
    }
}
