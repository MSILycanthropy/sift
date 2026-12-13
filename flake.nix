{
  description = "A terminal diff viewer over git.";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      manifest = lib.importTOML ./Cargo.toml;
      sift =
        {
          rustPlatform,
          git,
        }:
        rustPlatform.buildRustPackage {
          pname = "sift";
          inherit (manifest.workspace.package) version;

          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./crates
            ];
          };

          cargoLock.lockFile = ./Cargo.lock;

          nativeCheckInputs = [ git ];

          meta = {
            description = "A terminal diff viewer over git";
            homepage = "https://github.com/MSILycanthropy/sift";
            license = lib.licenses.mit;
            mainProgram = "sift";
            platforms = systems;
          };
        };
    in
    {
      packages = lib.genAttrs systems (system: {
        default = nixpkgs.legacyPackages.${system}.callPackage sift { };
      });
    };
}
