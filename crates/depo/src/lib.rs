//! Orko · depo: zinciri diske çökmeye dayanıklı yazar ve budar.
//!
//! Üç ayrı kayıt:
//! - `ana.wh`: her bloğun kalıcı kısmı (başlık, ödül, adres kayıtları, işlem izleri).
//!   Hiç budanmaz. Bloğun "yazıldı" işareti budur: bir blok ana kayda girmediyse yok sayılır.
//! - `zarf/NNNNNNNN.wh`: zarflar, günlük dilimler. Saklama süresi (normal düğümde 1 yıl)
//!   dolan dilim dosyası bütünüyle silinir.
//! - `kanit/NNNNNNNN.wh`: kanıtlar, saatlik dilimler. Normal düğümde 1 gün sonra silinir.
//!
//! Her kayıt: uzunluk (4) ‖ sağlama etiketi (8) ‖ içerik. Açılışta yarım ya da bozuk kayıt
//! görülürse dosya oradan kesilir. Yazma sırası kanıt → zarf → ana; her biri diske
//! zorlanır (fsync). Ana kayda girmemiş kanıt ve zarf kayıtları açılışta atılır.
//!
//! Klasörü aynı anda tek süreç açabilir (işletim sistemi kilidi).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use wh_temel::kod::{KodHatasi, Okuyucu, Yazici};
use wh_temel::{kimlik, Kimlik};
use wh_zincir::tipler::{Baslik, Blok, IslemIzi, Kayit, SakliBlok, SakliIslem, AZAMI_KANIT, ZARF_BAYT};
use wh_zincir::{genesis, Kurallar, Sonuc, Zincir};

/// Ne kadar saklanır ve dilimler kaç blok.
#[derive(Clone, Copy, Debug)]
pub struct Saklama {
    /// Kanıtlar uçtan bu kadar blok geride kalınca silinir.
    pub kanit: u64,
    /// Zarflar uçtan bu kadar blok geride kalınca silinir.
    pub zarf: u64,
    pub kanit_dilim: u64,
    pub zarf_dilim: u64,
}

impl Saklama {
    /// Normal düğüm: kanıt 1 gün (2.880 blok), zarf 1 yıl.
    pub const NORMAL: Saklama = Saklama { kanit: 2_880, zarf: 365 * 2_880, kanit_dilim: 120, zarf_dilim: 2_880 };
    /// Arşiv düğümü: hiçbir şey silinmez.
    pub const ARSIV: Saklama = Saklama { kanit: u64::MAX, zarf: u64::MAX, kanit_dilim: 120, zarf_dilim: 2_880 };
}

#[derive(Debug)]
pub enum Hata {
    Io(io::Error),
    /// Klasör başka bir süreçte açık.
    Kilitli,
    /// Kayıt beklenen biçimde değil (sağlama tuttu ama içerik çözülemedi).
    Bozuk(u64),
    /// Yazılması gereken bloğun gövdesi bellekten atılmış (disk uzun süre yazılamadı).
    /// Program yeniden açılınca eksikler ağdan alınır.
    GovdeYok(u64),
    /// Eklenen blok son bloğun çocuğu değil.
    Sirasiz,
    /// Diskteki bir blok zincire yüklenemedi (yükseklik, neden).
    Yukleme(u64, wh_zincir::Hata),
}

impl From<io::Error> for Hata {
    fn from(e: io::Error) -> Self {
        Hata::Io(e)
    }
}
impl From<KodHatasi> for Hata {
    fn from(_: KodHatasi) -> Self {
        Hata::Bozuk(0)
    }
}

#[derive(Clone, Copy, Debug)]
struct Konum {
    ana: u64,
    kanit: Option<u64>,
    zarf: Option<u64>,
}

pub struct Depo {
    klasor: PathBuf,
    _kilit: File,
    s: Saklama,
    ana: File,
    /// konumlar[h - 1]: h yüksekliğindeki bloğun kayıtlarının yeri.
    konumlar: Vec<Konum>,
    son: Kimlik,
    genesis: Kimlik,
    /// Bu dilimden aşağısı silindi.
    kanit_tabani: u64,
    zarf_tabani: u64,
    /// Yarım kalmış ve geri kesilememiş yazım: (dosya, sağlam boy). Önce bu onarılır.
    yarim: Option<(PathBuf, u64)>,
}

