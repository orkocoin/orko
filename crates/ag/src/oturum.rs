//! Kuantuma dayanıklı şifreli bağlantı (Tor'un içinde, ayrıca).
//!
//! El sıkışma (kalıcı kimlik yok, her bağlantıda yeni anahtarlar):
//! 1. Başlatan → karşı: ML-KEM-1024 açık anahtarı (1568) ‖ X25519 açık anahtarı (32)
//! 2. Karşı → başlatan: ML-KEM şifreli metni (1568) ‖ X25519 açık anahtarı (32)
//!
//! Ortak sır = özet(ağ kimliği, ML-KEM sırrı, X25519 sırrı, bütün el sıkışma baytları).
//! İki yön için ayrı ChaCha20-Poly1305 anahtarı türetilir. Biri kırılsa (ör. kuantum
//! bilgisayarla X25519) diğeri korur. Yanlış ağdan gelen bağlantının ilk çerçevesi çözülmez.
//!
//! Çerçeve: uzunluk (4, açık, doğrulanan ek veri) ‖ şifreli içerik ‖ etiket (16).
//! Sayaç her çerçevede bir artar; tekrar, sıra değişikliği ve kesip yapıştırma çözülmez.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use ml_kem::ml_kem_1024::{Ciphertext, DecapsulationKey, EncapsulationKey};
use ml_kem::{Decapsulate, KeyExport, Seed};
use rand::RngExt;
use wh_temel::{kimlik, kimlik_parcali, Kimlik};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use crate::mesaj::AZAMI_MESAJ;

pub const EL_BAYT: usize = 1568 + 32;
pub const ETIKET: usize = 16;
/// Şifreli çerçevenin en büyük içeriği.
pub const AZAMI_CERCEVE: usize = AZAMI_MESAJ + ETIKET;

#[derive(Debug, PartialEq, Eq)]
pub enum OturumHatasi {
    ElSikismaBozuk,
    CerceveBozuk,
    CerceveBuyuk,
}

/// Başlatan taraf, karşının yanıtını bekliyor.
pub struct Baslatan {
    dk: DecapsulationKey,
    x: StaticSecret,
    ilk: [u8; EL_BAYT],
}

fn rastgele32() -> [u8; 32] {
    let mut b = [0u8; 32];
    rand::rng().fill(&mut b);
    b
}

pub fn baslat() -> (Baslatan, [u8; EL_BAYT]) {
    let mut tohum = [0u8; 64];
    rand::rng().fill(&mut tohum);
    let dk = DecapsulationKey::from_seed(Seed::from(tohum));
    tohum.zeroize();
    let x = StaticSecret::from(rastgele32());
    let mut ilk = [0u8; EL_BAYT];
    ilk[..1568].copy_from_slice(dk.encapsulation_key().to_bytes().as_slice());
    ilk[1568..].copy_from_slice(PublicKey::from(&x).as_bytes());
    (Baslatan { dk, x, ilk }, ilk)
}

fn turet(ag: &[u8; 4], kem_ss: &[u8], x_ss: &[u8; 32], ilk: &[u8], yanit: &[u8], baslatan: bool) -> Oturum {
    let mut ana = kimlik_parcali("wh3/ag-oturum", &[ag, kem_ss, x_ss, ilk, yanit]);
    let mut ileri = kimlik("wh3/ag-ileri", &ana);
    let mut geri = kimlik("wh3/ag-geri", &ana);
    let ozet = kimlik("wh3/ag-oturum-kimligi", &ana);
    ana.zeroize();
    let (g, a) = if baslatan { (&ileri, &geri) } else { (&geri, &ileri) };
    let o = Oturum {
        gonderen: Gonderen { s: ChaCha20Poly1305::new_from_slice(g).unwrap(), sayac: 0 },
        alan: Alan { s: ChaCha20Poly1305::new_from_slice(a).unwrap(), sayac: 0 },
        kimlik: ozet,
    };
    ileri.zeroize();
    geri.zeroize();
    o
}

