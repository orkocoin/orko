//! Tauri kabuğu: arayüzün çağırdığı komutlar ve saniyede bir yayılan özet.

mod cihaz;
mod motor;
mod takas;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use motor::{ingilizce, Kurulum, Motor, Ozet};
use serde::Serialize;
use sysinfo::{Disks, ProcessesToUpdate, System};
use tauri::{Emitter, Manager, State};
use wh_cuzdan::Tohum;
use wh_dugum::{AgBilgisi, BlokAyrinti, BlokOzeti, Hata, IslemTam, Program};

type Paylasilan = Arc<Motor>;

/// Cihaz ölçümleri için kalıcı sysinfo nesnesi (işlemci yüzdesi iki ölçüm arasındaki farktır).
struct Cihaz {
    sys: Mutex<System>,
    /// toplam işlemci ölçümü için bir önceki (boşta, toplam) çekirdek zamanı
    cpu: Mutex<Option<(u64, u64)>>,
    basladi: std::time::Instant,
}

/// Uzun sürebilen her iş arayüz iş parçacığından uzakta çalışır.
async fn arkada<T: Send + 'static>(m: State<'_, Paylasilan>, f: impl FnOnce(&Paylasilan) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let m = m.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f(&m)).await.map_err(|e| e.to_string())?
}

/// Açık düğümle iş yapar; hatayı arayüzün diline çevirir.
async fn dugumle<T: Send + 'static>(m: State<'_, Paylasilan>, f: impl FnOnce(&Program) -> Result<T, Hata> + Send + 'static) -> Result<T, String> {
    arkada(m, move |m| f(&*m.program()?).map_err(|e| ingilizce(&e))).await
}

// ------------------------------------------------------------------ açılış ve düğüm

#[derive(Serialize)]
struct Baslangic {
    kasa_var: bool,
    /// Masaüstünde "boştayken kaz" sorulur; telefonda sorulmaz.
    masaustu: bool,
    acik: bool,
    /// Yeni deneme ağından önceki ağa dönülebilir.
    onceki_var: bool,
    /// Orko ortak test ağında: "test ağına katıl" gizlenir.
    test_aginda: bool,
}

#[tauri::command]
async fn baslangic(s: State<'_, Paylasilan>) -> Result<Baslangic, String> {
    arkada(s, |m| Ok(Baslangic { kasa_var: m.kasa_var(), masaustu: cfg!(desktop), acik: m.acik(), onceki_var: m.onceki_var(), test_aginda: m.test_aginda() })).await
}

#[tauri::command]
async fn dugum_yeniden(s: State<'_, Paylasilan>, cevrimdisi: bool) -> Result<(), String> {
    arkada(s, move |m| {
        m.dugumu_ac(cevrimdisi);
        Ok(())
    })
    .await
}

#[tauri::command]
async fn aga_katil(s: State<'_, Paylasilan>, kod: String) -> Result<(), String> {
    arkada(s, move |m| m.aga_katil(&kod)).await
}

#[tauri::command]
async fn yeni_ag(s: State<'_, Paylasilan>) -> Result<(), String> {
    arkada(s, |m| m.yeni_ag()).await
}

#[tauri::command]
async fn test_agina_gec(s: State<'_, Paylasilan>) -> Result<(), String> {
    arkada(s, |m| m.test_agina_gec()).await
}

#[tauri::command]
async fn onceki_aga_don(s: State<'_, Paylasilan>) -> Result<(), String> {
    arkada(s, |m| m.onceki_aga_don()).await
}

#[tauri::command]
async fn katilma_kodu(s: State<'_, Paylasilan>) -> Result<Option<String>, String> {
    arkada(s, |m| m.katilma_kodu()).await
}

#[tauri::command]
async fn es_ekle(s: State<'_, Paylasilan>, adres: String) -> Result<(), String> {
    arkada(s, move |m| m.es_ekle(&adres)).await
}

// ------------------------------------------------------------------ cüzdan

#[tauri::command]
fn yeni_kelimeler() -> String {
    Tohum::yeni().kelimeler().join(" ")
}

#[tauri::command]
fn kelimeler_gecerli(kelimeler: String) -> bool {
    Tohum::kelimelerden(&kelimeler).is_ok()
}

