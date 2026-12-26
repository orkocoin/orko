//! Devre içi özet: KoalaBear alanı üzerinde Poseidon2 (genişlik 24).
//!
//! Tek bir sıkıştırma fonksiyonu var: `sikistir(a, b, etiket)`.
//! Permütasyon girdisi `a ‖ b ‖ etiket ‖ 0…0`, çıktı ilk N eleman.
//! Etiket her kullanımı ayırır (adres anahtarı, nullifier, taahhüt, Merkle seviyesi…).
//! Böylece bir kullanımın çıktısı başka bir kullanımın çıktısı yerine geçemez.

use p3_field::{PrimeCharacteristicRing, PrimeField32};
use p3_koala_bear::{default_koalabear_poseidon2_24, KoalaBear};
use p3_symmetric::Permutation;

pub type F = KoalaBear;
/// Permütasyon genişliği.
pub const W: usize = 24;
/// Özetin eleman sayısı: 9 × 31 bit = 279 bit; çarpışmaya karşı ~139 bit.
pub const N: usize = 9;
pub type Ozet = [F; N];
/// Bir özetin bayt hâli: eleman başına 4 bayt.
pub const OZET_BAYT: usize = 4 * N;
/// Etiketin permütasyon girdisindeki yeri. Sonrası sıfırdır.
pub const ETIKET_YERI: usize = 2 * N;
const _: () = assert!(ETIKET_YERI < W);

/// Taahhüt rastgeleliği: taahhüdün ikinci yarısında iki tutar parçasından sonra kalan yer.
pub const RCM_N: usize = N - 2;
pub type Rcm = [F; RCM_N];

/// Tutar iki 28 bitlik parçaya bölünür: tutar = alt + üst·2^28.
pub const PARCA_BIT: usize = 28;
/// Bir notun en büyük tutarı: 2^56 − 1 parça (~720 milyon coin).
pub const AZAMI_TUTAR: u64 = (1u64 << (2 * PARCA_BIT)) - 1;

// Etiketler. Uzlaşma sabitidir; değişirse bütün notlar geçersiz olur.
pub const ET_APK: u32 = 1;
pub const ET_NK: u32 = 2;
pub const ET_IC: u32 = 3;
pub const ET_CM: u32 = 4;
pub const ET_NF: u32 = 5;
/// Takas kilidi: bir dal (taraf ‖ şart) ve iki dalı birleştiren sahip alanı.
pub const ET_DAL: u32 = 6;
pub const ET_KOSUL: u32 = 7;
/// Merkle seviyesi h için etiket: ET_MERKLE + h.
pub const ET_MERKLE: u32 = 32;

pub const SIFIR: Ozet = [F::ZERO; N];

pub fn f(x: u32) -> F {
    F::from_u32(x)
}

pub fn permutasyon(girdi: [F; W]) -> [F; W] {
    default_koalabear_poseidon2_24().permute(girdi)
}

/// Permütasyon girdisini kurar: a ‖ b ‖ etiket ‖ 0…0.
pub fn girdi_kur(a: &Ozet, b: &Ozet, etiket: u32) -> [F; W] {
    let mut s = [F::ZERO; W];
    s[..N].copy_from_slice(a);
    s[N..2 * N].copy_from_slice(b);
    s[ETIKET_YERI] = f(etiket);
    s
}

pub fn sikistir(a: &Ozet, b: &Ozet, etiket: u32) -> Ozet {
    permutasyon(girdi_kur(a, b, etiket))[..N].try_into().expect("N <= W")
}

/// Harcama anahtarından adresin açık değeri.
pub fn apk(sk: &Ozet) -> Ozet {
    sikistir(sk, &SIFIR, ET_APK)
}

/// Harcama anahtarından nullifier anahtarı.
pub fn nk(sk: &Ozet) -> Ozet {
    sikistir(sk, &SIFIR, ET_NK)
}

/// Notun iç özeti: sahibi ve `rho`'yu bağlar. Ödül notunda yalnız bu açıklanır.
pub fn not_ic(apk: &Ozet, rho: &Ozet) -> Ozet {
    sikistir(apk, rho, ET_IC)
}