const ETIKET: usize = 8;

fn etiket(icerik: &[u8]) -> [u8; ETIKET] {
    kimlik("wh3/depo-kayit", icerik)[..ETIKET].try_into().unwrap()
}

/// Kaydı dosyanın sonuna yazar ve diske zorlar. Kaydın başladığı yeri döndürür. Yarım kalırsa
/// dosyayı eski boyuna keser; o da olmazsa `yarim`a yazar.
fn kayit_yaz(f: &mut File, yol: PathBuf, yarim: &mut Option<(PathBuf, u64)>, icerik: &[u8]) -> io::Result<u64> {
    let yer = f.seek(SeekFrom::End(0))?;
    let mut v = Vec::with_capacity(4 + ETIKET + icerik.len());
    v.extend_from_slice(&(icerik.len() as u32).to_le_bytes());
    v.extend_from_slice(&etiket(icerik));
    v.extend_from_slice(icerik);
    if let Err(e) = f.write_all(&v).and_then(|_| f.sync_data()) {
        *yarim = Some((yol, yer));
        if f.set_len(yer).and_then(|_| f.sync_all()).is_ok() {
            *yarim = None;
        }
        return Err(e);
    }
    Ok(yer)
}

/// Verilen yerdeki kaydı okur; bozuksa `None`.
fn kayit_oku(f: &mut File, yer: u64) -> io::Result<Option<Vec<u8>>> {
    f.seek(SeekFrom::Start(yer))?;
    let mut bas = [0u8; 4 + ETIKET];
    if f.read_exact(&mut bas).is_err() {
        return Ok(None);
    }
    let n = u32::from_le_bytes(bas[..4].try_into().unwrap()) as usize;
    if n > 64 * 1024 * 1024 {
        return Ok(None);
    }
    let mut v = vec![0u8; n];
    if f.read_exact(&mut v).is_err() || etiket(&v) != bas[4..] {
        return Ok(None);
    }
    Ok(Some(v))
}

/// Dosyadaki geçerli kayıtları sırayla okur; ilk bozuk kayıttan itibaren dosyayı keser.
/// (yer, içerik) listesi döner.
fn tara_ve_kes(yol: &Path) -> io::Result<Vec<(u64, Vec<u8>)>> {
    let mut f = OpenOptions::new().read(true).write(true).open(yol)?;
    let boy = f.metadata()?.len();
    let mut yer = 0u64;
    let mut v = vec![];
    while yer < boy {
        match kayit_oku(&mut f, yer)? {
            Some(icerik) => {
                let n = icerik.len() as u64;
                v.push((yer, icerik));
                yer += 4 + ETIKET as u64 + n;
            }
            None => break,
        }
    }
    if yer < boy {
        f.set_len(yer)?;
        f.sync_all()?;
    }
    Ok(v)
}

fn dilim_yolu(klasor: &Path, tur: &str, dilim: u64) -> PathBuf {
    klasor.join(tur).join(format!("{dilim:08}.wh"))
}

fn dilimler(klasor: &Path, tur: &str) -> io::Result<Vec<u64>> {
    let mut v = vec![];
    for g in fs::read_dir(klasor.join(tur))? {
        let ad = g?.file_name().to_string_lossy().to_string();
        if let Some(n) = ad.strip_suffix(".wh").and_then(|s| s.parse().ok()) {
            v.push(n);
        }
    }
    v.sort_unstable();
    Ok(v)
}

fn yukseklik_oku(icerik: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(icerik.get(..8)?.try_into().ok()?))
}

