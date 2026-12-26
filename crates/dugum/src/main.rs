//! `orko`: düğüm, kazıcı ve cüzdanın komut satırı.

use std::io::{self, BufRead, IsTerminal, Write};
use std::path::PathBuf;

use wh_ag::tcp::simdi;
use wh_cuzdan::kasa::Zorluk;
use wh_cuzdan::{GonderimDurumu as G, Guven};
use wh_dugum::kazici::Kip;
use wh_dugum::{tor_bul, yerel_kurallar, Ayar, Durum, Hata, Pow, Program, Tasima};
use wh_zincir::{Ag, Kurallar, COIN};
use zeroize::Zeroizing;

const YARDIM: &str = "\
Kullanım: orko [seçenekler]
  --ag yerel|test        Ağ (varsayılan: yerel deneme ağı)
  --klasor YOL           Verilerin duracağı klasör (varsayılan: orko-veri)
  --es ADRES             Bilinen bir düğüm (birden çok kez yazılabilir)
  --ilk                  Ağın ilk düğümü: eş beklemeden kazar
  --baslangic SANİYE     Yerel ağın başlangıç zamanı (ötekiyle aynı ağda olmak için)
  --hafif-kayit          Eski kanıtları ve zarfları sil (varsayılan: hepsini sakla)
  --duz ADRES            Tor YERİNE düz bağlantı, ör. 127.0.0.1:9333 (IP adresiniz görünür)
  --tor YOL              Tor programının yeri
  --servis               Sunucu kipi: komut beklemez, kazmaz; durumu her dakika yazar (ekrana ve
                         klasördeki saglik.json'a), kapatma sinyaliyle düzgün kapanır
  --cuzdan-parola-dosyasi YOL
                         Servis kipinde cüzdanı bu dosyadaki parolayla açar: adres kendiliğinden
                         kaydolur, gelen ödemeler görülür (yine kazmaz)";

const KOMUTLAR: &str = "\
  durum                  Düğüm, cüzdan ve kazım durumu
  kur                    Yeni cüzdan
  geri-kur               24 kelimeden cüzdan
  ac / kilitle           Cüzdanı aç / kapat
  adres                  Adresini göster
  kaydol                 Adres kaydını şimdi başlat (gerek yok: eşitlenince kendiliğinden)
  gonder ADRES TUTAR [NOT]
  gonderimler            Yolladığın ödemeler
  iptal NO               Henüz bloğa girmemiş ödemeyi geri çekmeyi dene
  gelenler               Sana gelen ödemeler
  birlestir              Küçük paraları birleştir
  kaz SAYI / kaz dur     Kazımı başlat / durdur
  es ADRES               Düğüm adresi ekle
  cik                    Kapat";

struct Secenek {
    ag: Ag,
    klasor: PathBuf,
    esler: Vec<String>,
    ilk: bool,
    baslangic: Option<u64>,
    arsiv: bool,
    duz: Option<String>,
    tor: PathBuf,
    servis: bool,
    parola_dosyasi: Option<PathBuf>,
}

fn secenekler() -> Result<Secenek, String> {
    let mut s = Secenek {
        ag: Ag::Yerel,
        klasor: "orko-veri".into(),
        esler: vec![],
        ilk: false,
        baslangic: None,
        arsiv: true,
        duz: None,
        tor: tor_bul(),
        servis: false,
        parola_dosyasi: None,
    };
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        let mut deger = || a.next().ok_or(format!("{x} için değer eksik"));
        match x.as_str() {
            "--ag" => {
                s.ag = match deger()?.as_str() {
                    "yerel" => Ag::Yerel,
                    "test" => Ag::Test,
                    "ana" => return Err("Ana ağ henüz yok: önce test ağı ve dış denetim.".into()),
                    y => return Err(format!("bilinmeyen ağ: {y}")),
                }
            }
            "--klasor" => s.klasor = deger()?.into(),
            "--es" => s.esler.push(deger()?),
            "--ilk" => s.ilk = true,
            "--baslangic" => s.baslangic = Some(deger()?.parse().map_err(|_| "başlangıç zamanı sayı olmalı")?),
            "--hafif-kayit" => s.arsiv = false,
            "--duz" => s.duz = Some(deger()?),
            "--tor" => s.tor = deger()?.into(),
            "--servis" => s.servis = true,
            "--cuzdan-parola-dosyasi" => s.parola_dosyasi = Some(PathBuf::from(deger()?)),
            "--yardim" | "--help" | "-h" => return Err(YARDIM.into()),
            _ => return Err(format!("bilinmeyen seçenek: {x}\n\n{YARDIM}")),
        }
    }
    Ok(s)
}

