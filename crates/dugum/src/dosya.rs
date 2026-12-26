//! Küçük dosyaları çökmeye dayanıklı yazar: önce yan dosyaya yazılıp diske zorlanır, sonra
//! yerine geçirilir. Elektrik kesilirse ya eski ya yeni hâli kalır; yarım dosya kalmaz.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

pub fn yaz(yol: &Path, bayt: &[u8]) -> io::Result<()> {
    let mut ad = yol.as_os_str().to_owned();
    ad.push(".yeni");
    let yan = Path::new(&ad);
    {
        let mut f = File::create(yan)?;
        f.write_all(bayt)?;
        f.sync_all()?;
    }
    fs::rename(yan, yol)?;
    // Unix'te yeniden adlandırma ancak klasör de diske zorlanınca kalıcıdır.
    #[cfg(unix)]
    if let Some(k) = yol.parent() {
        File::open(k)?.sync_all()?;
    }
    Ok(())
}

/// Dosya yoksa `None`; başka hata hatadır.
pub fn oku(yol: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(yol) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