impl Depo {
    /// Klasörü açar (yoksa kurar), yarım kalmış yazımları temizler, dizini kurar.
    pub fn ac(klasor: &Path, k: &Kurallar, s: Saklama) -> Result<Self, Hata> {
        fs::create_dir_all(klasor.join("kanit"))?;
        fs::create_dir_all(klasor.join("zarf"))?;
        let kilit = OpenOptions::new().create(true).truncate(false).write(true).open(klasor.join("kilit"))?;
        match kilit.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Err(Hata::Kilitli),
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        let ana_yol = klasor.join("ana.wh");
        OpenOptions::new().create(true).truncate(false).append(true).open(&ana_yol)?;

        // Ana kayıt: bloklar sırayla ve ebeveyn bağıyla. Bağ kopuksa oradan kesilir.
        let mut konumlar = vec![];
        let mut islemli = vec![];
        let genesis_id = genesis(k).kimlik();
        let mut son = genesis_id;
        let kayitlar = tara_ve_kes(&ana_yol)?;
        let mut kes_yer = None;
        for (yer, icerik) in &kayitlar {
            let h = konumlar.len() as u64 + 1;
            let b = match ana_coz(icerik) {
                Ok((kh, b)) if kh == h && b.baslik.onceki == son => b,
                _ => {
                    kes_yer = Some(*yer);
                    break;
                }
            };
            son = b.baslik.kimlik();
            islemli.push(!b.islemler.is_empty());
            konumlar.push(Konum { ana: *yer, kanit: None, zarf: None });
        }
        if let Some(y) = kes_yer {
            let f = OpenOptions::new().write(true).open(&ana_yol)?;
            f.set_len(y)?;
            f.sync_all()?;
        }
        let n = konumlar.len() as u64;

        // Kanıt ve zarf dilimleri: ana kayıtta olmayan ya da sırasız kayıtlar atılır.
        for (tur, dilim_boyu) in [("kanit", s.kanit_dilim), ("zarf", s.zarf_dilim)] {
            for d in dilimler(klasor, tur)? {
                let yol = dilim_yolu(klasor, tur, d);
                let mut kes = None;
                for (yer, icerik) in tara_ve_kes(&yol)? {
                    match yukseklik_oku(&icerik) {
                        Some(h) if h >= 1 && h <= n && h / dilim_boyu == d => {
                            let k = &mut konumlar[(h - 1) as usize];
                            if tur == "kanit" {
                                k.kanit = Some(yer);
                            } else {
                                k.zarf = Some(yer);
                            }
                        }
                        _ => {
                            kes = Some(yer);
                            break;
                        }
                    }
                }
                if let Some(y) = kes {
                    let f = OpenOptions::new().write(true).open(&yol)?;
                    f.set_len(y)?;
                    f.sync_all()?;
                }
                if fs::metadata(&yol)?.len() == 0 {
                    fs::remove_file(&yol)?;
                }
            }
        }
        // Sona ekleme kipi değil: Windows o kipte dosyanın kısaltılmasına (geri alma) izin vermez.
        // `kayit_yaz` her yazımda dosyanın sonuna gider.
        let ana = OpenOptions::new().read(true).write(true).open(&ana_yol)?;
        Self {
            klasor: klasor.to_path_buf(),
            _kilit: kilit,
            s,
            ana,
            konumlar,
            son,
            genesis: genesis_id,
            kanit_tabani: 0,
            zarf_tabani: 0,
            yarim: None,
        }
        .deligi_kes(k, islemli)
    }

    /// Budama hep baştan siler. Ortada ya da uçtaki son bloklarda eksik kanıt/zarf varsa disk
    /// bozulmuştur: zincir oradan kesilir, gerisi ağdan yeniden alınır. Yoksa cüzdan o
    /// bloktaki parayı hiç göremezdi.
    fn deligi_kes(mut self, k: &Kurallar, islemli: Vec<bool>) -> Result<Self, Hata> {
        let n = self.yukseklik();
        // Uçta her zaman bulunması gereken blok sayısı (saklama süresi kısaysa ona göre).
        let pay = |sure: u64, dilim: u64| n.saturating_sub(k.geri_alma.min(sure.saturating_sub(dilim)));
        let (kanit_payi, zarf_payi) = (pay(self.s.kanit, self.s.kanit_dilim), pay(self.s.zarf, self.s.zarf_dilim));
        let (mut kanit_var, mut zarf_var) = (false, false);
        for h in 1..=n {
            let i = (h - 1) as usize;
            if !islemli[i] {
                continue;
            }
            let c = self.konumlar[i];
            let eksik = |var: bool, x: Option<u64>, payi: u64| x.is_none() && (var || h > payi);
            if eksik(kanit_var, c.kanit, kanit_payi) || eksik(zarf_var, c.zarf, zarf_payi) {
                self.geri_al(n - h + 1)?;
                break;
            }
            kanit_var |= c.kanit.is_some();
            zarf_var |= c.zarf.is_some();
        }
        Ok(self)
    }

