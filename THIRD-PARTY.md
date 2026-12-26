# Third-party software

Orko's own code is under the BSD 3-Clause licence (`LICENSE`). These parts keep their own licences:

| Part | Where | Licence |
|---|---|---|
| RandomX (proof of work), unmodified | `crates/randomx/RandomX` | BSD 3-Clause (`crates/randomx/RandomX/LICENSE`) |
| Archivo and Courier Prime fonts | `uygulama/ui/fonts` | SIL Open Font Licence 1.1 (`uygulama/ui/fonts/OFL.txt`) |
| Tor (shipped next to the app as a separate program, not in this source) | release bundles only | BSD 3-Clause, with GPL-3 parts in the official expert bundle. Source: https://www.torproject.org/download/tor/ |
| Rust crates (Plonky3, ml-kem, x25519-dalek, chacha20poly1305, argon2, blake3, rust-bitcoin, Tauri and others) | fetched by Cargo, listed in `Cargo.lock` | Each crate's own licence, mostly MIT or Apache-2.0; rust-bitcoin is CC0 |

`cargo tree` shows every dependency; `cargo about` or `cargo deny` can list their licences.
