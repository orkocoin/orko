//! Bilgisayarın boşta mı ve şarjda mı olduğu ("boştayken kaz", S6).
//! Windows'ta işletim sisteminden okunur; başka sistemlerde şimdilik bilinmez (None).

/// Son klavye ya da fare hareketinden bu yana geçen saniye.
pub fn bos_saniye() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetTickCount;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut l = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: l doğru boyutla kurulmuş yerel bir yapı; işlev yalnız ona yazar.
        let tamam = unsafe { GetLastInputInfo(&mut l) } != 0;
        if !tamam {
            return None;
        }
        let simdi = unsafe { GetTickCount() };
        Some(simdi.wrapping_sub(l.dwTime) as u64 / 1000)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Prize takılı mı. Pili olmayan masaüstünde true. Bilinmiyorsa None.
pub fn sarjda() -> Option<bool> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        // SAFETY: sıfırlanmış yerel yapı; işlev yalnız ona yazar.
        let mut d: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { GetSystemPowerStatus(&mut d) } == 0 {
            return None;
        }
        match d.ACLineStatus {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Bilgisayarın toplam işlemci kullanımı (0..100), bir önceki çağrıdan bu yana.
/// Windows'ta performans sayaçları bozuk olabilir (sysinfo o zaman %100 der); bu yüzden doğrudan
/// çekirdek zamanlarından hesaplanır. İlk çağrı `None` döner.
#[cfg(windows)]
pub fn toplam_cpu(onceki: &std::sync::Mutex<Option<(u64, u64)>>) -> Option<f32> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let sifir = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut bos, mut cek, mut kul) = (sifir, sifir, sifir);
    // SAFETY: üç geçerli FILETIME göstericisi verilir; çağrı yalnız onlara yazar.
    if unsafe { GetSystemTimes(&mut bos, &mut cek, &mut kul) } == 0 {
        return None;
    }
    let u = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    // Çekirdek zamanı boşta geçeni de içerir.
    let (bos, toplam) = (u(bos), u(cek) + u(kul));
    let mut o = onceki.lock().unwrap_or_else(|e| e.into_inner());
    let sonuc = o.and_then(|(b0, t0)| {
        let (db, dt) = (bos.saturating_sub(b0), toplam.saturating_sub(t0));
        (dt > 0).then(|| (100.0 * (1.0 - db as f64 / dt as f64)).clamp(0.0, 100.0) as f32)
    });
    *o = Some((bos, toplam));
    sonuc
}

#[cfg(not(windows))]
pub fn toplam_cpu(_: &std::sync::Mutex<Option<(u64, u64)>>) -> Option<f32> {
    None
}