    /// Yarım kalmış yazımı temizler.
    fn onar(&mut self) -> Result<(), Hata> {
        if let Some((yol, boy)) = &self.yarim {
            let f = OpenOptions::new().write(true).open(yol)?;
            f.set_len(*boy)?;
            f.sync_all()?;
            self.yarim = None;
        }
        Ok(())
    }

    /// Diski zincirin ana dalıyla aynı hâle getirir: ortak bloktan sonrasını siler, eksikleri
    /// yazar, budar. Önceki bir yazma hatasından sonra da kaldığı yerden sürer.
    pub fn esitle(&mut self, z: &Zincir) -> Result<(), Hata> {
        while self.yukseklik() > 0 && z.ana_kimlik(self.yukseklik()) != Some(self.son) {
            self.geri_al(1)?;
        }
        if self.yukseklik() == z.yukseklik() {
            return Ok(());
        }
        for h in self.yukseklik() + 1..=z.yukseklik() {
            let id = z.ana_kimlik(h).expect("ana zincir");
            self.ekle(z.blok(&id).ok_or(Hata::GovdeYok(h))?)?;
        }
        self.buda()
    }

    pub fn yukseklik(&self) -> u64 {
        self.konumlar.len() as u64
    }

    pub fn son(&self) -> Kimlik {
        self.son
    }

    fn dilim_ac(&self, tur: &str, d: u64) -> io::Result<File> {
        OpenOptions::new().create(true).truncate(false).read(true).append(true).open(dilim_yolu(&self.klasor, tur, d))
    }

    /// Bloğu sona ekler. Blok son bloğun çocuğu olmalı.
    pub fn ekle(&mut self, b: &Blok) -> Result<(), Hata> {
        if b.baslik.onceki != self.son {
            return Err(Hata::Sirasiz);
        }
        self.onar()?;
        let h = self.yukseklik() + 1;
        let mut konum = Konum { ana: 0, kanit: None, zarf: None };
        if !b.islemler.is_empty() {
            let mut y = Yazici::new();
            y.u64(h).u32(b.islemler.len() as u32);
            for i in &b.islemler {
                y.uzunluklu(&i.kanit);
            }
            konum.kanit = Some(kayit_yaz(&mut self.dilim_ac("kanit", h / self.s.kanit_dilim)?, dilim_yolu(&self.klasor, "kanit", h / self.s.kanit_dilim), &mut self.yarim, &y.bitir())?);
            let mut y = Yazici::new();
            y.u64(h).u32(b.islemler.len() as u32);
            for i in &b.islemler {
                y.bayt(&i.zarflar[0][..]).bayt(&i.zarflar[1][..]);
            }
            konum.zarf = Some(kayit_yaz(&mut self.dilim_ac("zarf", h / self.s.zarf_dilim)?, dilim_yolu(&self.klasor, "zarf", h / self.s.zarf_dilim), &mut self.yarim, &y.bitir())?);
        }
        konum.ana = kayit_yaz(&mut self.ana, self.klasor.join("ana.wh"), &mut self.yarim, &ana_kodla(h, &SakliBlok::from(b)))?;
        self.konumlar.push(konum);
        self.son = b.kimlik();
        Ok(())
    }

