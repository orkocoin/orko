//! Uzlaşma kuralları. Bütün sayılar tek yerde; ağ türüne göre üç takım.

use primitive_types::U256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ag {
    Ana,
    Test,
    /// Tek bilgisayarda deneme: kolay zorluk, kısa süreler.
    Yerel,
}

#[derive(Clone, Debug)]
pub struct Kurallar {
    pub ag: Ag,
    /// Ağ kimliği: tel protokolünde ve işlem bağlamında kullanılır; ağlar arası tekrar oynatmayı önler.
    pub ag_kimligi: [u8; 4],
    pub genesis_zaman: u64,

    // Blok ve zorluk
    pub blok_suresi: u64,
    /// ASERT yarı ömrü (sn).
    pub yari_omur: u64,
    /// Başlangıç bloğunun hedefi (ASERT çapası).
    pub ilk_hedef: U256,
    /// En kolay hedef.
    pub hedef_siniri: U256,
    /// 0: ASERT takvimi başlangıç bloğundan sayar (ana ağ). 0 değilse göreli kip:
    /// her blok ebeveyninin hedefinden, ebeveyn ile dedesi arasındaki süreye göre ayarlanır ve
    /// bu süre en çok bu kadar saniye sayılır. Kapalı kalan bir ağ açılınca kaçırdığı blokları
    /// yetiştirmek için hızlı blok basmaz (test ve yerel deneme ağı).
    pub bekleme_siniri: u64,
    pub azami_islem: usize,
    pub azami_kayit: usize,
    /// Zaman damgası: son kaç bloğun ortancasından büyük olmalı.
    pub ortanca_sayisi: usize,
    /// Zaman damgası: düğüm saatinden en çok kaç saniye ileride olabilir.
    pub gelecek_siniri: u64,
    /// Bundan derin yeniden düzenleme reddedilir.
    pub geri_alma: u64,
    /// Ödül notu ağaca bu kadar blok sonra girer (ondan önce harcanamaz).
    pub olgunluk: u64,
    /// İşlem çapası ve kayıt çapası son kaç blokta olabilir.
    pub capa_penceresi: u64,
    /// RandomX anahtarı bu kadar blokta bir değişir…
    pub rx_donemi: u64,
    /// …ve kullanılmadan bu kadar blok önce bellidir.
    pub rx_gecikme: u64,

    // Ekonomi (parça cinsinden; 1 coin = 10^8)
    pub ana_arz: u64,
    pub odul_kaydirma: u32,
    pub taban_odul: u64,
    pub ucret_donemi: u64,
    pub ilk_ucret: u64,
    pub asgari_ucret: u64,
    /// Dönem geçişinden sonra önceki ücret kaç blok daha kabul edilir.
    pub ucret_gecisi: u64,
    /// Kayıt damgasının beklenen deneme sayısı.
    pub ilk_damga: u64,
    pub asgari_damga: u64,
}

pub const COIN: u64 = 100_000_000;

impl Kurallar {
    pub fn ana() -> Self {
        Self {
            ag: Ag::Ana,
            ag_kimligi: *b"WH3A",
            genesis_zaman: 1_800_000_000,
            blok_suresi: 30,
            yari_omur: 3600,
            // Ana ağda başlangıç zorluğu ölçüme göre belirlenecek (yer tutucu).
            ilk_hedef: U256::MAX >> 20,
            hedef_siniri: U256::MAX >> 8,
            bekleme_siniri: 0,
            azami_islem: 36,
            azami_kayit: 20,
            ortanca_sayisi: 11,
            gelecek_siniri: 120,
            geri_alma: 120,
            olgunluk: 100,
            capa_penceresi: 360,
            rx_donemi: 2048,
            rx_gecikme: 64,
            ana_arz: 18_000_000 * COIN,
            odul_kaydirma: 22,
            taban_odul: COIN / 10,
            ucret_donemi: 720,
            ilk_ucret: COIN / 1000,
            asgari_ucret: COIN / 10_000,
            ucret_gecisi: 4,
            // Orta sınıf telefonda RandomX hafif kipte ~1 dk hedefi (ölçülecek; yer tutucu).
            ilk_damga: 2_000,
            asgari_damga: 100,
        }
    }

    /// Ortak test ağı. Ana ağdan farkı zorluk kipi: göreli kip (bekleme en çok 10 dk, yarı ömür
    /// 30 dk). Test ağında kazıcılar gelip gider; mutlak ASERT kapalı geçen saatleri saniyede bir
    /// blokla yetiştirmeye çalışırdı. Başlangıç zorluğu 8192 deneme: 12 iş parçacıklı bir masaüstü
    /// hafif kipte (~385 deneme/sn) ~20 sn'de blok bulur, ağ birkaç saatte 30 sn'ye oturur.
    pub fn test() -> Self {
        Self {
            ag: Ag::Test,
            ag_kimligi: *b"WH3T",
            // 27 Aralık 2026 00:00 UTC.
            genesis_zaman: 1_798_329_600,
            ilk_hedef: U256::MAX >> 13,
            yari_omur: 1800,
            bekleme_siniri: 600,
            ..Self::ana()
        }
    }

    pub fn yerel() -> Self {
        Self {
            ag: Ag::Yerel,
            ag_kimligi: *b"WH3Y",
            ilk_hedef: U256::MAX >> 3,
            hedef_siniri: U256::MAX >> 1,
            geri_alma: 10,
            olgunluk: 5,
            capa_penceresi: 20,
            rx_donemi: 16,
            rx_gecikme: 4,
            ucret_donemi: 10,
            ilk_damga: 4,
            asgari_damga: 1,
            ..Self::ana()
        }
    }
}
