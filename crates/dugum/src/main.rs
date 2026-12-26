//! `orko`: düğüm, kazıcı ve cüzdanın komut satırı. Ekran metni İngilizce; eski Türkçe seçenek ve
//! komut adları da çalışır (sunucu betikleri onları kullanır).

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
Usage: orko [options]
  --network local|test   Network (default: local trial network)
  --dir PATH             Data folder (default: orko-veri)
  --peer ADDRESS         A known node (may be given more than once)
  --first                First node of a network: mine without waiting for peers
  --start SECONDS        Start time of a local network (to join someone else's)
  --prune                Delete old proofs and envelopes (default: keep everything)
  --plain ADDRESS        Plain TCP INSTEAD of Tor, e.g. 127.0.0.1:9333 (your IP address is visible)
  --tor PATH             Where the Tor program is
  --service              Server mode: no prompt, no mining; writes status every minute (to the
                         screen and to status file saglik.json in the folder), stops cleanly on a signal
  --wallet-password-file PATH
                         In service mode, open the wallet with the password in this file: the address
                         registers itself and incoming payments are seen (still no mining)";

const KOMUTLAR: &str = "\
  status                 Node, wallet and mining status
  create                 New wallet
  restore                Wallet from 24 words
  open / lock            Open / close the wallet
  address                Show your address
  register               Register your address now (not needed: happens by itself once synced)
  send ADDRESS AMOUNT [NOTE]
  sent                   Payments you sent
  cancel NO              Try to withdraw a payment that is not in a block yet
  received               Payments you received
  merge                  Merge small coins
  mine THREADS / mine stop
                         Start / stop mining
  peer ADDRESS           Add a node address
  quit                   Close";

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
        let mut deger = || a.next().ok_or(format!("missing value for {x}"));
        match x.as_str() {
            "--network" | "--ag" => {
                s.ag = match deger()?.as_str() {
                    "local" | "yerel" => Ag::Yerel,
                    "test" => Ag::Test,
                    "main" | "ana" => return Err("There is no main network yet: first the test network and an outside audit.".into()),
                    y => return Err(format!("unknown network: {y}")),
                }
            }
            "--dir" | "--klasor" => s.klasor = deger()?.into(),
            "--peer" | "--es" => s.esler.push(deger()?),
            "--first" | "--ilk" => s.ilk = true,
            "--start" | "--baslangic" => s.baslangic = Some(deger()?.parse().map_err(|_| "start time must be a number")?),
            "--prune" | "--hafif-kayit" => s.arsiv = false,
            "--plain" | "--duz" => s.duz = Some(deger()?),
            "--tor" => s.tor = deger()?.into(),
            "--service" | "--servis" => s.servis = true,
            "--wallet-password-file" | "--cuzdan-parola-dosyasi" => s.parola_dosyasi = Some(PathBuf::from(deger()?)),
            "--help" | "-h" | "--yardim" => return Err(YARDIM.into()),
            _ => return Err(format!("unknown option: {x}\n\n{YARDIM}")),
        }
    }
    Ok(s)
}

