//! Açık cüzdan ve dosyaları. Yalnız çekirdek iş parçacığında kullanılır: zincir ile cüzdan
//! arasında yarış olmaz.
//!
//! **Kural:** bir işlem yayınlanmadan önce gönderim defteri diske yazılmış olmalıdır. Yazım
//! başarısızsa değişiklik geri alınır ve hiçbir şey yayınlanmaz.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use wh_ag::Dugum;
use wh_cuzdan::{Bakiye, Cuzdan, Gelen, GonderimDurumu, Hata as CHata};
use wh_kanit::ozet::{ozet_bayt, OZET_BAYT};
use wh_temel::Kimlik;
use wh_zincir::tipler::{Islem, Kayit};

use crate::gezgin::BlokIzi;
use crate::{dosya, Hata};

/// Bir turda en çok bu kadar blok taranır (düğüm mesajlara yanıt verebilsin).
const TUR_BLOK: u64 = 100;
/// Tarama bu kadar blokta bir diske yazılır.
const KAYIT_ARALIGI: u64 = 20;
/// Planlı ödemede bir turda en çok bu kadar birleştirme (kanıtlar düğümü bekletir).
const AZAMI_BIRLESTIRME: usize = 6;

#[derive(Clone, Debug)]
pub struct CuzdanDurumu {
    pub adres: String,
    /// Adres zincirde kayıtlı mı (değilse kimse ödeme yollayamaz).
    pub kayitli: bool,
    pub yukseklik: u64,
    pub bakiye: Bakiye,
    /// Zincir geri dönünce düşen ve geri gelmeyen gelen ödeme sayısı. Sıfır değilse uyarılmalı.
    pub geri_alinan: usize,
    pub hata: Option<String>,
    /// Adres kaydı sürüyor (küçük iş kazılıyor ya da bloğa girmesi bekleniyor).
    pub kayit_suruyor: bool,
    /// Tek ödemeye ayrılabilecek en büyük toplam (ücretler dahil).
    pub azami_gonderim: u64,
    /// Önce birleştirme gerekmeden ayrılabilecek toplam.
    pub birlesmeden: u64,
    pub plan: Option<Plan>,
}

/// Çok sayıda küçük nottan yapılan ödeme: notlar önce birleştirilir, ödeme kendiliğinden gider.
/// Diske yazılmaz: cüzdan kapanırsa vazgeçilmiş sayılır, para yerinde durur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub adres: String,
    pub tutar: u64,
    pub not_metni: String,
    /// Kaçıncı birleştirme turu ve tahmini toplam.
    pub tur: u32,
    pub toplam: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GonderimBilgisi {
    pub no: u64,
    pub birlestirme: bool,
    pub alici: String,
    pub tutar: u64,
    pub durum: GonderimDurumu,
}

pub struct Yer {
    pub c: Cuzdan,
    klasor: PathBuf,
    /// Deftere yazılmış ama eş olmadığı için yollanamamış işlemler.
    bekleyen: Vec<Islem>,
    kayit: Option<(Kayit, u64)>,
    /// Kayıt istendi ama süresi doldu: yeni çapayla yeniden kazılmalı.
    pub kayit_yenile: bool,
    /// Kullanıcı almayı açtı ama adres henüz zincirde değil. Diskte de işaretlidir: program
    /// kapanıp açılınca kayıt kendiliğinden yeniden başlar.
    kayit_istegi: bool,
    son_bakim: Option<[u8; 32]>,
    son_kayit: u64,
    hata: Option<String>,
    pub plan: Option<Plan>,
    pub plan_hatasi: Option<Hata>,
    /// Havuzdaki işlemlerde bize gelenler (her işlemin zarfı bir kez denenir).
    gelen_onbellek: HashMap<Kimlik, Vec<(usize, Gelen)>>,
    /// Geçmiş için bakılmış blokların izleri.
    pub iz_onbellek: HashMap<Kimlik, BlokIzi>,
}

