//! Gerçek TCP bağlantılarıyla (yerel makinede) ağ testi.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use wh_ag::tcp::{baslat, simdi, tcp_baglan, tek_seferlik, Calistirici};
use wh_ag::{Dugum, Mesaj};
use wh_cuzdan::{Cuzdan, Tohum};
use wh_kanit::Kanitci;
use wh_zincir::is::TestIsi;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::{Kurallar, Zincir, COIN};

fn kanitci() -> Arc<Kanitci> {
    static K: OnceLock<Arc<Kanitci>> = OnceLock::new();
    K.get_or_init(|| Arc::new(Kanitci::new())).clone()
}

fn kurallar() -> Kurallar {
    static K: OnceLock<u64> = OnceLock::new();
    let mut k = Kurallar::yerel();
    k.genesis_zaman = *K.get_or_init(|| simdi() - 100_000);
    k
}

fn dugum() -> Dugum {
    let mut d = Dugum::new(Zincir::kanitciyla(kurallar(), Arc::new(TestIsi), kanitci()), None, simdi());
    // Test kısa sürsün: gizli aktarımın ambargosu 1-2 sn.
    d.ambargo = (1, 2);
    d
}

fn kaz_blok(d: &mut Dugum, madenci: &Cuzdan) {
    let onceki = d.z.uc();
    let zaman = simdi().max(d.z.asgari_zaman(&onceki));
    let mut b = taslak(&mut d.z, &d.havuz, madenci.odul_ic(&onceki), zaman).unwrap();
    assert!(kaz(d.z.pow(), &d.z.rx_anahtar(&onceki), &mut b, 1_000_000));
    d.yerel_blok(b, simdi()).unwrap();
}