#[tauri::command]
async fn cuzdan_kur(s: State<'_, Paylasilan>, kelimeler: String, parola: String) -> Result<(), String> {
    arkada(s, move |m| m.kur(&kelimeler, &parola)).await
}

#[tauri::command]
async fn cuzdan_ac(s: State<'_, Paylasilan>, parola: String) -> Result<(), String> {
    arkada(s, move |m| m.ac_parola(&parola)).await
}

#[tauri::command]
async fn kilitle(s: State<'_, Paylasilan>) -> Result<(), String> {
    arkada(s, |m| m.kilitle()).await
}

#[tauri::command]
async fn kelimeleri_goster(s: State<'_, Paylasilan>, parola: String) -> Result<String, String> {
    dugumle(s, move |p| p.kelimeler(&parola).map(|k| k.join(" "))).await
}

#[tauri::command]
async fn ozet(s: State<'_, Paylasilan>) -> Result<Ozet, String> {
    arkada(s, |m| Ok(m.ozet())).await
}

#[derive(Serialize)]
struct AdresBilgi {
    tam: String,
    qr: String,
}

/// QR görüntüsü (SVG). Yalnız adres büyük harfe çevrilir: QR'ın sıkı "harf-rakam" kipine
/// girer, daha kolay okunur. Not içeren bağlantı harf büyüklüğünü korumalı.
fn qr_svg(metin: &str) -> String {
    use qrcode::render::svg::Color;
    qrcode::QrCode::with_error_correction_level(metin.as_bytes(), qrcode::EcLevel::M)
        .map(|q| q.render::<Color>().min_dimensions(200, 200).quiet_zone(false).dark_color(Color("#07090D")).light_color(Color("#F2F6FF")).build())
        .unwrap_or_default()
}

#[tauri::command]
async fn adres(s: State<'_, Paylasilan>) -> Result<AdresBilgi, String> {
    dugumle(s, |p| {
        let tam = p.durum()?.cuzdan.ok_or(Hata::CuzdanKapali)?.adres;
        let qr = qr_svg(&tam.to_uppercase());
        Ok(AdresBilgi { tam, qr })
    })
    .await
}

/// Ödeme isteği bağlantısının QR'ı: `orko:orko1…?amount=…&note=…`. Yalnız kendi adresimizle
/// başlayan, kısa bir bağlantı kabul edilir; arayüz başka bir şeyi QR'a çeviremez.
#[tauri::command]
async fn istek_qr(s: State<'_, Paylasilan>, baglanti: String) -> Result<String, String> {
    let adres = dugumle(s, |p| Ok(p.durum()?.cuzdan.ok_or(Hata::CuzdanKapali)?.adres)).await?;
    let kalan = baglanti.strip_prefix(&format!("orko:{adres}")).ok_or("This payment link is not for your address.")?;
    if baglanti.len() > 600 || !baglanti.is_ascii() || !(kalan.is_empty() || kalan.starts_with('?')) {
        return Err("This payment link is too long or malformed.".into());
    }
    Ok(qr_svg(&baglanti))
}

#[derive(Serialize)]
struct Denetim {
    durum: &'static str,
    kisa: String,
}

#[tauri::command]
async fn adres_denetle(s: State<'_, Paylasilan>, adres: String) -> Result<Denetim, String> {
    arkada(s, move |m| m.adres_denetle(&adres).map(|(durum, kisa)| Denetim { durum, kisa })).await
}

#[tauri::command]
async fn kaydol(s: State<'_, Paylasilan>) -> Result<(), String> {
    dugumle(s, |p| p.kaydol()).await
}

/// `tutar`: en küçük birimle (1 coin = 10^8).
#[tauri::command]
async fn gonder(s: State<'_, Paylasilan>, adres: String, tutar: u64, not_metni: String) -> Result<String, String> {
    arkada(s, move |m| m.gonder(&adres, tutar, &not_metni)).await
}

#[tauri::command]
async fn iptal(s: State<'_, Paylasilan>, no: u64) -> Result<(), String> {
    dugumle(s, move |p| p.iptal(no)).await
}

#[tauri::command]
async fn plan_iptal(s: State<'_, Paylasilan>) -> Result<(), String> {
    dugumle(s, |p| p.plan_iptal()).await
}

// ------------------------------------------------------------------ takas

