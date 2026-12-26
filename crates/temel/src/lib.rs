//! Orko · ortak temel: isimler, bayt kodlaması, özet fonksiyonu.
//!
//! Protokol belgesi: `Orko-Protokol.md`.

pub mod kod;
pub mod marka;

/// 32 baytlık kimlik (blok, işlem, adres parmak izi).
pub type Kimlik = [u8; 32];

/// Alan ayrımlı BLAKE3-256. Aynı veri farklı `alan` ile asla aynı özeti vermez.
///
/// `alan` protokol sabiti olmalı (ör. `"wh3/blok"`); isim değişse bile değişmez.
pub fn kimlik(alan: &str, veri: &[u8]) -> Kimlik {
    blake3::Hasher::new_derive_key(alan).update(veri).finalize().into()
}

/// Birden çok parçayı sırayla özetler. Her parçanın uzunluğu da özete girer,
/// böylece `["ab","c"]` ile `["a","bc"]` farklı sonuç verir.
pub fn kimlik_parcali(alan: &str, parcalar: &[&[u8]]) -> Kimlik {
    let mut h = blake3::Hasher::new_derive_key(alan);
    for p in parcalar {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize().into()
}

/// Alan ayrımlı, istenen uzunlukta çıktı (XOF).
pub fn genisletilmis(alan: &str, veri: &[u8], cikti: &mut [u8]) {
    let mut h = blake3::Hasher::new_derive_key(alan);
    h.update(veri);
    h.finalize_xof().fill(cikti);
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn alanlar_ayrisir() {
        assert_ne!(kimlik("wh3/a", b"x"), kimlik("wh3/b", b"x"));
        assert_eq!(kimlik("wh3/a", b"x"), kimlik("wh3/a", b"x"));
    }

    #[test]
    fn parca_sinirlari_ozete_girer() {
        assert_ne!(
            kimlik_parcali("wh3/t", &[b"ab", b"c"]),
            kimlik_parcali("wh3/t", &[b"a", b"bc"])
        );
    }
}