impl Yer {
    pub fn new(c: Cuzdan, klasor: PathBuf) -> Self {
        let son_kayit = c.yukseklik();
        let istek = Self::istek_yolu(&klasor).exists();
        Self {
            c,
            klasor,
            bekleyen: vec![],
            kayit: None,
            kayit_yenile: istek,
            kayit_istegi: istek,
            son_bakim: None,
            son_kayit,
            hata: None,
            plan: None,
            plan_hatasi: None,
            gelen_onbellek: HashMap::new(),
            iz_onbellek: HashMap::new(),
        }
    }

    pub fn defter_yolu(k: &Path) -> PathBuf {
        k.join("defter.wh")
    }
    fn istek_yolu(k: &Path) -> PathBuf {
        k.join("kayit-istegi")
    }

    /// Almayı açma isteği diske yazılır (yazılamazsa kayıt yine sürer, yalnız kapanışta unutulur).
    pub fn kayit_istendi(&mut self) {
        if !self.kayit_istegi {
            self.kayit_istegi = dosya::yaz(&Self::istek_yolu(&self.klasor), b"1").is_ok();
        }
    }

    pub fn tarama_yolu(k: &Path) -> PathBuf {
        k.join("tarama.wh")
    }

    fn defteri_yaz(&self) -> Result<(), Hata> {
        let b = self.c.defter_kaydet()?;
        dosya::yaz(&Self::defter_yolu(&self.klasor), &b).map_err(Hata::Yazilamadi)
    }

    pub fn taramayi_yaz(&mut self) -> io::Result<()> {
        let b = self.c.tarama_kaydet().map_err(|e| io::Error::other(format!("{e:?}")))?;
        dosya::yaz(&Self::tarama_yolu(&self.klasor), &b)?;
        self.son_kayit = self.c.yukseklik();
        Ok(())
    }

    /// Defteri değiştiren `f`yi çalıştırır, defteri diske yazar, ancak ondan sonra yayına alır.
    fn yazip_yayinla<T>(
        &mut self,
        d: &mut Dugum,
        yalniz: bool,
        f: impl FnOnce(&mut Cuzdan, &Dugum) -> Result<(T, Vec<Islem>), CHata>,
    ) -> Result<T, Hata> {
        let ani = self.c.defter_ani();
        let (t, islemler) = match f(&mut self.c, d) {
            Ok(x) => x,
            Err(e) => {
                self.c.defter_don(ani);
                return Err(e.into());
            }
        };
        if !islemler.is_empty() {
            if let Err(e) = self.defteri_yaz() {
                self.c.defter_don(ani);
                return Err(e);
            }
            self.bekleyen.extend(islemler);
            self.yayinla(d, yalniz);
        }
        Ok(t)
    }

    /// Bekleyen işlemleri gizli yoldan yollar. Giden eş yoksa bekler: gelen eşlere doğrudan
    /// duyurmak işlemin kaynağını belli ederdi. `yalniz`: ağın ilk düğümü, eş beklenmez.
    fn yayinla(&mut self, d: &mut Dugum, yalniz: bool) {
        if !yalniz && !d.sap_hazir() {
            return;
        }
        for i in self.bekleyen.drain(..) {
            // Hata (ör. ücret dönemi değişti, havuz dolu) kaybettirmez: işlem defterde durur,
            // `bakim` onu yeniden yayınlar ya da aynı notlarla yeniler.
            let _ = d.yerel_islem(i);
        }
    }

    pub fn gonder(&mut self, d: &mut Dugum, yalniz: bool, adres: &str, tutar: u64, not: &str) -> Result<u64, Hata> {
        self.yazip_yayinla(d, yalniz, |c, d| {
            let i = c.gonder(&d.z, adres, tutar, not)?;
            Ok((c.gonderimler().last().expect("yeni eklendi").no, vec![i]))
        })
    }

