# Linux packaging

Run from a clean checkout on an x86-64 Linux build host with Rust, a musl C compiler for the TLS dependency, and dist 0.34.0. Configure the repository URL in Cargo.toml for the intended distribution owner before producing release installers. The current URL targets the fork.

```sh
rustup target add x86_64-unknown-linux-musl
dist plan
dist build --artifacts=all
(cd target/distrib && sha256sum -c sha256.sum)
```

This builds two static binary archives and standalone shell installers under `target/distrib`. Packaging does not publish a release. The scripts expect release assets at a versioned download URL. Inspect them before running. To install from a trusted release directory, first verify the archives against an independently authenticated checksum list. Then run the appropriate line from that directory.

```sh
sh ae-cli-installer.sh
sh ae-mcp-installer.sh
```

For a local offline smoke test without a release, unpack the verified CLI archive into an empty directory. The sample text files are included alongside the executable.

```sh
tar -xf ae-cli-x86_64-unknown-linux-musl.tar.xz
cd ae-cli-x86_64-unknown-linux-musl
./ae ask 'What is Maven?' --dir ./corpus --json
```

Use an explicit `--dir` when running outside the checkout. Executables embed browser assets. Shell installers install binaries only. Keep the project and trust-store license files with redistributed archives.

Run `scripts/test-dist.sh` from the checkout after building to check both installers, checksums, sample answers and MCP initialization with a temporary home directory. The test overrides the download URL to read the local archives.