    /// `h` yüksekliğindeki bloğu okur. Budanmış parçalar `None` olarak gelir.
    pub fn oku(&self, h: u64) -> Result<Option<SakliBlok>, Hata> {
        let Some(k) = h.checked_sub(1).and_then(|i| self.konumlar.get(i as usize)).copied() else {
            return Ok(None);
        };
        let mut ana = File::open(self.klasor.join("ana.wh"))?;
        let icerik = kayit_oku(&mut ana, k.ana)?.ok_or(Hata::Bozuk(h))?;
        let (_, mut b) = ana_coz(&icerik).map_err(|_| Hata::Bozuk(h))?;
        if let Some(yer) = k.kanit {
            if let Ok(mut f) = File::open(dilim_yolu(&self.klasor, "kanit", h / self.s.kanit_dilim)) {
                let v = kayit_oku(&mut f, yer)?.ok_or(Hata::Bozuk(h))?;
                let mut o = Okuyucu::new(&v);
                if o.u64()? != h || o.u32()? as usize != b.islemler.len() {
                    return Err(Hata::Bozuk(h));
                }
                for i in b.islemler.iter_mut() {
                    let kanit = o.uzunluklu(AZAMI_KANIT)?.to_vec();
                    if wh_zincir::tipler::Islem::kanit_ozeti(&kanit) != i.iz.kanit_ozeti {
                        return Err(Hata::Bozuk(h));
                    }
                    i.kanit = Some(kanit);
                }
            }
        }
        if let Some(yer) = k.zarf {
            if let Ok(mut f) = File::open(dilim_yolu(&self.klasor, "zarf", h / self.s.zarf_dilim)) {
                let v = kayit_oku(&mut f, yer)?.ok_or(Hata::Bozuk(h))?;
                let mut o = Okuyucu::new(&v);
                if o.u64()? != h || o.u32()? as usize != b.islemler.len() {
                    return Err(Hata::Bozuk(h));
                }
                for i in b.islemler.iter_mut() {
                    let z = [Box::new(o.dizi::<ZARF_BAYT>()?), Box::new(o.dizi::<ZARF_BAYT>()?)];
                    if wh_zincir::tipler::Islem::zarf_ozeti(&z) != i.iz.zarf_ozeti {
                        return Err(Hata::Bozuk(h));
                    }
                    i.zarflar = Some(z);
                }
            }
        }
        Ok(Some(b))
    }

    /// Son `n` bloğu siler (zincir geri döndü).
    pub fn geri_al(&mut self, n: u64) -> Result<(), Hata> {
        let n = n.min(self.yukseklik());
        if n == 0 {
            return Ok(());
        }
        self.onar()?;
        let ilk = self.yukseklik() - n + 1;
        let son = match ilk - 1 {
            0 => self.genesis,
            h => self.oku(h)?.ok_or(Hata::Bozuk(h))?.kimlik(),
        };
        // Önce ana kayıt: burada kesilirse kalan kanıt ve zarflar yetimdir, açılışta atılır.
        self.ana.set_len(self.konumlar[(ilk - 1) as usize].ana)?;
        self.ana.sync_all()?;
        for (tur, dilim_boyu) in [("kanit", self.s.kanit_dilim), ("zarf", self.s.zarf_dilim)] {
            let ilk_yer = (ilk..=self.yukseklik()).find_map(|h| {
                let k = self.konumlar[(h - 1) as usize];
                let yer = if tur == "kanit" { k.kanit } else { k.zarf };
                yer.map(|y| (h / dilim_boyu, y))
            });
            if let Some((d, yer)) = ilk_yer {
                let yol = dilim_yolu(&self.klasor, tur, d);
                if let Ok(f) = OpenOptions::new().write(true).open(&yol) {
                    f.set_len(yer)?;
                    f.sync_all()?;
                }
                for sonraki in dilimler(&self.klasor, tur)?.into_iter().filter(|&x| x > d) {
                    fs::remove_file(dilim_yolu(&self.klasor, tur, sonraki))?;
                }
            }
        }
        self.konumlar.truncate((ilk - 1) as usize);
        self.son = son;
        Ok(())
    }

