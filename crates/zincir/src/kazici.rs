//! Blok taslağı kurma ve kazma.

use primitive_types::U256;
use wh_kanit::ozet::Ozet;
use wh_temel::Kimlik;

use crate::havuz::Havuz;
use crate::is::{hedef_ac, hedef_sikistir, hedefi_tutar, IsKaniti};
use crate::tipler::{Baslik, Blok, Kayit, BASLIK_SURUMU};
use crate::zincir::Zincir;
use crate::Hata;

/// Ucun üstüne blok taslağı kurar. `odul_ic`: madencinin ödül notunun iç özeti.
/// `zaman`: madencinin saati; ortancanın altındaysa yukarı çekilir.
pub fn taslak(z: &mut Zincir, havuz: &Havuz, odul_ic: Ozet, zaman: u64) -> Result<Blok, Hata> {
    let onceki = z.uc();
    let (islemler, kayitlar) = havuz.sablon(z.k.azami_islem, z.k.azami_kayit);
    let mut b = Blok {
        baslik: Baslik {
            surum: BASLIK_SURUMU,
            onceki,
            icerik_kok: [0; 32],
            durum_kok: [0; 32],
            zaman: zaman.max(z.asgari_zaman(&onceki)),
            hedef: hedef_sikistir(&z.sonraki_hedef(&onceki)),
            nonce: 0,
        },
        odul_ic,
        kayitlar,
        islemler,
    };
    b.baslik.icerik_kok = b.icerik_kok();
    b.baslik.durum_kok = z.durum_koku_hesapla(&b)?;
    Ok(b)
}

/// Nonce arar. Bulursa `true`. `anahtar`: RandomX anahtarı (`Zincir::rx_anahtar`).
pub fn kaz(pow: &dyn IsKaniti, anahtar: &Kimlik, b: &mut Blok, azami_deneme: u64) -> bool {
    let hedef = hedef_ac(b.baslik.hedef);
    for _ in 0..azami_deneme {
        if hedefi_tutar(&pow.ozet(anahtar, &b.baslik.kodla()), &hedef) {
            return true;
        }
        b.baslik.nonce = b.baslik.nonce.wrapping_add(1);
    }
    false
}

/// Kayıt damgası arar: cihazın küçük işi. Beklenen deneme sayısı `damga`.
pub fn damga_kaz(pow: &dyn IsKaniti, anahtar: &Kimlik, parmak: &Kimlik, capa: &Kimlik, damga: u64) -> u64 {
    let mut nonce = 0u64;
    while !damga_tutar(pow, anahtar, parmak, capa, damga, nonce) {
        nonce += 1;
    }
    nonce
}

pub fn damga_tutar(pow: &dyn IsKaniti, anahtar: &Kimlik, parmak: &Kimlik, capa: &Kimlik, damga: u64, nonce: u64) -> bool {
    let hedef = U256::MAX / U256::from(damga.max(1));
    hedefi_tutar(&pow.ozet(anahtar, &Kayit::damga_verisi(parmak, capa, nonce)), &hedef)
}
