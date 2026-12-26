//! Zarf: alıcıya şifreli not bilgisi.
//!
//! İki anahtar anlaşması birlikte kullanılır: ML-KEM-1024 (kuantuma dayanıklı) ve X25519
//! (klasik). Ortak anahtar ikisinden ve şifreli metinlerden türetilir; biri kırılsa bile
//! öteki ayakta kaldıkça zarf güvendedir.
//!
//! Biçim: ML-KEM şifreli metni (1568) ‖ X25519 geçici anahtarı (32) ‖
//! ChaCha20-Poly1305(tutar 8 ‖ rcm 28 ‖ not alanı 128) + etiket 16 = 1780 bayt.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use ml_kem::ml_kem_1024::Ciphertext;
use ml_kem::Decapsulate;
use p3_field::PrimeField32;
use rand::RngExt;
use wh_kanit::ozet::{f, Rcm, F, RCM_N};
use wh_temel::kimlik_parcali;
use wh_zincir::tipler::{AnahtarPaketi, ZARF_BAYT};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use crate::anahtar::{ek_coz, Anahtarlar};
use crate::Hata;

pub const NOT_ALANI: usize = 128;
const KEM_CT: usize = 1568;
const DUZ: usize = 8 + 4 * RCM_N + NOT_ALANI;
const _: () = assert!(KEM_CT + 32 + DUZ + 16 == ZARF_BAYT);

/// Zarfın içindeki bilgi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotBilgisi {
    pub tutar: u64,
    pub rcm: Rcm,
    pub not_alani: [u8; NOT_ALANI],
}

fn anahtar_turet(kem_ss: &[u8], x_ss: &[u8; 32], kem_ct: &[u8], x_gecici: &[u8; 32], x_alici: &[u8; 32]) -> [u8; 32] {
    kimlik_parcali("wh3/zarf", &[kem_ss, x_ss, kem_ct, x_gecici, x_alici])
}

fn duz_kodla(n: &NotBilgisi) -> [u8; DUZ] {
    let mut b = [0u8; DUZ];
    b[..8].copy_from_slice(&n.tutar.to_le_bytes());
    for (i, x) in n.rcm.iter().enumerate() {
        b[8 + 4 * i..12 + 4 * i].copy_from_slice(&x.as_canonical_u32().to_le_bytes());
    }
    b[8 + 4 * RCM_N..].copy_from_slice(&n.not_alani);
    b
}

fn duz_coz(b: &[u8]) -> Option<NotBilgisi> {
    let tutar = u64::from_le_bytes(b[..8].try_into().ok()?);
    let mut rcm = [F::default(); RCM_N];
    for (i, r) in rcm.iter_mut().enumerate() {
        let x = u32::from_le_bytes(b[8 + 4 * i..12 + 4 * i].try_into().ok()?);
        if x >= 0x7f00_0001 {
            return None;
        }
        *r = f(x);
    }
    Some(NotBilgisi { tutar, rcm, not_alani: b[8 + 4 * RCM_N..].try_into().ok()? })
}

/// Notu alıcının paketine şifreler.
pub fn kapat(paket: &AnahtarPaketi, n: &NotBilgisi) -> Result<Box<[u8; ZARF_BAYT]>, Hata> {
    let ek = ek_coz(paket)?;
    let mut m = [0u8; 32];
    rand::rng().fill(&mut m);
    let (ct, kem_ss) = ek.encapsulate_deterministic(&m.into());
    m.zeroize();
    let mut g = [0u8; 32];
    rand::rng().fill(&mut g);
    let gecici = StaticSecret::from(g);
    g.zeroize();
    let x_gecici = PublicKey::from(&gecici).to_bytes();
    let x_alici = paket.x25519();
    let x_ss = gecici.diffie_hellman(&PublicKey::from(x_alici)).to_bytes();
    let mut anahtar = anahtar_turet(kem_ss.as_slice(), &x_ss, ct.as_slice(), &x_gecici, &x_alici);
    let sifre = ChaCha20Poly1305::new_from_slice(&anahtar).expect("32 bayt");
    anahtar.zeroize();
    let mut duz = duz_kodla(n);
    // Anahtar her zarfta tektir; sabit nonce güvenlidir.
    let sifreli = sifre
        .encrypt(&Nonce::default(), Payload { msg: &duz, aad: b"wh3/zarf" })
        .map_err(|_| Hata::Sifreleme)?;
    duz.zeroize();
    let mut z = Box::new([0u8; ZARF_BAYT]);
    z[..KEM_CT].copy_from_slice(ct.as_slice());
    z[KEM_CT..KEM_CT + 32].copy_from_slice(&x_gecici);
    z[KEM_CT + 32..].copy_from_slice(&sifreli);
    Ok(z)
}

/// Zarfı açmayı dener. Bu anahtarlara ait değilse `None`.
pub fn ac(a: &Anahtarlar, z: &[u8; ZARF_BAYT]) -> Option<NotBilgisi> {
    let ct = Ciphertext::try_from(&z[..KEM_CT]).ok()?;
    let kem_ss = a.dk().decapsulate(&ct);
    let x_gecici: [u8; 32] = z[KEM_CT..KEM_CT + 32].try_into().ok()?;
    let x_ss = a.x_gizli().diffie_hellman(&PublicKey::from(x_gecici)).to_bytes();
    let mut anahtar = anahtar_turet(kem_ss.as_slice(), &x_ss, &z[..KEM_CT], &x_gecici, &a.x_acik);
    let sifre = ChaCha20Poly1305::new_from_slice(&anahtar).ok()?;
    anahtar.zeroize();
    let duz = sifre.decrypt(&Nonce::default(), Payload { msg: &z[KEM_CT + 32..], aad: b"wh3/zarf" }).ok()?;
    duz_coz(&duz)
}
