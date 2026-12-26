//! Taşıyıcılar: ağ çekirdeğini (`Dugum`) gerçek bağlantılarla çalıştırır.
//!
//! Her bağlantıda önce kuantuma dayanıklı el sıkışma yapılır, sonra bütün mesajlar şifreli
//! çerçevelerle gider. Çekirdek tek bir iş parçacığında çalışır; her bağlantının bir okuyan
//! ve bir yazan iş parçacığı vardır. Bağlantının nereden geldiği (düz TCP ya da Tor)
//! `Tasiyici` arayüzünün arkasında kalır.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::RngExt;

use crate::dugum::{Dugum, Eylem, EsNo};
use crate::mesaj::{Merhaba, Mesaj, PROTOKOL_SURUMU};
use crate::oturum::{baslat as el_baslat, yanitla, Alan, Cerceveci, Gonderen, EL_BAYT};

pub const EL_SURESI: Duration = Duration::from_secs(10);
/// Tek seferlik gönderimde alındı yanıtı en çok bu kadar beklenir.
const YANIT_SURESI: Duration = Duration::from_secs(60);
/// Yanıtları okumayan eş için yazılmayı bekleyen en çok bayt (16 dolu blok + pay). Aşan kesilir.
const AZAMI_ES_CIKTI: usize = 80 * 1024 * 1024;
/// Bütün eşlerin toplamı bunu aşarsa en çok biriktiren kesilir.
const AZAMI_CIKTI: usize = 256 * 1024 * 1024;
/// Eşin işlenmemiş mesajları bu kadar baytı geçince ondan okumaya ara verilir.
const AZAMI_ES_GIRDI: usize = 1024 * 1024;

/// Açık bir bağlantı: okuma ve yazma yarıları, bir de bağlantıyı zorla kapatan işlev
/// (bekleyen okumayı da sonlandırmalı).
pub struct Baglanti {
    pub oku: Box<dyn Read + Send>,
    pub yaz: Box<dyn Write + Send>,
    pub kapat: Arc<dyn Fn() + Send + Sync>,
}

/// Bağlantı kurma ve dinleme yolu (düz TCP, Tor).
pub trait Tasiyici: Send + Sync + 'static {
    /// Adrese giden bağlantı açar.
    fn baglan(&self, adres: &str) -> io::Result<Baglanti>;
    /// Sıradaki gelen bağlantıyı bekler. `None`: dinleme bitti.
    fn kabul(&self) -> Option<Baglanti>;
    /// Başkalarının bize bağlanacağı adres (yoksa `None`).
    fn adres(&self) -> Option<String>;
    /// Dinlemeyi durdurur (`kabul` beklemesini bitirir).
    fn durdur(&self);
}

type Komut = Box<dyn FnOnce(&mut Dugum) + Send>;
type Kapatici = Arc<dyn Fn() + Send + Sync>;
/// Her eşin yazıcı kuyruğu, kuyruktaki bayt sayısı ve bağlantıyı kapatan.
type Yazici = (Sender<Vec<u8>>, Arc<AtomicUsize>, Kapatici);

enum Olay {
    Baglandi { no: EsNo, giden: bool, adres: Option<String>, yazici: Sender<Vec<u8>>, cikti: Arc<AtomicUsize>, kapat: Kapatici },
    Baglanamadi(String),
    /// Son alan: bu eşin işlenmeyi bekleyen bayt sayacı.
    Mesaj(EsNo, Vec<u8>, Arc<AtomicUsize>),
    Koptu(EsNo),
    Komut(Komut),
    Dur,
}

pub fn simdi() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Çalışan düğüm.
pub struct Calistirici {
    gonder: Sender<Olay>,
    tasiyici: Arc<dyn Tasiyici>,
    cekirdek: Mutex<Option<JoinHandle<Dugum>>>,
}

