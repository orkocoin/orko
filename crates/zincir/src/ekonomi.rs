//! Blok ödülü, dönemlik tek ücret, kayıt damgasının zorluğu.

use crate::ayarlar::Kurallar;

/// Blok ödülü: max(taban, (ana_arz − dağıtılan) >> kaydırma). Yarılanma sıçraması yok;
/// ödül her blokta çok az azalır ve sonunda tabana oturur.
pub fn blok_odulu(k: &Kurallar, dagitilan: u64) -> u64 {
    (k.ana_arz.saturating_sub(dagitilan) >> k.odul_kaydirma).max(k.taban_odul)
}

/// Dönemlik ayar adımı: %12,5, en az 1 (küçük değerler takılı kalmasın).
fn adim(x: u64) -> u64 {
    (x / 8).max(1)
}

/// Durumun ekonomi kısmı. Küçük ve kopyalanabilir; geri almada bütünüyle saklanır.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ekonomi {
    /// Şimdiye kadar basılan toplam ödül (ücretler yeni para değildir).
    pub dagitilan: u64,
    /// Bu dönemin ücreti: her işlem tam olarak bunu öder.
    pub ucret: u64,
    /// Önceki dönemin ücreti; `gecis_bitis` yüksekliğine kadar o da kabul edilir.
    pub onceki_ucret: u64,
    pub gecis_bitis: u64,
    /// Kayıt damgasının beklenen deneme sayısı.
    pub damga: u64,
    /// Dönem içinde toplanan işlem ve kayıt sayıları.
    pub donem_islem: u64,
    pub donem_kayit: u64,
}

impl Ekonomi {
    pub fn baslangic(k: &Kurallar) -> Self {
        Self {
            dagitilan: 0,
            ucret: k.ilk_ucret,
            onceki_ucret: k.ilk_ucret,
            gecis_bitis: 0,
            damga: k.ilk_damga,
            donem_islem: 0,
            donem_kayit: 0,
        }
    }

    /// `yukseklik`teki blokta bu ücret geçerli mi.
    pub fn ucret_gecerli(&self, yukseklik: u64, ucret: u64) -> bool {
        ucret == self.ucret || (yukseklik <= self.gecis_bitis && ucret == self.onceki_ucret)
    }

    /// Blok uygulandıktan sonra: ödülü say, dönem sonuysa ücreti ve damgayı ayarla.
    pub fn blok_sonrasi(&mut self, k: &Kurallar, yukseklik: u64, islem: usize, kayit: usize, odul: u64) {
        self.dagitilan = self.dagitilan.saturating_add(odul);
        self.donem_islem += islem as u64;
        self.donem_kayit += kayit as u64;
        if yukseklik > 0 && yukseklik.is_multiple_of(k.ucret_donemi) {
            let kapasite = k.ucret_donemi * k.azami_islem as u64;
            let yeni = if self.donem_islem * 2 > kapasite {
                self.ucret + adim(self.ucret)
            } else if self.donem_islem * 4 < kapasite {
                self.ucret.saturating_sub(adim(self.ucret)).max(k.asgari_ucret)
            } else {
                self.ucret
            };
            self.onceki_ucret = self.ucret;
            self.ucret = yeni;
            self.gecis_bitis = yukseklik + k.ucret_gecisi;

            let kayit_kap = k.ucret_donemi * k.azami_kayit as u64;
            if self.donem_kayit * 2 > kayit_kap {
                self.damga += adim(self.damga);
            } else if self.donem_kayit * 4 < kayit_kap {
                self.damga = self.damga.saturating_sub(adim(self.damga)).max(k.asgari_damga);
            }
            self.donem_islem = 0;
            self.donem_kayit = 0;
        }
    }

    pub fn bayt(&self) -> [u8; 56] {
        let mut b = [0u8; 56];
        for (i, x) in [
            self.dagitilan,
            self.ucret,
            self.onceki_ucret,
            self.gecis_bitis,
            self.damga,
            self.donem_islem,
            self.donem_kayit,
        ]
        .iter()
        .enumerate()
        {
            b[8 * i..8 * i + 8].copy_from_slice(&x.to_le_bytes());
        }
        b
    }
}
