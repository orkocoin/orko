//! Harcama devresi (AIR) ve izin üretimi.
//!
//! İzin her satırı bir Poseidon2 permütasyonudur. Satırların ne iş yaptığı sabittir ve
//! periyodik sütunlarla (seçiciler) belirlenir:
//!
//! ```text
//! girdi bloğu i (39 satır, i*39'dan başlar):
//!   +0  APK   sk ‖ 0          → apk
//!   +1  NK    sk ‖ 0          → nk        (sk, +0 ile aynı)
//!   +2  DAL   apk ‖ şart_i    → dal       (şart açık; normal girdide kullanılmaz)
//!   +3  KOŞUL dal ‖ kardeş ya da kardeş ‖ dal (yol bitine göre) → koşul
//!             sahip = kosullu ? koşul : apk
//!   +4  IC    sahip ‖ rho     → ic
//!   +5  CM    ic ‖ alt,üst,rcm → cm
//!   +6…+37  Merkle h=0…31     → +37'nin çıktısı = kök (boş girdi değilse)
//!   +38 NF    (kosullu ? sahip : nk) ‖ rho → nf_i (açık)
//! çıktı j (2 satır, 78+2j'den başlar):
//!   +0  IC    apk_j ‖ nf_j    → ic        (rho = aynı sıradaki girdinin nf'si)
//!   +1  CM    ic ‖ alt,üst,rcm → cm_j (açık)
//! 82…89: tutar parçalarının aralık denetimi (her biri < 2^28)
//! ```
//!
//! Her satırda permütasyon girdisinin `ETIKET_YERI` elemanı o satırın etiketine eşit,
//! ondan sonrası sıfırdır. Etiket periyodik bir sütundan gelir.

use core::borrow::{Borrow, BorrowMut};
use core::mem::{size_of, MaybeUninit};
use std::borrow::Cow;

use p3_air::{Air, AirBuilder, BaseAir, WindowAccess};
use p3_field::{PrimeCharacteristicRing, PrimeField32};
use p3_koala_bear::{
    GenericPoseidon2LinearLayersKoalaBear, KOALABEAR_POSEIDON2_HALF_FULL_ROUNDS,
    KOALABEAR_POSEIDON2_PARTIAL_ROUNDS_24, KOALABEAR_POSEIDON2_RC_24_EXTERNAL_FINAL,
    KOALABEAR_POSEIDON2_RC_24_EXTERNAL_INITIAL, KOALABEAR_POSEIDON2_RC_24_INTERNAL,
    KOALABEAR_S_BOX_DEGREE,
};
use p3_matrix::dense::RowMajorMatrix;
use p3_poseidon2::GenericPoseidon2LinearLayers;
use p3_poseidon2_air::{generate_trace_rows_for_perm, num_cols, Poseidon2Cols, RoundConstants};

use crate::agac::DERINLIK;
use crate::ozet::*;
use crate::{Acik, Hile, Tanik};

const HF: usize = KOALABEAR_POSEIDON2_HALF_FULL_ROUNDS;
const PR: usize = KOALABEAR_POSEIDON2_PARTIAL_ROUNDS_24;
const SBD: u64 = KOALABEAR_S_BOX_DEGREE;
type LL = GenericPoseidon2LinearLayersKoalaBear;
type PCols<T> = Poseidon2Cols<T, W, SBD, 0, HF, PR>;
const NP: usize = num_cols::<W, SBD, 0, HF, PR>();

/// İz yüksekliği.
pub const SATIR: usize = 128;

const BLOK: usize = 6 + DERINLIK + 1;
const CIKTI_BAS: usize = 2 * BLOK;
const ARALIK_BAS: usize = CIKTI_BAS + 4;
const _: () = assert!(ARALIK_BAS + 8 <= SATIR);

// ------------------------------------------------------------------ açık değerlerin yeri

