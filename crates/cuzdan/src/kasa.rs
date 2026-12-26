//! Kasa: tohumun parolayla şifrelenmiş hâli (diskte durur).
//!
//! Biçim: "WH3K" ‖ sürüm ‖ tuz (16) ‖ Argon2id ayarları (bellek KiB, tur, paralellik) ‖
//! ChaCha20-Poly1305(tohum 32) + etiket 16. Başlık doğrulamaya ek veri olarak girer;
//! ayarlarla oynanırsa kasa açılmaz.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use rand::RngExt;
use zeroize::Zeroize;

use crate::anahtar::Tohum;
use crate::Hata;

const SIHIR: &[u8; 4] = b"WH3K";
const SURUM: u8 = 1;
const BASLIK: usize = 4 + 1 + 16 + 12;
pub const KASA_BAYT: usize = BASLIK + 32 + 16;

#[derive(Clone, Copy, Debug)]
pub struct Zorluk {
    pub bellek_kib: u32,
    pub tur: u32,
    pub paralel: u32,
}

impl Zorluk {
    /// Varsayılan: 64 MiB, 3 tur. Telefonda ~0,5–1 sn.
    pub const VARSAYILAN: Zorluk = Zorluk { bellek_kib: 64 * 1024, tur: 3, paralel: 1 };
    /// Yalnız testler için.
    pub const TEST: Zorluk = Zorluk { bellek_kib: 64, tur: 1, paralel: 1 };
}

fn anahtar(parola: &str, tuz: &[u8], z: Zorluk) -> Result<[u8; 32], Hata> {
    let p = Params::new(z.bellek_kib, z.tur, z.paralel, Some(32)).map_err(|_| Hata::KasaBozuk)?;
    let mut k = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, p)
        .hash_password_into(parola.as_bytes(), tuz, &mut k)
        .map_err(|_| Hata::KasaBozuk)?;
    Ok(k)
}

pub fn kilitle(t: &Tohum, parola: &str, z: Zorluk) -> Result<Vec<u8>, Hata> {
    let mut tuz = [0u8; 16];
    rand::rng().fill(&mut tuz);
    let mut v = Vec::with_capacity(KASA_BAYT);
    v.extend_from_slice(SIHIR);
    v.push(SURUM);
    v.extend_from_slice(&tuz);
    v.extend_from_slice(&z.bellek_kib.to_le_bytes());
    v.extend_from_slice(&z.tur.to_le_bytes());
    v.extend_from_slice(&z.paralel.to_le_bytes());
    let mut k = anahtar(parola, &tuz, z)?;
    let s = ChaCha20Poly1305::new_from_slice(&k).expect("32 bayt");
    k.zeroize();
    let c = s.encrypt(&Nonce::default(), Payload { msg: t.bayt(), aad: &v }).map_err(|_| Hata::Sifreleme)?;
    v.extend_from_slice(&c);
    Ok(v)
}

pub fn ac(b: &[u8], parola: &str) -> Result<Tohum, Hata> {
    if b.len() != KASA_BAYT || &b[..4] != SIHIR || b[4] != SURUM {
        return Err(Hata::KasaBozuk);
    }
    let tuz = &b[5..21];
    let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let z = Zorluk { bellek_kib: u(21), tur: u(25), paralel: u(29) };
    // Kasa dosyası dışarıdan değiştirilip düğümü aşırı belleğe zorlamasın.
    if z.bellek_kib > 4 * 1024 * 1024 || z.tur > 64 || z.paralel > 16 {
        return Err(Hata::KasaBozuk);
    }
    let mut k = anahtar(parola, tuz, z)?;
    let s = ChaCha20Poly1305::new_from_slice(&k).expect("32 bayt");
    k.zeroize();
    let mut d = s
        .decrypt(&Nonce::default(), Payload { msg: &b[BASLIK..], aad: &b[..BASLIK] })
        .map_err(|_| Hata::ParolaYanlis)?;
    let t = Tohum::baytlardan(d.as_slice().try_into().map_err(|_| Hata::KasaBozuk)?);
    d.zeroize();
    Ok(t)
}
