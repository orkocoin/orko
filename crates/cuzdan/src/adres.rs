//! Kısa adres: `orko1` + bech32m(sürüm ‖ parmak izi). ~64 karakter.
//!
//! Parmak izi, zincirde kayıtlı anahtar paketinin BLAKE3 özetidir. Gönderen paketi
//! zincirden bulur ve parmak izinin tuttuğunu denetler.

use bech32::primitives::decode::CheckedHrpstring;
use bech32::{Bech32m, Hrp};
use wh_temel::marka::ADRES_ONEK;
use wh_temel::Kimlik;

use crate::Hata;

pub const ADRES_SURUMU: u8 = 0;

pub fn kodla(parmak: &Kimlik) -> String {
    let hrp = Hrp::parse(ADRES_ONEK).expect("geçerli ön ek");
    let mut veri = Vec::with_capacity(33);
    veri.push(ADRES_SURUMU);
    veri.extend_from_slice(parmak);
    bech32::encode::<Bech32m>(hrp, &veri).expect("kısa veri")
}

/// Adresi çözer. Ön ek, sağlama (bech32m) ve sürüm denetlenir; tek harf hatası yakalanır.
pub fn coz(s: &str) -> Result<Kimlik, Hata> {
    let c = CheckedHrpstring::new::<Bech32m>(s.trim()).map_err(|_| Hata::AdresGecersiz)?;
    if !c.hrp().as_str().eq_ignore_ascii_case(ADRES_ONEK) {
        return Err(Hata::AdresGecersiz);
    }
    let v: Vec<u8> = c.byte_iter().collect();
    if v.len() != 33 || v[0] != ADRES_SURUMU {
        return Err(Hata::AdresGecersiz);
    }
    Ok(v[1..].try_into().unwrap())
}