pub const AD_KOK: usize = 0;
pub const AD_NF: [usize; 2] = [N, 2 * N];
pub const AD_CM: [usize; 2] = [3 * N, 4 * N];
pub const AD_UCRET_ALT: usize = 5 * N;
pub const AD_UCRET_UST: usize = 5 * N + 1;
pub const AD_ISLEM: usize = 5 * N + 2;
pub const AD_KOSULLU: [usize; 2] = [6 * N + 2, 6 * N + 3];
pub const AD_YOL: [usize; 2] = [6 * N + 4, 6 * N + 5];
pub const AD_SART: [usize; 2] = [6 * N + 6, 7 * N + 6];
pub const AD_SAYI: usize = 8 * N + 6;

// ------------------------------------------------------------------ iz sütunları

#[repr(C)]
pub struct Sutunlar<T> {
    pub p: PCols<T>,
    /// Girdi bloğu boyunca taşınan değerler: apk, nk, rho ve boş girdi bayrağı.
    pub apk: [T; N],
    pub nk: [T; N],
    pub rho: [T; N],
    pub bos: T,
    /// Girdi bloğu boyunca: notun sahip alanı ve notun kilitli olup olmadığı.
    pub sahip: [T; N],
    pub kosul: T,
    /// Merkle satırında: mevcut düğüm sağda mı. Koşul satırında: iade dalı mı.
    pub sag: T,
    /// Bütün iz boyunca sabit: dört notun tutar parçaları [g0 alt, g0 üst, g1…, ç0…, ç1…].
    pub v: [T; 8],
    /// Denge denklemindeki elde: e = e0 + 2·e1 + 4·e2 − 3.
    pub elde: [T; 3],
    /// Aralık satırlarında tutar parçasının bitleri; başka satırlarda sıfır.
    pub bit: [T; PARCA_BIT],
}
pub const GENISLIK: usize = size_of::<Sutunlar<u8>>();

impl<T> Borrow<Sutunlar<T>> for [T] {
    fn borrow(&self) -> &Sutunlar<T> {
        debug_assert_eq!(self.len(), GENISLIK);
        let (on, orta, son) = unsafe { self.align_to::<Sutunlar<T>>() };
        debug_assert!(on.is_empty() && son.is_empty() && orta.len() == 1);
        &orta[0]
    }
}
impl<T> BorrowMut<Sutunlar<T>> for [T] {
    fn borrow_mut(&mut self) -> &mut Sutunlar<T> {
        debug_assert_eq!(self.len(), GENISLIK);
        let (on, orta, son) = unsafe { self.align_to_mut::<Sutunlar<T>>() };
        debug_assert!(on.is_empty() && son.is_empty() && orta.len() == 1);
        &mut orta[0]
    }
}

// ------------------------------------------------------------------ periyodik sütunlar

const S_APK: usize = 0;
const S_NK: usize = 1;
const S_GIC: usize = 2; // girdi IC
const S_GCM: [usize; 2] = [3, 4];
const S_KOK: usize = 5;
const S_NF: [usize; 2] = [6, 7];
const S_TASI: usize = 8; // sonraki satır aynı girdi bloğunda
const S_BAG: usize = 9; // IC → CM: sonraki satırın ilk yarısı bu satırın çıktısı
const S_MBAG: usize = 10; // sonraki satır bir Merkle satırı
const S_CIC: [usize; 2] = [11, 12];
const S_CCM: [usize; 2] = [13, 14];
const S_ARALIK: usize = 15; // 8 sütun
const S_ETIKET: usize = S_ARALIK + 8;
const S_DAL: [usize; 2] = [S_ETIKET + 1, S_ETIKET + 2];
const S_KOSUL: [usize; 2] = [S_ETIKET + 3, S_ETIKET + 4];
const S_SAYI: usize = S_ETIKET + 5;

