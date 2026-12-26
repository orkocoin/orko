//! En küçük Electrum istemcisi (satır başına bir JSON-RPC). Akış dışarıdan verilir: uygulama
//! Tor'un SOCKS kapısından açılmış bir bağlantı geçirir, böylece Bitcoin sorguları da IP
//! adresini göstermez.
//!
//! Güven: Electrum sunucusu yalan söyleyebilir (olmayan bir ödeme, yanlış yükseklik). Takas
//! akışı bu yüzden iki ayrı sunucunun aynı şeyi söylemesini ve yeterli onayı bekler
//! (`takas` modülü).

use std::io::{Read, Write};

use bitcoin::consensus::encode::{deserialize_hex, serialize_hex};
use bitcoin::{OutPoint, ScriptBuf, Transaction, Txid};
use serde_json::{json, Value};

use crate::htlc::betik_ozeti;
use crate::Hata;

/// Bir yanıt satırının en büyük boyu (büyük işlemler ~1 MB onaltılı olabilir).
const AZAMI_SATIR: usize = 4 << 20;

pub struct Electrum<S: Read + Write> {
    akim: S,
    tampon: Vec<u8>,
    no: u64,
}

/// HTLC adresine gelmiş harcanmamış bir çıktı.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cikti {
    pub nokta: OutPoint,
    pub tutar: u64,
    /// 0: henüz blokta değil.
    pub yukseklik: u32,
}

/// Betiğin geçmişindeki bir işlem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gecmis {
    pub txid: Txid,
    pub yukseklik: i64,
}

impl<S: Read + Write> Electrum<S> {
    /// Bağlanır ve sürümü konuşur.
    pub fn new(akim: S) -> Result<Self, Hata> {
        let mut e = Self { akim, tampon: Vec::new(), no: 0 };
        e.cagir("server.version", json!(["orko", "1.4"]))?;
        Ok(e)
    }

    fn satir_oku(&mut self) -> Result<Vec<u8>, Hata> {
        loop {
            if let Some(i) = self.tampon.iter().position(|&b| b == b'\n') {
                let satir = self.tampon[..i].to_vec();
                self.tampon.drain(..=i);
                return Ok(satir);
            }
            if self.tampon.len() > AZAMI_SATIR {
                return Err(Hata::Sunucu("yanıt çok uzun".into()));
            }
            let mut b = [0u8; 8192];
            let n = self.akim.read(&mut b).map_err(|e| Hata::Ag(e.to_string()))?;
            if n == 0 {
                return Err(Hata::Ag("bağlantı kapandı".into()));
            }
            self.tampon.extend_from_slice(&b[..n]);
        }
    }

    pub fn cagir(&mut self, yontem: &str, params: Value) -> Result<Value, Hata> {
        self.no += 1;
        let istek = json!({"jsonrpc": "2.0", "id": self.no, "method": yontem, "params": params});
        let mut b = serde_json::to_vec(&istek).expect("json");
        b.push(b'\n');
        self.akim.write_all(&b).map_err(|e| Hata::Ag(e.to_string()))?;
        self.akim.flush().map_err(|e| Hata::Ag(e.to_string()))?;
        loop {
            let satir = self.satir_oku()?;
            let v: Value = serde_json::from_slice(&satir).map_err(|_| Hata::Sunucu("bozuk json".into()))?;
            // Abonelik bildirimleri ve başka yanıtlar atlanır.
            if v.get("id").and_then(Value::as_u64) != Some(self.no) {
                continue;
            }
            if let Some(h) = v.get("error").filter(|h| !h.is_null()) {
                return Err(Hata::Sunucu(h.to_string()));
            }
            return v.get("result").cloned().ok_or_else(|| Hata::Sunucu("sonuç yok".into()));
        }
    }

    /// Zincir ucunun yüksekliği.
    pub fn yukseklik(&mut self) -> Result<u32, Hata> {
        let v = self.cagir("blockchain.headers.subscribe", json!([]))?;
        v.get("height").and_then(Value::as_u64).map(|h| h as u32).ok_or_else(|| Hata::Sunucu("yükseklik".into()))
    }

    /// Bir çıktı betiğine gelmiş, harcanmamış çıktılar.
    pub fn harcanmamis(&mut self, betik: &ScriptBuf) -> Result<Vec<Cikti>, Hata> {
        let v = self.cagir("blockchain.scripthash.listunspent", json!([betik_ozeti(betik)]))?;
        let liste = v.as_array().ok_or_else(|| Hata::Sunucu("liste".into()))?;
        liste
            .iter()
            .map(|c| {
                let txid: Txid = c.get("tx_hash").and_then(Value::as_str).and_then(|s| s.parse().ok()).ok_or_else(|| Hata::Sunucu("txid".into()))?;
                let vout = c.get("tx_pos").and_then(Value::as_u64).ok_or_else(|| Hata::Sunucu("tx_pos".into()))? as u32;
                let tutar = c.get("value").and_then(Value::as_u64).ok_or_else(|| Hata::Sunucu("value".into()))?;
                let yukseklik = c.get("height").and_then(Value::as_i64).unwrap_or(0).max(0) as u32;
                Ok(Cikti { nokta: OutPoint { txid, vout }, tutar, yukseklik })
            })
            .collect()
    }

    /// Betiği ilgilendiren bütün işlemler (harcayanlar dahil).
    pub fn gecmis(&mut self, betik: &ScriptBuf) -> Result<Vec<Gecmis>, Hata> {
        let v = self.cagir("blockchain.scripthash.get_history", json!([betik_ozeti(betik)]))?;
        let liste = v.as_array().ok_or_else(|| Hata::Sunucu("liste".into()))?;
        liste
            .iter()
            .map(|c| {
                let txid: Txid = c.get("tx_hash").and_then(Value::as_str).and_then(|s| s.parse().ok()).ok_or_else(|| Hata::Sunucu("txid".into()))?;
                Ok(Gecmis { txid, yukseklik: c.get("height").and_then(Value::as_i64).unwrap_or(0) })
            })
            .collect()
    }

    /// İşlemi indirir; kimliği tutmuyorsa reddeder.
    pub fn islem(&mut self, txid: &Txid) -> Result<Transaction, Hata> {
        let v = self.cagir("blockchain.transaction.get", json!([txid.to_string()]))?;
        let hex = v.as_str().ok_or_else(|| Hata::Sunucu("işlem".into()))?;
        let tx: Transaction = deserialize_hex(hex).map_err(|_| Hata::Sunucu("bozuk işlem".into()))?;
        if tx.compute_txid() != *txid {
            return Err(Hata::Sunucu("işlem kimliği tutmuyor".into()));
        }
        Ok(tx)
    }

    pub fn yayinla(&mut self, tx: &Transaction) -> Result<Txid, Hata> {
        self.cagir("blockchain.transaction.broadcast", json!([serialize_hex(tx)]))?;
        Ok(tx.compute_txid())
    }

    /// `blok` içinde onaylanmak için önerilen ücret (sat/vB, en az 1).
    pub fn ucret_orani(&mut self, blok: u32) -> Result<u64, Hata> {
        let v = self.cagir("blockchain.estimatefee", json!([blok]))?;
        let btc_kb = v.as_f64().unwrap_or(-1.0);
        Ok(if btc_kb > 0.0 { ((btc_kb * 1e8 / 1000.0).ceil() as u64).max(1) } else { 2 })
    }
}
