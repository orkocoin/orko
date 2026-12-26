//! Orko · zincir: uzlaşma kuralları, durum, blok ağacı, bekleyen işlem havuzu, kazım.
//!
//! Protokol belgesi: `Orko-Protokol.md` §5–§8.

pub mod ayarlar;
pub mod durum;
pub mod ekonomi;
pub mod havuz;
pub mod is;
pub mod kazici;
pub mod tipler;
pub mod zincir;

pub use ayarlar::{Ag, Kurallar, COIN};
pub use havuz::Havuz;
pub use zincir::{genesis, CatalAlarmi, Sonuc, Zincir};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hata {
    // Başlık
    Surum,
    EbeveynYok,
    EbeveynGecersiz,
    BilinenGecersiz,
    ZamanEski,
    ZamanIleride,
    HedefYanlis,
    IsYetersiz,
    // Gövde
    BlokBuyuk,
    IcerikKokYanlis,
    DurumKokYanlis,
    /// Gereken blok gövdesi bellekte değil (diskten okunmalı).
    BlokBellekteYok,
    Kanit(wh_kanit::Hata),
    // Durum
    CapaGecersiz,
    UcretYanlis,
    CiftHarcama,
    PaketBozuk,
    ZatenKayitli,
    DamgaYetersiz,
    AgacDolu,
    /// Takas kilidinin iade dalı, iade yüksekliğinden önce kullanıldı.
    KilitAcilmadi,
    /// Bekleme havuzu dolu; sonra yeniden denenmeli.
    HavuzDolu,
}

impl core::fmt::Display for Hata {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Hata {}