fn periyodik_tablo() -> Vec<Vec<F>> {
    let mut s = vec![vec![F::ZERO; SATIR]; S_SAYI];
    let bir = F::ONE;
    for i in 0..2 {
        let b = i * BLOK;
        s[S_APK][b] = bir;
        s[S_ETIKET][b] = f(ET_APK);
        s[S_NK][b + 1] = bir;
        s[S_ETIKET][b + 1] = f(ET_NK);
        s[S_DAL[i]][b + 2] = bir;
        s[S_ETIKET][b + 2] = f(ET_DAL);
        s[S_KOSUL[i]][b + 3] = bir;
        s[S_ETIKET][b + 3] = f(ET_KOSUL);
        s[S_GIC][b + 4] = bir;
        s[S_BAG][b + 4] = bir;
        s[S_ETIKET][b + 4] = f(ET_IC);
        s[S_GCM[i]][b + 5] = bir;
        s[S_ETIKET][b + 5] = f(ET_CM);
        for h in 0..DERINLIK {
            s[S_ETIKET][b + 6 + h] = f(ET_MERKLE + h as u32);
        }
        // Dal → koşul ve CM → Merkle → … bağları aynı biçimde: sonraki satırda sola ya da sağa.
        s[S_MBAG][b + 2] = bir;
        for r in b + 5..b + 5 + DERINLIK {
            s[S_MBAG][r] = bir;
        }
        s[S_KOK][b + 5 + DERINLIK] = bir;
        s[S_NF[i]][b + BLOK - 1] = bir;
        s[S_ETIKET][b + BLOK - 1] = f(ET_NF);
        for r in b..b + BLOK - 1 {
            s[S_TASI][r] = bir;
        }
    }
    for j in 0..2 {
        let r = CIKTI_BAS + 2 * j;
        s[S_CIC[j]][r] = bir;
        s[S_BAG][r] = bir;
        s[S_ETIKET][r] = f(ET_IC);
        s[S_CCM[j]][r + 1] = bir;
        s[S_ETIKET][r + 1] = f(ET_CM);
    }
    for k in 0..8 {
        s[S_ARALIK + k][ARALIK_BAS + k] = bir;
    }
    s
}

// ------------------------------------------------------------------ AIR

pub struct HarcamaAir {
    rc: RoundConstants<F, W, HF, PR>,
    periyodik: Vec<Vec<F>>,
}

impl Default for HarcamaAir {
    fn default() -> Self {
        Self::new()
    }
}

impl HarcamaAir {
    pub fn new() -> Self {
        Self {
            rc: RoundConstants::new(
                KOALABEAR_POSEIDON2_RC_24_EXTERNAL_INITIAL,
                KOALABEAR_POSEIDON2_RC_24_INTERNAL,
                KOALABEAR_POSEIDON2_RC_24_EXTERNAL_FINAL,
            ),
            periyodik: periyodik_tablo(),
        }
    }
}

impl BaseAir<F> for HarcamaAir {
    fn width(&self) -> usize {
        GENISLIK
    }
    fn num_public_values(&self) -> usize {
        AD_SAYI
    }
    fn max_constraint_degree(&self) -> Option<usize> {
        Some(3)
    }
    fn num_periodic_columns(&self) -> usize {
        S_SAYI
    }
    fn periodic_columns(&self) -> Cow<'_, [Vec<F>]> {
        Cow::Borrowed(&self.periyodik)
    }
}

/// Poseidon2 tur kısıtları. p3-poseidon2-air (MIT/Apache-2.0) içindeki değerlendirmenin
/// aynısı; oradaki sürüm satırın yalnız Poseidon2 sütunlarından oluşmasını beklediği için
/// burada ayrıca yazıldı.
fn permutasyon_kisitlari<AB: AirBuilder<F = F>>(
    rc: &RoundConstants<F, W, HF, PR>,
    builder: &mut AB,
    c: &PCols<AB::Var>,
) {
    let mut st: [AB::Expr; W] = c.inputs.map(|x| x.into());
    LL::external_linear_layer(&mut st);
    let tam_tur = |st: &mut [AB::Expr; W],
                   tur: &p3_poseidon2_air::FullRound<AB::Var, W, SBD, 0>,
                   k: &[F; W],
                   builder: &mut AB| {
        for i in 0..W {
            let x = st[i].clone() + AB::Expr::from(k[i]);
            st[i] = x.cube();
        }
        LL::external_linear_layer(st);
        for i in 0..W {
            builder.assert_eq(st[i].clone(), tur.post[i]);
            st[i] = tur.post[i].into();
        }
    };
    for r in 0..HF {
        tam_tur(&mut st, &c.beginning_full_rounds[r], &rc.beginning_full_round_constants()[r], builder);
    }
    for r in 0..PR {
        let x = (st[0].clone() + AB::Expr::from(rc.partial_round_constants()[r])).cube();
        builder.assert_eq(x, c.partial_rounds[r].post_sbox);
        st[0] = c.partial_rounds[r].post_sbox.into();
        LL::internal_linear_layer(&mut st);
    }
    for r in 0..HF {
        tam_tur(&mut st, &c.ending_full_rounds[r], &rc.ending_full_round_constants()[r], builder);
    }
}