type TakasDurumu = Arc<takas::Takaslar>;

async fn takasla<T: Send + 'static>(t: State<'_, TakasDurumu>, f: impl FnOnce(&takas::Takaslar) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let t = t.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f(&t)).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct TakasListesi {
    takaslar: Vec<takas::TakasGorunum>,
    /// Bitcoin sunucusuna ulaşılamadıysa nedeni.
    hata: Option<String>,
    sunucu: Option<String>,
}

#[tauri::command]
async fn takas_listesi(t: State<'_, TakasDurumu>) -> Result<TakasListesi, String> {
    takasla(t, |t| {
        let (takaslar, hata) = t.liste()?;
        Ok(TakasListesi { takaslar, hata, sunucu: t.ayar().sunucu })
    })
    .await
}

/// `rol`: "satici" (ORKO veririm) ya da "alici" (BTC veririm). `orko`: en küçük birimle.
#[tauri::command]
async fn takas_teklif(t: State<'_, TakasDurumu>, rol: String, orko: u64, sat: u64, btc_ag: String, btc_hedef: String) -> Result<String, String> {
    takasla(t, move |t| t.teklif_ver(&rol, orko, sat, &btc_ag, &btc_hedef)).await
}

#[tauri::command]
async fn takas_teklif_oku(t: State<'_, TakasDurumu>, kod: String) -> Result<takas::TeklifOnizleme, String> {
    takasla(t, move |t| t.teklif_oku(&kod)).await
}

#[tauri::command]
async fn takas_kabul(t: State<'_, TakasDurumu>, kod: String, btc_hedef: String) -> Result<String, String> {
    takasla(t, move |t| t.kabul_et(&kod, &btc_hedef)).await
}

#[tauri::command]
async fn takas_kabul_isle(t: State<'_, TakasDurumu>, kod: String) -> Result<(), String> {
    takasla(t, move |t| t.kabul_isle(&kod)).await
}

#[tauri::command]
async fn takas_iptal(t: State<'_, TakasDurumu>, kimlik: String) -> Result<(), String> {
    takasla(t, move |t| t.iptal(&kimlik)).await
}

#[tauri::command]
async fn takas_sil(t: State<'_, TakasDurumu>, kimlik: String) -> Result<(), String> {
    takasla(t, move |t| t.sil(&kimlik)).await
}

#[tauri::command]
async fn takas_yenile(t: State<'_, TakasDurumu>) -> Result<(), String> {
    takasla(t, |t| {
        t.tur();
        Ok(())
    })
    .await
}

#[tauri::command]
async fn takas_sunucu(t: State<'_, TakasDurumu>, sunucu: Option<String>) -> Result<(), String> {
    takasla(t, move |t| t.ayar_degistir(sunucu)).await
}

// ------------------------------------------------------------------ kazım

#[tauri::command]
async fn madencilik(s: State<'_, Paylasilan>, acik: bool) -> Result<(), String> {
    arkada(s, move |m| m.madencilik(acik)).await
}

#[tauri::command]
async fn cekirdek(s: State<'_, Paylasilan>, n: usize) -> Result<usize, String> {
    arkada(s, move |m| m.cekirdek_ayarla(n)).await
}

#[tauri::command]
async fn oto_kaz(s: State<'_, Paylasilan>, acik: bool) -> Result<(), String> {
    arkada(s, move |m| m.oto_kaz_ayarla(acik)).await
}

// ------------------------------------------------------------------ gezgin

#[tauri::command]
async fn ag_durumu(s: State<'_, Paylasilan>) -> Result<AgBilgisi, String> {
    dugumle(s, |p| p.ag_bilgisi()).await
}

#[tauri::command]
async fn bloklar(s: State<'_, Paylasilan>, son: Option<u64>, adet: usize) -> Result<Vec<BlokOzeti>, String> {
    dugumle(s, move |p| p.bloklar(son, adet)).await
}

#[tauri::command]
async fn blok_ayrinti(s: State<'_, Paylasilan>, yukseklik: u64) -> Result<Option<BlokAyrinti>, String> {
    dugumle(s, move |p| p.blok_ayrinti(yukseklik)).await
}

