//! Tohum (24 kelime) ve ondan türeyen anahtarlar.
//!
//! Tohum 256 bit entropidir. Bütün anahtarlar ondan belirlenimci türetilir; tohumu bilen
//! cüzdanı her yerde aynen geri kurar.

use ml_kem::ml_kem_1024::{DecapsulationKey, EncapsulationKey};
use ml_kem::{KeyExport, Seed};
use rand::RngExt;
use wh_kanit::ozet::{apk, nk, ozet_turet, Ozet};
use wh_temel::{kimlik, kimlik_parcali, Kimlik};
use wh_zincir::tipler::{AnahtarPaketi, MLKEM_EK_BAYT};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::Hata;

/// 256 bitlik tohum. Bellekten çıkarken silinir.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Tohum([u8; 32]);

impl Tohum {
    /// İşletim sisteminin rastgeleliğiyle yeni tohum.
    pub fn yeni() -> Self {
        let mut b = [0u8; 32];
        rand::rng().fill(&mut b);
        Self(b)
    }

    pub fn baytlardan(b: [u8; 32]) -> Self {
        Self(b)
    }

    pub fn bayt(&self) -> &[u8; 32] {
        &self.0
    }

    /// 24 kelime (BIP39 İngilizce listesi; son kelime sağlama içerir).
    pub fn kelimeler(&self) -> Vec<String> {
        bip39::Mnemonic::from_entropy(&self.0)
            .expect("32 bayt geçerli entropi")
            .words()
            .map(|w| w.to_string())
            .collect()
    }

    /// Kelimelerden geri kurar. Yalnız 24 kelime kabul edilir; yanlış kelime ya da tutmayan
    /// sağlama hata verir.
    pub fn kelimelerden(metin: &str) -> Result<Self, Hata> {
        let temiz: Vec<String> = metin.split_whitespace().map(|w| w.to_lowercase()).collect();
        if temiz.len() != 24 {
            return Err(Hata::KelimeSayisi);
        }
        let m = bip39::Mnemonic::parse_in_normalized(bip39::Language::English, &temiz.join(" "))
            .map_err(|_| Hata::KelimeGecersiz)?;
        let e = m.to_entropy();
        Ok(Self(e.as_slice().try_into().map_err(|_| Hata::KelimeGecersiz)?))
    }
}

/// Bir hesabın bütün anahtarları.
pub struct Anahtarlar {
    pub hesap: u32,
    pub sk: Ozet,
    pub nk: Ozet,
    pub apk: Ozet,
    x_gizli: StaticSecret,
    pub x_acik: [u8; 32],
    dk: DecapsulationKey,
    pub paket: AnahtarPaketi,
    /// Adres parmak izi.
    pub parmak: Kimlik,
}

impl Anahtarlar {
    pub fn turet(t: &Tohum, hesap: u32) -> Self {
        let ana = kimlik("wh3/cuzdan-ana", t.bayt());
        let hk = kimlik_parcali("wh3/hesap", &[&ana, &hesap.to_le_bytes()]);
        let sk = ozet_turet("wh3/sk", &hk);
        let x_gizli = StaticSecret::from(kimlik("wh3/x25519", &hk));
        let x_acik = PublicKey::from(&x_gizli).to_bytes();
        let mut tohum = [0u8; 64];
        tohum[..32].copy_from_slice(&kimlik("wh3/mlkem-d", &hk));
        tohum[32..].copy_from_slice(&kimlik("wh3/mlkem-z", &hk));
        let dk = DecapsulationKey::from_seed(Seed::from(tohum));
        tohum.zeroize();
        let ek: [u8; MLKEM_EK_BAYT] = dk.encapsulation_key().to_bytes().as_slice().try_into().expect("1568 bayt");
        let a = apk(&sk);
        let paket = AnahtarPaketi::yeni(&a, &x_acik, &ek);
        let parmak = paket.parmak_izi();
        Self { hesap, sk, nk: nk(&sk), apk: a, x_gizli, x_acik, dk, paket, parmak }
    }

    pub(crate) fn x_gizli(&self) -> &StaticSecret {
        &self.x_gizli
    }

    pub(crate) fn dk(&self) -> &DecapsulationKey {
        &self.dk
    }
}

/// Paketteki ML-KEM anahtarını kullanılabilir hâle getirir (FIPS 203 denetimiyle).
pub(crate) fn ek_coz(paket: &AnahtarPaketi) -> Result<EncapsulationKey, Hata> {
    let k = paket.mlkem_ek().try_into().map_err(|_| Hata::PaketBozuk)?;
    EncapsulationKey::new(k).map_err(|_| Hata::PaketBozuk)
}
