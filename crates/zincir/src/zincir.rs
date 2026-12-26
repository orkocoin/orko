//! Zincir: blok ağacı, en çok iş kuralı, yeniden düzenleme, durum.
//!
//! Bloklar şimdilik bellekte tutulur; diske yazma ve budama 4. adımda (`depo`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use primitive_types::U256;
use rayon::prelude::*;
use wh_kanit::ozet::SIFIR;
use wh_kanit::Kanitci;
use wh_temel::Kimlik;

use crate::ayarlar::Kurallar;
use crate::durum::{Durum, GeriAlma};
use crate::is::{hedef_ac, hedef_sikistir, hedefi_tutar, is_miktari, rx_anahtar_yuksekligi, sonraki_hedef, IsKaniti};
use crate::tipler::{Baslik, Blok, Islem, SakliBlok, BASLIK_SURUMU};
use crate::Hata;

struct BlokKaydi {
    baslik: Baslik,
    /// Tam blok; eski bloklar bellekten atılır (`bellek_siniri`), yalnız başlık kalır.
    blok: Option<Arc<Blok>>,
    yukseklik: u64,
    toplam_is: U256,
    gecersiz: bool,
}

/// `ekle`nin sonucu.
#[derive(Debug, PartialEq, Eq)]
pub enum Sonuc {
    /// Blok zaten biliniyordu.
    ZatenVar,
    /// Yan dalda saklandı; uç değişmedi.
    YanDal,
    /// Uç değişti. `cikan`: ana zincirden düşen bloklar (işlemleri havuza dönebilir).
    UcDegisti { eklenen: Vec<Kimlik>, cikan: Vec<Kimlik> },
    /// Daha çok işli dal var ama çatal noktası geri alma sınırından derin: geçilmedi.
    DerinCatal,
}

/// Yan dal en az bu kadar uzunsa alarm verilir (1-2 blokluk doğal çatallar sıradandır).
pub const ALARM_BOYU: u64 = 3;
/// Uçtaki bloğun işinin 1/8'inden az iş taşıyan yan blok önemsizdir (ucuz blokla oyalama).
const ONEMLI_IS: u64 = 8;
/// Saklanan yan blok sayısının üst sınırı.
const AZAMI_YAN: usize = 4096;

/// Ana zincire rakip, güçlü bir yan dal var. `catal`dan sonraki ödemeler tehlikede.
/// Yalnız uyarıdır: hangi zincirin seçileceğini değiştirmez.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalAlarmi {
    /// Son ortak bloğun yüksekliği.
    pub catal: u64,
    /// Çataldan beri rakibin ve ana zincirin blok sayısı.
    pub rakip_boy: u64,
    pub ana_boy: u64,
    /// Rakibin işi daha çok ama geri alma sınırından derin: bu düğüm geçmez, başkaları
    /// geçmiş olabilir. Ağ bölünmüş sayılmalı.
    pub derin: bool,
}

pub struct Zincir {
    pub k: Kurallar,
    pow: Arc<dyn IsKaniti>,
    kanitci: Arc<Kanitci>,
    bloklar: HashMap<Kimlik, BlokKaydi>,
    /// Ana zincir: yükseklik → kimlik.
    ana: Vec<Kimlik>,
    durum: Durum,
    /// Ana zincirin son blokları için geri alma kayıtları.
    geri: VecDeque<GeriAlma>,
    /// Kanıtı doğrulanmış işlemler (yeniden doğrulamamak için).
    dogrulanmis: HashSet<Kimlik>,
    /// Ana zincirde uçtan bu kadar derin blokların gövdesi bellekten atılır (None: hepsi tutulur).
    bellek_siniri: Option<u64>,
    /// Gövdesi atılmamış en alçak ana zincir yüksekliği.
    bellek_tabani: u64,
    /// Ana zincirde olmayan bloklar (yükseklik, kimlik), geliş sırasıyla.
    yan: Vec<(u64, Kimlik)>,
    azami_yan: usize,
}

pub fn genesis(k: &Kurallar) -> Blok {
    let durum = Durum::baslangic(k);
    let mut b = Blok {
        baslik: Baslik {
            surum: BASLIK_SURUMU,
            onceki: [0; 32],
            icerik_kok: [0; 32],
            durum_kok: durum.kok(),
            zaman: k.genesis_zaman,
            hedef: hedef_sikistir(&k.ilk_hedef),
            nonce: 0,
        },
        odul_ic: SIFIR,
        kayitlar: vec![],
        islemler: vec![],
    };
    b.baslik.icerik_kok = b.icerik_kok();
    b
}

