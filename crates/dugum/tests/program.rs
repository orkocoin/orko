//! Programın bütünü: gerçek disk, gerçek bağlantı (yerel makinede), gerçek kazıcı iş parçacıkları.
//! Yalnız iş kanıtı hızlı test işidir.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use wh_cuzdan::kasa::Zorluk;
use wh_cuzdan::{Cuzdan, GonderimDurumu as G, Guven, Hata as CHata, Tohum};
use wh_depo::{Depo, Saklama};
use wh_dugum::{Ayar, Durum, Hata, Pow, Program, Tasima};
use wh_zincir::{Kurallar, COIN};

const PAROLA: &str = "deneme-parola";

fn gecici(ad: &str) -> PathBuf {
    eski_klasorleri_sil("wh3-dugum-");
    let p = std::env::temp_dir().join(format!("wh3-dugum-{ad}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

/// Takvimin gerisinde bir ağ: zorluk en kolayda kalır, bloklar hızlı gelir.
fn kurallar() -> Kurallar {
    Kurallar { genesis_zaman: 1_790_000_000, ..Kurallar::yerel() }
}

fn ac(klasor: &Path, yalniz: bool, esler: &[String]) -> Result<Program, Hata> {
    Program::ac(Ayar {
        kurallar: kurallar(),
        klasor: klasor.to_path_buf(),
        tasima: Tasima::Duz { dinle: "127.0.0.1:0".into() },
        esler: esler.to_vec(),
        arsiv: true,
        yalniz,
        pow: Pow::Test,
        tam_kazim: false,
        oturma: 1,
        kasa_zorluk: Zorluk::TEST,
    })
}

fn bekle(adim: &str, mut kosul: impl FnMut() -> bool) {
    let bas = Instant::now();
    while !kosul() {
        assert!(bas.elapsed() < Duration::from_secs(90), "zaman aşımı: {adim}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn d(p: &Program) -> Durum {
    p.durum().unwrap()
}

fn bakiye(p: &Program) -> u64 {
    d(p).cuzdan.unwrap().bakiye.harcanabilir
}

/// En az `n` blok daha kazar ve durur.
fn kaz(p: &Program, n: u64) {
    let h = d(p).yukseklik + n;
    p.kazim(Some(2)).unwrap();
    bekle("kazım", || d(p).yukseklik >= h);
    p.kazim(None).unwrap();
    bekle("cüzdan yetişsin", || {
        let x = d(p);
        x.cuzdan.unwrap().yukseklik == x.yukseklik
    });
}

fn durumu(p: &Program, no: u64) -> G {
    p.gonderimler().unwrap().into_iter().find(|g| g.no == no).unwrap().durum
}

#[test]
fn iki_program_esitlenir_kaydolur_oder_kapanip_acilinca_kaldigi_yerden_surer() {
    let (ka, kb) = (gecici("a"), gecici("b"));
    let a = ac(&ka, true, &[]).unwrap();
    a.cuzdan_kur(PAROLA).unwrap();
    assert!(matches!(a.cuzdan_kur(PAROLA), Err(Hata::CuzdanVar)));
    kaz(&a, 20);
    assert!(bakiye(&a) > 10 * COIN);

    let b = ac(&kb, false, &[d(&a).adres.unwrap()]).unwrap();
    let kelimeler = b.cuzdan_kur(PAROLA).unwrap().join(" ");
    assert!(matches!(b.kaydol(), Err(Hata::Esitlenmedi)), "eş yokken ödeme ve kayıt yapılmaz");
    bekle("eşitleme", || d(&b).hazir && d(&b).uc == d(&a).uc);

    let b_adres = d(&b).cuzdan.unwrap().adres;
    bekle("a eşit", || d(&a).hazir);
    assert!(matches!(a.gonder(&b_adres, COIN, ""), Err(Hata::Cuzdan(CHata::AdresKayitsiz))));
    // b hiçbir şey yapmadan kaydolur: eşitlenince kayıt kendiliğinden başlar.
    bekle("kayıt kendiliğinden başlar", || d(&b).cuzdan.unwrap().kayit_suruyor);
    b.kaydol().unwrap(); // elle istemek de zararsız: zaten sürüyor
    // Kayıt a'ya ulaşana kadar aralıklı kazılır (çapa yalnız 20 blok geçerli).
    bekle("kayıt", || {
        kaz(&a, 1);
        std::thread::sleep(Duration::from_secs(1));
        d(&b).cuzdan.unwrap().kayitli
    });
    bekle("aynı uç", || d(&b).uc == d(&a).uc);

    let no = a.gonder(&b_adres, 3 * COIN, "selam").unwrap();
    assert_eq!(durumu(&a, no), G::Bekliyor);
    bekle("b bekleyen ödemeyi görür", || b.gelenler().unwrap().iter().any(|g| g.guven == Guven::Bekliyor));
    assert_eq!(bakiye(&b), 0, "bekleyen ödeme bakiyeye girmez");
    kaz(&a, 1);
    bekle("ödeme b'de", || bakiye(&b) == 3 * COIN);
    assert!(matches!(durumu(&a, no), G::Odendi { .. }));
    kaz(&a, 11);
    bekle("kesin", || b.gelenler().unwrap()[0].guven == Guven::Kesin);

    // Kapat, aç: zincir, cüzdan, defter yerinde; parola denetlenir; aynı klasör iki kez açılmaz.
    let (once, uc) = (d(&a).cuzdan.unwrap().bakiye, d(&a).uc);
    assert!(matches!(ac(&ka, true, &[]), Err(Hata::Depo(wh_depo::Hata::Kilitli))));
    a.kapat().unwrap();
    let a = ac(&ka, true, &[]).unwrap();
    assert_eq!(d(&a).uc, uc);
    assert!(matches!(a.cuzdan_ac("yanlış parola"), Err(Hata::Cuzdan(CHata::ParolaYanlis))));
    a.cuzdan_ac(PAROLA).unwrap();
    assert_eq!(d(&a).cuzdan.unwrap().yukseklik, d(&a).yukseklik, "zincir baştan taranmamalı");
    assert_eq!(d(&a).cuzdan.unwrap().bakiye, once);
    assert!(matches!(durumu(&a, no), G::Odendi { .. }));
    a.kapat().unwrap();
    b.kapat().unwrap();

    // Aynı 24 kelimeyle başka bir klasörde (başka cihaz) para yerinde.
    let kc = gecici("c");
    let b = ac(&kb, false, &[]).unwrap();
    let c = ac(&kc, false, &[d(&b).adres.unwrap()]).unwrap();
    c.cuzdan_geri_kur(&kelimeler, PAROLA).unwrap();
    bekle("geri kurulan cüzdan", || bakiye(&c) == 3 * COIN);
    c.kapat().unwrap();
    b.kapat().unwrap();
}

/// Kendi adresini kaydetmiş, parası olan tek başına düğüm.
fn hazir_dugum(k: &Path) -> Program {
    let a = ac(k, true, &[]).unwrap();
    a.cuzdan_kur(PAROLA).unwrap();
    kaz(&a, 20);
    a.kaydol().unwrap();
    a.kazim(Some(1)).unwrap();
    bekle("kayıt", || d(&a).cuzdan.unwrap().kayitli);
    a.kazim(None).unwrap();
    kaz(&a, 1);
    a
}

#[test]
fn defter_yazilamazsa_odeme_yapilmaz_bozuk_dosyalar_ve_baska_ag_zarar_vermez() {
    let k = gecici("hata");
    let a = hazir_dugum(&k);
    let adres = d(&a).cuzdan.unwrap().adres;
    let once = d(&a).cuzdan.unwrap().bakiye;
    // Defterin yan dosyası yazılamaz (dolu disk gibi).
    let engel = k.join("cuzdan/defter.wh.yeni");
    std::fs::create_dir(&engel).unwrap();
    assert!(matches!(a.gonder(&adres, COIN, "olmaz"), Err(Hata::Yazilamadi(_))));
    assert_eq!(d(&a).cuzdan.unwrap().bakiye, once, "para kilitli kalmamalı");
    assert!(a.gonderimler().unwrap().is_empty());
    kaz(&a, 6);
    assert!(a.gonderimler().unwrap().is_empty(), "yazılamayan ödeme sonradan da yapılmamalı");
    std::fs::remove_dir(&engel).unwrap();
    let no = a.gonder(&adres, COIN, "olur").unwrap();
    // İptal yazılamazsa asıl ödeme olduğu gibi sürer.
    std::fs::create_dir(&engel).unwrap();
    assert!(matches!(a.iptal(no), Err(Hata::Yazilamadi(_))));
    assert_eq!(durumu(&a, no), G::Bekliyor);
    std::fs::remove_dir(&engel).unwrap();
    kaz(&a, 1);
    assert!(matches!(durumu(&a, no), G::Odendi { .. }));
    let (uc, h, para) = (d(&a).uc, d(&a).yukseklik, d(&a).cuzdan.unwrap().bakiye);
    a.kapat().unwrap();

    // Başka ağın kurallarıyla açmak zinciri silmez.
    let baska = Program::ac(Ayar {
        kurallar: Kurallar { genesis_zaman: 5, ..kurallar() },
        klasor: k.clone(),
        tasima: Tasima::Duz { dinle: "127.0.0.1:0".into() },
        esler: vec![],
        arsiv: true,
        yalniz: true,
        pow: Pow::Test,
        tam_kazim: false,
        oturma: 0,
        kasa_zorluk: Zorluk::TEST,
    });
    assert!(matches!(baska.err(), Some(Hata::BaskaAg)));

    // Tarama kaydı bozuk: baştan taranır, sonuç aynı.
    let t = k.join("cuzdan/tarama.wh");
    let mut b = std::fs::read(&t).unwrap();
    let n = b.len();
    b[n / 2] ^= 1;
    std::fs::write(&t, b).unwrap();
    let a = ac(&k, true, &[]).unwrap();
    assert_eq!((d(&a).uc, d(&a).yukseklik), (uc, h));
    a.cuzdan_ac(PAROLA).unwrap();
    bekle("baştan tarama", || d(&a).cuzdan.unwrap().bakiye == para);
    a.kapat().unwrap();

    // Defter bozuk ya da yok: kilitler bilinmeden cüzdan açılmaz.
    let df = k.join("cuzdan/defter.wh");
    let asil = std::fs::read(&df).unwrap();
    std::fs::write(&df, &asil[..asil.len() - 1]).unwrap();
    let a = ac(&k, true, &[]).unwrap();
    assert!(matches!(a.cuzdan_ac(PAROLA), Err(Hata::DefterYok)));
    std::fs::remove_file(&df).unwrap();
    assert!(matches!(a.cuzdan_ac(PAROLA), Err(Hata::DefterYok)));
    std::fs::write(&df, &asil).unwrap();
    a.cuzdan_ac(PAROLA).unwrap();
    a.kapat().unwrap();
}

/// Öldürülecek süreç: sürekli kazar, durmadan kendine öder. Her başarılı `gonder`i yazar.
#[test]
#[ignore]
fn cocuk_oder() {
    let k = PathBuf::from(std::env::var("WH_COCUK").unwrap());
    let a = ac(&k, true, &[]).unwrap();
    a.cuzdan_ac(PAROLA).unwrap();
    let adres = d(&a).cuzdan.unwrap().adres;
    a.kazim(Some(2)).unwrap();
    let tur = std::env::var("WH_TUR").unwrap();
    // Ana süreç bu çocuğu öldürene kadar öder (sonsuz döngü bilerek).
    let mut i = 0u64;
    loop {
        let etiket = format!("t{tur}-{i}");
        if let Ok(no) = a.gonder(&adres, COIN / 10, &etiket) {
            println!("ODENDI {no} {etiket}");
        }
        std::thread::sleep(Duration::from_millis(30));
        i += 1;
    }
}

#[test]
fn odeme_sirasinda_oldurulen_program_ne_odeme_kaybeder_ne_iki_kez_oder() {
    let k = gecici("oldur");
    let a = ac(&k, true, &[]).unwrap();
    let t = Tohum::yeni();
    a.cuzdan_geri_kur(&t.kelimeler().join(" "), PAROLA).unwrap();
    kaz(&a, 30);
    a.kaydol().unwrap();
    a.kazim(Some(1)).unwrap();
    bekle("kayıt", || d(&a).cuzdan.unwrap().kayitli);
    a.kapat().unwrap();

    let mut soylenen: Vec<(u64, String)> = vec![];
    for tur in 0..8u64 {
        let mut c = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "cocuk_oder", "--nocapture"])
            .env("WH_COCUK", &k)
            .env("WH_TUR", tur.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let cikti = c.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<(u64, String)>();
        let oku = std::thread::spawn(move || {
            for s in BufReader::new(cikti).lines().map_while(Result::ok) {
                let Some((no, e)) = s.split("ODENDI ").nth(1).and_then(|s| s.split_once(' ')) else { continue };
                let _ = tx.send((no.parse().unwrap(), e.to_string()));
            }
        });
        // Birkaç ödemeden sonra rastgele bir anda öldür (makine yavaşsa da ödeme yapılmış olur).
        for _ in 0..2 + rand::random::<u64>() % 5 {
            soylenen.push(rx.recv_timeout(Duration::from_secs(60)).expect("çocuk ödeme yapmalı"));
        }
        std::thread::sleep(Duration::from_millis(rand::random::<u64>() % 500));
        c.kill().unwrap();
        c.wait().unwrap();
        oku.join().unwrap();
        soylenen.extend(rx.try_iter());
    }
    assert!(soylenen.len() >= 8, "deneme yeterince ödeme yapmadı: {}", soylenen.len());

    let a = ac(&k, true, &[]).unwrap();
    a.cuzdan_ac(PAROLA).unwrap();
    a.kazim(Some(2)).unwrap();
    bekle("bütün ödemeler sonuçlanır", || {
        a.gonderimler().unwrap().iter().all(|g| matches!(g.durum, G::Odendi { .. }))
    });
    a.kazim(None).unwrap();
    // Söylenen her ödeme defterde.
    let defter = a.gonderimler().unwrap();
    for (no, e) in &soylenen {
        assert!(defter.iter().any(|g| g.no == *no), "{e} defterde yok");
    }
    bekle("cüzdan yetişsin", || {
        let x = d(&a);
        x.cuzdan.unwrap().yukseklik == x.yukseklik
    });
    let (para, uc) = (d(&a).cuzdan.unwrap().bakiye, d(&a).uc);
    a.kapat().unwrap();

    // Bağımsız denetim: zincir diskten okunur, cüzdan 24 kelimeden baştan kurulur.
    let kr = kurallar();
    let mut depo = Depo::ac(&k.join("zincir"), &kr, Saklama::ARSIV).unwrap();
    let mut z = wh_zincir::Zincir::yeni(kr.clone(), std::sync::Arc::new(wh_zincir::is::TestIsi));
    depo.zincire_yukle(&mut z).unwrap();
    assert_eq!(z.uc(), uc, "diskteki zincir kapanıştakiyle aynı olmalı");
    let mut c = Cuzdan::new(&t, kr);
    c.esitle_kaynakla(&z, &|h| depo.oku(h).unwrap()).unwrap();
    let say = |e: &str| {
        c.notlar().iter().filter(|n| n.not_alani[..e.len()] == *e.as_bytes() && n.not_alani[e.len()] == 0).count()
    };
    for (_, e) in &soylenen {
        assert_eq!(say(e), 1, "{e} tam bir kez ödenmeli");
    }
    let b = c.bakiye();
    assert_eq!(b.harcanabilir + b.olgunlasmamis, z.durum().eko.dagitilan, "para kayboldu ya da çoğaldı");
    assert_eq!(b, para, "kayıttan süren cüzdan, baştan taranan ile aynı olmalı");
    println!("{} ödeme, 8 öldürme, {} blok", defter.len(), z.yukseklik());
}

/// Küçük ödüllerden büyük ödeme: birleştirmeler kendiliğinden yapılır, ödeme tam bir kez gider;
/// geçmiş, blok gezgini ve arama zincirle tutar.
#[test]
fn planli_odeme_gecmis_ve_gezgin() {
    let k = gecici("plan");
    let a = hazir_dugum(&k);
    let c = d(&a).cuzdan.unwrap();
    let (adres, once) = (c.adres, c.bakiye.harcanabilir + c.bakiye.olgunlasmamis);
    assert!(c.birlesmeden < c.azami_gonderim && c.azami_gonderim < c.bakiye.harcanabilir);
    let tutar = 40 * COIN;
    assert!(matches!(a.gonder(&adres, tutar, ""), Err(Hata::Cuzdan(CHata::BirlestirmeGerekli))));
    assert!(matches!(a.gonder_planli(&adres, once * 2, ""), Err(Hata::Cuzdan(CHata::Yetersiz { .. }))));
    assert!(d(&a).cuzdan.unwrap().plan.is_none());
    // Vazgeçilen plan ödemez.
    assert_eq!(a.gonder_planli(&adres, 30 * COIN, "vazgeç\u{202e}\n").unwrap(), None);
    a.plan_iptal().unwrap();
    kaz(&a, 3);
    assert!(a.gonderimler().unwrap().iter().all(|g| g.birlestirme && matches!(g.durum, G::Odendi { .. })));
    assert_eq!(a.gonder_planli(&adres, tutar, "büyük\u{202e}\n").unwrap(), None);
    let p = d(&a).cuzdan.unwrap().plan.unwrap();
    assert!(p.toplam >= 1);
    assert!(matches!(a.gonder_planli(&adres, COIN, ""), Err(Hata::PlanVar)));
    for _ in 0..p.toplam + 2 {
        kaz(&a, 1);
    }
    assert!(d(&a).cuzdan.unwrap().plan.is_none() && a.plan_hatasi_al().is_none());
    let odemeler: Vec<_> = a.gonderimler().unwrap().into_iter().filter(|g| !g.birlestirme).collect();
    assert_eq!(odemeler.len(), 1, "tam bir ödeme");
    assert!(matches!(odemeler[0].durum, G::Odendi { .. }));

    // Olabilecek en büyük ödeme de çıkar.
    kaz(&a, 6);
    let c = d(&a).cuzdan.unwrap();
    let azami = c.azami_gonderim - d(&a).ucret;
    if a.gonder_planli(&adres, azami, "hepsi").unwrap().is_none() {
        let n = d(&a).cuzdan.unwrap().plan.unwrap().toplam;
        kaz(&a, n as u64 + 3);
    }
    assert!(a.plan_hatasi_al().is_none());
    assert!(a.gonderimler().unwrap().iter().any(|g| g.tutar == azami && matches!(g.durum, G::Odendi { .. })));

    // Geçmiş: her ödül bir kez, tutarları blok gezginiyle aynı.
    let (uc, h) = (d(&a).yukseklik, a.hareketler(500).unwrap());
    let oduller: Vec<_> = h.iter().filter(|x| x.tur == "odul").collect();
    assert_eq!(oduller.len() as u64, uc, "bütün blokları biz kazdık");
    let bloklar: Vec<_> = (0..=uc / 50).flat_map(|i| a.bloklar(Some(uc.saturating_sub(i * 50)), 50).unwrap()).collect();
    for x in &oduller {
        let b = bloklar.iter().find(|b| Some(b.yukseklik) == x.yukseklik).unwrap();
        assert!(b.benim);
        assert_eq!(b.odul, x.tutar);
        assert_eq!(x.durum, if x.onay > kurallar().olgunluk { "hazir" } else { "olgunlasiyor" });
    }
    let yeni: u64 = bloklar.iter().filter(|b| b.yukseklik > 0).map(|b| (b.yukseklik, b.odul - b.ucretler)).collect::<std::collections::BTreeMap<_, _>>().values().sum();
    let ag = a.ag_bilgisi().unwrap();
    assert_eq!((ag.yukseklik, ag.dagitilan), (uc, yeni));
    assert!(bloklar.iter().find(|b| b.yukseklik == 0).is_some_and(|b| b.odul == 0 && !b.benim));
    let g = h.iter().find(|x| x.not_metni == "büyük").expect("nottaki denetim karakterleri atılmalı");
    assert_eq!((g.tur, g.tutar, g.no.is_some(), g.kim.as_str()), ("giden", tutar, true, adres.as_str()));
    let yer = g.yukseklik.unwrap();
    let b = a.blok_ayrinti(yer).unwrap().unwrap();
    assert!(b.islemler.iter().any(|i| i.id == g.id && i.benim && i.ucret == g.ucret && !i.kanit_silindi));
    assert_eq!(b.ozet.benim_islemler.len(), b.islemler.len());
    let t = a.islem_ayrinti(&g.id, Some(yer)).unwrap().unwrap();
    assert_eq!((t.yukseklik, t.onay, t.hareket.as_ref()), (Some(yer), uc + 1 - yer, Some(g)));
    assert_eq!(a.ara(&format!("#{yer}")).unwrap(), Some((yer, None)));
    assert_eq!(a.ara(&b.ozet.kimlik[..20]).unwrap(), Some((yer, None)));
    assert_eq!(a.ara(&g.id.to_uppercase()).unwrap(), Some((yer, Some(g.id.clone()))));
    assert_eq!(a.ara("zz").unwrap(), None);
    assert!(a.blok_ayrinti(uc + 1).unwrap().is_none());
    // Bekleyen ödeme de bulunur.
    let no = a.gonder(&adres, COIN, "yolda").unwrap();
    let y = a.hareketler(5).unwrap().into_iter().find(|x| x.no == Some(no)).unwrap();
    assert_eq!(y.durum, "bekliyor");
    assert!(a.islem_ayrinti(&y.id, None).unwrap().unwrap().yukseklik.is_none());

    // Cüzdan kapalıyken gezgin çalışır ama hiçbir şeyi "bizim" diye göstermez.
    a.cuzdan_kapat().unwrap();
    assert!(a.bloklar(None, 10).unwrap().iter().all(|b| !b.benim && b.benim_islemler.is_empty()));
    assert!(matches!(a.hareketler(5), Err(Hata::CuzdanKapali)));
    a.kapat().unwrap();
}

/// Unutulan parola: aynı kelimelerle yenilenen cüzdan bekleyen ödemesini unutmaz; başka
/// kelimeler eskisini silmez, yedekler.
#[test]
fn parola_yenilenince_bekleyen_odeme_unutulmaz() {
    let k = gecici("yenile");
    let a = hazir_dugum(&k);
    let c = d(&a).cuzdan.unwrap();
    let kelimeler = a.kelimeler(PAROLA).unwrap().join(" ");
    assert!(matches!(a.kelimeler("yanlış"), Err(Hata::Cuzdan(CHata::ParolaYanlis))));
    let no = a.gonder(&c.adres, COIN, "sürer").unwrap();
    assert!(matches!(a.cuzdan_yenile("bir iki üç", "yeni-parola"), Err(Hata::Cuzdan(_))));
    a.cuzdan_yenile(&kelimeler, "yeni-parola").unwrap();
    assert_eq!(d(&a).cuzdan.unwrap().adres, c.adres);
    assert_eq!(a.gonderimler().unwrap().len(), 1);
    kaz(&a, 1);
    assert!(matches!(durumu(&a, no), G::Odendi { .. }));
    a.cuzdan_kapat().unwrap();
    assert!(matches!(a.cuzdan_ac(PAROLA), Err(Hata::Cuzdan(CHata::ParolaYanlis))));
    a.cuzdan_ac("yeni-parola").unwrap();

    let eski_kasa = std::fs::read(k.join("cuzdan/kasa.wh")).unwrap();
    a.cuzdan_yenile(&Tohum::yeni().kelimeler().join(" "), PAROLA).unwrap();
    assert_ne!(d(&a).cuzdan.unwrap().adres, c.adres);
    assert!(a.gonderimler().unwrap().is_empty());
    let yedekler: Vec<_> = std::fs::read_dir(k.join("cuzdan")).unwrap().flatten().filter(|e| e.path().is_dir()).collect();
    assert!(yedekler.iter().any(|y| std::fs::read(y.path().join("kasa.wh")).unwrap() == eski_kasa));
    a.cuzdan_yenile(&kelimeler, PAROLA).unwrap();
    bekle("eski cüzdan geri geldi", || bakiye(&a) > 10 * COIN);
    a.kapat().unwrap();
}

/// Testlerin geçici klasörleri: aynı önekli ve 1 saatten eski kalıntılar silinir. Son
/// çalışmanınki incelemek için kalır; aynı anda çalışan başka bir denemeninkine dokunulmaz.
fn eski_klasorleri_sil(onek: &str) {
    let Ok(it) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in it.flatten() {
        let eski = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|y| y.as_secs() > 3600);
        if eski && e.file_name().to_string_lossy().starts_with(onek) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Göreli kip değişikliğinden önce açılmış bir deneme ağı eski zorluk kuralıyla açılır; sonradan
/// açılan ağ göreli kipte çalışır. Başlangıç bloğu kimliği sabitlenmiştir: değişirse bütün ağlar
/// ayrılır. (Sürüm 2, takas kilidiyle bilerek değiştirdi; sürüm 1 ağları artık ayrı ağlardır.)
#[test]
fn eski_deneme_agi_ayni_kalir_yenisi_goreli_kipte() {
    let eski = gecici("eski-ag");
    std::fs::create_dir_all(&eski).unwrap();
    std::fs::write(eski.join("baslangic.txt"), "1798053254").unwrap();
    let k = wh_dugum::yerel_kurallar(&eski, None).unwrap();
    let kimlik: String = wh_zincir::genesis(&k).kimlik().iter().map(|x| format!("{x:02x}")).collect();
    assert_eq!(kimlik, "51fb721b1dbdbcb01c4076df215069d5adbc5a68ec2b93a8a330897fa0bd3a9a");
    assert_eq!(k.bekleme_siniri, 0);
    let yeni = gecici("yeni-ag");
    let k = wh_dugum::yerel_kurallar(&yeni, Some(wh_dugum::GORELI_KIP_BASLANGICI)).unwrap();
    assert_eq!(k.bekleme_siniri, 180);
}
