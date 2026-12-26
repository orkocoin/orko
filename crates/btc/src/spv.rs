//! Electrum sunucusuna körü körüne güvenmemek için: HTLC'ye yatırılan Bitcoin'in gerçekten
//! bir blokta olduğu, Merkle yolu ve blok başlığının iş kanıtıyla denetlenir. Sahte bir
//! ödeme göstermek için sunucunun gerçek Bitcoin zorluğunda blok kazması gerekir.

use bitcoin::block::Header;
use bitcoin::consensus::encode::deserialize_hex;
use bitcoin::hashes::{sha256d, Hash};
use bitcoin::{Network, Txid};
use serde_json::{json, Value};

use crate::electrum::Electrum;
use crate::Hata;

/// Ana ağda başlık hash'inin en az bu kadar sıfır bitle başlaması istenir. 2026'da bloklar
/// ~78 bitle başlar; 60 bit (~10^18 deneme) sahte başlık üretmeyi anlamsız kılar.
const ANA_AG_SIFIR_BIT: u32 = 60;

fn ters_hex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut b = [0u8; 32];
    for (i, x) in b.iter_mut().enumerate() {
        *x = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    b.reverse();
    Some(b)
}

/// Merkle yolundan kök hesaplar (iç bayt sırasıyla).
pub fn merkle_koku(txid: &Txid, yol: &[[u8; 32]], mut konum: u64) -> [u8; 32] {
    let mut h = txid.to_byte_array();
    for k in yol {
        let mut v = [0u8; 64];
        if konum & 1 == 1 {
            v[..32].copy_from_slice(k);
            v[32..].copy_from_slice(&h);
        } else {
            v[..32].copy_from_slice(&h);
            v[32..].copy_from_slice(k);
        }
        h = sha256d::Hash::hash(&v).to_byte_array();
        konum >>= 1;
    }
    h
}

fn sifir_bit(h: &[u8; 32]) -> u32 {
    // Başlık hash'i küçük-uçlu sayıdır: en anlamlı bayt sonda.
    let mut n = 0;
    for b in h.iter().rev() {
        if *b == 0 {
            n += 8;
        } else {
            return n + b.leading_zeros();
        }
    }
    n
}

/// Başlık kendi hedefini tutuyor mu; ana ağda üstelik gerçekçi bir zorlukta mı.
pub fn baslik_gecerli(b: &Header, ag: Network) -> bool {
    if b.validate_pow(b.target()).is_err() {
        return false;
    }
    ag != Network::Bitcoin || sifir_bit(&b.block_hash().to_byte_array()) >= ANA_AG_SIFIR_BIT
}

/// `txid` işlemi `yukseklik` bloğunda mı: sunucudan Merkle yolu ve başlık alınıp denetlenir.
pub fn blokta_mi<S: std::io::Read + std::io::Write>(e: &mut Electrum<S>, txid: &Txid, yukseklik: u32, ag: Network) -> Result<bool, Hata> {
    let m = e.cagir("blockchain.transaction.get_merkle", json!([txid.to_string(), yukseklik]))?;
    let konum = m.get("pos").and_then(Value::as_u64).ok_or_else(|| Hata::Sunucu("pos".into()))?;
    let yol = m
        .get("merkle")
        .and_then(Value::as_array)
        .ok_or_else(|| Hata::Sunucu("merkle".into()))?
        .iter()
        .map(|x| x.as_str().and_then(ters_hex).ok_or_else(|| Hata::Sunucu("merkle".into())))
        .collect::<Result<Vec<_>, _>>()?;
    if yol.len() > 32 {
        return Ok(false);
    }
    let hex = e.cagir("blockchain.block.header", json!([yukseklik]))?;
    let b: Header = deserialize_hex(hex.as_str().unwrap_or("")).map_err(|_| Hata::Sunucu("başlık".into()))?;
    Ok(baslik_gecerli(&b, ag) && merkle_koku(txid, &yol, konum) == b.merkle_root.to_byte_array())
}