impl Calistirici {
    /// Başkalarının bize bağlanacağı adres.
    pub fn adres(&self) -> Option<String> {
        self.tasiyici.adres()
    }

    /// Çekirdek iş parçacığında `f`yi çalıştırır ve sonucunu döndürür.
    pub fn komut<R: Send + 'static>(&self, f: impl FnOnce(&mut Dugum) -> R + Send + 'static) -> R {
        self.komut_dene(f).expect("çekirdek çalışıyor")
    }

    /// `komut` gibi; çekirdek durmuşsa `None`.
    pub fn komut_dene<R: Send + 'static>(&self, f: impl FnOnce(&mut Dugum) -> R + Send + 'static) -> Option<R> {
        let (tx, rx) = channel();
        let k: Komut = Box::new(move |d| {
            let _ = tx.send(f(d));
        });
        self.gonder.send(Olay::Komut(k)).ok()?;
        rx.recv().ok()
    }

    /// Düğümü durdurur, çekirdeği geri verir.
    pub fn dur(self) -> Dugum {
        self.durdur().expect("çekirdek")
    }

    /// Düğümü durdurur. Çekirdek zaten durmuş ya da çökmüşse `None`.
    pub fn durdur(&self) -> Option<Dugum> {
        self.tasiyici.durdur();
        let _ = self.gonder.send(Olay::Dur);
        self.cekirdek.lock().ok()?.take()?.join().ok()
    }
}

/// El sıkışmayı yapar. `EL_SURESI` içinde bitmezse bağlantı kapatılır.
fn el_sikis(b: &mut Baglanti, baslatan: bool, ag: &[u8; 4]) -> io::Result<(Gonderen, Alan)> {
    let bitti = Arc::new(AtomicBool::new(false));
    {
        let bitti = bitti.clone();
        let kapat = b.kapat.clone();
        thread::spawn(move || {
            thread::sleep(EL_SURESI);
            if !bitti.load(Ordering::SeqCst) {
                kapat();
            }
        });
    }
    let hata = |_| io::Error::other("el sıkışma");
    let r = if baslatan {
        let (bas, ilk) = el_baslat();
        b.yaz.write_all(&ilk)?;
        b.yaz.flush()?;
        let mut yanit = [0u8; EL_BAYT];
        b.oku.read_exact(&mut yanit)?;
        bas.bitir(ag, &yanit).map_err(hata)?
    } else {
        let mut ilk = [0u8; EL_BAYT];
        b.oku.read_exact(&mut ilk)?;
        let (o, yanit) = yanitla(ag, &ilk).map_err(hata)?;
        b.yaz.write_all(&yanit)?;
        b.yaz.flush()?;
        o
    };
    bitti.store(true, Ordering::SeqCst);
    Ok((r.gonderen, r.alan))
}

/// El sıkışması bitmiş bağlantı için okuyan ve yazan iş parçacıklarını başlatır.
fn baglanti_kur(b: Baglanti, no: EsNo, giden: bool, adres: Option<String>, mut g: Gonderen, mut a: Alan, tx: &Sender<Olay>) {
    let Baglanti { mut oku, mut yaz, kapat } = b;
    let (ytx, yrx) = channel::<Vec<u8>>();
    let cikti = Arc::new(AtomicUsize::new(0));
    // Önce çekirdeğe bildir: mesajlar bundan sonra gelir.
    if tx.send(Olay::Baglandi { no, giden, adres, yazici: ytx, cikti: cikti.clone(), kapat: kapat.clone() }).is_err() {
        kapat();
        return;
    }
    {
        let kapat = kapat.clone();
        thread::spawn(move || {
            for m in yrx {
                if yaz.write_all(&g.sifrele(&m)).and_then(|_| yaz.flush()).is_err() {
                    break;
                }
                cikti.fetch_sub(m.len(), Ordering::SeqCst);
            }
            kapat();
        });
    }
    let tx = tx.clone();
    thread::spawn(move || {
        let mut c = Cerceveci::default();
        let girdi = Arc::new(AtomicUsize::new(0));
        let mut tampon = vec![0u8; 64 * 1024];
        'dis: loop {
            let n = match oku.read(&mut tampon) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            c.ekle(&tampon[..n]);
            loop {
                match c.sonraki() {
                    Ok(Some(govde)) => match a.coz(&govde) {
                        Ok(m) => {
                            while girdi.load(Ordering::SeqCst) > AZAMI_ES_GIRDI {
                                thread::sleep(Duration::from_millis(5));
                            }
                            girdi.fetch_add(m.len(), Ordering::SeqCst);
                            if tx.send(Olay::Mesaj(no, m, girdi.clone())).is_err() {
                                break 'dis;
                            }
                        }
                        Err(_) => break 'dis,
                    },
                    Ok(None) => break,
                    Err(_) => break 'dis,
                }
            }
        }
        kapat();
        let _ = tx.send(Olay::Koptu(no));
    });
}

