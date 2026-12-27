# Orko: private money that stays private

**Whitepaper · draft 0.2 · December 2026**

> Status: Orko runs on test networks today. There is no main network and no coin with value yet. The spend circuit is our own code and must pass an outside audit before a main network launches. Features marked *planned* are designed but not built. Numbers marked *placeholder* will be set by measurement on the public test network. Orko is free and open-source software under the BSD 3-Clause licence.

## Abstract

Orko is a proof-of-work cryptocurrency in which every payment is private. Sender, receiver and amount are hidden in every transaction; there is no transparent transaction type to fall back to. Ownership is proven with a zero-knowledge STARK instead of a signature, and payments are encrypted to the receiver with a hybrid of ML-KEM-1024 and X25519. Both are built from hash functions and lattice problems that are believed to resist quantum computers. Nodes talk only over Tor by default, and new transactions spread through Dandelion++, so the network does not learn where a payment came from. Blocks are mined with RandomX on ordinary CPUs. There is no premine, no developer share and no founder fund: every coin is mined.

Orko can also lock a payment behind a hash and a deadline. With that one feature, two people can swap ORKO for bitcoin directly from the wallet, with no exchange and no middleman: either both sides get paid or both get their coins back.

The whole system, from the proof circuit to the desktop app, is written from scratch in Rust and published as open source.

## 1. Why another coin

Two problems sit under most private-payment systems today.

1. **Privacy is optional.** When private payments are a choice, few people make it, and the few who do stand out. Orko has one transaction format and every payment uses it.
2. **The cryptography will age.** Elliptic-curve signatures and encryption can be broken by a large quantum computer. Records written to a blockchain today are public forever, so "harvest now, decrypt later" is a real threat to privacy coins in particular. Orko uses no elliptic-curve assumption for ownership, and its receiver encryption stays secure unless both ML-KEM-1024 and X25519 are broken.

A third problem is practical: a private coin is only useful if people can get into it and out of it without handing their identity to an exchange. Orko's swaps with Bitcoin (section 8) address this inside the wallet.

Orko is written from scratch in Rust with a small set of parts. Every feature has to answer the question "does the coin work without this?"

## 2. Design principles

1. **Few parts, solid parts.**
2. **Every payment is private.** No transparent transactions.
3. **Quantum-resistant with a single proof per transaction.**
4. **We do not invent cryptography.** Orko uses reviewed libraries. The one cryptographic component we wrote ourselves, the spend circuit, gets an outside audit before any main network.
5. **Miners make blocks and earn rewards; nothing else.** No council, no voting, no staking.
6. **No premine, no developer share, no founder fund.** Development is funded by voluntary donations only.
7. **Open source, verifiable releases.** Anyone can read, build and check the code. Nobody should have to trust a privacy coin they cannot inspect.

## 3. Cryptography

