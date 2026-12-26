//! Tor taşıyıcısı: uygulamayla gelen Tor programını (tor.exe, Tor'un C sürümü) başlatır ve
//! yönetir. Dışarıya ek kütüphane gerekmez; Tor ile yerel kapılardan konuşulur.
//!
//! - Program kendi ayar dosyasıyla açılır; bizim süreç kapanınca Tor da kapanır
//!   (`__OwningControllerProcess`).
//! - Gelen bağlantılar: Tor bir onion adresi açar (`xxxx.onion:9333`) ve gelenleri yalnız
//!   bu makinenin içindeki (127.0.0.1) bir kapıya iletir. Düğüm internete doğrudan açılmaz.
//!   Onion anahtarı klasörde durur; adres yeniden açılışta aynı kalır.
//! - Giden bağlantılar: Tor'un SOCKS5 kapısından. Her eş ayrı devreden gider (SOCKS kullanıcı
//!   adıyla yalıtım). Cüzdan işlemi için `yeni_devreyle_baglan` her çağrıda rastgele kimlikle
//!   yeni devre ister.
//! - Tor'un şifrelemesi klasiktir; içinde ayrıca kuantuma dayanıklı oturum vardır (`oturum`).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rand::RngExt;

use crate::mesaj::Mesaj;
use crate::tcp::{tcp_baglanti, tek_seferlik, Baglanti, Tasiyici};

/// Onion adresindeki port.
pub const PORT: u16 = 9333;
const ACILIS_SURESI: Duration = Duration::from_secs(180);
const SOCKS_SURESI: Duration = Duration::from_secs(60);
/// Tek seferlik yayında en çok bu kadar deneme (her biri yeni devreyle).
const YAYIN_DENEME: usize = 4;

fn hata(m: impl Into<String>) -> io::Error {
    io::Error::other(m.into())
}

/// torrc içine güvenli yol: ters bölü yerine düz bölü, tırnak içinde.
fn yol(p: &Path) -> String {
    format!("\"{}\"", p.to_string_lossy().replace('\\', "/"))
}

/// Açılışı izlemek ve ondan vazgeçmek için.
#[derive(Default)]
pub struct Acilis {
    pub iptal: AtomicBool,
    /// Tor'un ağa bağlanma ilerlemesi (0–100).
    pub yuzde: AtomicU8,
}

/// Program çökerse ya da zorla kapatılırsa eski Tor, `__OwningControllerProcess` sayesinde en
/// geç ~15 sn içinde kendini kapatır. O ana kadar veri klasörü kilitlidir ve yeni Tor hemen
/// çıkar: bu süre boyunca yeniden denenir. Yoksa "internete bağlanılamadı" denirdi.
const ESKI_TOR_BEKLE: Duration = Duration::from_secs(30);

/// Tor sürecini `klasor/torrc` ile açar ve ağa bağlanmasını bekler. SOCKS kapısını da verir.
fn surec_ac(program: &Path, klasor: &Path, acilis: &Acilis) -> io::Result<(Child, u16)> {
    let bas = std::time::Instant::now();
    loop {
        match surec_dene(program, klasor, acilis) {
            Err(e) if e.kind() == io::ErrorKind::ResourceBusy && bas.elapsed() < ESKI_TOR_BEKLE => {
                if acilis.iptal.load(Ordering::SeqCst) {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_secs(2));
            }
            r => return r,
        }
    }
}