impl Zincir {
    pub fn yeni(k: Kurallar, pow: Arc<dyn IsKaniti>) -> Self {
        Self::kanitciyla(k, pow, Arc::new(Kanitci::new()))
    }

    pub fn kanitciyla(k: Kurallar, pow: Arc<dyn IsKaniti>, kanitci: Arc<Kanitci>) -> Self {
        let g = genesis(&k);
        let id = g.kimlik();
        let mut bloklar = HashMap::new();
        bloklar.insert(
            id,
            BlokKaydi { baslik: g.baslik.clone(), blok: Some(Arc::new(g)), yukseklik: 0, toplam_is: U256::zero(), gecersiz: false },
        );
        let durum = Durum::baslangic(&k);
        Self {
            k,
            pow,
            kanitci,
            bloklar,
            ana: vec![id],
            durum,
            geri: VecDeque::new(),
            dogrulanmis: HashSet::new(),
            bellek_siniri: None,
            bellek_tabani: 0,
            yan: vec![],
            azami_yan: AZAMI_YAN,
        }
    }

    // ------------------------------------------------------------------ okuma

    pub fn yukseklik(&self) -> u64 {
        (self.ana.len() - 1) as u64
    }
    pub fn uc(&self) -> Kimlik {
        *self.ana.last().expect("genesis")
    }
    pub fn uc_baslik(&self) -> &Baslik {
        &self.bloklar[&self.uc()].baslik
    }
    pub fn durum(&self) -> &Durum {
        &self.durum
    }
    pub fn toplam_is(&self) -> U256 {
        self.bloklar[&self.uc()].toplam_is
    }
    pub fn ana_kimlik(&self, h: u64) -> Option<Kimlik> {
        self.ana.get(h as usize).copied()
    }
    /// Bellekteki tam blok (eskiyse diskten okunmalı).
    pub fn blok(&self, id: &Kimlik) -> Option<&Blok> {
        self.bloklar.get(id).and_then(|b| b.blok.as_deref())
    }
    pub fn baslik(&self, id: &Kimlik) -> Option<&Baslik> {
        self.bloklar.get(id).map(|b| &b.baslik)
    }
    /// Bloğa kadar zincirin toplam işi.
    pub fn toplam_is_of(&self, id: &Kimlik) -> Option<U256> {
        self.bloklar.get(id).map(|b| b.toplam_is)
    }
    pub fn yukseklik_of(&self, id: &Kimlik) -> Option<u64> {
        self.bloklar.get(id).map(|b| b.yukseklik)
    }

    /// Uçtan `n` bloktan derin ana zincir bloklarının gövdesini bellekten atar (başlık kalır).
    /// Geri alma için gereken bloklar her zaman tutulur.
    pub fn bellek_siniri(&mut self, n: u64) {
        self.bellek_siniri = Some(n.max(self.k.geri_alma + 1));
        self.bellek_buda();
    }

    fn bellek_buda(&mut self) {
        let Some(n) = self.bellek_siniri else { return };
        let uc = self.yukseklik();
        while self.bellek_tabani + n < uc {
            let id = self.ana[self.bellek_tabani as usize];
            if let Some(b) = self.bloklar.get_mut(&id) {
                b.blok = None;
            }
            self.bellek_tabani += 1;
        }
    }

    /// Yan blokları düzenler. Ana zincire geçmiş olan listeden çıkar (silinmez). Geri alma
    /// sınırından eski olanın gövdesi atılır; başlığı, dal önemliyse alarm için kalır. Bir blok
    /// silinince bütün torunları da silinir: ebeveynsiz blok kalmamalı.
    fn yan_buda(&mut self) {
        let uc = self.yukseklik();
        let sinir = self.k.geri_alma + 1;
        let ana = &self.ana;
        self.yan.retain(|(h, id)| ana.get(*h as usize) != Some(id));
        let fazla = self.yan.len().saturating_sub(self.azami_yan);
        let mut sil: HashSet<Kimlik> = self.yan.iter().take(fazla).map(|(_, id)| *id).collect();
        for (h, id) in &self.yan {
            if h + sinir <= uc {
                if !self.dal_onemli(id) {
                    sil.insert(*id);
                }
                self.bloklar.get_mut(id).expect("yan blok").blok = None;
            }
        }
        if sil.is_empty() {
            return;
        }
        let mut sirali = self.yan.clone();
        sirali.sort_unstable_by_key(|(h, _)| *h);
        for (_, id) in &sirali {
            if sil.contains(&self.bloklar[id].baslik.onceki) {
                sil.insert(*id);
            }
        }
        self.yan.retain(|(_, id)| !sil.contains(id));
        for id in &sil {
            self.bloklar.remove(id);
        }
    }

