//! Bitcoin HTLC (P2WSH).
//!
//! ```text
//! OP_IF
//!     OP_SIZE 32 OP_EQUALVERIFY OP_SHA256 <kilit> OP_EQUALVERIFY <alıcı>
//! OP_ELSE
//!     <iade yüksekliği> OP_CHECKLOCKTIMEVERIFY OP_DROP <iade eden>
//! OP_ENDIF
//! OP_CHECKSIG
//! ```
//!
//! Sırrın boyu 32 bayta sabitlenir: Orko tarafı yalnız 32 baytlık sır kabul eder. Bu olmasaydı
//! Bitcoin'i başka boyda bir ön görüntüyle alan taraf, karşısındakinin Orko'yu almasını
//! engelleyebilirdi.

use bitcoin::absolute::LockTime;
use bitcoin::blockdata::opcodes::all::*;
use bitcoin::ecdsa::Signature;
use bitcoin::hashes::Hash;
use bitcoin::script::Builder;
use bitcoin::secp256k1::{Message, Secp256k1, SecretKey};
use bitcoin::sighash::{EcdsaSighashType, SighashCache};
use bitcoin::transaction::Version;
use bitcoin::{Address, Amount, Network, OutPoint, PublicKey, ScriptBuf, Sequence, Transaction, TxIn, TxOut, Witness};

use crate::Hata;

/// Toz sınırının güvenli üstü: bundan küçük çıktı kurulmaz.
pub const ASGARI_CIKTI: u64 = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Htlc {
    /// sha256(sır).
    pub kilit: [u8; 32],
    /// Sırla alan tarafın anahtarı.
    pub alici: PublicKey,
    /// Süre dolunca geri alan tarafın anahtarı.
    pub iade: PublicKey,
    /// Bu Bitcoin blok yüksekliğinden itibaren iade edilebilir.
    pub iade_yuksekligi: u32,
}

/// Anahtar çifti: gizli anahtar baytlarından.
pub fn anahtar(gizli: &[u8; 32]) -> Result<(SecretKey, PublicKey), Hata> {
    let sk = SecretKey::from_slice(gizli).map_err(|_| Hata::Anahtar)?;
    let pk = PublicKey::new(sk.public_key(&Secp256k1::signing_only()));
    Ok((sk, pk))
}

impl Htlc {
    pub fn betik(&self) -> ScriptBuf {
        Builder::new()
            .push_opcode(OP_IF)
            .push_opcode(OP_SIZE)
            .push_int(32)
            .push_opcode(OP_EQUALVERIFY)
            .push_opcode(OP_SHA256)
            .push_slice(self.kilit)
            .push_opcode(OP_EQUALVERIFY)
            .push_key(&self.alici)
            .push_opcode(OP_ELSE)
            .push_int(self.iade_yuksekligi as i64)
            .push_opcode(OP_CLTV)
            .push_opcode(OP_DROP)
            .push_key(&self.iade)
            .push_opcode(OP_ENDIF)
            .push_opcode(OP_CHECKSIG)
            .into_script()
    }

    pub fn adres(&self, ag: Network) -> Address {
        Address::p2wsh(&self.betik(), ag)
    }

    pub fn cikti_betigi(&self) -> ScriptBuf {
        ScriptBuf::new_p2wsh(&self.betik().wscript_hash())
    }

    /// Sırla alım işlemi: HTLC çıktısını `hedef`e gönderir.
    pub fn alim(&self, girdi: OutPoint, tutar: u64, hedef: &Address, sat_vb: u64, sk: &SecretKey, sir: &[u8; 32]) -> Result<Transaction, Hata> {
        if bitcoin::hashes::sha256::Hash::hash(sir).to_byte_array() != self.kilit {
            return Err(Hata::SirYanlis);
        }
        self.harca(girdi, tutar, hedef, sat_vb, sk, LockTime::ZERO, |imza| {
            Witness::from_slice(&[imza, sir.to_vec(), vec![1], self.betik().into_bytes()])
        })
    }

    /// Süre dolunca iade işlemi.
    pub fn iade_et(&self, girdi: OutPoint, tutar: u64, hedef: &Address, sat_vb: u64, sk: &SecretKey) -> Result<Transaction, Hata> {
        let kilit = LockTime::from_height(self.iade_yuksekligi).map_err(|_| Hata::Yukseklik)?;
        self.harca(girdi, tutar, hedef, sat_vb, sk, kilit, |imza| {
            Witness::from_slice(&[imza, vec![], self.betik().into_bytes()])
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn harca(
        &self,
        girdi: OutPoint,
        tutar: u64,
        hedef: &Address,
        sat_vb: u64,
        sk: &SecretKey,
        kilit: LockTime,
        tanik: impl Fn(Vec<u8>) -> Witness,
    ) -> Result<Transaction, Hata> {
        let betik = self.betik();
        let kur = |cikti: u64| -> Result<Transaction, Hata> {
            let mut tx = Transaction {
                version: Version::TWO,
                lock_time: kilit,
                input: vec![TxIn { previous_output: girdi, script_sig: ScriptBuf::new(), sequence: Sequence::ENABLE_RBF_NO_LOCKTIME, witness: Witness::new() }],
                output: vec![TxOut { value: Amount::from_sat(cikti), script_pubkey: hedef.script_pubkey() }],
            };
            let ozet = SighashCache::new(&tx)
                .p2wsh_signature_hash(0, &betik, Amount::from_sat(tutar), EcdsaSighashType::All)
                .map_err(|_| Hata::Imza)?;
            let imza = Secp256k1::signing_only().sign_ecdsa(&Message::from_digest(ozet.to_byte_array()), sk);
            tx.input[0].witness = tanik(Signature { signature: imza, sighash_type: EcdsaSighashType::All }.to_vec());
            Ok(tx)
        };
        // Önce boyutu ölçmek için kur, sonra ücreti düşüp yeniden kur (imza boyu ±1 bayt).
        let deneme = kur(tutar.saturating_sub(ASGARI_CIKTI).max(1))?;
        let ucret = sat_vb.saturating_mul(deneme.vsize() as u64 + 1);
        let cikti = tutar.checked_sub(ucret).filter(|c| *c >= ASGARI_CIKTI).ok_or(Hata::TutarAz)?;
        kur(cikti)
    }

    /// Bir işlem bu HTLC'yi sırla harcıyorsa sırrı çıkarır (iade eden taraf, Bitcoin'de
    /// açıklanan sırla Orko'yu alır ya da tersi).
    pub fn sirri_bul(&self, tx: &Transaction) -> Option<[u8; 32]> {
        let betik = self.betik().into_bytes();
        tx.input.iter().find_map(|g| {
            let w: Vec<&[u8]> = g.witness.iter().collect();
            if w.len() == 4 && w[2] == [1] && w[3] == betik.as_slice() {
                let sir: [u8; 32] = w[1].try_into().ok()?;
                (bitcoin::hashes::sha256::Hash::hash(&sir).to_byte_array() == self.kilit).then_some(sir)
            } else {
                None
            }
        })
    }
}

/// Bir betiğin Electrum "scripthash"i: sha256(betik), ters sırada, onaltılı.
pub fn betik_ozeti(betik: &ScriptBuf) -> String {
    let mut h = bitcoin::hashes::sha256::Hash::hash(betik.as_bytes()).to_byte_array();
    h.reverse();
    h.iter().map(|b| format!("{b:02x}")).collect()
}