fn kurallar(s: &Secenek) -> Result<Kurallar, String> {
    if s.ag == Ag::Test {
        let k = Kurallar::test();
        if k.genesis_zaman > simdi() {
            return Err("Test ağı henüz başlamadı. Şimdilik yerel ağı kullanın.".into());
        }
        return Ok(k);
    }
    yerel_kurallar(&s.klasor, s.baslangic).map_err(|e| e.to_string())
}

/// "1,5" ya da "1.5" → parça. Fazla ondalık yuvarlanmaz, reddedilir.
fn tutar_coz(s: &str) -> Option<u64> {
    let (tam, kesir) = s.split_once([',', '.']).unwrap_or((s, ""));
    let rakam = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    if tam.is_empty() || !rakam(tam) || !rakam(kesir) || kesir.len() > 8 {
        return None;
    }
    let k: u64 = format!("{kesir:0<8}").parse().ok()?;
    tam.parse::<u64>().ok()?.checked_mul(COIN)?.checked_add(k)
}

fn tutar_yaz(p: u64) -> String {
    let k = format!("{:08}", p % COIN);
    let k = k.trim_end_matches('0');
    if k.is_empty() { format!("{}", p / COIN) } else { format!("{},{k}", p / COIN) }
}

fn sor(ne: &str) -> io::Result<String> {
    print!("{ne}");
    io::stdout().flush()?;
    let mut s = String::new();
    if io::stdin().lock().read_line(&mut s)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(s.trim().to_string())
}

fn parola(ne: &str) -> io::Result<Zeroizing<String>> {
    if io::stdin().is_terminal() {
        rpassword::prompt_password(ne).map(Zeroizing::new)
    } else {
        sor(ne).map(Zeroizing::new)
    }
}

fn yeni_parola() -> Result<Zeroizing<String>, Hata> {
    let p = parola("Yeni parola (en az 8 karakter): ")?;
    if p.chars().count() < 8 {
        return Err(io::Error::other("parola çok kısa").into());
    }
    if *p != *parola("Parola yeniden: ")? {
        return Err(io::Error::other("iki parola aynı değil").into());
    }
    Ok(p)
}

fn durum_yaz(d: &Durum) {
    println!("Blok: {} ({} sn önce)   Eş: {} giden, {} gelen   {}", d.yukseklik, d.son_blok_yasi, d.giden, d.gelen,
        if d.hazir { "ağla eşit" } else { "ağa bağlanıyor / eşitleniyor" });
    if let Some(a) = &d.adres {
        println!("Düğüm adresi: {a}");
    }
    println!("İşlem ücreti: {}", tutar_yaz(d.ucret));
    uyari_yaz(d);
    if let Some(c) = &d.cuzdan {
        println!("Bakiye: {}   (gönderimde {}, olgunlaşmamış ödül {})", tutar_yaz(c.bakiye.harcanabilir),
            tutar_yaz(c.bakiye.gonderimde), tutar_yaz(c.bakiye.olgunlasmamis));
        if !c.kayitli {
            println!("Adresiniz henüz ağda kayıtlı değil; kayıt kendiliğinden yapılır, bloğa girince para alabilirsiniz.");
        }
    } else {
        println!("Cüzdan kapalı.");
    }
    if let Some(k) = &d.kazim {
        let kip = match k.kip {
            Kip::Tam => "tam kip",
            Kip::Hafif => "hafif kip",
            Kip::Test => "test",
        };
        println!("Kazım: {} iş parçacığı, {:.0} deneme/sn ({kip}), {} blok bulundu{}", k.isci, k.hiz, k.bulunan,
            if k.bekliyor { "  (beklemede: eş yok ya da eşitleniyor)" } else { "" });
        if let Some(h) = &k.hata {
            println!("!! Kazım durdu: {h}");
        }
    }
}

