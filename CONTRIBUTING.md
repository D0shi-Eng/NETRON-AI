# Contributing to NETRON

Bug reports, fixes, translations and documentation are welcome.

## Before you start

- Open an issue first for a new feature or a change in behaviour. Small fixes can go straight to a pull request.
- Report vulnerabilities privately, see [SECURITY.md](SECURITY.md).
- By contributing you agree that your work is licensed under the [Apache License 2.0](LICENSE).

## Set up

You need Windows 10 or 11, Git, Node.js 22+, Rust 1.92+ (`x86_64-pc-windows-msvc`) and Visual Studio Build Tools with the C++ workload.

```powershell
git clone https://github.com/D0shi-Eng/NETRON-AI.git
cd NETRON-AI
npm ci --prefix apps/desktop
npm run dev
```

`npm run dev --prefix apps/desktop` opens only the interface in a browser, with a simulated core. The core crate also builds and tests on Linux; the desktop features do not work there.

## Check your change

```powershell
npm run build --prefix apps/desktop
npm test --prefix apps/desktop
npm run typecheck --prefix apps/desktop
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Tests marked `#[ignore]` need a network connection, a local model or a key. The comment above each one says which.

## Expectations

- One topic per pull request, targeting `develop`.
- A bug fix comes with a test that fails without it.
- Anything that runs a program, reads files, sends data or changes the computer goes through the permission gate in `tools/mod.rs`. Never report success for an action that did not happen.
- Every interface string exists in `locales/en.json` and `locales/ar.json`, and the layout works right to left.
- Code comments may be Arabic or English. Explain why, not what.
- New dependencies need a license that `cargo deny check` accepts. After changing dependencies run `node scripts/third-party-notices.mjs`.
- Do not add screenshots, logs or test data that contain personal information.
