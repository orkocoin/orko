//! Gerçek Tor ağı üzerinden deneme (uygulamayla gelen tor.exe ile). İnternet ister ve bir iki
//! dakika sürer; normal koşuda çalışmaz. Elle:
//! cargo test --release -p wh-ag --test tor -- --ignored --nocapture

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use wh_ag::tcp::{calistir, simdi, Tasiyici};
use wh_ag::tor::Tor;
use wh_ag::{Dugum, Mesaj};
use wh_cuzdan::{Cuzdan, Tohum};
use wh_kanit::Kanitci;
use wh_zincir::is::TestIsi;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::{Kurallar, Zincir, COIN};

fn tor_programi() -> PathBuf {
    std::env::var("WH_TOR").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../araclar/tor/tor/tor.exe")
    })
}

fn kurallar() -> Kurallar {
    static K: OnceLock<u64> = OnceLock::new();
    let mut k = Kurallar::yerel();
    k.genesis_zaman = *K.get_or_init(|| simdi() - 100_000);
    k
}

fn dugum() -> Dugum {
    static K: OnceLock<Arc<Kanitci>> = OnceLock::new();
    let k = K.get_or_init(|| Arc::new(Kanitci::new())).clone();
    let mut d = Dugum::new(Zincir::kanitciyla(kurallar(), Arc::new(TestIsi), k), None, simdi());
    d.ambargo = (2, 4);
    d
}

fn kaz_blok(d: &mut Dugum, m: &Cuzdan) {
    let onceki = d.z.uc();
    let zaman = simdi().max(d.z.asgari_zaman(&onceki));
    let mut b = taslak(&mut d.z, &d.havuz, m.odul_ic(&onceki), zaman).unwrap();
    assert!(kaz(d.z.pow(), &d.z.rx_anahtar(&onceki), &mut b, 1_000_000));
    d.yerel_blok(b, simdi()).unwrap();
}

fn bekle(adim: &str, saniye: u64, mut kosul: impl FnMut() -> bool) {
    let bas = Instant::now();
    while !kosul() {
        assert!(bas.elapsed() < Duration::from_secs(saniye), "zaman aşımı: {adim}");
        std::thread::sleep(Duration::from_millis(500));
    }
    println!("{adim}: {:.1} sn", bas.elapsed().as_secs_f64());
}

#[test]
#[ignore]
fn iki_dugum_tor_uzerinden_esitlenir_cuzdan_yeni_devreyle_yayar() {
    let kok = std::env::temp_dir().join("wh3-torexe-deneme");
    let bas = Instant::now();
    let ta = Tor::baslat(&tor_programi(), &kok.join("a"), true).unwrap();
    let a_adres = ta.adres().unwrap();
    println!("A Tor'a bağlandı: {:.1} sn, adres {a_adres}", bas.elapsed().as_secs_f64());
    assert!(a_adres.ends_with(".onion:9333"));
    let madenci = Cuzdan::new(&Tohum::yeni(), kurallar());
    let mut da = dugum();
    for _ in 0..10 {
        kaz_blok(&mut da, &madenci);
    }
    let a = calistir(da, ta);

    let bas = Instant::now();
    let tb = Tor::baslat(&tor_programi(), &kok.join("b"), false).unwrap();
    println!("B Tor'a bağlandı: {:.1} sn", bas.elapsed().as_secs_f64());
    let mut db = dugum();
    db.defter.ekle(&a_adres, "tohum");
    let tb2 = tb.clone();
    let b = calistir(db, tb);
    bekle("B, A'nın zincirine eşitlendi (onion servisinin yayımlanması dahil)", 600, || {
        b.komut(|d| d.z.yukseklik()) == 10
    });

    // Cüzdan: kayıt ve ödeme, her biri yeni Tor devresiyle A'ya tek seferlik, gizli aktarım olarak.
    let ag = kurallar().ag_kimligi;
    let alici = Arc::new(Mutex::new(Cuzdan::new(&Tohum::yeni(), kurallar())));
    let al = alici.clone();
    let r = b.komut(move |d| al.lock().unwrap().kayit(&d.z).unwrap());
    tb2.tek_seferlik_yay(std::slice::from_ref(&a_adres), ag, &[Mesaj::SapKayit(Box::new(r))]).unwrap();
    bekle("kayıt A'ya ulaştı", 120, || a.komut(|d| d.havuz.kayit_sayisi()) == 1);
    let m2 = Cuzdan::new(&Tohum::yeni(), kurallar());
    a.komut(move |d| kaz_blok(d, &m2));
    bekle("kayıt bloğu B'ye ulaştı", 120, || b.komut(|d| d.z.yukseklik()) == 11);
    let madenci = Arc::new(Mutex::new(madenci));
    let m = madenci.clone();
    let adres = alici.lock().unwrap().adres();
    let i = b.komut(move |d| {
        let mut m = m.lock().unwrap();
        m.esitle(&d.z).unwrap();
        m.gonder(&d.z, &adres, 2 * COIN, "tor").unwrap()
    });
    let bas = Instant::now();
    tb2.tek_seferlik_yay(std::slice::from_ref(&a_adres), ag, &[Mesaj::SapIslem(Box::new(i))]).unwrap();
    println!("ödeme yeni devreyle verildi: {:.1} sn", bas.elapsed().as_secs_f64());
    bekle("işlem A'ya ve B'ye ulaştı", 120, || {
        a.komut(|d| d.havuz.islem_sayisi()) == 1 && b.komut(|d| d.havuz.islem_sayisi()) == 1
    });
    // Tor süreci dışarıdan öldürülürse yeniden açılır ve düğüm bağlanmayı sürdürür.
    let no = tb2.surec_no();
    let oldur = std::process::Command::new("taskkill").args(["/F", "/PID", &no.to_string()]).output().unwrap();
    assert!(oldur.status.success());
    bekle("öldürülen Tor yeniden açıldı", 200, || tb2.denetle().unwrap());
    assert_ne!(tb2.surec_no(), no);
    let m3 = Cuzdan::new(&Tohum::yeni(), kurallar());
    a.komut(move |d| kaz_blok(d, &m3));
    bekle("yeni Tor ile blok ulaştı", 300, || b.komut(|d| d.z.yukseklik()) == 12);
    let _ = a.dur();
    let _ = b.dur();
}