/// Düğümü verilen taşıyıcıyla başlatır.
pub fn calistir(mut d: Dugum, tasiyici: Arc<dyn Tasiyici>) -> Calistirici {
    if d.benim_adres.is_none() {
        d.benim_adres = tasiyici.adres();
    }
    let ag = d.z.k.ag_kimligi;
    let (tx, rx) = channel();
    let sayac = Arc::new(AtomicU64::new(1));
    {
        let tx = tx.clone();
        let sayac = sayac.clone();
        let t = tasiyici.clone();
        thread::spawn(move || {
            while let Some(mut b) = t.kabul() {
                let tx = tx.clone();
                let no = sayac.fetch_add(1, Ordering::SeqCst);
                thread::spawn(move || match el_sikis(&mut b, false, &ag) {
                    Ok((g, a)) => baglanti_kur(b, no, false, None, g, a, &tx),
                    Err(_) => (b.kapat)(),
                });
            }
        });
    }
    let tx2 = tx.clone();
    let t = tasiyici.clone();
    let cekirdek = thread::spawn(move || cekirdek(d, rx, tx2, sayac, ag, t));
    Calistirici { gonder: tx, tasiyici, cekirdek: Mutex::new(Some(cekirdek)) }
}

fn cekirdek(
    mut d: Dugum,
    rx: Receiver<Olay>,
    tx: Sender<Olay>,
    sayac: Arc<AtomicU64>,
    ag: [u8; 4],
    tasiyici: Arc<dyn Tasiyici>,
) -> Dugum {
    let mut yazicilar: HashMap<EsNo, Yazici> = HashMap::new();
    let mut son_tik = Instant::now() - Duration::from_secs(10);
    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Olay::Baglandi { no, giden, adres, yazici, cikti, kapat }) => {
                if d.baglandi(no, giden, adres, simdi()) {
                    yazicilar.insert(no, (yazici, cikti, kapat));
                } else {
                    kapat();
                }
            }
            Ok(Olay::Baglanamadi(a)) => d.baglanamadi(&a),
            Ok(Olay::Mesaj(no, b, girdi)) => {
                d.mesaj(no, &b, simdi());
                girdi.fetch_sub(b.len(), Ordering::SeqCst);
            }
            Ok(Olay::Koptu(no)) => {
                yazicilar.remove(&no);
                d.koptu(no);
            }
            Ok(Olay::Komut(f)) => f(&mut d),
            Ok(Olay::Dur) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if son_tik.elapsed() >= Duration::from_secs(1) {
            son_tik = Instant::now();
            d.tik(simdi());
        }
        while let Some(e) = d.eylem() {
            match e {
                Eylem::Gonder(no, b) => {
                    let Some((w, c, _)) = yazicilar.get(&no) else { continue };
                    let bekleyen = c.fetch_add(b.len(), Ordering::SeqCst) + b.len();
                    let _ = w.send(b);
                    let boy = |c: &Arc<AtomicUsize>| c.load(Ordering::SeqCst);
                    let kesilecek = if bekleyen > AZAMI_ES_CIKTI {
                        Some(no)
                    } else if yazicilar.values().map(|(_, c, _)| boy(c)).sum::<usize>() > AZAMI_CIKTI {
                        yazicilar.iter().max_by_key(|(_, (_, c, _))| boy(c)).map(|(n, _)| *n)
                    } else {
                        None
                    };
                    if let Some((_, _, kapat)) = kesilecek.and_then(|n| yazicilar.remove(&n)) {
                        // Okuyan iş parçacığı kopuşu çekirdeğe bildirir.
                        kapat();
                    }
                }
                Eylem::Kes(no) => {
                    if let Some((_, _, kapat)) = yazicilar.remove(&no) {
                        kapat();
                    }
                }
                Eylem::Baglan(adres) => {
                    let tx = tx.clone();
                    let no = sayac.fetch_add(1, Ordering::SeqCst);
                    let t = tasiyici.clone();
                    thread::spawn(move || {
                        let sonuc = t.baglan(&adres).and_then(|mut b| match el_sikis(&mut b, true, &ag) {
                            Ok(ga) => Ok((b, ga)),
                            Err(e) => {
                                (b.kapat)();
                                Err(e)
                            }
                        });
                        match sonuc {
                            Ok((b, (g, a))) => baglanti_kur(b, no, true, Some(adres), g, a, &tx),
                            Err(_) => {
                                let _ = tx.send(Olay::Baglanamadi(adres));
                            }
                        }
                    });
                }
            }
        }
    }
    for (_, (_, _, kapat)) in yazicilar.drain() {
        kapat();
    }
    d
}