#[tauri::command]
async fn islem_ayrinti(s: State<'_, Paylasilan>, id: String, yukseklik: Option<u64>) -> Result<Option<IslemTam>, String> {
    dugumle(s, move |p| p.islem_ayrinti(&id, yukseklik)).await
}

#[derive(Serialize)]
struct AramaSonucu {
    yukseklik: u64,
    islem: Option<String>,
}

#[tauri::command]
async fn ara(s: State<'_, Paylasilan>, metin: String) -> Result<Option<AramaSonucu>, String> {
    dugumle(s, move |p| Ok(p.ara(&metin)?.map(|(yukseklik, islem)| AramaSonucu { yukseklik, islem }))).await
}

// ------------------------------------------------------------------ cihaz

#[derive(Serialize)]
struct Sistem {
    isletim: String,
    islemci: String,
    cekirdek: u32,
    cpu_yuzde: f32,
    uygulama_cpu: f32,
    bellek_toplam: u64,
    bellek_kullanilan: u64,
    uygulama_bellek: u64,
    disk_bos: u64,
    disk_toplam: u64,
    veri_boyutu: u64,
    veri_klasoru: String,
    calisma_sn: u64,
    surum: &'static str,
}

fn boyut(k: &Path) -> u64 {
    let Ok(it) = std::fs::read_dir(k) else { return 0 };
    it.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => boyut(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

#[tauri::command]
async fn sistem(s: State<'_, Paylasilan>, c: State<'_, Cihaz>) -> Result<Sistem, String> {
    let klasor = s.ag_klasoru();
    let veri_boyutu = boyut(&klasor);
    let mut sys = c.sys.lock().unwrap_or_else(|e| e.into_inner());
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    let pid = sysinfo::get_current_pid().ok();
    if let Some(pid) = pid {
        sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    }
    let surec = pid.and_then(|p| sys.process(p));
    let cekirdek = sys.cpus().len().max(1) as u32;
    let disks = Disks::new_with_refreshed_list();
    let disk = (disks.list().iter())
        .filter(|d| klasor.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len());
    Ok(Sistem {
        isletim: System::long_os_version().unwrap_or_else(|| "Unknown".into()),
        islemci: sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default(),
        cekirdek,
        cpu_yuzde: cihaz::toplam_cpu(&c.cpu).unwrap_or_else(|| sys.global_cpu_usage()),
        uygulama_cpu: surec.map(|p| p.cpu_usage() / cekirdek as f32).unwrap_or(0.0),
        bellek_toplam: sys.total_memory(),
        bellek_kullanilan: sys.used_memory(),
        uygulama_bellek: surec.map(|p| p.memory()).unwrap_or(0),
        disk_bos: disk.map(|d| d.available_space()).unwrap_or(0),
        disk_toplam: disk.map(|d| d.total_space()).unwrap_or(0),
        veri_boyutu,
        veri_klasoru: klasor.display().to_string(),
        calisma_sn: c.basladi.elapsed().as_secs(),
        surum: env!("CARGO_PKG_VERSION"),
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// Uygulamanın ilk adı WhiteHush'tı ve verisi `network.whitehush.v3` klasöründeydi. Yeni klasör
/// yoksa eski klasör bir kez **kopyalanır** (önce geçici ada, bitince yerine); eskisi olduğu gibi
/// kalır. Kopya yarıda kalırsa geçici klasör silinir, uygulama boş açılır, bir dahaki açılışta yeniden denenir.
fn eski_veriyi_tasi(yeni: &std::path::Path) {
    fn kopyala(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(b)?;
        for e in std::fs::read_dir(a)? {
            let e = e?;
            let hedef = b.join(e.file_name());
            if e.file_type()?.is_dir() {
                kopyala(&e.path(), &hedef)?;
            } else {
                std::fs::copy(e.path(), hedef)?;
            }
        }
        Ok(())
    }
    let Some(ust) = yeni.parent() else { return };
    let eski = ust.join("network.whitehush.v3");
    if yeni.exists() || !eski.is_dir() {
        return;
    }
    let gecici = ust.join("network.orko.app.tasiniyor");
    let _ = std::fs::remove_dir_all(&gecici);
    if kopyala(&eski, &gecici).and_then(|_| std::fs::rename(&gecici, yeni)).is_err() {
        let _ = std::fs::remove_dir_all(&gecici);
    }
}

pub fn run() {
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
    tauri::Builder::default()
        .setup(|app| {
            // Aynı bilgisayarda ikinci bir deneme düğümü için klasör dışarıdan verilebilir.
            let klasor = match std::env::var_os("ORKO_KLASOR").or_else(|| std::env::var_os("WHITEHUSH_KLASOR")) {
                Some(k) => k.into(),
                None => {
                    let k = app.path().app_data_dir()?;
                    eski_veriyi_tasi(&k);
                    k
                }
            };
            let motor = Motor::ac(klasor.clone(), Kurulum::GERCEK);
            let takaslar = takas::Takaslar::new(motor.clone(), &klasor);
            takaslar.baslat();
            app.manage(takaslar);
            // İlk ölçüm hep sıfırdır: açılışta bir kez ölçülür ki Düğüm sayfası ilk bakışta doğru göstersin.
            let mut sys = System::new();
            sys.refresh_cpu_usage();
            if let Ok(p) = sysinfo::get_current_pid() {
                sys.refresh_processes(ProcessesToUpdate::Some(&[p]), true);
            }
            let cpu = Mutex::new(None);
            cihaz::toplam_cpu(&cpu);
            app.manage(Cihaz { sys: Mutex::new(sys), cpu, basladi: std::time::Instant::now() });
            app.manage(motor.clone());
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(1000));
                let (ozet, olaylar) = motor.tik(cihaz::bos_saniye(), cihaz::sarjda());
                // Önce özet: olayı işleyen arayüz yeni durumu bilsin.
                let _ = handle.emit("ozet", ozet);
                for o in olaylar {
                    let _ = handle.emit("olay", o);
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            baslangic,
            dugum_yeniden,
            aga_katil,
            yeni_ag,
            onceki_aga_don,
            test_agina_gec,
            istek_qr,
            katilma_kodu,
            es_ekle,
            yeni_kelimeler,
            kelimeler_gecerli,
            cuzdan_kur,
            cuzdan_ac,
            kilitle,
            kelimeleri_goster,
            ozet,
            adres,
            adres_denetle,
            kaydol,
            gonder,
            iptal,
            plan_iptal,
            madencilik,
            cekirdek,
            oto_kaz,
            ag_durumu,
            bloklar,
            blok_ayrinti,
            islem_ayrinti,
            ara,
            sistem,
            takas_listesi,
            takas_teklif,
            takas_teklif_oku,
            takas_kabul,
            takas_kabul_isle,
            takas_iptal,
            takas_sil,
            takas_yenile,
            takas_sunucu
        ])
        .build(tauri::generate_context!())
        .expect("uygulama başlatılamadı")
        .run(|app, olay| {
            if let tauri::RunEvent::Exit = olay {
                app.state::<Paylasilan>().kapat();
            }
        });
}

#[cfg(test)]
mod tasima_testi {
    /// Eski klasör yenisine kopyalanır, eskisi olduğu gibi kalır; yeni klasör varsa dokunulmaz.
    #[test]
    fn eski_veri_kopyalanir_eskisi_kalir() {
        let kok = std::env::temp_dir().join(format!("orko-tasima-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&kok);
        let eski = kok.join("network.whitehush.v3");
        std::fs::create_dir_all(eski.join("yerel/cuzdan")).unwrap();
        std::fs::write(eski.join("yerel/cuzdan/kasa.wh"), b"kasa").unwrap();
        std::fs::write(eski.join("ayar.json"), b"{}").unwrap();
        let yeni = kok.join("network.orko.app");
        super::eski_veriyi_tasi(&yeni);
        assert_eq!(std::fs::read(yeni.join("yerel/cuzdan/kasa.wh")).unwrap(), b"kasa");
        assert_eq!(std::fs::read(eski.join("yerel/cuzdan/kasa.wh")).unwrap(), b"kasa");
        assert!(!kok.join("network.orko.app.tasiniyor").exists());
        // İkinci açılışta yeni klasör var: eskiden bir daha kopyalanmaz.
        std::fs::write(eski.join("ayar.json"), b"degisti").unwrap();
        super::eski_veriyi_tasi(&yeni);
        assert_eq!(std::fs::read(yeni.join("ayar.json")).unwrap(), b"{}");
        let _ = std::fs::remove_dir_all(&kok);
    }
}