    /// Ödemeyi yapar. Önce birleştirme gerekiyorsa başlatır ve `None` verir; ödeme, yolu açılınca
    /// kendiliğinden gider.
    pub fn gonder_planli(&mut self, d: &mut Dugum, yalniz: bool, adres: &str, tutar: u64, not: &str) -> Result<Option<u64>, Hata> {
        if self.plan.is_some() {
            return Err(Hata::PlanVar);
        }
        match self.gonder(d, yalniz, adres, tutar, not) {
            Ok(no) => return Ok(Some(no)),
            Err(Hata::Cuzdan(CHata::BirlestirmeGerekli)) => {}
            Err(e) => return Err(e),
        }
        let mut n = self.c.gereken_not(tutar, d.z.durum().eko.ucret)?;
        let mut toplam = 0;
        while n > 2 {
            n -= (n / 2).min(n - 2).min(AZAMI_BIRLESTIRME);
            toplam += 1;
        }
        self.yazip_yayinla(d, yalniz, |c, d| Ok(((), c.birlestir_hedefli(&d.z, tutar, AZAMI_BIRLESTIRME)?)))?;
        self.plan = Some(Plan { adres: adres.into(), tutar, not_metni: not.into(), tur: 1, toplam });
        Ok(None)
    }

    /// Yeni blokta plana bakar: yol açıldıysa öder, gerekiyorsa bir tur daha birleştirir.
    fn plan_adimi(&mut self, d: &mut Dugum, yalniz: bool) {
        let Some(p) = self.plan.clone() else { return };
        let suren = self.c.gonderimler().iter().filter(|g| g.birlestirme).any(|g| {
            use GonderimDurumu as G;
            matches!(self.c.gonderim_durumu(&d.z, g.no), Some(G::Bekliyor | G::IptalBekliyor | G::UcretArtti | G::KaynakYok))
        });
        let r = match self.gonder(d, yalniz, &p.adres, p.tutar, &p.not_metni) {
            Ok(_) => {
                self.plan = None;
                return;
            }
            Err(Hata::Cuzdan(CHata::BirlestirmeGerekli | CHata::Yetersiz { .. })) if suren => return,
            Err(Hata::Cuzdan(CHata::EsitlenmemisCuzdan)) => return,
            Err(Hata::Cuzdan(CHata::BirlestirmeGerekli)) => {
                self.yazip_yayinla(d, yalniz, |c, d| Ok(((), c.birlestir_hedefli(&d.z, p.tutar, AZAMI_BIRLESTIRME)?)))
            }
            Err(e) => Err(e),
        };
        match r {
            Ok(()) => {
                if let Some(p) = &mut self.plan {
                    p.tur += 1;
                    p.toplam = p.toplam.max(p.tur);
                }
            }
            Err(e) => {
                self.plan = None;
                self.plan_hatasi = Some(e);
            }
        }
    }

    /// Bu cüzdanı ilgilendiren etiketler: notlarımızın nullifier ve taahhütleri, gönderimlerimiz.
    pub fn izlerim(&self) -> HashSet<[u8; OZET_BAYT]> {
        let n = self.c.notlar().iter().flat_map(|n| [ozet_bayt(&n.nf), ozet_bayt(&n.cm)]);
        let n = n.chain(self.c.kilitler().iter().flat_map(|k| [ozet_bayt(&k.nf), ozet_bayt(&k.cm)]));
        n.chain(self.c.gonderimler().iter().flat_map(|g| g.nf().map(|x| ozet_bayt(&x)))).collect()
    }

    /// Takas kilidi: ödeme gibi deftere yazılır, sonra yayınlanır.
    pub fn kilitle(&mut self, d: &mut Dugum, yalniz: bool, adres: &str, tutar: u64, kilit: [u8; 32], iade: u64) -> Result<u64, Hata> {
        self.yazip_yayinla(d, yalniz, |c, d| {
            let i = c.kilitle(&d.z, adres, tutar, kilit, iade, "")?;
            Ok((c.gonderimler().last().expect("yeni eklendi").no, vec![i]))
        })
    }