fn bekle(adim: &str, mut kosul: impl FnMut() -> bool) {
    let bas = Instant::now();
    while !kosul() {
        assert!(bas.elapsed() < Duration::from_secs(60), "zaman aşımı: {adim}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn uc(c: &Calistirici) -> ([u8; 32], u64) {
    c.komut(|d| (d.z.uc(), d.z.yukseklik()))
}

#[test]
fn uc_dugum_tcp_uzerinden_esitlenir_blok_ve_islem_yayar() {
    let madenci = Cuzdan::new(&Tohum::yeni(), kurallar());
    let mut a = dugum();
    for _ in 0..25 {
        kaz_blok(&mut a, &madenci);
    }
    let a = baslat(a, "127.0.0.1:0").unwrap();
    let a_adres = a.adres().unwrap();
    let mut digerleri = vec![];
    for _ in 0..2 {
        let mut d = dugum();
        d.defter.ekle(&a_adres, "tohum");
        digerleri.push(baslat(d, "127.0.0.1:0").unwrap());
    }
    let (b, c) = (&digerleri[0], &digerleri[1]);
    bekle("eşitleme", || uc(b) == uc(&a) && uc(c) == uc(&a));
    assert_eq!(uc(c).1, 25);
    // b ve c birbirini a üzerinden öğrenip bağlanır.
    bekle("adres yayılımı", || b.komut(|d| d.esler().len()) >= 2 && c.komut(|d| d.esler().len()) >= 2);

    // c'de kazılan blok herkese yayılır.
    let m2 = Cuzdan::new(&Tohum::yeni(), kurallar());
    c.komut(move |d| kaz_blok(d, &m2));
    bekle("blok yayılımı", || uc(&a).1 == 26 && uc(b).1 == 26);

    // Kayıt ve ödeme: b'den yayılır, a kazar, c'deki alıcı parayı görür.
    let alici = Arc::new(std::sync::Mutex::new(Cuzdan::new(&Tohum::yeni(), kurallar())));
    let al2 = alici.clone();
    b.komut(move |d| {
        let r = al2.lock().unwrap().kayit(&d.z).unwrap();
        d.yerel_kayit(r).unwrap();
    });
    bekle("kayıt yayılımı", || a.komut(|d| d.havuz.kayit_sayisi()) == 1);
    let m3 = Cuzdan::new(&Tohum::yeni(), kurallar());
    a.komut(move |d| kaz_blok(d, &m3));
    bekle("kayıt bloğu", || uc(b).1 == 27 && uc(c).1 == 27);
    let adres = alici.lock().unwrap().adres();
    let madenci = Arc::new(std::sync::Mutex::new(madenci));
    let m4 = madenci.clone();
    // Hafif cüzdan işlemi bir düğüme tek seferlik bağlantıyla, gizli aktarım (sap) olarak verir.
    let i = b.komut(move |d| {
        let mut m = m4.lock().unwrap();
        m.esitle(&d.z).unwrap();
        m.gonder(&d.z, &adres, 5 * COIN, "tcp").unwrap()
    });
    let ag = kurallar().ag_kimligi;
    tek_seferlik(tcp_baglan(&b.adres().unwrap()).unwrap(), ag, &[Mesaj::SapIslem(Box::new(i))]).unwrap();
    bekle("işlem yayılımı", || c.komut(|d| d.havuz.islem_sayisi()) == 1);
    let m5 = Cuzdan::new(&Tohum::yeni(), kurallar());
    c.komut(move |d| kaz_blok(d, &m5));
    bekle("işlem bloğu", || uc(&a).1 == 28 && uc(b).1 == 28);
    let al3 = alici.clone();
    let bakiye = a.komut(move |d| {
        let mut al = al3.lock().unwrap();
        al.esitle(&d.z).unwrap();
        al.bakiye().harcanabilir
    });
    assert_eq!(bakiye, 5 * COIN);

    let _ = a.dur();
    for d in digerleri {
        let _ = d.dur();
    }
}

#[test]
fn el_sikismayan_ve_cop_yollayan_baglanti_dugumu_bozmaz() {
    let a = baslat(dugum(), "127.0.0.1:0").unwrap();
    // Çöp baytlar: el sıkışma çözülemez ya da ilk çerçeve açılamaz, bağlantı kapanır.
    let mut s = TcpStream::connect(a.adres().unwrap()).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
    let _ = s.write_all(&[7u8; 1600]);
    let _ = s.write_all(&[1, 0, 0, 0, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9]);
    // El sıkışma yanıtı ve düğümün şifreli selamı gelebilir; çöp çerçeveden sonra bağlantı
    // kapatılmalı (zaman aşımına kalmadan).
    let mut b = [0u8; 4096];
    let bas = Instant::now();
    let kapandi = loop {
        match s.read(&mut b) {
            Ok(0) => break true,
            Ok(_) => {}
            Err(e) => break !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut),
        }
    };
    assert!(kapandi && bas.elapsed() < Duration::from_secs(10), "çöp yollayan bağlantı kapatılmalı");
    // Düğüm hâlâ çalışıyor ve dürüst bir düğümle eşitlenir.
    let madenci = Cuzdan::new(&Tohum::yeni(), kurallar());
    a.komut(move |d| {
        for _ in 0..3 {
            kaz_blok(d, &madenci);
        }
    });
    let mut d = dugum();
    d.defter.ekle(&a.adres().unwrap(), "tohum");
    let b = baslat(d, "127.0.0.1:0").unwrap();
    bekle("eşitleme", || uc(&b) == uc(&a));
    let _ = a.dur();
    let _ = b.dur();
}

#[test]
fn tek_seferlik_yayin_karsi_almadan_basarili_saymaz() {
    let ag = kurallar().ag_kimligi;
    let a = baslat(dugum(), "127.0.0.1:0").unwrap();
    let kayit = |a: &Calistirici| {
        let c = Cuzdan::new(&Tohum::yeni(), kurallar());
        Mesaj::SapKayit(Box::new(a.komut(move |d| c.kayit(&d.z).unwrap())))
    };
    // Başarı dönünce işlem karşıya ulaşmıştır: ayrıca beklemeden görülür.
    let m = kayit(&a);
    tek_seferlik(tcp_baglan(&a.adres().unwrap()).unwrap(), ag, &[m]).unwrap();
    assert_eq!(a.komut(|d| d.havuz.kayit_sayisi() + d.sap_sayisi()), 1);
    // El sıkışıp mesajları okumadan kapatan karşı taraf: hata.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let adres = l.local_addr().unwrap().to_string();
    let t = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut ilk = [0u8; wh_ag::oturum::EL_BAYT];
        s.read_exact(&mut ilk).unwrap();
        let (_, yanit) = wh_ag::oturum::yanitla(&ag, &ilk).unwrap();
        s.write_all(&yanit).unwrap();
        std::thread::sleep(Duration::from_millis(500));
    });
    let m = kayit(&a);
    assert!(tek_seferlik(tcp_baglan(&adres).unwrap(), ag, &[m]).is_err());
    t.join().unwrap();
    let _ = a.dur();
}