fn uyari_yaz(d: &Durum) {
    if let Some(a) = d.catal {
        if a.derin {
            println!("!! AĞ BÖLÜNMÜŞ GÖRÜNÜYOR. Yeni ödeme durduruldu.");
        } else {
            println!("!! Güçlü bir rakip zincir var: {}. bloktan sonraki ödemeler geri alınabilir.", a.catal);
        }
    }
    if d.yavas {
        println!("!! Bloklar çok yavaş geliyor: bağlantı kopuk ya da düğüm kuşatılmış olabilir. Gelen ödemelere güvenmeyin.");
    }
    if let Some(h) = &d.disk_hatasi {
        println!("!! Zincir diske yazılamıyor: {h}");
    }
    if let Some(h) = &d.tor_hatasi {
        println!("!! Tor çalışmıyor: {h}");
    }
    if let Some(c) = &d.cuzdan {
        if c.geri_alinan > 0 {
            println!("!! Daha önce gelen {} ödeme zincirden düştü.", c.geri_alinan);
        }
        if let Some(h) = &c.hata {
            println!("!! {h}");
        }
    }
}

fn gonderim_metni(d: &G) -> String {
    match d {
        G::Bekliyor => "bloğa girmeyi bekliyor".into(),
        G::IptalBekliyor => "iptal istendi, sonuç bekleniyor".into(),
        G::UcretArtti => "ücret çok arttı; bekleyin ya da iptal edin".into(),
        G::KaynakYok => "harcanan para zincirden düştü; geri gelirse sürer".into(),
        G::Odendi { onay } => format!("ödendi ({onay} onay)"),
        G::IptalEdildi { onay } => format!("iptal edildi ({onay} onay)"),
        G::BaskaYerdeHarcandi { onay } => format!("yapılmadı: aynı para başka cihazdan harcanmış ({onay} onay)"),
    }
}

/// `false`: çıkış.
fn komut(p: &Program, satir: &str) -> Result<bool, Hata> {
    let mut s = satir.split_whitespace();
    let Some(k) = s.next() else { return Ok(true) };
    let v: Vec<&str> = s.collect();
    match (k, v.as_slice()) {
        ("durum", _) => durum_yaz(&p.durum()?),
        ("kur", _) => {
            if p.cuzdan_var() {
                return Err(Hata::CuzdanVar);
            }
            let kelimeler = Zeroizing::new(p.cuzdan_kur(&yeni_parola()?)?);
            println!("\nBu 24 kelimeyi sırasıyla kâğıda yazın. Bir daha gösterilmez; kaybolursa para geri gelmez.\n");
            for (i, k) in kelimeler.iter().enumerate() {
                print!("{:>2}. {k:<12}{}", i + 1, if i % 4 == 3 { "\n" } else { "" });
            }
            println!();
        }
        ("geri-kur", _) => {
            if p.cuzdan_var() {
                return Err(Hata::CuzdanVar);
            }
            let k = parola("24 kelime (boşlukla ayırın): ")?;
            p.cuzdan_geri_kur(&k, &yeni_parola()?)?;
            println!("Cüzdan geri kuruldu; zincir taranıyor.");
        }
        ("ac", _) => {
            p.cuzdan_ac(&parola("Parola: ")?)?;
            println!("Cüzdan açıldı.");
        }
        ("kilitle", _) => {
            p.cuzdan_kapat()?;
            println!("Cüzdan kapandı.");
        }
        ("adres", _) => println!("{}", p.durum()?.cuzdan.ok_or(Hata::CuzdanKapali)?.adres),
        ("kaydol", _) => {
            p.kaydol()?;
            println!("Kayıt sürüyor; bloğa girince 'durum' artık uyarmaz.");
        }
        ("gonder", [adres, tutar, not @ ..]) => {
            let Some(t) = tutar_coz(tutar) else {
                println!("Tutar anlaşılmadı. Örnek: 1,5 (en çok 8 ondalık)");
                return Ok(true);
            };
            let d = p.durum()?;
            uyari_yaz(&d);
            println!("{adres}\nadresine {} gidecek, ücret {}.", tutar_yaz(t), tutar_yaz(d.ucret));
            if sor("Onaylamak için 'evet' yazın: ")? != "evet" {
                println!("Vazgeçildi.");
                return Ok(true);
            }
            match p.gonder_planli(adres, t, &not.join(" "))? {
                Some(no) => println!("Gönderim no {no}. 'gonderimler' ile izleyin."),
                None => println!("Para çok parçada: önce birleştiriliyor, ödeme sonra kendiliğinden gidecek. Program açık kalsın."),
            }
        }
        ("gonderimler", _) => {
            for g in p.gonderimler()? {
                let kime = if g.birlestirme { "birleştirme".to_string() } else { g.alici };
                println!("{:>3}  {}  {}  {}", g.no, tutar_yaz(g.tutar), kime, gonderim_metni(&g.durum));
            }
        }
        ("iptal", [no]) if no.parse::<u64>().is_ok() => {
            p.iptal(no.parse().expect("denetlendi"))?;
            println!("İptal istendi. 'iptal edildi' görmeden ödeme iptal olmuş sayılmaz.");
        }
        ("gelenler", _) => {
            uyari_yaz(&p.durum()?);
            for g in p.gelenler()? {
                let durum = match g.guven {
                    Guven::Tehlikede => "TEHLİKEDE: geri alınabilir",
                    Guven::Bekliyor => "bekliyor: henüz blokta değil, güvenmeyin",
                    Guven::Onaylaniyor => "onaylanıyor",
                    Guven::Guvenli => "güvenli",
                    Guven::Kesin => "kesin",
                };
                let not = String::from_utf8_lossy(&g.not_alani);
                // Not alanını gönderen yazar: uçbirimi yönetecek karakterler gösterilmez.
                let not: String = not.trim_end_matches('\0').chars().filter(|c| !c.is_control()).collect();
                println!("{}  {} ({}/{} onay)  {not}", tutar_yaz(g.tutar), durum, g.onay, g.onerilen_onay);
            }
        }
        ("birlestir", _) => println!("Gönderim no {}.", p.birlestir()?),
        ("kaz", ["dur"]) => p.kazim(None)?,
        ("kaz", [n]) if n.parse::<usize>().is_ok_and(|n| (1..=1024).contains(&n)) => {
            p.kazim(Some(n.parse().expect("denetlendi")))?;
            println!("Kazım açıldı.");
        }
        ("es", [a]) if wh_ag::mesaj::adres_gecerli(a) => p.es_ekle(a)?,
        ("cik", _) => return Ok(false),
        _ => println!("{KOMUTLAR}"),
    }
    Ok(true)
}

