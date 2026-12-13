# Sift

A terminal diff viewer over git: side-by-side or unified, with syntax
highlighting, intraline emphasis, and a file tree.

## Install

### NixOS

To try it without installing anything:

```bash
nix run github:MSILycanthropy/sift
```

To keep it, add the flake to your inputs and the package to your config:

```nix
inputs.sift.url = "github:MSILycanthropy/sift";

environment.systemPackages = [
  inputs.sift.packages.${pkgs.stdenv.hostPlatform.system}.default
];
```

### Arch

There's a PKGBUILD that builds from `main`. Grab it into an empty directory
and build it:

```bash
curl -LO https://raw.githubusercontent.com/MSILycanthropy/sift/main/packaging/arch/PKGBUILD
makepkg -si
```

### From source

You'll need Rust stable (edition 2024) and git.

```bash
cargo install --locked --git https://github.com/MSILycanthropy/sift sift
```
