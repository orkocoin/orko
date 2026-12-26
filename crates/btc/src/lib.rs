//! Orko takasının Bitcoin tarafı.
//!
//! Orko cüzdanı bir Bitcoin cüzdanı değildir: kullanıcı BTC'yi kendi cüzdanından HTLC
//! adresine gönderir; Orko yalnız HTLC'yi izler, sırla alır ya da süre dolunca iade eder
//! ve parayı kullanıcının verdiği adrese yollar.

pub mod electrum;
pub mod htlc;
pub mod spv;
pub mod takas;

pub use bitcoin;
pub use htlc::Htlc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hata {
    Anahtar,
    Imza,
    SirYanlis,
    Yukseklik,
    /// Ücret düşülünce çıktı toz sınırının altında kalıyor.
    TutarAz,
    Ag(String),
    Sunucu(String),
    /// Teklif ya da kabul geçersiz (kullanıcıya gösterilecek metin).
    Teklif(String),
}

impl core::fmt::Display for Hata {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Hata::Teklif(m) => f.write_str(m),
            Hata::Ag(m) => write!(f, "Bitcoin connection: {m}"),
            Hata::Sunucu(m) => write!(f, "Bitcoin server: {m}"),
            Hata::TutarAz => f.write_str("The amount is too small to cover the Bitcoin fee."),
            _ => write!(f, "{self:?}"),
        }
    }
}
impl std::error::Error for Hata {}

/// Orko tohumundan, takasa özel Bitcoin anahtarı (32 bayt gizli değer). Takasın kimliği
/// tekliftedir: cüzdan tohumdan geri kurulsa da teklif koduyla anahtar yeniden bulunur.
pub fn takas_anahtari(tohum: &[u8], kimlik: &[u8]) -> [u8; 32] {
    let mut sayac = 0u32;
    loop {
        let k = wh_temel::kimlik_parcali("wh3/btc-takas", &[tohum, kimlik, &sayac.to_le_bytes()]);
        if bitcoin::secp256k1::SecretKey::from_slice(&k).is_ok() {
            return k;
        }
        sayac += 1;
    }
}

/// Takasın sırrı (yalnız BTC ödeyen taraf üretir).
pub fn takas_sirri(tohum: &[u8], kimlik: &[u8]) -> [u8; 32] {
    wh_temel::kimlik_parcali("wh3/takas-sir", &[tohum, kimlik])
}
