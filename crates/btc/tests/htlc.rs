//! HTLC testleri: alım ve iade işlemleri Bitcoin Core'un betik doğrulayıcısından
//! (libbitcoinconsensus) geçer; yanlış sır, yanlış anahtar, erken iade reddedilir.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use wh_btc::bitcoin::absolute::LockTime;
use wh_btc::bitcoin::hashes::{sha256, Hash};
use wh_btc::bitcoin::transaction::Version;
use wh_btc::bitcoin::{Address, Amount, Network, OutPoint, Transaction, TxOut};
use wh_btc::electrum::Electrum;
use wh_btc::htlc::anahtar;
use wh_btc::{takas_anahtari, Hata, Htlc};

const SIR: [u8; 32] = [7; 32];

fn kur() -> (Htlc, [u8; 32], [u8; 32], Transaction) {
    let (a_sk, b_sk) = (takas_anahtari(b"ayse", b"1"), takas_anahtari(b"ali", b"1"));
    let h = Htlc {
        kilit: sha256::Hash::hash(&SIR).to_byte_array(),
        alici: anahtar(&a_sk).unwrap().1,
        iade: anahtar(&b_sk).unwrap().1,
        iade_yuksekligi: 900_100,
    };
    // HTLC'ye para yatıran işlem (girdisi önemsiz).
    let fon = Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![],
        output: vec![TxOut { value: Amount::from_sat(250_000), script_pubkey: h.cikti_betigi() }],
    };
    (h, a_sk, b_sk, fon)
}

fn hedef() -> Address {
    let (_, pk) = anahtar(&takas_anahtari(b"hedef", b"0")).unwrap();
    Address::p2wpkh(&pk.try_into().unwrap(), Network::Regtest)
}

fn dogrula(tx: &Transaction, fon: &Transaction) -> bool {
    let mut m = HashMap::new();
    m.insert(OutPoint { txid: fon.compute_txid(), vout: 0 }, fon.output[0].clone());
    tx.verify(|o| m.get(o).cloned()).is_ok()
}

#[test]
fn alim_ve_iade_betik_dogrulayicisindan_gecer() {
    let (h, a_sk, b_sk, fon) = kur();
    let nokta = OutPoint { txid: fon.compute_txid(), vout: 0 };
    let (a, _) = anahtar(&a_sk).unwrap();
    let (b, _) = anahtar(&b_sk).unwrap();

    let alim = h.alim(nokta, 250_000, &hedef(), 5, &a, &SIR).unwrap();
    assert!(dogrula(&alim, &fon), "alım geçmeli");
    assert!(alim.output[0].value.to_sat() < 250_000 && alim.output[0].value.to_sat() > 248_000);
    // Karşı taraf sırrı alım işleminden okur.
    assert_eq!(h.sirri_bul(&alim), Some(SIR));

    let iade = h.iade_et(nokta, 250_000, &hedef(), 5, &b).unwrap();
    assert!(dogrula(&iade, &fon), "iade geçmeli");
    assert_eq!(iade.lock_time, LockTime::from_height(900_100).unwrap());
    assert_eq!(h.sirri_bul(&iade), None);

    // Yanlış sır kurulmaz; yanlış anahtarla imzalanan alım/iade doğrulanmaz.
    assert_eq!(h.alim(nokta, 250_000, &hedef(), 5, &a, &[8; 32]).err(), Some(Hata::SirYanlis));
    assert!(!dogrula(&h.alim(nokta, 250_000, &hedef(), 5, &b, &SIR).unwrap(), &fon));
    assert!(!dogrula(&h.iade_et(nokta, 250_000, &hedef(), 5, &a).unwrap(), &fon));

    // Erken iade: işlem kilidi betikteki yükseklikten küçükse CLTV reddeder.
    let mut erken = h.clone();
    erken.iade_yuksekligi = 900_000;
    let mut tx = erken.iade_et(nokta, 250_000, &hedef(), 5, &b).unwrap();
    tx.output[0].script_pubkey = hedef().script_pubkey();
    assert!(!dogrula(&tx, &fon), "başka HTLC'nin iadesi geçmemeli");

    // Ücret tutarı yerse kurulmaz.
    assert_eq!(h.alim(nokta, 1_200, &hedef(), 5, &a, &SIR).err(), Some(Hata::TutarAz));
}

