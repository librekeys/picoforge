## Prerequisites

Before building, ensure you have the following requirements installed:

- **[Rust](https://www.rust-lang.org/)** - Rust 1.98 or newer; rustup installs the version in `rust-toolchain.toml`
- **PC/SC Middleware**:
  - Linux: `pcscd` (usually pre-installed)
  - macOS: Built-in
  - Windows: Built-in

## Building from Source

### 1. Build the Application

#### Development Build

```bash
cargo run
```

#### Production Build

```bash
cargo build --release
```

The compiled binary will be available in `target/release/picoforge` (Linux/macOS) or `target/release/picoforge.exe` (Windows).

## Building and Development with Nix

[Nix](https://nixos.org/) provides developers with a complete and consistent development environment.

You can use Nix to build and develop picoforge painlessly.

### 1. Install Nix

Follow the [Installation Guide](https://nixos.org/download/#download-nix) and [NixOS Wiki](https://wiki.nixos.org/wiki/Flakes#Setup) to install Nix and enable Flakes.

### 2. Build & Run

#### a. with Flakes

You can build and run PicoForge with a single command:

```bash
nix run github:librekeys/picoforge
```

Or simply build it and link to the current directory:

```bash
nix build github:librekeys/picoforge
```

> [!TIP]
> You can use our binary cache to save build time by allowing Nix to set extra-substitutes.

#### b. without Flakes

Download the package definition:

```bash
curl -LO https://raw.githubusercontent.com/librekeys/picoforge/main/package.nix
```

Run the following command in the directory containing `package.nix`:

```bash
nix-build -E 'with import <nixpkgs> {}; callPackage ./package.nix { }'
```

The compiled binary will be available at: `result/bin/picoforge`

### 3. Develop

You can enter a developement environement with all the required dependencies.

#### a. with Flakes

```bash
nix develop github:librekeys/picoforge
```

#### b. without Flakes

You can use the `shell.nix` file that is at the root of the repository by running:

```bash
nix-shell
```

Then you can build from source and run the application with:

```bash
cargo run
```

## macOS release package

Use rustup so local builds and CI select `rust-toolchain.toml`. Apple's command
line developer tools provide the SDK and linker. Build and package natively:

```sh
cargo build --locked --release --target aarch64-apple-darwin
.github/scripts/package_macos.sh aarch64-apple-darwin
```

On an Intel Mac, use `x86_64-apple-darwin` for both commands. The script creates
an ad-hoc signed app, derives its version from Cargo and its minimum macOS
version from the executable, then builds a DMG under the target's release
folder. It verifies the installed copy's signature, launches that copy from
a temporary working directory, and checks the laid-out page content width.
Running the launch check requires a graphical macOS session and a Metal device.
On CI runners without Metal, packaging still verifies the extracted bundle and
explicitly reports the GUI check as skipped.

Ad-hoc signing verifies bundle integrity. Developer ID signing and Apple
notarization require an Apple Developer Program account and are not configured
for these releases.