fn kurallar(s: &Secenek) -> Result<Kurallar, String> {
    if s.ag == Ag::Test {
        let k = Kurallar::test();
        if k.genesis_zaman > simdi() {
            return Err("The test network has not started yet. Use a local network for now.".into());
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
    let p = parola("New password (at least 8 characters): ")?;
    if p.chars().count() < 8 {
        return Err(io::Error::other("password too short").into());
    }
    if *p != *parola("Password again: ")? {
        return Err(io::Error::other("the passwords do not match").into());
    }
    Ok(p)
}

fn durum_yaz(d: &Durum) {
    println!("Block: {} ({} s ago)   Peers: {} out, {} in   {}", d.yukseklik, d.son_blok_yasi, d.giden, d.gelen,
        if d.hazir { "in sync" } else { "connecting / syncing" });
    if let Some(a) = &d.adres {
        println!("Node address: {a}");
    }
    println!("Transaction fee: {}", tutar_yaz(d.ucret));
    uyari_yaz(d);
    if let Some(c) = &d.cuzdan {
        println!("Balance: {}   (being sent {}, immature rewards {})", tutar_yaz(c.bakiye.harcanabilir),
            tutar_yaz(c.bakiye.gonderimde), tutar_yaz(c.bakiye.olgunlasmamis));
        if !c.kayitli {
            println!("Your address is not registered on the network yet. It registers itself; once that is in a block you can receive payments.");
        }
    } else {
        println!("Wallet locked.");
    }
    if let Some(k) = &d.kazim {
        let kip = match k.kip {
            Kip::Tam => "fast mode",
            Kip::Hafif => "light mode",
            Kip::Test => "test",
        };
        println!("Mining: {} threads, {:.0} hashes/s ({kip}), {} blocks found{}", k.isci, k.hiz, k.bulunan,
            if k.bekliyor { "  (waiting: no peers or syncing)" } else { "" });
        if let Some(h) = &k.hata {
            println!("!! Mining stopped: {h}");
        }
    }
}

fn uyari_yaz(d: &Durum) {
    if let Some(a) = d.catal {
        if a.derin {
            println!("!! THE NETWORK LOOKS SPLIT. New payments are paused.");
        } else {
            println!("!! A strong competing chain exists: payments after block {} may be reversed.", a.catal);
        }
    }
    if d.yavas {
        println!("!! Blocks are arriving very slowly: the connection may be down or the node isolated. Do not trust incoming payments.");
    }
    if let Some(h) = &d.disk_hatasi {
        println!("!! The chain cannot be written to disk: {h}");
    }
    if let Some(h) = &d.tor_hatasi {
        println!("!! Tor is not working: {h}");
    }
    if let Some(c) = &d.cuzdan {
        if c.geri_alinan > 0 {
            println!("!! {} earlier incoming payment(s) dropped off the chain.", c.geri_alinan);
        }
        if let Some(h) = &c.hata {
            println!("!! {h}");
        }
    }
}

fn gonderim_metni(d: &G) -> String {
    match d {
        G::Bekliyor => "waiting for a block".into(),
        G::IptalBekliyor => "cancel requested, waiting for the result".into(),
        G::UcretArtti => "the fee rose a lot; wait or cancel".into(),
        G::KaynakYok => "the coins it spends dropped off the chain; it continues if they return".into(),
        G::Odendi { onay } => format!("paid ({onay} confirmations)"),
        G::IptalEdildi { onay } => format!("cancelled ({onay} confirmations)"),
        G::BaskaYerdeHarcandi { onay } => format!("not made: the same coins were spent from another device ({onay} confirmations)"),
    }
}

/// `false`: çıkış.
fn komut(p: &Program, satir: &str) -> Result<bool, Hata> {
    let mut s = satir.split_whitespace();
    let Some(k) = s.next() else { return Ok(true) };
    let v: Vec<&str> = s.collect();
    match (k, v.as_slice()) {
        ("status" | "durum", _) => durum_yaz(&p.durum()?),
        ("create" | "kur", _) => {
            if p.cuzdan_var() {
                return Err(Hata::CuzdanVar);
            }
            let kelimeler = Zeroizing::new(p.cuzdan_kur(&yeni_parola()?)?);
            println!("\nWrite these 24 words on paper, in order. They are not shown again; if they are lost, the coins are lost.\n");
            for (i, k) in kelimeler.iter().enumerate() {
                print!("{:>2}. {k:<12}{}", i + 1, if i % 4 == 3 { "\n" } else { "" });
            }
            println!();
        }
        ("restore" | "geri-kur", _) => {
            if p.cuzdan_var() {
                return Err(Hata::CuzdanVar);
            }
            let k = parola("24 words (separated by spaces): ")?;
            p.cuzdan_geri_kur(&k, &yeni_parola()?)?;
            println!("Wallet restored; scanning the chain.");
        }
        ("open" | "ac", _) => {
            p.cuzdan_ac(&parola("Password: ")?)?;
            println!("Wallet open.");
        }
        ("lock" | "kilitle", _) => {
            p.cuzdan_kapat()?;
            println!("Wallet locked.");
        }
        ("address" | "adres", _) => println!("{}", p.durum()?.cuzdan.ok_or(Hata::CuzdanKapali)?.adres),
        ("register" | "kaydol", _) => {
            p.kaydol()?;
            println!("Registering; once it is in a block, 'status' stops warning.");
        }
        ("send" | "gonder", [adres, tutar, not @ ..]) => {
            let Some(t) = tutar_coz(tutar) else {
                println!("Amount not understood. Example: 1.5 (at most 8 decimals)");
                return Ok(true);
            };
            let d = p.durum()?;
            uyari_yaz(&d);
            println!("Sending {} to\n{adres}\nFee {}.", tutar_yaz(t), tutar_yaz(d.ucret));
            if !matches!(sor("Type 'yes' to confirm: ")?.as_str(), "yes" | "evet") {
                println!("Cancelled.");
                return Ok(true);
            }
            match p.gonder_planli(adres, t, &not.join(" "))? {
                Some(no) => println!("Payment no {no}. Follow it with 'sent'."),
                None => println!("Your coins are in many pieces: merging first, then the payment goes out by itself. Keep the program open."),
            }
        }
        ("sent" | "gonderimler", _) => {
            for g in p.gonderimler()? {
                let kime = if g.birlestirme { "merge".to_string() } else { g.alici };
                println!("{:>3}  {}  {}  {}", g.no, tutar_yaz(g.tutar), kime, gonderim_metni(&g.durum));
            }
        }
        ("cancel" | "iptal", [no]) if no.parse::<u64>().is_ok() => {
            p.iptal(no.parse().expect("denetlendi"))?;
            println!("Cancel requested. The payment is not cancelled until it shows 'cancelled'.");
        }
        ("received" | "gelenler", _) => {
            uyari_yaz(&p.durum()?);
            for g in p.gelenler()? {
                let durum = match g.guven {
                    Guven::Tehlikede => "AT RISK: may be reversed",
                    Guven::Bekliyor => "pending: not in a block yet, do not trust",
                    Guven::Onaylaniyor => "confirming",
                    Guven::Guvenli => "safe",
                    Guven::Kesin => "final",
                };
                let not = String::from_utf8_lossy(&g.not_alani);
                // Not alanını gönderen yazar: uçbirimi yönetecek karakterler gösterilmez.
                let not: String = not.trim_end_matches('\0').chars().filter(|c| !c.is_control()).collect();
                println!("{}  {} ({}/{} confirmations)  {not}", tutar_yaz(g.tutar), durum, g.onay, g.onerilen_onay);
            }
        }
        ("merge" | "birlestir", _) => println!("Payment no {}.", p.birlestir()?),
        ("mine" | "kaz", ["stop" | "dur"]) => p.kazim(None)?,
        ("mine" | "kaz", [n]) if n.parse::<usize>().is_ok_and(|n| (1..=1024).contains(&n)) => {
            p.kazim(Some(n.parse().expect("denetlendi")))?;
            println!("Mining started.");
        }
        ("peer" | "es", [a]) if wh_ag::mesaj::adres_gecerli(a) => p.es_ekle(a)?,
        ("quit" | "exit" | "cik", _) => return Ok(false),
        _ => println!("{KOMUTLAR}"),
    }
    Ok(true)
}

fn calis() -> Result<(), String> {
    let s = secenekler()?;
    let k = kurallar(&s)?;
    let test = s.ag == Ag::Test;
    if s.ag == Ag::Yerel {
        println!("Local trial network (start {}). Coins here have no value.", k.genesis_zaman);
    }
    let tasima = match s.duz {
        Some(dinle) => {
            println!("Tor is OFF: your IP address is visible to the nodes you connect to.");
            Tasima::Duz { dinle }
        }
        None => {
            println!("Connecting to Tor (the first start can take a minute or two)...");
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
            let pw = Zeroizing::new(std::fs::read_to_string(y).map_err(|e| format!("could not read the password file: {e}"))?);
            p.cuzdan_ac(pw.trim_end_matches(['\r', '\n'])).map_err(|e| format!("could not open the wallet: {e}"))?;
            println!("Wallet open (receiving only; mining is off).");
        }
        return servis(&p, &klasor);
    } else if s.parola_dosyasi.is_some() {
        return Err("--wallet-password-file works only with --service.".into());
    }
    println!("Node started. Type 'help' for commands.");
    if !p.cuzdan_var() {
        println!("No wallet yet: 'create' or 'restore'.");
    }
    while let Ok(satir) = sor("> ") {
        match komut(&p, &satir) {
            Ok(true) => {}
            Ok(false) => break,
            Err(Hata::Durdu) => return Err("The node has stopped.".into()),
            Err(e) => println!("{e}"),
        }
    }
    println!("Shutting down...");
    p.kapat().map_err(|e| e.to_string())
}

/// Sunucu kipi: kapatma sinyaline (Ctrl+C, systemd'nin SIGTERM'i) kadar çalışır.
fn servis(p: &Program, klasor: &std::path::Path) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::Arc;
    let dur = Arc::new(AtomicBool::new(false));
    let d2 = dur.clone();
    ctrlc::set_handler(move || d2.store(true, SeqCst)).map_err(|e| format!("cannot listen for signals: {e}"))?;
    println!("Running in service mode. Status every minute; Ctrl+C to stop.");
    let mut son = std::time::Instant::now() - std::time::Duration::from_secs(3600);
    let mut hata = None;
    while !dur.load(SeqCst) {
        if son.elapsed() >= std::time::Duration::from_secs(60) {
            son = std::time::Instant::now();
            match p.durum() {
                Ok(d) => {
                    println!("Block {} ({} s ago) · peers {} out, {} in · {}{}", d.yukseklik, d.son_blok_yasi, d.giden, d.gelen,
                        if d.hazir { "in sync" } else { "syncing" }, d.adres.as_deref().map(|a| format!(" · {a}")).unwrap_or_default());
                    uyari_yaz(&d);
                    if let Err(e) = wh_dugum::dosya::yaz(&klasor.join("saglik.json"), saglik_json(&d, simdi()).as_bytes()) {
                        println!("could not write saglik.json: {e}");
                    }
                }
                Err(Hata::Durdu) => {
                    hata = Some("The node has stopped.".to_string());
                    break;
                }
                Err(e) => println!("Could not read status: {e}"),
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    println!("Shutting down...");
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