    /// Sırrı verir; alım bir sonraki blok beklenmeden kurulsun diye bakım yeniden çalışır.
    pub fn kilit_sirri(&mut self, sir: [u8; 32]) -> Result<(), Hata> {
        self.c.kilit_sirri(sir)?;
        self.son_bakim = None;
        Ok(())
    }

    pub fn birlestir(&mut self, d: &mut Dugum, yalniz: bool) -> Result<u64, Hata> {
        self.yazip_yayinla(d, yalniz, |c, d| {
            let i = c.birlestir(&d.z)?;
            Ok((c.gonderimler().last().expect("yeni eklendi").no, vec![i]))
        })
    }

    pub fn iptal(&mut self, d: &mut Dugum, yalniz: bool, no: u64) -> Result<(), Hata> {
        self.yazip_yayinla(d, yalniz, |c, d| Ok(((), vec![c.iptal(&d.z, no)?])))
    }

    pub fn kayit_ver(&mut self, d: &mut Dugum, r: Kayit) {
        let _ = d.yerel_kayit(r.clone());
        self.kayit = Some((r, d.z.yukseklik()));
    }

    pub fn kayit_suruyor(&self) -> bool {
        self.kayit.is_some()
    }

    /// Zincire yetiştirir; uçtaysa bekleyen ödemelere bakar. `hazir`: düğüm ağla eşit.
    pub fn tur(&mut self, d: &mut Dugum, hazir: bool, yalniz: bool) {
        let r = {
            let depo = d.depo.as_ref();
            self.c.esitle_parca(&d.z, &|h| depo.and_then(|x| x.oku(h).ok().flatten()), TUR_BLOK)
        };
        match r {
            Ok(uca_vardi) => {
                self.hata = None;
                if self.c.yukseklik().abs_diff(self.son_kayit) >= KAYIT_ARALIGI {
                    if let Err(e) = self.taramayi_yaz() {
                        self.hata = Some(format!("The wallet file cannot be written to disk: {e}"));
                    }
                }
                if uca_vardi && hazir {
                    self.bakim(d, yalniz);
                }
            }
            Err(CHata::DerinGeriDonus) => self.c.bastan(),
            Err(e) => self.hata = Some(Hata::Cuzdan(e).to_string()),
        }
    }

    fn bakim(&mut self, d: &mut Dugum, yalniz: bool) {
        self.yayinla(d, yalniz);
        let uc = d.z.uc();
        // Yayınlanamayacaksa bakım bekler: süre sayacı boşuna ilerlemesin.
        if self.son_bakim == Some(uc) || !(yalniz || d.sap_hazir()) {
            return;
        }
        match self.yazip_yayinla(d, yalniz, |c, d| Ok(((), c.bakim(&d.z)?))) {
            Ok(()) => {
                self.son_bakim = Some(uc);
                self.plan_adimi(d, yalniz);
            }
            Err(e) => self.hata = Some(e.to_string()),
        }
        let kayitli = d.z.durum().kayitli(&self.c.a.parmak).is_some();
        if kayitli && self.kayit_istegi && std::fs::remove_file(Self::istek_yolu(&self.klasor)).is_ok() {
            self.kayit_istegi = false;
        }
        if let Some((r, h)) = &mut self.kayit {
            let y = d.z.yukseklik();
            if kayitli || d.z.capa_anahtari(&r.capa).is_none() {
                // Girdi ya da süresi doldu. Zincir geri dönüp kayıt düşerse kullanıcı uyarılır.
                self.kayit_yenile = !kayitli;
                self.kayit = None;
            } else if y >= *h + 4 {
                *h = y;
                let _ = d.yerel_kayit(r.clone());
            }
        }
        // Para almak için kayıt otomatiktir: cüzdan zincirle eşit, adres kayıtsız ve süren
        // kayıt yoksa başlar. Kullanıcının bir şey yapması gerekmez; zaman aşımında yenilenir.
        if !kayitli && self.kayit.is_none() {
            self.kayit_yenile = true;
        }
    }