    /// Saklanacak en çok yan blok sayısı.
    pub fn yan_siniri(&mut self, n: usize) {
        self.azami_yan = n;
        self.yan_buda();
    }

    /// Bloğun kendi işi, uçtaki bloğun işine göre anlamlı mı. Önemli yan bloklar eşlere de
    /// duyurulur ki alarm bütün ağda çalsın.
    pub fn dal_onemli(&self, id: &Kimlik) -> bool {
        let is = |b: &Baslik| is_miktari(&hedef_ac(b.hedef));
        self.bloklar.get(id).is_some_and(|b| is(&b.baslik) >= is(self.uc_baslik()) / ONEMLI_IS)
    }

    /// Güçlü rakip dal varsa en derin çatallı olanı verir. Güçlü: en az `ALARM_BOYU` blok ve
    /// çataldan beri ana zincirin yaptığı işin en az yarısı. Ana zincir arayı açınca söner.
    pub fn catal_alarmi(&self) -> Option<CatalAlarmi> {
        let uc = self.yukseklik();
        let ana_is = self.toplam_is();
        let mut sirali = self.yan.clone();
        sirali.sort_unstable_by_key(|(h, _)| *h);
        let mut catal: HashMap<Kimlik, u64> = HashMap::new();
        let mut en: Option<CatalAlarmi> = None;
        for (h, id) in &sirali {
            let b = &self.bloklar[id];
            if b.gecersiz {
                continue;
            }
            let Some(c) = catal.get(&b.baslik.onceki).copied().or_else(|| {
                (self.ana.get(*h as usize - 1) == Some(&b.baslik.onceki)).then(|| h - 1)
            }) else {
                continue;
            };
            catal.insert(*id, c);
            let ortak = self.bloklar[&self.ana[c as usize]].toplam_is;
            let (rakip, bizim) = (b.toplam_is - ortak, ana_is - ortak);
            if h - c < ALARM_BOYU || rakip < bizim / 2 {
                continue;
            }
            let derin = uc - c > self.k.geri_alma;
            if derin && b.toplam_is <= ana_is {
                // Sınırın ötesinde ve gerideyse bu ağda kimse geçmez.
                continue;
            }
            let a = CatalAlarmi { catal: c, rakip_boy: h - c, ana_boy: uc - c, derin };
            en = Some(match en {
                Some(e) => CatalAlarmi {
                    catal: e.catal.min(c),
                    rakip_boy: if c <= e.catal { a.rakip_boy } else { e.rakip_boy },
                    ana_boy: e.ana_boy.max(a.ana_boy),
                    derin: e.derin || derin,
                },
                None => a,
            });
        }
        en
    }
    pub fn biliniyor(&self, id: &Kimlik) -> bool {
        self.bloklar.contains_key(id)
    }
    pub fn pow(&self) -> &dyn IsKaniti {
        &*self.pow
    }
    pub fn kanitci(&self) -> &Kanitci {
        &self.kanitci
    }

    /// Ana zincirde son `n` bloğun zaman damgalarının ortancası (sıradaki blok bundan büyük olmalı).
    fn ortanca_zaman(&self, ebeveyn: &Kimlik) -> u64 {
        let mut z = vec![];
        let mut id = *ebeveyn;
        while z.len() < self.k.ortanca_sayisi {
            let b = &self.bloklar[&id];
            z.push(b.baslik.zaman);
            if b.yukseklik == 0 {
                break;
            }
            id = b.baslik.onceki;
        }
        z.sort_unstable();
        z[z.len() / 2]
    }

    /// `ebeveyn`in çocuğu için asgari zaman damgası.
    pub fn asgari_zaman(&self, ebeveyn: &Kimlik) -> u64 {
        self.ortanca_zaman(ebeveyn) + 1
    }