impl<AB: AirBuilder<F = F>> Air<AB> for HarcamaAir {
    fn eval(&self, builder: &mut AB) {
        let main = builder.main();
        let l: &Sutunlar<AB::Var> = main.current_slice().borrow();
        let n: &Sutunlar<AB::Var> = main.next_slice().borrow();

        permutasyon_kisitlari::<AB>(&self.rc, builder, &l.p);

        let s: Vec<AB::Expr> = builder.periodic_values().iter().map(|&x| x.into()).collect();
        let pv: Vec<AB::Expr> = builder.public_values().iter().map(|&x| x.into()).collect();
        let e = |x: AB::Var| -> AB::Expr { x.into() };
        let gir = |c: &Sutunlar<AB::Var>, i: usize| e(c.p.inputs[i]);
        let cik = |c: &Sutunlar<AB::Var>, i: usize| e(c.p.ending_full_rounds[HF - 1].post[i]);
        let bir = AB::Expr::ONE;

        // 0/1 sütunlar
        builder.assert_bool(l.sag);
        builder.assert_bool(l.bos);
        builder.assert_bool(l.kosul);
        for x in l.elde {
            builder.assert_bool(x);
        }
        for x in l.bit {
            builder.assert_bool(x);
        }

        // Etiket ve sıfır dolgu: her satırda.
        builder.assert_zero(gir(l, ETIKET_YERI) - s[S_ETIKET].clone());
        for i in ETIKET_YERI + 1..W {
            builder.assert_zero(gir(l, i));
        }

        let snf = s[S_NF[0]].clone() + s[S_NF[1]].clone();
        let sanahtar = s[S_APK].clone() + s[S_NK].clone();
        for i in 0..N {
            // APK ve NK satırlarında ikinci yarı sıfır.
            builder.assert_zero(sanahtar.clone() * gir(l, N + i));
            // APK: çıktı = apk; sonraki (NK) satırın ilk yarısı aynı sk.
            builder.assert_zero(s[S_APK].clone() * (e(l.apk[i]) - cik(l, i)));
            builder.when_transition().assert_zero(s[S_APK].clone() * (gir(n, i) - gir(l, i)));
            // NK: çıktı = nk.
            builder.assert_zero(s[S_NK].clone() * (e(l.nk[i]) - cik(l, i)));
            // Dal: apk ‖ açık şart. Koşul: sahip = kosullu ? çıktı : apk.
            for k in 0..2 {
                builder.assert_zero(s[S_DAL[k]].clone() * (gir(l, i) - e(l.apk[i])));
                builder.assert_zero(s[S_DAL[k]].clone() * (gir(l, N + i) - pv[AD_SART[k] + i].clone()));
                builder.assert_zero(
                    s[S_KOSUL[k]].clone()
                        * (e(l.sahip[i]) - e(l.apk[i]) - e(l.kosul) * (cik(l, i) - e(l.apk[i]))),
                );
            }
            // Girdi IC: sahip ‖ rho.
            builder.assert_zero(s[S_GIC].clone() * (gir(l, i) - e(l.sahip[i])));
            builder.assert_zero(s[S_GIC].clone() * (gir(l, N + i) - e(l.rho[i])));
            // IC → CM bağı.
            builder.when_transition().assert_zero(s[S_BAG].clone() * (gir(n, i) - cik(l, i)));
            // Merkle zinciri: mevcut düğüm sonraki satırda, bite göre solda ya da sağda.
            builder
                .when_transition()
                .assert_zero(s[S_MBAG].clone() * (bir.clone() - e(n.sag)) * (gir(n, i) - cik(l, i)));
            builder
                .when_transition()
                .assert_zero(s[S_MBAG].clone() * e(n.sag) * (gir(n, N + i) - cik(l, i)));
            // Kök: boş girdi değilse açık kök.
            builder.assert_zero(
                s[S_KOK].clone() * (bir.clone() - e(l.bos)) * (cik(l, i) - pv[AD_KOK + i].clone()),
            );
            // NF: (kosullu ? sahip : nk) ‖ rho → açık nf. Kilitli notta iki dal aynı nf'yi verir.
            builder.assert_zero(
                snf.clone() * (gir(l, i) - e(l.nk[i]) - e(l.kosul) * (e(l.sahip[i]) - e(l.nk[i]))),
            );
            builder.assert_zero(snf.clone() * (gir(l, N + i) - e(l.rho[i])));
            for k in 0..2 {
                builder.assert_zero(s[S_NF[k]].clone() * (cik(l, i) - pv[AD_NF[k] + i].clone()));
                // Çıktı k: rho = nf_k; taahhüt = açık cm_k.
                builder.assert_zero(s[S_CIC[k]].clone() * (gir(l, N + i) - pv[AD_NF[k] + i].clone()));
                builder.assert_zero(s[S_CCM[k]].clone() * (cik(l, i) - pv[AD_CM[k] + i].clone()));
            }
            // Blok içinde taşınan değerler değişmez.
            let t = s[S_TASI].clone();
            builder.when_transition().assert_zero(t.clone() * (e(n.apk[i]) - e(l.apk[i])));
            builder.when_transition().assert_zero(t.clone() * (e(n.nk[i]) - e(l.nk[i])));
            builder.when_transition().assert_zero(t.clone() * (e(n.rho[i]) - e(l.rho[i])));
            builder.when_transition().assert_zero(t * (e(n.sahip[i]) - e(l.sahip[i])));
        }
        builder.when_transition().assert_zero(s[S_TASI].clone() * (e(n.bos) - e(l.bos)));
        builder.when_transition().assert_zero(s[S_TASI].clone() * (e(n.kosul) - e(l.kosul)));
        // Koşul satırında: kilit bayrağı ve yol biti açık değerlere eşit.
        for k in 0..2 {
            builder.assert_zero(s[S_KOSUL[k]].clone() * (e(l.kosul) - pv[AD_KOSULLU[k]].clone()));
            builder.assert_zero(s[S_KOSUL[k]].clone() * (e(l.sag) - pv[AD_YOL[k]].clone()));
        }

        // Tutar parçaları bütün iz boyunca sabit.
        for i in 0..8 {
            builder.when_transition().assert_zero(e(n.v[i]) - e(l.v[i]));
        }
        // CM satırlarında taahhüdün ikinci yarısının ilk iki elemanı tutar parçalarıdır.
        let cm_secici = [
            (s[S_GCM[0]].clone(), 0),
            (s[S_GCM[1]].clone(), 2),
            (s[S_CCM[0]].clone(), 4),
            (s[S_CCM[1]].clone(), 6),
        ];
        for (sec, vi) in cm_secici.iter() {
            builder.assert_zero(sec.clone() * (gir(l, N) - e(l.v[*vi])));
            builder.assert_zero(sec.clone() * (gir(l, N + 1) - e(l.v[*vi + 1])));
        }
        // Boş girdinin tutarı sıfır.
        for (k, vi) in [(0usize, 0usize), (1, 2)] {
            builder.assert_zero(s[S_GCM[k]].clone() * e(l.bos) * e(l.v[vi]));
            builder.assert_zero(s[S_GCM[k]].clone() * e(l.bos) * e(l.v[vi + 1]));
        }

        // Denge (ilk satırda): girdiler = çıktılar + ücret, 28 bitlik parçalarla ve eldeyle.
        let elde = e(l.elde[0]) + e(l.elde[1]) * F::TWO + e(l.elde[2]) * f(4) - f(3);
        let alt = e(l.v[0]) + e(l.v[2]) - e(l.v[4]) - e(l.v[6]) - pv[AD_UCRET_ALT].clone()
            - elde.clone() * f(1 << PARCA_BIT);
        let ust = e(l.v[1]) + e(l.v[3]) - e(l.v[5]) - e(l.v[7]) - pv[AD_UCRET_UST].clone() + elde;
        builder.when_first_row().assert_zero(alt);
        builder.when_first_row().assert_zero(ust);

        // Aralık: k. aralık satırında v[k] = Σ bit·2^i, yani v[k] < 2^28.
        // Başka satırlarda seçili değer sıfır, dolayısıyla bitler de sıfır.
        let mut secili = AB::Expr::ZERO;
        for k in 0..8 {
            secili += s[S_ARALIK + k].clone() * e(l.v[k]);
        }
        let mut toplam = AB::Expr::ZERO;
        for (i, &b) in l.bit.iter().enumerate() {
            toplam += e(b) * f(1 << i);
        }
        builder.assert_zero(secili - toplam);
    }
}

