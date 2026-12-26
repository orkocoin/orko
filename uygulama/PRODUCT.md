# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

(Tauri 2 desktop window on Windows, frameless, 1320×860 default, minimum 380×640; plain HTML/CSS/JS in `ui/`, CSP forbids inline scripts. An Android build is planned later, so layouts must survive a phone-width window.)

## Users

Two audiences in one app, confirmed by the owner:
- **Newcomers**: people who may be using a privacy coin for the first time. They need to send, receive and see their money without learning chain vocabulary.
- **Knowledgeable users**: people who run the node, mine, read blocks and peers. They want the detail, one step away.

The front of the app stays simple; detail opens on demand.

## Product Purpose

Orko (ticker ORKO) is a post-quantum privacy layer-1 coin. The desktop app is the wallet, the full node and the CPU miner in one window. It works when a person can hold, send and receive ORKO privately and understand at a glance whether they are private and connected.

## Positioning

- Every connection goes through bundled Tor. The app never falls back to an open connection.
- Payments use post-quantum proofs and are relayed with Dandelion++.
- Anyone can mine on an ordinary CPU (RandomX); there is no developer fund.

## Operating Context

- Opened on a personal computer, often left running for hours to mine.
- First run: create a 24-word recovery phrase, verify it, set a device password (or restore from words, or join a test network with a code).
- Daily flow: unlock, check privacy/connection status, check balance, send or receive, watch activity.

## Capabilities and Constraints

**Wallet**
- Balance is split into spendable, maturing (mined, waiting) and locked parts.
- Send takes an address, amount, fee and an optional private note.
- A transaction can be cancelled while it is still pending.
- Receive needs a one-time on-chain address registration ("turn on receiving"). It can be offline-pending, and it resumes across restarts.
- Activity feed with states.

**Node, mining and network**
- Pages: Blocks, Explorer, and Node (peers, device CPU/RAM/disk, a join code, add peer).
- Mining: core count, automatic mining while idle.
- Tor connection states: opening with %, open, error with retry, offline mode.
- Settings: hide balance, calm motion, change password, show words, lock.

**Text**
- UI copy is English today.

## Brand Commitments

- The name Orko stays.
- Everything visual from the previous design (crystal, snow, black plates, fonts, colours) is deliberately discarded. The owner asked for a completely new design.

## Evidence on Hand

- No real users, testimonials, prices or exchange listings exist; none may be invented.
- Live numbers come from the node.

## Product Principles

1. **Privacy state first.** On the home screen the first thing a person sees is whether they are private and connected. Balance and send/receive come right after.
2. **Simple in front, depth behind.** Newcomers never need chain words. Experts get every number one click away.
3. **Never ambiguous about money.** It must be obvious what is spendable, what is pending, and what can still be cancelled.
4. **Honest states.** Offline, connecting and errors are stated plainly, never hidden behind optimism.

## Accessibility & Inclusion

- Keyboard reachable.
- Respects reduced motion (there is a "calm motion" setting).
- Readable contrast for long sessions.