fn calis() -> Result<(), String> {
    let s = secenekler()?;
    let k = kurallar(&s)?;
    let test = s.ag == Ag::Test;
    if s.ag == Ag::Yerel {
        println!("Yerel deneme ağı (başlangıç {}). Buradaki paranın değeri yoktur.", k.genesis_zaman);
    }
    let tasima = match s.duz {
        Some(dinle) => {
            println!("Tor KAPALI: IP adresiniz bağlandığınız düğümlere görünür.");
            Tasima::Duz { dinle }
        }
        None => {
            println!("Tor'a bağlanılıyor (ilk açılış bir iki dakika sürebilir)...");
            Tasima::Tor { program: s.tor, acilis: Default::default() }
        }
    };
    let klasor = s.klasor.clone();
    let p = Program::ac(Ayar {
        kurallar: k,
        klasor: s.klasor,
        tasima,
        esler: s.esler,
        arsiv: s.arsiv,
        yalniz: s.ilk,
        pow: Pow::RandomX,
        tam_kazim: test,
        oturma: 10,
        kasa_zorluk: Zorluk::VARSAYILAN,
    })
    .map_err(|e| e.to_string())?;
    if s.servis {
        if let Some(y) = &s.parola_dosyasi {
            let pw = Zeroizing::new(std::fs::read_to_string(y).map_err(|e| format!("parola dosyası okunamadı: {e}"))?);
            p.cuzdan_ac(pw.trim_end_matches(['\r', '\n'])).map_err(|e| format!("cüzdan açılamadı: {e}"))?;
            println!("Cüzdan açık (yalnız almak için; kazım kapalı).");
        }
        return servis(&p, &klasor);
    } else if s.parola_dosyasi.is_some() {
        return Err("--cuzdan-parola-dosyasi yalnız --servis ile kullanılır.".into());
    }
    println!("Düğüm açıldı. Komutlar için 'yardim' yazın.");
    if !p.cuzdan_var() {
        println!("Cüzdan yok: 'kur' ya da 'geri-kur'.");
    }
    while let Ok(satir) = sor("> ") {
        match komut(&p, &satir) {
            Ok(true) => {}
            Ok(false) => break,
            Err(Hata::Durdu) => return Err("Düğüm durdu.".into()),
            Err(e) => println!("{e}"),
        }
    }
    println!("Kapatılıyor...");
    p.kapat().map_err(|e| e.to_string())
}