| Purpose | Choice |
|---|---|
| Block and transaction ids | BLAKE3-256 |
| Hashing inside the proof | Poseidon2 |
| Spend proof | STARK (Plonky3), 128-bit security target, zero-knowledge |
| Encryption to the receiver | ML-KEM-1024 + X25519 hybrid |
| Symmetric encryption | ChaCha20-Poly1305 |
| Wallet file | Argon2id + ChaCha20-Poly1305 |
| Proof of work | RandomX (audited version 1, unmodified, with Orko's own salt) |
| Swap lock | SHA-256 (the same hash Bitcoin scripts use) |

There are no signatures on the chain. The right to spend is proven inside the STARK by showing knowledge of the secret key.

## 4. Keys and addresses

A wallet is one 24-word seed (256 bits). From it the wallet derives a spending key, a nullifier key, and X25519 and ML-KEM-1024 key pairs. Swap keys and swap secrets (section 8) are derived from the same seed, so the 24 words back up everything. A separate *viewing key* that can see incoming payments but not spend them is *planned*.

**Short addresses through a key registry.** To encrypt a payment, the sender needs the receiver's ML-KEM-1024 public key, which is 1,568 bytes. Putting it inside the address would make addresses about 2,600 characters long. Orko instead writes each wallet's *key packet* (about 1.64 KB) to the chain once, in a registration record, and the address is a hash of that packet:

```
address = "orko1" + bech32m(version ‖ BLAKE3-256(key packet))
```

An address is 64 characters, about the length of a Bitcoin address.

- **Registration is automatic.** The wallet registers its address by itself as soon as it has caught up with the chain; the user does nothing.
- **Registration is free.** A new user has no coins yet, so registration costs a small proof of work instead of a fee, and that work is anchored to a recent block so it cannot be stockpiled. A block carries at most 20 registrations, and the work required adjusts like the fee does.
- **Registration reveals nothing useful.** It is public that *an* address was registered at a certain height. It is not public who owns it or who pays it.
- **No key substitution.** Before paying, the wallet checks that the packet it found hashes to the address. Finding another packet with the same 32-byte fingerprint takes about 2^128 work, even with a quantum computer.
- **Light wallets will ask for a bucket** (*planned*), not a single address: the node sees a request for one of at least ~256 addresses and cannot tell which one is being paid.

## 5. Notes and transactions

Coins live in *notes*. A note holds an owner value, an amount and two random values. Notes are committed into a Poseidon2 Merkle tree of depth 32 (about 4.3 billion notes). Spending a note publishes its *nullifier*, which is derived from the note's owner and secret values and cannot be linked to the note's place in the tree.

**Every transaction has exactly two inputs and two outputs**, so all transactions have the same shape and size. A single-note spend uses a zero-value dummy as its second input.

A transaction contains an anchor (a tree root from the last 360 blocks), two nullifiers, two output commitments, two encrypted envelopes for the receivers, the fee, an optional unlock condition for each input (section 7) and one proof. The proof shows that:

1. the input notes exist in the tree at the anchor;
2. the spender knows their secret keys;
3. the nullifiers are derived correctly;
4. the output commitments are built correctly;
5. inputs equal outputs plus fee;
6. every amount is below 2^56 units, so nothing can overflow;
7. for a locked input, the spender is the party the lock names for the condition they claim, and that condition is the one published with the transaction.

**Envelopes.** Each output carries an envelope for its receiver: the amount, the random values and a 128-byte note field, encrypted with the ML-KEM-1024 + X25519 hybrid. Only the receiver can open it. The wallet uses the note field for the payer's message, for payment-request references and for swap details.

**Measured** on a desktop CPU: the proof is 111.7 KB and the whole transaction about 115 KB. Proving takes about 0.26 seconds; checking a proof takes about 22 milliseconds.

## 6. Fees

In any period, **every transaction pays exactly the same fee**, so the fee says nothing about the sender. A period is 720 blocks (6 hours). At the end of a period the fee rises 12.5% if blocks averaged more than half full and falls 12.5% if they averaged less than a quarter full, never going below a floor. The whole fee goes to the miner. Nothing is burned.

| | Value |
|---|---|
| Starting fee | 0.001 ORKO |
| Minimum fee | 0.0001 ORKO |

## 7. Locked notes

A payment can be locked so that it has two possible owners:

- the **receiver** can spend it at any time by revealing a 32-byte secret whose SHA-256 hash is the lock;
- the **sender** can take it back once the chain reaches a refund height.

This is the hash time-locked contract that Bitcoin and Lightning use, built into Orko's private notes. The note's owner value is a hash of both branches:

```
claim branch  = P(receiver ‖ P("claim", SHA-256 lock))
refund branch = P(sender   ‖ P("refund", refund height))
owner         = P(claim branch ‖ refund branch)
```

To spend, the wallet proves inside the STARK that it holds the key of one branch and that the other branch's hash completes the owner value. The transaction publishes only the condition being used: the secret for a claim, or the height for a refund. Consensus checks that the secret hashes to the published value, and that a refund height has been reached. The nullifier of a locked note is derived from its owner value, so a claim and a refund produce the same nullifier and the note can never be spent twice.

What stays hidden: the amount, the two parties and which other notes are involved. What becomes public: that *a* locked note was claimed with a certain secret, or refunded at a certain height. A locked note looks like any other note until it is spent.

The lock details travel in the receiver's encrypted envelope, so the receiver's wallet recognises the payment on its own. The sender's wallet writes a refund record into the envelope of its own change output, so a wallet restored from the 24 words still finds the lock and refunds it on time.

## 8. Swaps with Bitcoin

Two people can trade ORKO for bitcoin directly in the Orko app. Neither has to trust the other, and there is no exchange or matching server.

**Steps.** The party paying in bitcoin (the *buyer*) holds the secret.

1. The two sides exchange codes. One makes an offer code (amounts, Bitcoin network, its keys); the other answers with a reply code. Any messenger will do; the codes contain no secrets.
2. The buyer sends bitcoin to a P2WSH address that the seller can claim with the secret, or that returns to the buyer after **about 48 hours** (288 Bitcoin blocks).
3. The seller's wallet waits until that payment has two Bitcoin confirmations and checks it (see below). Only then does it lock the ORKO for the buyer, refundable after **about 12 hours**.
4. The buyer's wallet waits for enough Orko confirmations, then claims the ORKO. The claim publishes the secret on the Orko chain.
5. The seller's wallet sees the secret and claims the bitcoin.

If either side stops, the ORKO returns to the seller after 12 hours and the bitcoin returns to the buyer after 48 hours. The seller's wallet refuses to lock if less than 24 hours remain on the bitcoin, so after the secret appears it always has at least 12 hours to claim the bitcoin. The buyer's wallet refuses to reveal the secret if the ORKO lock has less than an hour left, if it holds less than the agreed amount, or if it is not yet confirmed.

**Bitcoin script.**

```
OP_IF
    OP_SIZE 32 OP_EQUALVERIFY OP_SHA256 <lock> OP_EQUALVERIFY <seller key>
OP_ELSE
    <refund height> OP_CHECKLOCKTIMEVERIFY OP_DROP <buyer key>
OP_ENDIF
OP_CHECKSIG
```

The secret must be exactly 32 bytes on both chains, so neither side can claim with a value the other chain would reject.

**Seeing Bitcoin privately.** The Orko wallet is not a Bitcoin wallet: the buyer pays from any Bitcoin wallet, and claims and refunds go to an address the user gives. To watch the swap address, the app asks public Electrum servers through Tor, or a server the user chooses. It does not trust the server: before the seller locks ORKO, the bitcoin payment is checked against the block header's proof of work and the transaction's Merkle path (SPV). On the main Bitcoin network the header must meet a real-world difficulty floor, so faking a payment would mean mining a real Bitcoin block.

**Fees.** Bitcoin claims and refunds use the server's fee estimate. If a claim is not confirmed within three Bitcoin blocks, the wallet replaces it with one that pays twice the fee.

**Not built yet.** An offer board shared over the Orko network (offers spread like transactions, with a small proof of work against spam) is *planned*. Until then, offers travel as codes.

## 9. Blocks and consensus

| Rule | Value |
|---|---|
| Target block time | 30 seconds |
| Largest block | 36 transactions plus up to 20 registrations |
| Difficulty adjustment | ASERT, half-life 1 hour (120 blocks), recalculated every block |
| Timestamps | Above the median of the last 11 blocks; at most 2 minutes ahead of node time |
| Chain selection | Most total work |
| Reorganisation limit | 120 blocks (1 hour) |
| Reward maturity | 100 blocks |
| Proof of work | RandomX; the key changes every 2,048 blocks |

**Test network difficulty.** The public test network keeps every rule above except one. Its miners come and go, and absolute ASERT would answer hours of downtime with a burst of near-instant blocks. So each test block adjusts from its parent's difficulty instead, by the time since the previous block (half-life 30 minutes, gaps counted up to 10 minutes). Main network keeps ASERT.

Thirty-second blocks are a deliberate compromise. A block needs a few seconds to cross the network, including slow phone connections. Shorter blocks would produce more stale blocks, and stale blocks favour large miners.

**A header proves its own work** (`RandomX(key, header) ≤ target`), so a new node can download and check all headers before it downloads any blocks.

**Private block rewards.** The reward output is a single 36-byte value. The miner's address is not visible. The amount is fixed by the rules, so anyone can verify the reward note without a proof, and the miner's wallet uses a fresh owner value for every block, so a miner's blocks cannot be linked to each other.

## 10. Supply

1 ORKO = 10^8 units.

```
block reward = max(0.1 ORKO, (18,000,000 ORKO − already issued) >> 22)
```

- The first reward is about **4.29 ORKO** and falls a little with every block. There are no halving cliffs.
- Half of the 18 million main supply is issued in about 2.8 years.
- After about 15 years the reward reaches its floor of **0.1 ORKO per block**: about 105,000 ORKO a year, forever. At that point yearly inflation is about 0.6% and keeps falling.
- The tail reward keeps miners paid, and so keeps the chain secure, after the main supply is out.
- The genesis block has no reward. **No coins exist before mining starts.**

## 11. Network

**Tor by default.** The Orko app ships the official Tor program, verified against the Tor Browser developers' signing key. Each node opens an onion address (`….onion:9333`) and never listens on the open internet. Outgoing connections use a separate Tor circuit per peer. A plain TCP mode exists for testing and must be switched on by hand. Swap traffic to Bitcoin servers also goes through Tor, on a new circuit each time.

**Encrypted connections.** On top of Tor, every connection starts with an ML-KEM-1024 + X25519 handshake, then uses ChaCha20-Poly1305 with separate keys in each direction. Nodes have no permanent identity.

**Dandelion++.** A new transaction or registration first travels quietly along a short "stem" of single hops through outgoing connections, then "blooms" and is announced to everyone. The nodes that announce it cannot tell where it started. If a stem hop swallows the item, the sender announces it itself after 30 to 60 seconds.

**Peers.** Each node keeps 8 outgoing and up to 64 incoming connections. Its address book is split into buckets, and no single source can fill more than 6.25% of it. Peers that break the rules are banned for 24 hours. Seed nodes only introduce peers and keep a copy of the chain. They do not mine and are not trusted: every node checks every block itself.

## 12. Keeping nodes small

About 97% of a transaction is its proof, and a proof is only needed at the moment it is checked. Orko nodes can therefore keep the chain's *state*, not all of its history.

| Data | Kept for | Size |
|---|---|---|
| Block headers and reward values | Forever | 184 bytes per block (~195 MB per year) |
| Transaction traces (2 nullifiers + 2 commitments) | Forever | 144 bytes per transaction |
| Address registry | Forever | ~1.7 KB per address |
| Payment envelopes | 1 year | ~3.6 KB per transaction |
| Proofs (full blocks) | 1 day | ~112 KB per transaction |

At 1,000 transactions a day, a pruning node is about 1.7 GB after the first year and grows about 220 MB a year after that. *Archive nodes* keep everything, so a wallet left closed for more than a year can still find its old payments.

**Joining today.** A new node downloads full blocks, with their proofs, from archive nodes and checks every block from genesis. Seed nodes are archive nodes, and the app keeps a full archive by default for now.

**Joining later** (*planned*). A new node will check every header, take the state at a block one day deep from its peers, compare it with the state root in that header, and then fully check the last day of blocks. To fool it, an attacker would need to outwork the honest network for more than a day. A recursive *chain proof* that removes this assumption is a goal before main network.

## 13. Node types

One program runs in different modes:

| Mode | For | Keeps | Status |
|---|---|---|---|
| Full | Desktops; Android with mining on | Checks everything; state, one year of envelopes, one day of proofs. | Built |
| Archive | Seed nodes, volunteers | Checks everything and deletes nothing. | Built (default for now) |
| Light | Phones | Headers, its own notes, contacts' key packets. Downloads all envelopes and decrypts them locally, so it never asks a server which payments are its own. | *Planned* |

App-store builds will be wallets only; mining is available in the desktop app and the Android APK.

## 14. The wallet

The desktop app is the reference wallet. Beyond sending and receiving it offers:

- **Payment requests.** A link or QR code of the form `orko:<address>?amount=…&note=…`; the payer's app fills in the form.
- **Shop mode.** A full-screen code for a sale, matched to the incoming payment by the reference in its encrypted note.
- **Cancel and speed-up.** An unconfirmed payment can be cancelled or rebuilt by the wallet, without ever spending the same coins twice.
- **Swaps** with Bitcoin (section 8), followed and finished in the background.
- **Idle mining** on the computer's spare CPU time, with the user's permission.

The wallet file is encrypted with Argon2id and ChaCha20-Poly1305. Every payment is written to disk before it is broadcast, so a crash can never cause a double payment.

## 15. Open source and verification

- **Licence.** Orko's code is released under the **BSD 3-Clause licence** and developed in the open at https://github.com/orkocoin/orko. Anyone may use, study, change and redistribute it, including commercially. Bundled third-party parts keep their own licences: Tor (BSD-3 and GPL-3 parts, shipped as a separate program with its licence and source link), RandomX (BSD-3), and the app's fonts (SIL Open Font Licence).
- **Signed releases.** Every release lists the SHA-256 of each file in a `SHA256SUMS` file, signed with the Orko release key (Ed25519, fingerprint `SHA256:QcSfqRYBJcHVxYhbas9vOEiRY6BYoGDHXbM+lDja4pY`). Anyone can check a download with `ssh-keygen -Y verify`.
- **Tests anyone can run.** The source includes the attack tests used during development: forged and mutated proofs, double spends, wrong lock branches, early refunds, malformed network messages, and Bitcoin swap scripts checked against Bitcoin Core's own script verifier.
- **Reproducible builds** (*planned*). The goal is that anyone who builds the same source gets byte-for-byte the same program as the published release.
- **The code is the authority.** Where this document and the code disagree, the code and the protocol document describe what the network actually does.

## 16. Known risks

1. **The spend circuit is ours.** A bug could allow coins to be created from nothing. Because amounts are hidden, total supply cannot be checked by simply adding up balances. An outside audit is required before main network. The lock branches added for swaps are part of that audit.
2. **Tor is an outside program.** It must be updated as Tor releases updates. Users who switch to plain TCP expose their IP address to peers (Dandelion++ still hides which transaction they sent).
3. **Transactions are large on the wire** (about 115 KB). Light wallets will download all envelopes: up to about 360 MB a day on a full network. A private retrieval method (PIR) will be needed as the network grows.
4. **New nodes depend on archive nodes** until snapshot joining exists, and will trust history older than one day after that, until the chain proof exists.
5. **If no archive node remains,** wallets closed for over a year cannot find their payments. The coins are still theirs; finding them requires the envelopes.
6. **Capacity** is about 1.2 transactions per second (about 100,000 a day). More would need a hard fork.
7. **Registrations are permanent.** When an address was registered is public; who owns it and who pays it are not.
8. **Swap risks.**
   - The Bitcoin side is not quantum-resistant; this affects only bitcoin while it sits in a swap lock.
   - A swap needs each wallet to come online before its deadline. The deadlines are long (12 and 48 hours), but a wallet that stays off longer can lose its side of the trade.
   - The side that locks second can walk away if the price moves; the cost is the other side's time and fees, not its coins.
   - The secret and the refund height become public when a lock is spent, so a swap's two halves can be linked by timing and secret. The amounts and Orko parties stay hidden.
   - Watching Bitcoin depends on reachable Electrum servers. A server cannot fake a payment, but it can hide one; the wallet then waits, and the deadlines protect both sides.
9. **Law.** Rules on privacy coins differ by country, and some restrict regulated exchanges from handling them. Direct person-to-person swaps are a different case, but users must check their own country's rules.

## 17. Road to main network

1. Private trial networks. **Done:** desktop app, mining, payments, Tor, Dandelion++, locked notes and swaps with Bitcoin, signed releases.
2. Fuzz testing of the network and consensus code. **First round done:** 30,000 mutated proofs and 2 million malformed network inputs, all rejected without a crash.
3. Open-source release of the full code. **Done:** BSD 3-Clause licence, public repository at https://github.com/orkocoin/orko, and a source archive in the signed release files.
4. A public test network with seed nodes. **Started 27 December 2026** with one seed node; a second is being set up. Difficulty there adjusts block by block (section 9).
5. End-to-end swaps on Bitcoin testnet between independent users, and the shared offer board.
6. Snapshot joining, the light wallet and the viewing key.
7. Reproducible builds.
8. Outside audit of the spend circuit, including its lock branches.
9. Starting difficulty and registration work set from test-network measurements.
10. Main network launch. Genesis carries no reward, so every coin will be mined in the open.

## 18. Funding

Orko has no premine and no protocol fee to its developers. A public development address accepts voluntary donations, and those donations are the project's only funding. Nobody receives coins they did not mine or were not given.

---

*This document describes software under development. Values may change before main network; the code and the protocol document are the authority. Nothing here is an offer or investment advice.*