/// Kilitli notun bir dalı: tarafın adres değeri ve o tarafın şartı.
pub fn kosul_dali(apk: &Ozet, sart: &Ozet) -> Ozet {
    sikistir(apk, sart, ET_DAL)
}

/// Kilitli notun sahip alanı. Sol dal alım (sır gösterilerek), sağ dal iade (süre dolunca).
/// Dalın yeri anlamını belirler: düğüm, kanıttaki yol bitine göre şartı yorumlar.
pub fn kosul_sahibi(alim_dali: &Ozet, iade_dali: &Ozet) -> Ozet {
    sikistir(alim_dali, iade_dali, ET_KOSUL)
}

/// Alım şartı: SHA-256 kilidinden türetilir. Düğüm bunu işlemde açık yazılan sırdan hesaplar;
/// devre SHA-256 hesaplamaz.
pub fn alim_sarti(kilit: &[u8; 32]) -> Ozet {
    ozet_turet("wh3/takas-kilit", kilit)
}

/// İade şartı: notun geri alınabileceği en erken blok yüksekliği.
pub fn iade_sarti(yukseklik: u64) -> Ozet {
    ozet_turet("wh3/takas-iade", &yukseklik.to_le_bytes())
}

/// Takas kilidinin sahip alanı: `alici`, `sha256(s) = kilit` olan `s`'yi göstererek alır;
/// `iade_eden`, `iade_yuksekligi` ve sonrasında geri alır.
pub fn kilitli_sahip(alici: &Ozet, iade_eden: &Ozet, kilit: &[u8; 32], iade_yuksekligi: u64) -> Ozet {
    kosul_sahibi(&kosul_dali(alici, &alim_sarti(kilit)), &kosul_dali(iade_eden, &iade_sarti(iade_yuksekligi)))
}

pub fn parcalara_ayir(v: u64) -> (u32, u32) {
    let m = (1u64 << PARCA_BIT) - 1;
    ((v & m) as u32, ((v >> PARCA_BIT) & 0xFFFF_FFFF) as u32)
}

/// Taahhüdün ikinci yarısı: [alt, üst, rcm…].
pub fn cm_ikinci(alt: F, ust: F, rcm: &Rcm) -> Ozet {
    let mut o = [F::ZERO; N];
    o[0] = alt;
    o[1] = ust;
    o[2..].copy_from_slice(rcm);
    o
}

/// Not taahhüdü: cm = P(not_ic ‖ alt, üst, rcm; ET_CM).
pub fn cm(ic: &Ozet, tutar: u64, rcm: &Rcm) -> Ozet {
    let (a, u) = parcalara_ayir(tutar);
    sikistir(ic, &cm_ikinci(f(a), f(u), rcm), ET_CM)
}

/// Nullifier: nf = P(nk ‖ rho; ET_NF). Notun ağaçtaki yerine bağlı değildir.
pub fn nf(nk: &Ozet, rho: &Ozet) -> Ozet {
    sikistir(nk, rho, ET_NF)
}

/// Bayt verisinden alan ayrımlı özet türetir (eleman başına 8 bayt; sapma ~2^-33).
pub fn ozet_turet(alan: &str, veri: &[u8]) -> Ozet {
    let mut b = [0u8; 8 * N];
    wh_temel::genisletilmis(alan, veri, &mut b);
    core::array::from_fn(|i| F::from_u64(u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap())))
}

pub fn rcm_turet(alan: &str, veri: &[u8]) -> Rcm {
    ozet_turet(alan, veri)[..RCM_N].try_into().unwrap()
}

pub fn ozet_bayt(o: &Ozet) -> [u8; OZET_BAYT] {
    let mut b = [0u8; OZET_BAYT];
    for (i, x) in o.iter().enumerate() {
        b[4 * i..4 * i + 4].copy_from_slice(&x.as_canonical_u32().to_le_bytes());
    }
    b
}

/// Kanonik olmayan (alan modülünden büyük) eleman varsa `None`.
pub fn ozet_coz(b: &[u8; OZET_BAYT]) -> Option<Ozet> {
    let mut o = [F::ZERO; N];
    for i in 0..N {
        let x = u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
        if x >= F::ORDER_U32 {
            return None;
        }
        o[i] = f(x);
    }
    Some(o)
}
