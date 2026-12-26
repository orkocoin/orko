//! STARK ayarları: FRI parametreleri, gizleme (sıfır bilgi), güvenlik hesabı.

use p3_challenger::{HashChallenger, SerializingChallenger32};
use p3_commit::ExtensionMmcs;
use p3_field::extension::QuinticTrinomialExtensionField;
use p3_fri::{FriParameters, HidingFriPcs};
use p3_keccak::{Keccak256Hash, KeccakF};
use p3_merkle_tree::MerkleTreeHidingMmcs;
use p3_symmetric::{CompressionFunctionFromHasher, PaddingFreeSponge, SerializingHasher};
use p3_uni_stark::StarkConfig;
use rand::rngs::StdRng;

use crate::devre::{HarcamaAir, SATIR};
use crate::ozet::F;

pub type Genisleme = QuinticTrinomialExtensionField<F>;
type Dft = p3_dft::Radix2DitParallel<F>;
type U64Hash = PaddingFreeSponge<KeccakF, 25, 17, 4>;
type AlanHash = SerializingHasher<U64Hash>;
type Sikistirma = CompressionFunctionFromHasher<U64Hash, 2, 4>;
type DegerMmcs = MerkleTreeHidingMmcs<
    [F; p3_keccak::VECTOR_LEN],
    [u64; p3_keccak::VECTOR_LEN],
    AlanHash,
    Sikistirma,
    StdRng,
    2,
    4,
    4,
>;
type GenMmcs = ExtensionMmcs<F, Genisleme, DegerMmcs>;
type Meydan = SerializingChallenger32<F, HashChallenger<u8, Keccak256Hash, 32>>;
type Pcs = HidingFriPcs<F, Dft, DegerMmcs, GenMmcs, StdRng>;
pub type Ayarlar = StarkConfig<Pcs, Genisleme, Meydan>;

/// Sıfır bilgi için eklenen rastgele kod sözcüğü sayısı (genişleme derecesi kadar).
pub const RASTGELE: usize = 5;
/// Genişleme alanının büyüklüğü (bit): beşinci derece KoalaBear, ~155 bit.
pub const GEN_BIT: usize = 155;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ayar {
    pub log_blowup: usize,
    pub log_arity: usize,
    pub cap: usize,
    pub sorgu: usize,
    /// FRI son polinomunun log uzunluğu.
    pub son: usize,
    /// Sorgulardan önce kanıtlayıcının yapması gereken iş (bit).
    pub pow: usize,
}

/// Uzlaşmaya sabitlenmiş kanıt ayarı. Değişirse eski kanıtlar geçersiz olur.
/// `uzlasma_ayari_128_biti_saglar` testi bunun 128 bit kanıtlanmış güvenlik verdiğini denetler.
pub const UZLASMA_AYARI: Ayar = Ayar { log_blowup: 8, log_arity: 3, cap: 0, sorgu: 28, son: 5, pow: 22 };

fn fri(a: Ayar, mmcs: DegerMmcs) -> FriParameters<GenMmcs> {
    FriParameters {
        log_blowup: a.log_blowup,
        log_final_poly_len: a.son,
        max_log_arity: a.log_arity,
        num_queries: a.sorgu,
        batch_proof_of_work_bits: 16,
        commit_proof_of_work_bits: 8,
        query_proof_of_work_bits: a.pow,
        mmcs: GenMmcs::new(mmcs),
    }
}

fn mmcs(cap: usize) -> DegerMmcs {
    let h = U64Hash::new(KeccakF {});
    DegerMmcs::new(AlanHash::new(h), Sikistirma::new(h), cap, rand::make_rng())
}

/// Gizleme rastgeleliği işletim sisteminden gelir. Sabit tohum sıfır bilgiyi bozardı.
pub fn ayarlar(a: Ayar) -> Ayarlar {
    let m = mmcs(a.cap);
    let pcs = Pcs::new(Dft::default(), m.clone(), fri(a, m), RASTGELE, rand::make_rng());
    Ayarlar::new(pcs, Meydan::from_hasher(vec![], Keccak256Hash {}))
}

/// Ayarın kanıtlanmış güvenliği (bit). Sıfır bilgi kuralı sağlanmıyorsa 0.
pub fn guvenlik_biti(air: &HarcamaAir, a: Ayar) -> usize {
    use p3_air::symbolic::AirLayout;
    use p3_field::coset::TwoAdicMultiplicativeCoset;
    use p3_field::Field;
    use p3_uni_stark::{OpeningShape, ProvenSecurity, StarkSecurityParams};

    // Gizleme açılış noktalarını rastgele satırlarla örter: satır sayısı yetmeli.
    if 2 * (a.sorgu + RASTGELE * 2) > SATIR {
        return 0;
    }
    let derece = SATIR.trailing_zeros() as usize + 1; // +1: sıfır bilgi dolgusu
    let fri = fri(a, mmcs(a.cap));
    let sec = StarkSecurityParams::from_air::<F, Genisleme, _>(
        fri.security_regime(),
        air,
        AirLayout::from_air::<F>(air),
        TwoAdicMultiplicativeCoset::new(F::GENERATOR, derece - 1).expect("geçerli alt grup"),
        GEN_BIT,
        128,
        2,
        OpeningShape::hiding(RASTGELE),
        fri.grinding_sites(),
    );
    ProvenSecurity::compute_from_proof(derece, &sec).security_bits()
}