    /// Saklama süresi dolan kanıt ve zarf dilimlerini siler.
    pub fn buda(&mut self) -> Result<(), Hata> {
        let uc = self.yukseklik();
        for (tur, sure, dilim_boyu) in [("kanit", self.s.kanit, self.s.kanit_dilim), ("zarf", self.s.zarf, self.s.zarf_dilim)] {
            if sure == u64::MAX {
                continue;
            }
            let taban = if tur == "kanit" { self.kanit_tabani } else { self.zarf_tabani };
            let mut d = taban;
            // Dilimin en yüksek bloğu bile saklama süresinin dışındaysa dilim silinir.
            while (d + 1) * dilim_boyu - 1 + sure < uc {
                let yol = dilim_yolu(&self.klasor, tur, d);
                if yol.exists() {
                    fs::remove_file(&yol)?;
                }
                for h in (d * dilim_boyu).max(1)..((d + 1) * dilim_boyu).min(uc + 1) {
                    let k = &mut self.konumlar[(h - 1) as usize];
                    if tur == "kanit" {
                        k.kanit = None;
                    } else {
                        k.zarf = None;
                    }
                }
                d += 1;
            }
            if tur == "kanit" {
                self.kanit_tabani = d;
            } else {
                self.zarf_tabani = d;
            }
        }
        Ok(())
    }

    /// Zincirdeki değişikliği diske yansıtır.
    pub fn uygula(&mut self, z: &Zincir, sonuc: &Sonuc) -> Result<(), Hata> {
        if let Sonuc::UcDegisti { .. } = sonuc {
            self.esitle(z)?;
        }
        Ok(())
    }

    /// Diskteki zinciri `z`ye yükler (`z` boş, yalnız genesis olmalı). Bir blok yüklenemezse
    /// (disk bozulmuş) depo o bloktan itibaren kesilir; düğüm gerisini ağdan alır.
    pub fn zincire_yukle(&mut self, z: &mut Zincir) -> Result<u64, Hata> {
        for h in 1..=self.yukseklik() {
            let b = self.oku(h)?.ok_or(Hata::Bozuk(h))?;
            if let Err(e) = z.yerelden_ekle(&b) {
                let fazla = self.yukseklik() - h + 1;
                self.geri_al(fazla)?;
                return Err(Hata::Yukleme(h, e));
            }
        }
        Ok(self.yukseklik())
    }
}

fn ana_kodla(h: u64, b: &SakliBlok) -> Vec<u8> {
    let mut y = Yazici::new();
    y.u64(h).bayt(&b.baslik.kodla()).bayt(&wh_kanit_ozet_bayt(&b.odul_ic));
    y.u32(b.kayitlar.len() as u32);
    for r in &b.kayitlar {
        r.yaz(&mut y);
    }
    y.u32(b.islemler.len() as u32);
    for i in &b.islemler {
        i.iz.yaz(&mut y);
    }
    y.bitir()
}

fn ana_coz(v: &[u8]) -> Result<(u64, SakliBlok), KodHatasi> {
    let mut o = Okuyucu::new(v);
    let h = o.u64()?;
    let baslik = Baslik::oku(&mut o)?;
    let odul_ic = wh_kanit_ozet_coz(&o.dizi()?).ok_or(KodHatasi::KanonikDegil)?;
    let nk = o.u32()? as usize;
    if nk > 1000 {
        return Err(KodHatasi::CokUzun);
    }
    let kayitlar = (0..nk).map(|_| Kayit::oku(&mut o)).collect::<Result<_, _>>()?;
    let ni = o.u32()? as usize;
    if ni > 1000 {
        return Err(KodHatasi::CokUzun);
    }
    let islemler = (0..ni)
        .map(|_| IslemIzi::oku(&mut o).map(|iz| SakliIslem { iz, zarflar: None, kanit: None }))
        .collect::<Result<_, _>>()?;
    o.bitti()?;
    Ok((h, SakliBlok { baslik, odul_ic, kayitlar, islemler }))
}

use wh_kanit::ozet::{ozet_bayt as wh_kanit_ozet_bayt, ozet_coz as wh_kanit_ozet_coz};
