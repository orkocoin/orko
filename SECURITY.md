# Security policy

Orko is a privacy coin. A bug can leak who paid whom, or let someone create coins from nothing. We take reports seriously and we are grateful for them.

## Reporting a vulnerability

**Do not open a public issue.** Use GitHub's private reporting instead:

1. Go to the **Security** tab of this repository.
2. Click **Report a vulnerability**.

Only the maintainers can see the report. Please include what you found, how to reproduce it, and what an attacker could do with it. If you want to stay anonymous, a throwaway GitHub account is fine.

We will confirm receipt, keep you informed, and credit you in the fix unless you prefer not to be named.

## What matters most

Orko runs on test networks only and its coins have no value yet, so now is the best time to find problems. The most valuable areas are:

- **The spend circuit** (`crates/kanit`): anything that lets a proof pass while breaking the rules — inflation, double spends, spending someone else's note, claiming a locked note with the wrong branch.
- **Consensus** (`crates/zincir`): blocks or transactions that some nodes accept and others reject, supply errors, difficulty manipulation.
- **Privacy**: anything that links a payment to its sender, receiver or amount, or a node to its IP address.
- **Swaps** (`crates/btc`, `crates/cuzdan/src/takas.rs`): any path where one side can lose coins while following the protocol.
- **Network** (`crates/ag`): crashes, memory exhaustion, peer isolation.

## Supported versions

Only the latest code on `main` is supported until the main network launches.
