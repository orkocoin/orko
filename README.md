# Orko

[![test](https://github.com/orkocoin/orko/actions/workflows/test.yml/badge.svg)](https://github.com/orkocoin/orko/actions/workflows/test.yml)

Private money that stays private: a proof-of-work cryptocurrency in which every payment hides sender, receiver and amount, ownership is proven with a zero-knowledge STARK, and payments are encrypted with ML-KEM-1024 + X25519. Nodes talk over Tor. There is no premine and no developer share.

**Status:** public test network open since 27 December 2026 (the desktop app joins it by itself). There is no main network and no coin with value. The spend circuit has not had an outside audit yet; do not use Orko for anything you cannot afford to lose.

Source: https://github.com/orkocoin/orko

See the whitepaper ([`Orko-Whitepaper.md`](Orko-Whitepaper.md)) for the design.

## Layout

| Crate | What it does |
|---|---|
| `crates/temel` | Hashing, encoding, shared types |
| `crates/kanit` | The spend circuit and STARK prover/verifier (Plonky3), including locked notes |
| `crates/zincir` | Consensus: blocks, state, fees, supply, difficulty, mempool |
| `crates/randomx` | RandomX proof of work (bundled C++ source, unmodified) |
| `crates/cuzdan` | Wallet: 24-word seed, addresses, envelopes, sending, cancelling, swap locks |
| `crates/depo` | On-disk storage and pruning |
| `crates/ag` | Peer-to-peer network: Tor, encrypted handshake, Dandelion++, address book |
| `crates/btc` | Bitcoin side of swaps: HTLC script, Electrum client, SPV check, swap state machine |
| `crates/dugum` | The node program (`orko`), also used by the app |
| `uygulama` | Desktop app (Tauri): `src-tauri` in Rust, `ui` in plain HTML/CSS/JS |
| `sunucu` | Scripts to run a seed node as a systemd service |

Code comments and identifiers are in Turkish; user-facing text is in English.

## Build and test

Requirements: a recent stable Rust (tested with 1.98), a C++ compiler (for RandomX), and for the app Node.js and the Tauri prerequisites of your platform.

```sh
cargo test --release --workspace      # all tests (a few minutes)
cargo build --release -p wh-dugum     # the node: target/release/orko
```

The node and the app look for Tor next to the program, or at `araclar/tor/tor/tor(.exe)` while developing. Download the official Tor expert bundle and check its signature before using it.

The release page also has ready-made Linux node programs (`orko-linux-x86_64`, `orko-linux-aarch64`). Run `./orko-linux-x86_64 --network test --tor /path/to/tor` to join the public test network, with the `tor` program from the official expert bundle; `--help` lists all options; type `help` at the prompt for wallet and mining commands.

Desktop app:

```sh
cd uygulama
npm install
npx tauri build
```

The UI can also be previewed in a browser with a fake backend: serve `uygulama/ui` and open `index.html?demo`.

## Verifying a release

Release files are listed in `SHA256SUMS`, signed with the Orko release key (Ed25519, fingerprint `SHA256:QcSfqRYBJcHVxYhbas9vOEiRY6BYoGDHXbM+lDja4pY`):

```sh
ssh-keygen -Y verify -f orko-allowed-signers -I yayin@orko -n orko-yayin -s SHA256SUMS.sig < SHA256SUMS
sha256sum -c SHA256SUMS
```

## Security

Please report vulnerabilities privately through the repository's **Security** tab ("Report a vulnerability"), never in public issues. See [SECURITY.md](SECURITY.md). The spend circuit (`crates/kanit`) and the swap lock rules are the most valuable places to look.

Contributions: [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

BSD 3-Clause, see `LICENSE`. Third-party parts: `THIRD-PARTY.md`.
