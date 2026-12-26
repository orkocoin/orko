# Contributing

Thank you for looking at Orko. Bug reports, reviews, tests and fixes are all welcome.

- **Security problems:** see [SECURITY.md](SECURITY.md). Never in public issues.
- **Bugs and questions:** open an issue. Include your platform and what you expected to happen.
- **Code:** open a pull request. Keep it small and focused, and explain why the change is needed.

Before sending code, please run:

```sh
cargo test --release --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Consensus, the spend circuit and the network protocol change only with great care: a change there can split the network. Please open an issue to discuss such changes first.

Code comments and identifiers are in Turkish; English comments in your own code are fine. User-facing text is in English.

By contributing, you agree that your contribution is released under the project's BSD 3-Clause licence.
