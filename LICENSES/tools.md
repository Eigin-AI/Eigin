# Repository tools dependencies

Direct dependencies of `tools/` and `tools/clean/`. Each package records transitive dependencies in its Cargo lockfile.

| Dependency | Version | Scope | License |
|---|---|---|---|
| [anyhow](https://github.com/dtolnay/anyhow) | 1.0.102 (tools), 1.0.105 (clean) | runtime | MIT OR Apache-2.0 |
| [clap](https://github.com/clap-rs/clap) | 4.6.1 | runtime | MIT OR Apache-2.0 |
| [convert_case](https://github.com/rutrum/convert-case) | 0.6.0 | runtime | MIT |
| [ed25519-dalek](https://github.com/dalek-cryptography/curve25519-dalek/tree/main/ed25519-dalek) | 2.2.0 | runtime | BSD-3-Clause |
| [firm_lang](https://github.com/42futures/firm) | 0.5.0 | runtime | AGPL-3.0 |
| [hex](https://github.com/KokaKiwi/rust-hex) | 0.4.3 | runtime | MIT OR Apache-2.0 |
| [image](https://github.com/image-rs/image) | 0.25.10 | runtime | MIT OR Apache-2.0 |
| [jsonwebtoken](https://github.com/Keats/jsonwebtoken) | 9.3.1 | runtime | MIT |
| [libc](https://github.com/rust-lang/libc) | 0.2.186 | runtime | MIT OR Apache-2.0 |
| [minijinja](https://github.com/mitsuhiko/minijinja) | 2.19.0 | runtime | Apache-2.0 |
| [object_store](https://github.com/apache/arrow-rs-object-store) | 0.14.1 | runtime | MIT/Apache-2.0 |
| [rand](https://github.com/rust-random/rand) | 0.8.6 | runtime | MIT OR Apache-2.0 |
| [regex](https://github.com/rust-lang/regex) | 1.12.3 | runtime | MIT OR Apache-2.0 |
| [resvg](https://github.com/RazrFalcon/resvg) | 0.44.0 | runtime | MPL-2.0 |
| [rustix](https://github.com/bytecodealliance/rustix) | 1.1.7 | cleanup | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| [semver](https://github.com/dtolnay/semver) | 1.0.28 | runtime | MIT OR Apache-2.0 |
| [serde](https://github.com/serde-rs/serde) | 1.0.228 | runtime | MIT OR Apache-2.0 |
| [serde_json](https://github.com/serde-rs/json) | 1.0.149 | runtime | MIT OR Apache-2.0 |
| [sha2](https://github.com/RustCrypto/hashes) | 0.10.9 | runtime | MIT OR Apache-2.0 |
| [tempfile](https://github.com/Stebalien/tempfile) | 3.27.0 | test | MIT OR Apache-2.0 |
| [tokio](https://github.com/tokio-rs/tokio) | 1.53.1 | runtime | MIT |
| [toml](https://github.com/toml-rs/toml) | 0.8.23 | runtime | MIT OR Apache-2.0 |
| [toml_edit](https://github.com/toml-rs/toml) | 0.22.27 | runtime | MIT OR Apache-2.0 |
| [ttf-parser](https://github.com/harfbuzz/ttf-parser) | 0.25.1 | runtime | MIT OR Apache-2.0 |
| [unicase](https://github.com/seanmonstar/unicase) | 2.10.0 | cleanup | MIT OR Apache-2.0 |
| [uuid](https://github.com/uuid-rs/uuid) | 1.23.3 | runtime | Apache-2.0 OR MIT |
| [walkdir](https://github.com/BurntSushi/walkdir) | 2.5.0 | runtime | Unlicense/MIT |

## CI test tooling

| Dependency | Version | Scope | License |
|---|---|---|---|
| [PyYAML](https://github.com/yaml/pyyaml/tree/6.0.3) | 6.0.3 | Pipeline-flow tests; checksum-verified source distribution | MIT |