    /// `ebeveyn`in çocuğunun hedefi.
    pub fn sonraki_hedef(&self, ebeveyn: &Kimlik) -> U256 {
        let b = &self.bloklar[ebeveyn];
        // Yan blok budanırken torunları da gider: ebeveyn duruyorsa dedesi de durur.
        let dede = (b.yukseklik > 0).then(|| self.bloklar[&b.baslik.onceki].baslik.zaman);
        sonraki_hedef(&self.k, b.yukseklik, b.baslik.zaman, b.baslik.hedef, dede)
    }

    /// `id` bloğunun `h` yüksekliğindeki atası (kendi dalında).
    pub fn ata(&self, id: &Kimlik, h: u64) -> Kimlik {
        let mut cur = *id;
        loop {
            let b = &self.bloklar[&cur];
            if b.yukseklik == h {
                return cur;
            }
            // Ana zincirdeyse doğrudan atla.
            if self.ana.get(b.yukseklik as usize) == Some(&cur) {
                return self.ana[h as usize];
            }
            cur = b.baslik.onceki;
        }
    }

    /// `ebeveyn`in çocuğu için RandomX anahtarı.
    pub fn rx_anahtar(&self, ebeveyn: &Kimlik) -> Kimlik {
        let h = self.bloklar[ebeveyn].yukseklik + 1;
        self.ata(ebeveyn, rx_anahtar_yuksekligi(&self.k, h))
    }

    /// Kayıt çapası: ana zincirde, uçtan geriye `capa_penceresi` blok içinde mi.
    /// Öyleyse damganın RandomX anahtarını verir.
    pub fn capa_anahtari(&self, capa: &Kimlik) -> Option<Kimlik> {
        let b = self.bloklar.get(capa)?;
        if self.ana.get(b.yukseklik as usize) != Some(capa) {
            return None;
        }
        if b.yukseklik + self.k.capa_penceresi <= self.yukseklik() {
            return None;
        }
        Some(self.ana[rx_anahtar_yuksekligi(&self.k, b.yukseklik + 1) as usize])
    }

    // ------------------------------------------------------------------ doğrulama

    /// Başlık denetimi: sürüm, ebeveyn, zaman, hedef, iş.
    fn baslik_denetle(&self, b: &Baslik, simdi: Option<u64>) -> Result<(), Hata> {
        if b.surum != BASLIK_SURUMU {
            return Err(Hata::Surum);
        }
        let ebeveyn = self.bloklar.get(&b.onceki).ok_or(Hata::EbeveynYok)?;
        if ebeveyn.gecersiz {
            return Err(Hata::EbeveynGecersiz);
        }
        if b.zaman < self.asgari_zaman(&b.onceki) {
            return Err(Hata::ZamanEski);
        }
        if let Some(s) = simdi {
            if b.zaman > s + self.k.gelecek_siniri {
                return Err(Hata::ZamanIleride);
            }
        }
        let hedef = self.sonraki_hedef(&b.onceki);
        if b.hedef != hedef_sikistir(&hedef) {
            return Err(Hata::HedefYanlis);
        }
        let oz = self.pow.ozet(&self.rx_anahtar(&b.onceki), &b.kodla());
        if !hedefi_tutar(&oz, &hedef_ac(b.hedef)) {
            return Err(Hata::IsYetersiz);
        }
        Ok(())
    }

    /// Bağlamdan bağımsız gövde denetimi: içerik kökü, boyut, işlem kuralları, kanıtlar.
    fn govde_denetle(&mut self, b: &Blok) -> Result<(), Hata> {
        if b.islemler.len() > self.k.azami_islem || b.kayitlar.len() > self.k.azami_kayit {
            return Err(Hata::BlokBuyuk);
        }
        if b.icerik_kok() != b.baslik.icerik_kok {
            return Err(Hata::IcerikKokYanlis);
        }
        self.kanitlari_dogrula(&b.islemler)
    }