    pub fn durum(&self, d: &Dugum) -> CuzdanDurumu {
        let (azami_gonderim, birlesmeden) = self.c.azami_gonderim(d.z.durum().eko.ucret);
        CuzdanDurumu {
            adres: self.c.adres(),
            kayitli: d.z.durum().kayitli(&self.c.a.parmak).is_some(),
            yukseklik: self.c.yukseklik(),
            bakiye: self.c.bakiye(),
            geri_alinan: self.c.geri_alinanlar().len(),
            hata: self.hata.clone(),
            kayit_suruyor: self.kayit.is_some(),
            azami_gonderim,
            birlesmeden,
            plan: self.plan.clone(),
        }
    }

    pub fn gonderimler(&self, d: &Dugum) -> Vec<GonderimBilgisi> {
        self.c
            .gonderimler()
            .iter()
            .filter_map(|g| {
                Some(GonderimBilgisi {
                    no: g.no,
                    birlestirme: g.birlestirme,
                    alici: wh_cuzdan::adres::kodla(&g.alici),
                    tutar: g.tutar,
                    durum: self.c.gonderim_durumu(&d.z, g.no)?,
                })
            })
            .collect()
    }

    /// Bloktaki ve bekleyen gelen ödemeler (bekleyenler sonda).
    pub fn gelenler(&mut self, d: &Dugum) -> Vec<Gelen> {
        let mut v = self.c.gelenler(&d.z);
        v.extend(self.bekleyen_gelenler(d).into_iter().map(|(_, _, g)| g));
        v
    }

    /// Havuzdaki işlemlerden bize gelenler: işlem, çıktı sırası, ödeme.
    pub fn bekleyen_gelenler(&mut self, d: &Dugum) -> Vec<(Kimlik, usize, Gelen)> {
        let mut eski = std::mem::take(&mut self.gelen_onbellek);
        let mut v = vec![];
        for i in d.havuz.islemler() {
            let id = i.kimlik();
            let g = eski.remove(&id).unwrap_or_else(|| self.c.bekleyen_gelen_yerleri(i));
            v.extend(g.iter().map(|(j, g)| (id, *j, g.clone())));
            self.gelen_onbellek.insert(id, g);
        }
        v
    }
}