/// Tek deneme. Tor kendiliğinden hemen çıktıysa `ResourceBusy` (klasör büyük olasılıkla eski
/// bir Tor'da kilitli).
fn surec_dene(program: &Path, klasor: &Path, acilis: &Acilis) -> io::Result<(Child, u16)> {
    let mut komut = Command::new(program);
    komut
        .arg("-f")
        .arg(klasor.join("torrc"))
        .arg("--defaults-torrc")
        .arg(klasor.join("bos-varsayilan"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Ayrı konsol penceresi açılmasın.
        komut.creation_flags(0x0800_0000);
    }
    let mut surec = komut.spawn()?;
    let cikti = surec.stdout.take().ok_or_else(|| hata("no output from tor"))?;
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        // Çıktı hep okunur (boru dolup Tor tıkanmasın); ilk satırlar açılışı izlemek için.
        for satir in BufReader::new(cikti).lines() {
            let Ok(s) = satir else { break };
            let _ = tx.send(s);
        }
    });
    let mut socks = None;
    let bas = std::time::Instant::now();
    let mut kendi_cikti = false;
    let hazir = loop {
        let kalan = ACILIS_SURESI.saturating_sub(bas.elapsed());
        if kalan.is_zero() || acilis.iptal.load(Ordering::SeqCst) {
            break false;
        }
        match rx.recv_timeout(kalan.min(Duration::from_millis(200))) {
            Ok(s) => {
                if let Some(p) = s.split("Opened Socks listener connection (ready) on 127.0.0.1:").nth(1) {
                    socks = p.trim().parse().ok();
                }
                if let Some(y) = s.split("Bootstrapped ").nth(1).and_then(|s| s.split('%').next()?.parse().ok()) {
                    acilis.yuzde.store(y, Ordering::SeqCst);
                }
                if s.contains("Bootstrapped 100%") {
                    break true;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                kendi_cikti = true;
                break false;
            }
        }
    };
    let Some(socks) = socks.filter(|_| hazir) else {
        let _ = surec.kill();
        let _ = surec.wait();
        if kendi_cikti && bas.elapsed() < Duration::from_secs(10) {
            return Err(io::Error::new(io::ErrorKind::ResourceBusy, "Tor exited at once (its data folder may be locked)"));
        }
        return Err(hata("Tor did not start (timeout or program error)"));
    };
    Ok((surec, socks))
}

pub struct Tor {
    program: PathBuf,
    klasor: PathBuf,
    surec: Mutex<Child>,
    socks: AtomicU16,
    adres: Option<String>,
    dinleyici: Option<TcpListener>,
    yerel: Option<std::net::SocketAddr>,
    durdu: AtomicBool,
    acilis: Arc<Acilis>,
}

impl Tor {
    /// Tor'u başlatır ve ağa bağlanmasını bekler (ilk açılışta bir iki dakika sürebilir).
    /// `program`: tor.exe yolu. `klasor`: Tor verisi ve onion anahtarı.
    /// `servis`: onion adresi açılsın mı (düğüm); yalnız cüzdan için gerekmez.
    pub fn baslat(program: &Path, klasor: &Path, servis: bool) -> io::Result<Arc<Self>> {
        Self::baslat_izle(program, klasor, servis, Arc::default())
    }