// ------------------------------------------------------------------ iz üretimi

pub(crate) fn tutar_parcalari(t: &Tanik) -> [F; 8] {
    let tutarlar = [t.girdiler[0].tutar, t.girdiler[1].tutar, t.ciktilar[0].tutar, t.ciktilar[1].tutar];
    let mut v = [F::ZERO; 8];
    for (i, &x) in tutarlar.iter().enumerate() {
        let (a, u) = parcalara_ayir(x);
        v[2 * i] = f(a);
        v[2 * i + 1] = f(u);
    }
    v
}

/// Tanıktan izi üretir. Tanık dürüst değilse iz kısıtları sağlamaz ve kanıt doğrulanmaz.
///
/// `h` normalde `Hile::durust(t)`. Saldırı testleri izi gerçek bir saldırgan gibi kurabilsin
/// diye (alan dışı tutar parçaları, serbest rho, başka anahtarla nullifier) ayrı alınır.
pub(crate) fn iz_uret(air: &HarcamaAir, t: &Tanik, acik: &Acik, h: &Hile) -> RowMajorMatrix<F> {
    let v = h.parcalar;
    let mut degerler = F::zero_vec(SATIR * GENISLIK);
    // Kullanılmayan satırlar tamamen sıfırdır (etiketleri de sıfır).
    let mut girdiler: Vec<[F; W]> = vec![[F::ZERO; W]; SATIR];

    let v_u: [u32; 8] = v.map(|x| x.as_canonical_u32());
    let (ucret_alt, _) = parcalara_ayir(acik.ucret);
    // Elde, alt denklemi alan içinde sıfırlayan değer (−3…4). Dürüst tanıkta tam sayı
    // farkından çıkar; alan içinde aranması, saldırı izlerinin de en iyi hâliyle kurulmasını sağlar.
    let fark = v[0] + v[2] - v[4] - v[6] - f(ucret_alt);
    let elde = (-3i64..=4)
        .find(|&e| fark == (F::from_u64((e + 3) as u64) - f(3)) * f(1 << PARCA_BIT))
        .unwrap_or(0)
        + 3;

    for r in 0..SATIR {
        let satir: &mut Sutunlar<F> = degerler[r * GENISLIK..(r + 1) * GENISLIK].borrow_mut();
        satir.v = v;
        for k in 0..3 {
            satir.elde[k] = F::from_bool((elde >> k) & 1 == 1);
        }
    }
    for k in 0..8 {
        let r = ARALIK_BAS + k;
        let satir: &mut Sutunlar<F> = degerler[r * GENISLIK..(r + 1) * GENISLIK].borrow_mut();
        for i in 0..PARCA_BIT {
            satir.bit[i] = F::from_bool((v_u[k] >> i) & 1 == 1);
        }
    }

    for i in 0..2 {
        let g = &t.girdiler[i];
        let b = i * BLOK;
        let a = apk(&g.sk);
        let (sart, iade, kardes) = match &g.kosul {
            Some(c) => (c.sart, c.iade, c.kardes),
            None => (SIFIR, false, SIFIR),
        };
        let dal = sikistir(&a, &sart, ET_DAL);
        let (sol_k, sag_k) = if iade { (kardes, dal) } else { (dal, kardes) };
        let kosul_cikti = sikistir(&sol_k, &sag_k, ET_KOSUL);
        let sahip = if g.kosul.is_some() { kosul_cikti } else { a };
        let k = nk(&h.nk_sk[i]);
        let nf_anahtari = if g.kosul.is_some() { sahip } else { k };
        let ic = not_ic(&sahip, &g.rho);
        let ikinci = cm_ikinci(v[2 * i], v[2 * i + 1], &g.rcm);
        girdiler[b] = girdi_kur(&g.sk, &SIFIR, ET_APK);
        girdiler[b + 1] = girdi_kur(&h.nk_sk[i], &SIFIR, ET_NK);
        girdiler[b + 2] = girdi_kur(&a, &sart, ET_DAL);
        girdiler[b + 3] = girdi_kur(&sol_k, &sag_k, ET_KOSUL);
        girdiler[b + 4] = girdi_kur(&sahip, &g.rho, ET_IC);
        girdiler[b + 5] = girdi_kur(&ic, &ikinci, ET_CM);
        {
            let satir: &mut Sutunlar<F> = degerler[(b + 3) * GENISLIK..(b + 4) * GENISLIK].borrow_mut();
            satir.sag = F::from_bool(iade);
        }
        let mut cur = sikistir(&ic, &ikinci, ET_CM);
        for h in 0..DERINLIK {
            let sag = (g.konum >> h) & 1 == 1;
            let et = ET_MERKLE + h as u32;
            let (sol_d, sag_d) = if sag { (g.yol[h], cur) } else { (cur, g.yol[h]) };
            girdiler[b + 6 + h] = girdi_kur(&sol_d, &sag_d, et);
            cur = sikistir(&sol_d, &sag_d, et);
            let satir: &mut Sutunlar<F> = degerler[(b + 6 + h) * GENISLIK..(b + 7 + h) * GENISLIK].borrow_mut();
            satir.sag = F::from_bool(sag);
        }
        girdiler[b + BLOK - 1] = girdi_kur(&nf_anahtari, &g.rho, ET_NF);
        for r in b..b + BLOK {
            let satir: &mut Sutunlar<F> = degerler[r * GENISLIK..(r + 1) * GENISLIK].borrow_mut();
            satir.apk = a;
            satir.nk = k;
            satir.rho = g.rho;
            satir.bos = F::from_bool(g.bos);
            satir.sahip = sahip;
            satir.kosul = F::from_bool(g.kosul.is_some());
        }
    }
    for j in 0..2 {
        let c = &t.ciktilar[j];
        let r = CIKTI_BAS + 2 * j;
        let rho = h.cikti_rho[j];
        let ic = not_ic(&c.apk, &rho);
        girdiler[r] = girdi_kur(&c.apk, &rho, ET_IC);
        girdiler[r + 1] = girdi_kur(&ic, &cm_ikinci(v[4 + 2 * j], v[5 + 2 * j], &c.rcm), ET_CM);
    }

    for r in 0..SATIR {
        let dilim = &mut degerler[r * GENISLIK..r * GENISLIK + NP];
        // SAFETY: F ile MaybeUninit<F> aynı yerleşime sahip; bütün elemanlar zaten yazılı.
        let dilim: &mut [MaybeUninit<F>] = unsafe { &mut *(dilim as *mut [F] as *mut [MaybeUninit<F>]) };
        let perm: &mut PCols<MaybeUninit<F>> = dilim.borrow_mut();
        generate_trace_rows_for_perm::<F, LL, W, SBD, 0, HF, PR>(perm, girdiler[r], &air.rc);
    }
    RowMajorMatrix::new(degerler, GENISLIK)
}