#[cfg(test)]
mod testler {
    /// Testlerin geçici klasörleri: aynı önekli ve 1 saatten eski kalıntılar silinir. Son
    /// çalışmanınki incelemek için kalır; aynı anda çalışan başka bir denemeninkine dokunulmaz.
    fn eski_klasorleri_sil(onek: &str) {
        let Ok(it) = std::fs::read_dir(std::env::temp_dir()) else { return };
        for e in it.flatten() {
            let eski = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|y| y.as_secs() > 3600);
            if eski && e.file_name().to_string_lossy().starts_with(onek) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    use std::sync::Arc;

    use wh_ag::mesaj::{Merhaba, Mesaj, PROTOKOL_SURUMU};
    use wh_ag::Eylem;
    use wh_cuzdan::Tohum;
    use wh_zincir::is::TestIsi;
    use wh_zincir::kazici::{kaz, taslak};
    use wh_zincir::{Kurallar, Zincir, COIN};

    use super::*;

    /// Yalnız gelen eş varken ödeme yollanmaz (kaynağı belli olurdu); giden eş gelince gizli
    /// yoldan yollanır. Bu sırada ödeme diskte durur.
    #[test]
    fn giden_es_yokken_odeme_bekler_gelince_gizli_yoldan_gider() {
        let k = Kurallar::yerel();
        eski_klasorleri_sil("wh3-yer-");
        let klasor = std::env::temp_dir().join(format!("wh3-yer-{}", std::process::id()));
        std::fs::create_dir_all(&klasor).unwrap();
        let mut s = k.genesis_zaman;
        let mut d = Dugum::new(Zincir::yeni(k.clone(), Arc::new(TestIsi)), None, s);
        let mut y = Yer::new(Cuzdan::new(&Tohum::yeni(), k.clone()), klasor.clone());
        let mut blok = |d: &mut Dugum, y: &Yer| {
            s += 30;
            let on = d.z.uc();
            let mut b = taslak(&mut d.z, &d.havuz, y.c.odul_ic(&on), s).unwrap();
            assert!(kaz(d.z.pow(), &d.z.rx_anahtar(&on), &mut b, 1_000_000));
            d.yerel_blok(b, s).unwrap();
        };
        for _ in 0..7 {
            blok(&mut d, &y);
        }
        // Kayıt bloğa giremeden eskirse unutulmaz: yenilenmesi istenir. Girerse istenmez.
        // Almayı açma isteği kapanıştan sonra da hatırlanır.
        y.kayit_istendi();
        let y2 = Yer::new(Cuzdan::new(&Tohum::yeni(), k.clone()), klasor.clone());
        assert!(y2.kayit_yenile, "istek diskten okunmalı");
        let eski = y.c.kayit(&d.z).unwrap();
        for _ in 0..d.z.k.capa_penceresi {
            blok(&mut d, &y);
        }
        y.kayit_ver(&mut d, eski);
        y.tur(&mut d, true, true);
        assert!(std::mem::take(&mut y.kayit_yenile) && !y.kayit_suruyor());
        let r = y.c.kayit(&d.z).unwrap();
        y.kayit_ver(&mut d, r);
        blok(&mut d, &y);
        y.tur(&mut d, true, true);
        assert!(!y.kayit_yenile && !y.kayit_suruyor() && y.durum(&d).kayitli);
        assert!(!Yer::new(Cuzdan::new(&Tohum::yeni(), k.clone()), klasor.clone()).kayit_yenile, "kayıt girince istek silinir");
        let selam = Mesaj::Merhaba(Merhaba {
            surum: PROTOKOL_SURUMU,
            ag: d.z.k.ag_kimligi,
            yukseklik: 0,
            toplam_is: 0.into(),
            uc: [0; 32],
            arsiv: false,
        })
        .kodla();
        let simdi = d.z.uc_baslik().zaman;
        let turler = |d: &mut Dugum| {
            std::iter::from_fn(|| d.eylem())
                .filter_map(|e| if let Eylem::Gonder(es, b) = e { Some((es, b[0])) } else { None })
                .collect::<Vec<_>>()
        };
        assert!(d.baglandi(1, false, None, simdi));
        d.mesaj(1, &selam, simdi);
        y.tur(&mut d, true, false);
        turler(&mut d);
        let adres = y.c.adres();
        y.gonder(&mut d, false, &adres, COIN, "").unwrap();
        y.tur(&mut d, true, false);
        assert!(turler(&mut d).iter().all(|(_, t)| ![7, 9, 15].contains(t)), "gelen eşe hiçbir iz verilmemeli");
        assert!(dosya::oku(&Yer::defter_yolu(&klasor)).unwrap().is_some());
        assert!(d.baglandi(2, true, Some("x".into()), simdi));
        d.mesaj(2, &selam, simdi);
        turler(&mut d);
        y.tur(&mut d, true, false);
        let v = turler(&mut d);
        assert!(v.contains(&(2, 15)), "giden eşe gizli yoldan: {v:?}");
        assert!(v.iter().all(|(es, _)| *es == 2));
        let _ = std::fs::remove_dir_all(&klasor);
    }
}