/// Karşı taraf: ilk mesajı alır, yanıtı ve oturumu üretir.
pub fn yanitla(ag: &[u8; 4], ilk: &[u8]) -> Result<(Oturum, [u8; EL_BAYT]), OturumHatasi> {
    let ilk: &[u8; EL_BAYT] = ilk.try_into().map_err(|_| OturumHatasi::ElSikismaBozuk)?;
    let ek_b = ilk[..1568].try_into().map_err(|_| OturumHatasi::ElSikismaBozuk)?;
    let ek = EncapsulationKey::new(ek_b).map_err(|_| OturumHatasi::ElSikismaBozuk)?;
    let mut m = rastgele32();
    let (ct, kem_ss) = ek.encapsulate_deterministic(&m.into());
    m.zeroize();
    let x = StaticSecret::from(rastgele32());
    let karsi: [u8; 32] = ilk[1568..].try_into().unwrap();
    let ortak = x.diffie_hellman(&PublicKey::from(karsi));
    if !ortak.was_contributory() {
        return Err(OturumHatasi::ElSikismaBozuk);
    }
    let mut yanit = [0u8; EL_BAYT];
    yanit[..1568].copy_from_slice(ct.as_slice());
    yanit[1568..].copy_from_slice(PublicKey::from(&x).as_bytes());
    let o = turet(ag, kem_ss.as_slice(), ortak.as_bytes(), ilk, &yanit, false);
    Ok((o, yanit))
}

impl Baslatan {
    pub fn bitir(self, ag: &[u8; 4], yanit: &[u8]) -> Result<Oturum, OturumHatasi> {
        let yanit: &[u8; EL_BAYT] = yanit.try_into().map_err(|_| OturumHatasi::ElSikismaBozuk)?;
        let ct = Ciphertext::try_from(&yanit[..1568]).map_err(|_| OturumHatasi::ElSikismaBozuk)?;
        let kem_ss = self.dk.decapsulate(&ct);
        let karsi: [u8; 32] = yanit[1568..].try_into().unwrap();
        let ortak = self.x.diffie_hellman(&PublicKey::from(karsi));
        if !ortak.was_contributory() {
            return Err(OturumHatasi::ElSikismaBozuk);
        }
        Ok(turet(ag, kem_ss.as_slice(), ortak.as_bytes(), &self.ilk, yanit, true))
    }
}

pub struct Oturum {
    pub gonderen: Gonderen,
    pub alan: Alan,
    /// İki tarafta aynı; test ve günlük için.
    pub kimlik: Kimlik,
}

pub struct Gonderen {
    s: ChaCha20Poly1305,
    sayac: u64,
}

pub struct Alan {
    s: ChaCha20Poly1305,
    sayac: u64,
}

fn nonce(sayac: u64) -> Nonce {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&sayac.to_le_bytes());
    n.into()
}

impl Gonderen {
    /// Düz mesajı bir çerçeveye çevirir (uzunluk dahil).
    pub fn sifrele(&mut self, duz: &[u8]) -> Vec<u8> {
        assert!(duz.len() <= AZAMI_MESAJ);
        let boy = ((duz.len() + ETIKET) as u32).to_le_bytes();
        let ct = self.s.encrypt(&nonce(self.sayac), Payload { msg: duz, aad: &boy }).expect("şifreleme");
        self.sayac += 1;
        let mut v = Vec::with_capacity(4 + ct.len());
        v.extend_from_slice(&boy);
        v.extend_from_slice(&ct);
        v
    }
}

impl Alan {
    /// Çerçeve içeriğini (uzunluktan sonrası) çözer.
    pub fn coz(&mut self, govde: &[u8]) -> Result<Vec<u8>, OturumHatasi> {
        if govde.len() > AZAMI_CERCEVE {
            return Err(OturumHatasi::CerceveBuyuk);
        }
        let boy = (govde.len() as u32).to_le_bytes();
        let duz = self
            .s
            .decrypt(&nonce(self.sayac), Payload { msg: govde, aad: &boy })
            .map_err(|_| OturumHatasi::CerceveBozuk)?;
        self.sayac += 1;
        Ok(duz)
    }
}

/// Bayt akışından çerçeveleri ayıklar (TCP parça parça getirir).
#[derive(Default)]
pub struct Cerceveci {
    tampon: Vec<u8>,
}

impl Cerceveci {
    pub fn ekle(&mut self, b: &[u8]) {
        self.tampon.extend_from_slice(b);
    }

    /// Tam bir çerçeve geldiyse içeriğini döndürür.
    pub fn sonraki(&mut self) -> Result<Option<Vec<u8>>, OturumHatasi> {
        if self.tampon.len() < 4 {
            return Ok(None);
        }
        let n = u32::from_le_bytes(self.tampon[..4].try_into().unwrap()) as usize;
        if !(ETIKET..=AZAMI_CERCEVE).contains(&n) {
            return Err(OturumHatasi::CerceveBuyuk);
        }
        if self.tampon.len() < 4 + n {
            return Ok(None);
        }
        let govde = self.tampon[4..4 + n].to_vec();
        self.tampon.drain(..4 + n);
        Ok(Some(govde))
    }
}
