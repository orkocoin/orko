//! Kanonik bayt kodlaması.
//!
//! Kural: her değerin tek bir doğru kodlaması vardır. Okuyucu fazla bayt, eksik bayt
//! ya da kanonik olmayan değer görürse hata verir. Böylece aynı nesnenin iki farklı
//! kimliği olamaz.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KodHatasi {
    /// Veri beklenenden önce bitti.
    Eksik,
    /// Okuma bitti ama veri artıyor.
    FazlaVeri,
    /// Değer geçerli ama kanonik değil, ya da izin verilen aralıkta değil.
    KanonikDegil,
    /// Uzunluk sınırı aşıldı.
    CokUzun,
}

impl core::fmt::Display for KodHatasi {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let m = match self {
            KodHatasi::Eksik => "veri eksik",
            KodHatasi::FazlaVeri => "fazla veri",
            KodHatasi::KanonikDegil => "kanonik olmayan kodlama",
            KodHatasi::CokUzun => "uzunluk sınırı aşıldı",
        };
        f.write_str(m)
    }
}
impl std::error::Error for KodHatasi {}

#[derive(Default)]
pub struct Yazici {
    pub v: Vec<u8>,
}

impl Yazici {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn u8(&mut self, x: u8) -> &mut Self {
        self.v.push(x);
        self
    }
    pub fn u32(&mut self, x: u32) -> &mut Self {
        self.v.extend_from_slice(&x.to_le_bytes());
        self
    }
    pub fn u64(&mut self, x: u64) -> &mut Self {
        self.v.extend_from_slice(&x.to_le_bytes());
        self
    }
    pub fn bayt(&mut self, b: &[u8]) -> &mut Self {
        self.v.extend_from_slice(b);
        self
    }
    /// Uzunluğu (u32) önde yazılan bayt dizisi.
    pub fn uzunluklu(&mut self, b: &[u8]) -> &mut Self {
        self.u32(b.len() as u32);
        self.bayt(b)
    }
    pub fn bitir(self) -> Vec<u8> {
        self.v
    }
}

pub struct Okuyucu<'a> {
    b: &'a [u8],
}

impl<'a> Okuyucu<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b }
    }
    pub fn kalan(&self) -> usize {
        self.b.len()
    }
    pub fn al(&mut self, n: usize) -> Result<&'a [u8], KodHatasi> {
        if self.b.len() < n {
            return Err(KodHatasi::Eksik);
        }
        let (a, k) = self.b.split_at(n);
        self.b = k;
        Ok(a)
    }
    pub fn dizi<const N: usize>(&mut self) -> Result<[u8; N], KodHatasi> {
        Ok(self.al(N)?.try_into().expect("uzunluk denetlendi"))
    }
    pub fn u8(&mut self) -> Result<u8, KodHatasi> {
        Ok(self.al(1)?[0])
    }
    pub fn u32(&mut self) -> Result<u32, KodHatasi> {
        Ok(u32::from_le_bytes(self.dizi()?))
    }
    pub fn u64(&mut self) -> Result<u64, KodHatasi> {
        Ok(u64::from_le_bytes(self.dizi()?))
    }
    /// Uzunluğu önde yazılı bayt dizisi; `azami` baytı aşamaz.
    pub fn uzunluklu(&mut self, azami: usize) -> Result<&'a [u8], KodHatasi> {
        let n = self.u32()? as usize;
        if n > azami {
            return Err(KodHatasi::CokUzun);
        }
        self.al(n)
    }
    /// Okuma tamamlandı: artan bayt varsa hata.
    pub fn bitti(&self) -> Result<(), KodHatasi> {
        if self.b.is_empty() {
            Ok(())
        } else {
            Err(KodHatasi::FazlaVeri)
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn gidip_gelir() {
        let mut y = Yazici::new();
        y.u8(7).u32(9).u64(u64::MAX).uzunluklu(b"abc");
        let v = y.bitir();
        let mut o = Okuyucu::new(&v);
        assert_eq!(o.u8().unwrap(), 7);
        assert_eq!(o.u32().unwrap(), 9);
        assert_eq!(o.u64().unwrap(), u64::MAX);
        assert_eq!(o.uzunluklu(3).unwrap(), b"abc");
        o.bitti().unwrap();
    }

    #[test]
    fn eksik_fazla_ve_uzun_reddedilir() {
        assert_eq!(Okuyucu::new(&[1, 2]).u32(), Err(KodHatasi::Eksik));
        let o = Okuyucu::new(&[1]);
        assert_eq!(o.bitti(), Err(KodHatasi::FazlaVeri));
        let mut y = Yazici::new();
        y.uzunluklu(&[0; 10]);
        let v = y.bitir();
        assert_eq!(Okuyucu::new(&v).uzunluklu(9), Err(KodHatasi::CokUzun));
    }
}
