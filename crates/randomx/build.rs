//! RandomX'i cmake olmadan derler.
//!
//! `RandomX/` dizini tevador/RandomX'in değiştirilmemiş kaynağıdır (BSD-3). Derleme sırasında
//! kaynak `OUT_DIR` içine kopyalanır ve yalnız orada Argon2 tuzu Orko'nunkiyle değiştirilir.
//! Böylece kaynak temiz kalır ve tuz değişikliği tek satırdır.
//!
//! `WH_RANDOMX_STANDART=1` ile derlenirse tuz değiştirilmez (Monero'nun tuzu); bu yalnız
//! derlemenin doğruluğunu resmi test vektörleriyle sınamak içindir.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Orko tuzu (ilk adı WhiteHush iken konuldu). Uzlaşma sabiti; isim değişse de değişmez.
const TUZ: &str = r#""WH3RandomX\x01""#;
const STANDART_TUZ: &str = r#""RandomX\x03""#;

/// Resmi CMakeLists.txt'deki ortak kaynak listesi.
const ORTAK: &[&str] = &[
    "aes_hash.cpp",
    "argon2_ref.c",
    "argon2_core.c",
    "bytecode_machine.cpp",
    "cpu.cpp",
    "dataset.cpp",
    "soft_aes.cpp",
    "virtual_memory.c",
    "vm_interpreted.cpp",
    "vm_interpreted_light.cpp",
    "allocator.cpp",
    "assembly_generator_x86.cpp",
    "instruction.cpp",
    "randomx.cpp",
    "superscalar.cpp",
    "vm_compiled.cpp",
    "vm_compiled_light.cpp",
    "blake2_generator.cpp",
    "instructions_portable.cpp",
    "reciprocal.c",
    "virtual_machine.cpp",
    "blake2/blake2b.c",
];

fn kopyala(kaynak: &Path, hedef: &Path) {
    fs::create_dir_all(hedef).unwrap();
    for g in fs::read_dir(kaynak).unwrap() {
        let g = g.unwrap();
        let h = hedef.join(g.file_name());
        if g.file_type().unwrap().is_dir() {
            kopyala(&g.path(), &h);
        } else {
            fs::copy(g.path(), h).unwrap();
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=RandomX");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=WH_RANDOMX_STANDART");
    println!("cargo::rustc-check-cfg=cfg(randomx_standart)");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let src = out.join("rx");
    let _ = fs::remove_dir_all(&src);
    kopyala(Path::new("RandomX/src"), &src);

    // Tuz: yalnız kopyada değiştirilir.
    let standart = env::var("WH_RANDOMX_STANDART").is_ok_and(|v| v == "1");
    let ayar = src.join("configuration.h");
    let metin = fs::read_to_string(&ayar).unwrap();
    let eski = format!("#define RANDOMX_ARGON_SALT         {STANDART_TUZ}");
    assert!(metin.contains(&eski), "configuration.h beklenen tuz satırını içermiyor");
    if standart {
        println!("cargo:rustc-cfg=randomx_standart");
    } else {
        fs::write(&ayar, metin.replace(&eski, &format!("#define RANDOMX_ARGON_SALT         {TUZ}"))).unwrap();
    }

    let mimari = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let ortam = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let isletim = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let msvc = ortam == "msvc";

    let yeni = || {
        let mut b = cc::Build::new();
        b.include(&src).opt_level(2).warnings(false).cpp_link_stdlib(None);
        b
    };
    let mut cpp = yeni();
    cpp.cpp(true);
    if !msvc {
        cpp.flag("-std=c++11");
    }
    let mut c = yeni();
    let mut ekler: Vec<cc::Build> = vec![];

    for f in ORTAK {
        if f.ends_with(".c") {
            c.file(src.join(f));
        } else {
            cpp.file(src.join(f));
        }
    }

    match mimari.as_str() {
        "x86_64" => {
            cpp.file(src.join("jit_compiler_x86.cpp"));
            // Argon2'nin hızlı sürümleri kendi bayraklarıyla; işlemci desteklemezse çalışırken seçilmez.
            let mut ssse3 = yeni();
            ssse3.file(src.join("argon2_ssse3.c"));
            let mut avx2 = yeni();
            avx2.file(src.join("argon2_avx2.c"));
            if msvc {
                avx2.flag("/arch:AVX2");
                let mut asm = cc::Build::new();
                asm.file(src.join("jit_compiler_x86_static.asm")).include(&src);
                ekler.push(asm);
            } else {
                cpp.flag("-maes");
                c.flag("-maes");
                ssse3.flag("-mssse3");
                avx2.flag("-mavx2");
                c.file(src.join("jit_compiler_x86_static.S"));
            }
            ekler.push(ssse3);
            ekler.push(avx2);
        }
        "aarch64" => {
            cpp.file(src.join("jit_compiler_a64.cpp"));
            cpp.flag("-march=armv8-a+crypto");
            c.flag("-march=armv8-a+crypto");
            c.file(src.join("jit_compiler_a64_static.S"));
            if isletim == "linux" || isletim == "android" {
                cpp.define("HAVE_HWCAP", None);
                c.define("HAVE_HWCAP", None);
            }
            // x86'ya özgü Argon2 dosyaları bu mimaride boş derlenir; bağlantı için yine gerekir.
            c.file(src.join("argon2_ssse3.c"));
            c.file(src.join("argon2_avx2.c"));
        }
        _ => {
            c.file(src.join("argon2_ssse3.c"));
            c.file(src.join("argon2_avx2.c"));
        }
    }

    for (i, b) in ekler.into_iter().enumerate() {
        b.compile(&format!("randomx_ek{i}"));
    }
    c.compile("randomx_c");
    cpp.compile("randomx");

    // C++ çalışma kütüphanesi.
    match isletim.as_str() {
        "windows" if msvc => println!("cargo:rustc-link-lib=advapi32"),
        "windows" => println!("cargo:rustc-link-lib=stdc++"),
        "macos" | "ios" | "freebsd" => println!("cargo:rustc-link-lib=c++"),
        "android" => {
            println!("cargo:rustc-link-lib=c++_static");
            println!("cargo:rustc-link-lib=c++abi");
            // JIT ürettiği kodu çalıştırmadan önce işlemci önbelleğini temizler (__clear_cache);
            // bu işlev clang'ın yerleşik kütüphanesindedir ve Rust onu kendiliğinden bağlamaz.
            let cikti = cc::Build::new()
                .get_compiler()
                .to_command()
                .args(["--rtlib=compiler-rt", "-print-libgcc-file-name"])
                .output()
                .expect("NDK derleyicisi çalışmadı");
            let yol = PathBuf::from(String::from_utf8_lossy(&cikti.stdout).trim());
            let ad = yol.file_stem().unwrap().to_string_lossy();
            println!("cargo:rustc-link-search=native={}", yol.parent().unwrap().display());
            println!("cargo:rustc-link-lib=static={}", ad.trim_start_matches("lib"));
        }
        _ => println!("cargo:rustc-link-lib=stdc++"),
    }
}