    /// Kanıtları paralel doğrular; daha önce doğrulananları atlar.
    pub fn kanitlari_dogrula(&mut self, islemler: &[Islem]) -> Result<(), Hata> {
        let ag = self.k.ag_kimligi;
        let kanitci = &*self.kanitci;
        let dogrulanmis = &self.dogrulanmis;
        let sonuc: Vec<Result<Option<Kimlik>, Hata>> = islemler
            .par_iter()
            .map(|i| {
                let id = i.kimlik();
                if dogrulanmis.contains(&id) {
                    return Ok(None);
                }
                kanitci.dogrula(&i.acik(&ag), &i.kanit).map_err(Hata::Kanit)?;
                Ok(Some(id))
            })
            .collect();
        for s in sonuc {
            if let Some(id) = s? {
                if self.dogrulanmis.len() > 100_000 {
                    self.dogrulanmis.clear();
                }
                self.dogrulanmis.insert(id);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ ekleme

    /// Ağdan gelen blok. `simdi`: düğümün saati (gelecek sınırı için).
    pub fn ekle(&mut self, blok: Blok, simdi: u64) -> Result<Sonuc, Hata> {
        self.ekle_ic(blok, Some(simdi))
    }

    fn ekle_ic(&mut self, blok: Blok, simdi: Option<u64>) -> Result<Sonuc, Hata> {
        let id = blok.kimlik();
        if let Some(k) = self.bloklar.get(&id) {
            return if k.gecersiz { Err(Hata::BilinenGecersiz) } else { Ok(Sonuc::ZatenVar) };
        }
        self.baslik_denetle(&blok.baslik, simdi)?;
        self.govde_denetle(&blok)?;
        let ebeveyn = &self.bloklar[&blok.baslik.onceki];
        let yukseklik = ebeveyn.yukseklik + 1;
        let toplam_is = ebeveyn.toplam_is + is_miktari(&hedef_ac(blok.baslik.hedef));
        self.bloklar.insert(
            id,
            BlokKaydi { baslik: blok.baslik.clone(), blok: Some(Arc::new(blok)), yukseklik, toplam_is, gecersiz: false },
        );
        let sonuc = if toplam_is > self.toplam_is() { self.yeniden_duzenle(id) } else { Ok(Sonuc::YanDal) };
        if self.ana.get(yukseklik as usize) != Some(&id) {
            self.yan.push((yukseklik, id));
        }
        // Ana zincirden düşenler artık yan daldır: rakip olarak izlenir, eskiyince silinir.
        if let Ok(Sonuc::UcDegisti { cikan, .. }) = &sonuc {
            for c in cikan {
                self.yan.push((self.bloklar[c].yukseklik, *c));
            }
        }
        self.bellek_buda();
        self.yan_buda();
        sonuc
    }

    /// Ana zinciri `hedef` bloğuna taşır.
    fn yeniden_duzenle(&mut self, hedef: Kimlik) -> Result<Sonuc, Hata> {
        // Yeni dalın ana zincirde olmayan blokları (yukarıdan aşağı topla).
        let mut yol = vec![];
        let mut cur = hedef;
        while self.ana.get(self.bloklar[&cur].yukseklik as usize) != Some(&cur) {
            yol.push(cur);
            cur = self.bloklar[&cur].baslik.onceki;
        }
        yol.reverse();
        let catal = self.bloklar[&cur].yukseklik;
        let derinlik = self.yukseklik() - catal;
        if derinlik > self.k.geri_alma || derinlik as usize > self.geri.len() {
            return Ok(Sonuc::DerinCatal);
        }
        // Ana zinciri çatal noktasına geri al.
        let mut cikan = vec![];
        while self.yukseklik() > catal {
            let g = self.geri.pop_back().expect("geri alma kaydı");
            self.durum.geri_al(g);
            cikan.push(self.ana.pop().expect("blok"));
        }
        cikan.reverse();
        // Yeni dalı uygula.
        let mut eklenen = vec![];
        for id in &yol {
            match self.bagla(id) {
                Ok(()) => eklenen.push(*id),
                Err(e) => {
                    self.gecersiz_isaretle(id);
                    // Geri dön: uygulananları al, eski dalı yeniden bağla.
                    while self.yukseklik() > catal {
                        let g = self.geri.pop_back().expect("geri alma kaydı");
                        self.durum.geri_al(g);
                        self.ana.pop();
                    }
                    for eski in &cikan {
                        self.bagla(eski).expect("eski ana zincir geçerliydi");
                    }
                    return Err(e);
                }
            }
        }
        Ok(Sonuc::UcDegisti { eklenen, cikan })
    }

    /// Ucun çocuğu olan bloğu duruma uygular ve ana zincire ekler.
    fn bagla(&mut self, id: &Kimlik) -> Result<(), Hata> {
        let blok = self.bloklar[id].blok.clone().ok_or(Hata::BlokBellekteYok)?;
        debug_assert_eq!(blok.baslik.onceki, self.uc());
        let onceki = self.uc();
        let pow = self.pow.clone();
        let g = {
            let mut d = std::mem::replace(&mut self.durum, Durum::baslangic(&self.k));
            let capa = |c: &Kimlik| self.capa_anahtari(c);
            let r = d.uygula(&self.k, &blok.icerik(), &onceki, &*pow, &capa);
            self.durum = d;
            r?
        };
        if self.durum.kok() != blok.baslik.durum_kok {
            self.durum.geri_al(g);
            return Err(Hata::DurumKokYanlis);
        }
        self.ana.push(*id);
        self.geri.push_back(g);
        while self.geri.len() as u64 > self.k.geri_alma + 1 {
            self.geri.pop_front();
        }
        Ok(())
    }

    fn gecersiz_isaretle(&mut self, id: &Kimlik) {
        // Bloğu ve bilinen bütün torunlarını işaretle.
        let mut kuyruk = vec![*id];
        while let Some(x) = kuyruk.pop() {
            if let Some(b) = self.bloklar.get_mut(&x) {
                b.gecersiz = true;
            }
            for (cid, c) in &self.bloklar {
                if c.baslik.onceki == x && !c.gecersiz {
                    kuyruk.push(*cid);
                }
            }
        }
    }

    /// Diskten yükleme: daha önce doğrulanıp yazılmış blok. İş (RandomX) ve kanıtlar yeniden
    /// denetlenmez (kanıtlar budanmış olabilir); içerik kökü, hedef, zaman ve durum kökü
    /// denetlenir. Disk bozulduysa durum kökü tutmaz ve yükleme durur.
    pub fn yerelden_ekle(&mut self, b: &SakliBlok) -> Result<(), Hata> {
        let onceki = self.uc();
        if b.baslik.onceki != onceki {
            return Err(Hata::EbeveynYok);
        }
        if b.icerik_kok() != b.baslik.icerik_kok {
            return Err(Hata::IcerikKokYanlis);
        }
        if b.baslik.hedef != hedef_sikistir(&self.sonraki_hedef(&onceki)) {
            return Err(Hata::HedefYanlis);
        }
        if b.baslik.zaman < self.asgari_zaman(&onceki) {
            return Err(Hata::ZamanEski);
        }
        let pow = self.pow.clone();
        let mut d = std::mem::replace(&mut self.durum, Durum::baslangic(&self.k));
        let r = {
            let capa = |c: &Kimlik| self.capa_anahtari(c);
            d.uygula(&self.k, &b.icerik(), &onceki, &*pow, &capa)
        };
        self.durum = d;
        let g = r?;
        if self.durum.kok() != b.baslik.durum_kok {
            self.durum.geri_al(g);
            return Err(Hata::DurumKokYanlis);
        }
        let id = b.kimlik();
        let ebeveyn = &self.bloklar[&onceki];
        let kayit = BlokKaydi {
            baslik: b.baslik.clone(),
            blok: b.tam().map(Arc::new),
            yukseklik: ebeveyn.yukseklik + 1,
            toplam_is: ebeveyn.toplam_is + is_miktari(&hedef_ac(b.baslik.hedef)),
            gecersiz: false,
        };
        self.bloklar.insert(id, kayit);
        self.ana.push(id);
        self.geri.push_back(g);
        while self.geri.len() as u64 > self.k.geri_alma + 1 {
            self.geri.pop_front();
        }
        self.bellek_buda();
        Ok(())
    }

    /// Bir blok taslağının durum kökünü hesaplar (uygulayıp geri alarak). Kazıcı kullanır.
    pub fn durum_koku_hesapla(&mut self, blok: &Blok) -> Result<Kimlik, Hata> {
        if blok.baslik.onceki != self.uc() {
            return Err(Hata::EbeveynYok);
        }
        let onceki = self.uc();
        let pow = self.pow.clone();
        let mut d = std::mem::replace(&mut self.durum, Durum::baslangic(&self.k));
        let capa = |c: &Kimlik| self.capa_anahtari(c);
        let r = d.uygula(&self.k, &blok.icerik(), &onceki, &*pow, &capa);
        let sonuc = r.map(|g| {
            let kok = d.kok();
            d.geri_al(g);
            kok
        });
        self.durum = d;
        sonuc
    }
}
