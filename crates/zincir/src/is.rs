//! İş kanıtı: hedef, iş miktarı, ASERT zorluk ayarı, RandomX anahtar takvimi.

use primitive_types::{U256, U512};
use wh_temel::Kimlik;

use crate::ayarlar::Kurallar;

/// İş fonksiyonu. Ana ağda RandomX; testlerde hızlı bir yerine geçen.
pub trait IsKaniti: Send + Sync {
    fn ozet(&self, anahtar: &Kimlik, veri: &[u8]) -> Kimlik;
}

/// Testler ve yerel ağ için: anahtarlı BLAKE3. Ana ağda asla kullanılmaz.
pub struct TestIsi;

impl IsKaniti for TestIsi {
    fn ozet(&self, anahtar: &Kimlik, veri: &[u8]) -> Kimlik {
        wh_temel::kimlik_parcali("wh3/test-isi", &[anahtar, veri])
    }
}

/// Özet, sayı olarak (küçük uçlu) hedeften küçük ya da eşit mi.
pub fn hedefi_tutar(oz: &Kimlik, hedef: &U256) -> bool {
    U256::from_little_endian(oz) <= *hedef
}

/// Bir bloğun iş miktarı: 2^256 / (hedef + 1).
pub fn is_miktari(hedef: &U256) -> U256 {
    if *hedef == U256::MAX {
        return U256::one();
    }
    (!*hedef) / (*hedef + 1) + 1
}

/// Hedefin 4 baytlık sıkıştırılmış biçimi: üst bayt uzunluk, alt 3 bayt mantis.
/// Başlıkta bu biçim durur; uzlaşma hedefi bu biçime yuvarlanmış hâliyle kullanır.
pub fn hedef_sikistir(h: &U256) -> u32 {
    let boy = h.bits().div_ceil(8) as u32;
    let mantis = if boy <= 3 { h.low_u32() << (8 * (3 - boy)) } else { (*h >> (8 * (boy - 3))).low_u32() };
    (boy << 24) | (mantis & 0x00ff_ffff)
}

pub fn hedef_ac(c: u32) -> U256 {
    let boy = c >> 24;
    let mantis = U256::from(c & 0x00ff_ffff);
    if boy <= 3 {
        mantis >> (8 * (3 - boy))
    } else if boy > 32 {
        U256::MAX
    } else {
        mantis << (8 * (boy - 3))
    }
}

/// Hedefi sıkıştırılmış biçime yuvarlar.
pub fn yuvarla(h: &U256) -> U256 {
    hedef_ac(hedef_sikistir(h))
}

/// ASERT (aserti3-2d, çapa = başlangıç bloğu). Ebeveyni `yukseklik`te ve `zaman`da olan
/// bloğun hedefi. Takvim: h yüksekliği genesis_zaman + blok_suresi·h anında beklenir;
/// her yarı ömür kadar geride kalış hedefi iki katına çıkarır (kolaylaştırır).
pub fn asert(k: &Kurallar, ebeveyn_yukseklik: u64, ebeveyn_zaman: u64) -> U256 {
    let fark = ebeveyn_zaman as i128 - k.genesis_zaman as i128 - (k.blok_suresi as i128) * (ebeveyn_yukseklik as i128);
    olcekle(k, k.ilk_hedef, fark)
}

/// Ebeveyni `yukseklik`te ve `zaman`da olan bloğun hedefi. `bekleme_siniri` 0 ise [`asert`].
/// Değilse göreli kip: ebeveynin hedefi, ebeveyn ile dedesi arasındaki süre (en çok
/// `bekleme_siniri`) blok süresinden ne kadar saparsa o kadar ayarlanır. `dede_zaman` yalnız
/// ebeveyn başlangıç bloğuysa `None` olur; o zaman hedef değişmez.
pub fn sonraki_hedef(k: &Kurallar, ebeveyn_yukseklik: u64, ebeveyn_zaman: u64, ebeveyn_hedef: u32, dede_zaman: Option<u64>) -> U256 {
    if k.bekleme_siniri == 0 {
        return asert(k, ebeveyn_yukseklik, ebeveyn_zaman);
    }
    let sure = match dede_zaman {
        Some(d) => (ebeveyn_zaman as i128 - d as i128).min(k.bekleme_siniri as i128),
        None => k.blok_suresi as i128,
    };
    olcekle(k, hedef_ac(ebeveyn_hedef), sure - k.blok_suresi as i128)
}

/// `taban` hedefini 2^(fark / yarı ömür) ile çarpar; sınırlar içinde tutup yuvarlar.
fn olcekle(k: &Kurallar, taban: U256, fark: i128) -> U256 {
    let us = (fark * 65536).div_euclid(k.yari_omur as i128);
    let kayma = us >> 16;
    let kesir = (us & 0xffff) as u128;
    let carpan = 65536u128
        + ((195_766_423_245_049u128 * kesir + 971_821_376u128 * kesir * kesir + 5127u128 * kesir * kesir * kesir + (1u128 << 47))
            >> 48);
    if kayma > 256 {
        return yuvarla(&k.hedef_siniri);
    }
    if kayma < -300 {
        return yuvarla(&U256::one());
    }
    let mut x = U512::from(taban) * U512::from(carpan);
    if kayma >= 0 {
        x <<= kayma as usize;
    } else {
        x >>= (-kayma) as usize;
    }
    x >>= 16;
    let sinir = U512::from(k.hedef_siniri);
    let h = if x > sinir {
        k.hedef_siniri
    } else if x.is_zero() {
        U256::one()
    } else {
        U256::try_from(x).expect("sınırdan küçük")
    };
    yuvarla(&h)
}

/// `yukseklik`teki bloğun RandomX anahtarı olarak kullanılan atanın yüksekliği.
/// Anahtar `rx_donemi` blokta bir değişir ve `rx_gecikme` blok önceden bellidir.
pub fn rx_anahtar_yuksekligi(k: &Kurallar, yukseklik: u64) -> u64 {
    if yukseklik <= k.rx_donemi + k.rx_gecikme {
        0
    } else {
        (yukseklik - k.rx_gecikme - 1) / k.rx_donemi * k.rx_donemi
    }
}