/// Sunucu kipi: kapatma sinyaline (Ctrl+C, systemd'nin SIGTERM'i) kadar çalışır.
fn servis(p: &Program, klasor: &std::path::Path) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::Arc;
    let dur = Arc::new(AtomicBool::new(false));
    let d2 = dur.clone();
    ctrlc::set_handler(move || d2.store(true, SeqCst)).map_err(|e| format!("sinyal dinlenemiyor: {e}"))?;
    println!("Sunucu kipinde açıldı. Durum her dakika yazılır; kapatmak için Ctrl+C.");
    let mut son = std::time::Instant::now() - std::time::Duration::from_secs(3600);
    let mut hata = None;
    while !dur.load(SeqCst) {
        if son.elapsed() >= std::time::Duration::from_secs(60) {
            son = std::time::Instant::now();
            match p.durum() {
                Ok(d) => {
                    println!("Blok {} ({} sn önce) · eş {} giden, {} gelen · {}{}", d.yukseklik, d.son_blok_yasi, d.giden, d.gelen,
                        if d.hazir { "ağla eşit" } else { "eşitleniyor" }, d.adres.as_deref().map(|a| format!(" · {a}")).unwrap_or_default());
                    uyari_yaz(&d);
                    if let Err(e) = wh_dugum::dosya::yaz(&klasor.join("saglik.json"), saglik_json(&d, simdi()).as_bytes()) {
                        println!("saglik.json yazılamadı: {e}");
                    }
                }
                Err(Hata::Durdu) => {
                    hata = Some("Düğüm durdu.".to_string());
                    break;
                }
                Err(e) => println!("Durum okunamadı: {e}"),
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    println!("Kapatılıyor...");
    p.kapat().map_err(|e| e.to_string())?;
    hata.map_or(Ok(()), Err)
}

/// İzleme betiğinin okuduğu durum. Kimlik, IP ya da cüzdan bilgisi içermez.
fn saglik_json(d: &Durum, zaman: u64) -> String {
    let metin = |o: &Option<String>| o.as_ref().map_or("null".to_string(), |s| format!("{:?}", s));
    format!(
        "{{\"zaman\":{zaman},\"surum\":{:?},\"yukseklik\":{},\"son_blok_yasi\":{},\"giden\":{},\"gelen\":{},\"hazir\":{},\"yavas\":{},\"catal\":{},\"adres\":{},\"disk_hatasi\":{},\"tor_hatasi\":{},\"cuzdan\":{}}}\n",
        env!("CARGO_PKG_VERSION"), d.yukseklik, d.son_blok_yasi, d.giden, d.gelen, d.hazir, d.yavas, d.catal.is_some(),
        metin(&d.adres), metin(&d.disk_hatasi), metin(&d.tor_hatasi),
        d.cuzdan.as_ref().map_or("null".to_string(), |c| format!(
            "{{\"adres\":{:?},\"kayitli\":{},\"kayit_suruyor\":{},\"bakiye\":{},\"hata\":{}}}",
            c.adres, c.kayitli, c.kayit_suruyor, c.bakiye.harcanabilir, metin(&c.hata)))
    )
}

fn main() {
    // Bir iş parçacığı çökerse yarı çalışır hâlde sürmek yerine kapan: disk her an tutarlıdır.
    let eski = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |b| {
        // Kanıt kütüphanesinin bilerek yakalanan paniği (bozuk kanıt) programı kapatmaz.
        if wh_kanit::panik_yakalaniyor() {
            return;
        }
        eski(b);
        std::process::exit(101);
    }));
    if let Err(e) = calis() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn tutar_yazilisi_kesin() {
        for (s, p) in [("1", Some(COIN)), ("1,5", Some(150_000_000)), ("0.00000001", Some(1)), ("0,000000001", None),
            ("", None), (",5", None), ("-1", None), ("1e3", None), ("1.2.3", None), ("184467440738", None), ("99999999999999999999", None)] {
            assert_eq!(tutar_coz(s), p, "{s}");
        }
        for p in [0, 1, COIN, 150_000_000, 429_153_442, u64::MAX] {
            assert_eq!(tutar_coz(&tutar_yaz(p)), Some(p));
        }
    }
}