/// Tek seferlik gönderim: bağlan, el sık, selam ver, mesajları gönder, kapat.
/// Cüzdan işlemini bu yolla (Tor'da her seferinde yeni devreyle) yayar; böylece aynı
/// kişinin işlemleri birbirine bağlanamaz.
///
/// Sona bir ping eklenir ve yanıtı beklenir: karşı mesajları sırayla işlediğinden pong, hepsinin
/// ulaştığını gösterir. Yanıt gelmeden kapatılan yavaş bir bağlantıda işlem yolda kaybolurdu.
pub fn tek_seferlik(mut b: Baglanti, ag: [u8; 4], mesajlar: &[Mesaj]) -> io::Result<()> {
    let bitti = Arc::new(AtomicBool::new(false));
    {
        let (bitti, kapat) = (bitti.clone(), b.kapat.clone());
        thread::spawn(move || {
            let bas = Instant::now();
            while !bitti.load(Ordering::SeqCst) {
                if bas.elapsed() > YANIT_SURESI {
                    kapat();
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
        });
    }
    let sonuc = (|| {
        let (mut g, mut a) = el_sikis(&mut b, true, &ag)?;
        let selam = Mesaj::Merhaba(Merhaba {
            surum: PROTOKOL_SURUMU,
            ag,
            yukseklik: 0,
            toplam_is: 0u64.into(),
            uc: [0; 32],
            arsiv: false,
        });
        let soru: u64 = rand::rng().random();
        for m in std::iter::once(&selam).chain(mesajlar).chain([&Mesaj::Ping(soru)]) {
            b.yaz.write_all(&g.sifrele(&m.kodla()))?;
        }
        b.yaz.flush()?;
        let mut c = Cerceveci::default();
        let mut tampon = [0u8; 16 * 1024];
        loop {
            let n = b.oku.read(&mut tampon)?;
            if n == 0 {
                return Err(io::Error::other("alındı yanıtı gelmedi"));
            }
            c.ekle(&tampon[..n]);
            while let Some(govde) = c.sonraki().map_err(|_| io::Error::other("çerçeve"))? {
                let m = a.coz(&govde).map_err(|_| io::Error::other("çerçeve"))?;
                if Mesaj::coz(&m) == Ok(Mesaj::Pong(soru)) {
                    return Ok(());
                }
            }
        }
    })();
    bitti.store(true, Ordering::SeqCst);
    (b.kapat)();
    sonuc
}

// ------------------------------------------------------------------ düz TCP

pub struct Tcp {
    dinleyici: TcpListener,
    adres: SocketAddr,
    durdu: AtomicBool,
}

impl Tcp {
    pub fn dinle(adres: &str) -> io::Result<Arc<Self>> {
        let dinleyici = TcpListener::bind(adres)?;
        let adres = dinleyici.local_addr()?;
        Ok(Arc::new(Self { dinleyici, adres, durdu: AtomicBool::new(false) }))
    }
}

pub fn tcp_baglanti(s: TcpStream) -> io::Result<Baglanti> {
    let _ = s.set_nodelay(true);
    let oku = s.try_clone()?;
    let kapatici = s.try_clone()?;
    Ok(Baglanti {
        oku: Box::new(oku),
        yaz: Box::new(s),
        kapat: Arc::new(move || {
            let _ = kapatici.shutdown(Shutdown::Both);
        }),
    })
}

/// Düz TCP ile giden bağlantı.
pub fn tcp_baglan(adres: &str) -> io::Result<Baglanti> {
    // Onion adı DNS'e sorulmaz (ada bakmak bile sızıntıdır).
    if adres.contains(".onion") {
        return Err(io::Error::other("onion adresine yalnız Tor ile bağlanılır"));
    }
    let a = adres.to_socket_addrs()?.next().ok_or_else(|| io::Error::other("adres çözülemedi"))?;
    tcp_baglanti(TcpStream::connect_timeout(&a, EL_SURESI)?)
}

/// Hiç ağ yok: ne arar ne dinler. Çevrimdışı açılışta kullanılır.
#[derive(Default)]
pub struct Kapali {
    durdu: AtomicBool,
}

impl Tasiyici for Kapali {
    fn baglan(&self, _: &str) -> io::Result<Baglanti> {
        Err(io::Error::other("çevrimdışı"))
    }
    fn kabul(&self) -> Option<Baglanti> {
        while !self.durdu.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(100));
        }
        None
    }
    fn adres(&self) -> Option<String> {
        None
    }
    fn durdur(&self) {
        self.durdu.store(true, Ordering::SeqCst);
    }
}