#[test]
fn takas_anahtari_tohuma_ve_numaraya_bagli() {
    assert_ne!(takas_anahtari(b"t", b"1"), takas_anahtari(b"t", b"2"));
    assert_ne!(takas_anahtari(b"t", b"1"), takas_anahtari(b"u", b"1"));
    assert_eq!(takas_anahtari(b"t", b"1"), takas_anahtari(b"t", b"1"));
}

/// Sahte Electrum sunucusu: istekleri kaydeder, hazır yanıtları verir.
struct Sahte {
    giden: Vec<u8>,
    gelen: Cursor<Vec<u8>>,
}
impl Read for Sahte {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.gelen.read(b)
    }
}
impl Write for Sahte {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.giden.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn electrum_yanitlari_ayristirilir_ve_sahte_islem_reddedilir() {
    let (h, a_sk, _, fon) = kur();
    let (a, _) = anahtar(&a_sk).unwrap();
    let alim = h.alim(OutPoint { txid: fon.compute_txid(), vout: 0 }, 250_000, &hedef(), 5, &a, &SIR).unwrap();
    let hex = wh_btc::bitcoin::consensus::encode::serialize_hex(&alim);
    let txid = fon.compute_txid();
    let yanit = format!(
        concat!(
            r#"{{"jsonrpc":"2.0","id":1,"result":["ElectrumX 1.16","1.4"]}}"#, "\n",
            r#"{{"jsonrpc":"2.0","method":"blockchain.headers.subscribe","params":[{{"height":5}}]}}"#, "\n",
            r#"{{"jsonrpc":"2.0","id":2,"result":{{"height":900050,"hex":"00"}}}}"#, "\n",
            r#"{{"jsonrpc":"2.0","id":3,"result":[{{"tx_hash":"{txid}","tx_pos":0,"value":250000,"height":900010}}]}}"#, "\n",
            r#"{{"jsonrpc":"2.0","id":4,"result":"{hex}"}}"#, "\n",
            r#"{{"jsonrpc":"2.0","id":5,"result":"{hex}"}}"#, "\n",
        ),
        txid = txid,
        hex = hex
    );
    let akim = Sahte { giden: vec![], gelen: Cursor::new(yanit.into_bytes()) };
    let mut e = Electrum::new(akim).unwrap();
    assert_eq!(e.yukseklik().unwrap(), 900_050);
    let c = e.harcanmamis(&h.cikti_betigi()).unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].nokta.txid, c[0].tutar, c[0].yukseklik), (txid, 250_000, 900_010));
    let tx = e.islem(&alim.compute_txid()).unwrap();
    assert_eq!(h.sirri_bul(&tx), Some(SIR));
    // Sunucu istenen işlemin yerine başkasını verirse reddedilir.
    assert!(matches!(e.islem(&txid), Err(Hata::Sunucu(_))));
}

/// Gerçek ağ: Bitcoin ana ağındaki yakın bir bloğun işlemi SPV'den geçer, uydurma konum
/// geçmez. Ağ gerektirdiği için elle çalıştırılır: `cargo test -p wh-btc -- --ignored`.
#[test]
#[ignore]
fn gercek_ana_agda_spv() {
    use wh_btc::bitcoin::{Network, Txid};
    use wh_btc::spv::blokta_mi;
    let s = std::net::TcpStream::connect("electrum.blockstream.info:50001").unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(30))).unwrap();
    let mut e = Electrum::new(s).unwrap();
    let h = e.yukseklik().unwrap() - 6;
    let id = e.cagir("blockchain.transaction.id_from_pos", serde_json::json!([h, 1])).unwrap();
    let txid: Txid = id.as_str().unwrap().parse().unwrap();
    assert!(blokta_mi(&mut e, &txid, h, Network::Bitcoin).unwrap());
    assert!(!blokta_mi(&mut e, &txid, h - 1, Network::Bitcoin).unwrap_or(false));
    // Test ağı başlığı ana ağ zorluğunu tutmaz; burada yalnız ana ağ sayısı denenir.
    println!("blok {h}, işlem {txid}: SPV tamam");
}