    /// `baslat`, ilerlemesi `acilis`ten izlenerek ve gerekirse vazgeçilerek.
    pub fn baslat_izle(program: &Path, klasor: &Path, servis: bool, acilis: Arc<Acilis>) -> io::Result<Arc<Self>> {
        std::fs::create_dir_all(klasor)?;
        let (dinleyici, yerel) = if servis {
            let d = TcpListener::bind("127.0.0.1:0")?;
            let a = d.local_addr()?;
            (Some(d), Some(a))
        } else {
            (None, None)
        };
        let mut ayar = String::new();
        ayar += &format!("DataDirectory {}\n", yol(&klasor.join("veri")));
        ayar += "SocksPort auto IsolateSOCKSAuth\n";
        ayar += "ControlPort 0\n";
        ayar += "Log notice stdout\n";
        ayar += "AvoidDiskWrites 1\n";
        ayar += &format!("__OwningControllerProcess {}\n", std::process::id());
        if let Some(a) = yerel {
            ayar += &format!("HiddenServiceDir {}\n", yol(&klasor.join("onion")));
            ayar += &format!("HiddenServicePort {PORT} 127.0.0.1:{}\n", a.port());
        }
        let ayar_yolu = klasor.join("torrc");
        std::fs::write(&ayar_yolu, ayar)?;

        std::fs::write(klasor.join("bos-varsayilan"), "")?;
        let (surec, socks) = surec_ac(program, klasor, &acilis)?;
        let adres = if servis {
            let h = klasor.join("onion").join("hostname");
            let mut ad = None;
            for _ in 0..100 {
                if let Ok(s) = std::fs::read_to_string(&h) {
                    ad = Some(format!("{}:{PORT}", s.trim()));
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Some(ad.ok_or_else(|| hata("could not read the onion address"))?)
        } else {
            None
        };
        Ok(Arc::new(Self {
            surec: Mutex::new(surec),
            program: program.to_path_buf(),
            klasor: klasor.to_path_buf(),
            socks: AtomicU16::new(socks),
            adres,
            dinleyici,
            yerel,
            durdu: AtomicBool::new(false),
            acilis,
        }))
    }

    /// Tor süreci kendiliğinden kapandıysa aynı ayar ve aynı onion anahtarıyla yeniden açar.
    /// Yeniden açtıysa `true`. Açılamazsa hata verir; düz bağlantıya asla düşülmez.
    pub fn denetle(&self) -> io::Result<bool> {
        let calisiyor = self.surec.lock().map_err(|_| hata("kilit"))?.try_wait()?.is_none();
        if calisiyor || self.durdu.load(Ordering::SeqCst) {
            return Ok(false);
        }
        let (mut yeni, socks) = surec_ac(&self.program, &self.klasor, &self.acilis)?;
        let mut s = self.surec.lock().map_err(|_| hata("kilit"))?;
        if self.durdu.load(Ordering::SeqCst) {
            // Açılırken program kapatıldı.
            let _ = yeni.kill();
            let _ = yeni.wait();
            return Ok(false);
        }
        *s = yeni;
        self.socks.store(socks, Ordering::SeqCst);
        Ok(true)
    }

    /// Tor sürecinin numarası.
    pub fn surec_no(&self) -> u32 {
        self.surec.lock().map(|s| s.id()).unwrap_or(0)
    }

    /// SOCKS5 ile bağlanır. Aynı `kimlik` aynı devreyi, farklı `kimlik` ayrı devreyi kullanır.
    fn socks_baglan(&self, adres: &str, kimlik: &str) -> io::Result<Baglanti> {
        let (host, port) = adres.rsplit_once(':').ok_or_else(|| hata("address must be host:port"))?;
        let port: u16 = port.parse().map_err(|_| hata("port"))?;
        if host.len() > 255 || kimlik.len() > 255 {
            return Err(hata("address too long"));
        }
        let mut s = TcpStream::connect(("127.0.0.1", self.socks.load(Ordering::SeqCst)))?;
        s.set_read_timeout(Some(SOCKS_SURESI))?;
        // Selam: kullanıcı adı/parola yöntemi (devre yalıtımı için).
        s.write_all(&[5, 1, 2])?;
        let mut c = [0u8; 2];
        s.read_exact(&mut c)?;
        if c != [5, 2] {
            return Err(hata("SOCKS method rejected"));
        }
        let mut v = vec![1, kimlik.len() as u8];
        v.extend_from_slice(kimlik.as_bytes());
        v.push(1);
        v.push(b'x');
        s.write_all(&v)?;
        s.read_exact(&mut c)?;
        if c[1] != 0 {
            return Err(hata("SOCKS kimlik"));
        }
        // Bağlan: alan adıyla (onion adresi Tor'da çözülür; DNS sızmaz).
        let mut v = vec![5, 1, 0, 3, host.len() as u8];
        v.extend_from_slice(host.as_bytes());
        v.extend_from_slice(&port.to_be_bytes());
        s.write_all(&v)?;
        let mut b = [0u8; 4];
        s.read_exact(&mut b)?;
        if b[0] != 5 || b[1] != 0 {
            return Err(hata(format!("SOCKS connection refused ({})", b[1])));
        }
        let kalan = match b[3] {
            1 => 4,
            4 => 16,
            3 => {
                let mut n = [0u8; 1];
                s.read_exact(&mut n)?;
                n[0] as usize
            }
            _ => return Err(hata("bad SOCKS reply")),
        };
        let mut atla = vec![0u8; kalan + 2];
        s.read_exact(&mut atla)?;
        s.set_read_timeout(None)?;
        tcp_baglanti(s)
    }

    /// Her çağrıda yeni Tor devresiyle bağlanır (cüzdanın tek seferlik işlem yayını için).
    pub fn yeni_devreyle_baglan(&self, adres: &str) -> io::Result<Baglanti> {
        let mut r = [0u8; 16];
        rand::rng().fill(&mut r);
        let kimlik: String = r.iter().map(|b| format!("{b:02x}")).collect();
        self.socks_baglan(adres, &kimlik)
    }

    /// Cüzdanın yayını: mesajları (gizli aktarım olarak) rastgele bir düğüme, her denemede
    /// yeni Tor devresiyle verir. Tor'da yeni devre bazen kurulamaz; başka devre ve başka
    /// düğümle yeniden denenir. Başarılı olunan düğümün adresini döndürür.
    pub fn tek_seferlik_yay(&self, adresler: &[String], ag: [u8; 4], mesajlar: &[Mesaj]) -> io::Result<String> {
        if adresler.is_empty() {
            return Err(hata("no known nodes"));
        }
        let mut son = hata("denenmedi");
        for _ in 0..YAYIN_DENEME {
            let a = &adresler[rand::rng().random_range(0..adresler.len())];
            match self.yeni_devreyle_baglan(a).and_then(|b| tek_seferlik(b, ag, mesajlar)) {
                Ok(()) => return Ok(a.clone()),
                Err(e) => son = e,
            }
        }
        Err(son)
    }
}

impl Tasiyici for Tor {
    fn baglan(&self, adres: &str) -> io::Result<Baglanti> {
        // Eş başına ayrı devre.
        self.socks_baglan(adres, &format!("es:{adres}"))
    }
    fn kabul(&self) -> Option<Baglanti> {
        let Some(d) = &self.dinleyici else {
            while !self.durdu.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(300));
            }
            return None;
        };
        loop {
            let s = d.accept();
            if self.durdu.load(Ordering::SeqCst) {
                return None;
            }
            if let Ok(b) = s.and_then(|(s, _)| tcp_baglanti(s)) {
                return Some(b);
            }
        }
    }
    fn adres(&self) -> Option<String> {
        self.adres.clone()
    }
    fn durdur(&self) {
        self.durdu.store(true, Ordering::SeqCst);
        // Yeniden açılmayı bekleyen denetim de hemen bitsin.
        self.acilis.iptal.store(true, Ordering::SeqCst);
        if let Some(a) = self.yerel {
            let _ = TcpStream::connect_timeout(&a, Duration::from_millis(200));
        }
        if let Ok(mut s) = self.surec.lock() {
            let _ = s.kill();
            let _ = s.wait();
        }
    }
}

impl Drop for Tor {
    fn drop(&mut self) {
        if let Ok(mut s) = self.surec.lock() {
            let _ = s.kill();
            let _ = s.wait();
        }
    }
}

/// Uygulamayla gelen tor programının varsayılan yeri (çalışan programın yanında `tor/tor.exe`).
pub fn varsayilan_program() -> PathBuf {
    let ad = if cfg!(windows) { "tor.exe" } else { "tor" };
    let yaninda = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("tor").join(ad)));
    if let Some(p) = yaninda.filter(|p| p.exists()) {
        return p;
    }
    // Linux sunucuda Tor sistemin paketinden gelir (ör. `apt install tor`).
    if !cfg!(windows) {
        for p in ["/usr/bin/tor", "/usr/sbin/tor", "/usr/local/bin/tor"] {
            if Path::new(p).exists() {
                return PathBuf::from(p);
            }
        }
    }
    PathBuf::from(ad)
}