impl Tasiyici for Tcp {
    fn baglan(&self, adres: &str) -> io::Result<Baglanti> {
        tcp_baglan(adres)
    }
    fn kabul(&self) -> Option<Baglanti> {
        loop {
            let s = self.dinleyici.accept();
            if self.durdu.load(Ordering::SeqCst) {
                return None;
            }
            if let Ok(b) = s.and_then(|(s, _)| tcp_baglanti(s)) {
                return Some(b);
            }
        }
    }
    fn adres(&self) -> Option<String> {
        // "0.0.0.0" başkasının bağlanabileceği bir adres değildir; yayılmaz.
        (!self.adres.ip().is_unspecified()).then(|| self.adres.to_string())
    }
    fn durdur(&self) {
        self.durdu.store(true, Ordering::SeqCst);
        // Bekleyen `accept`i uyandır.
        let mut a = self.adres;
        if a.ip().is_unspecified() {
            a.set_ip(if a.is_ipv4() { std::net::Ipv4Addr::LOCALHOST.into() } else { std::net::Ipv6Addr::LOCALHOST.into() });
        }
        let _ = TcpStream::connect_timeout(&a, Duration::from_millis(200));
    }
}

/// Düğümü düz TCP ile `dinle` adresinde (ör. "127.0.0.1:0") başlatır.
pub fn baslat(d: Dugum, dinle: &str) -> io::Result<Calistirici> {
    Ok(calistir(d, Tcp::dinle(dinle)?))
}
