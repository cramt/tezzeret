{
  description = "tezzeret: COSMIC-style tiling for the river compositor";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    crane.url = "github:ipetkov/crane";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = {
    self,
    nixpkgs,
    crane,
    flake-utils,
  }:
    flake-utils.lib.eachSystem ["x86_64-linux" "aarch64-linux"] (system: let
      pkgs = nixpkgs.legacyPackages.${system};
      craneLib = crane.mkLib pkgs;
      src = pkgs.lib.fileset.toSource {
        root = ./.;
        fileset = pkgs.lib.fileset.unions [
          (craneLib.fileset.commonCargoSources ./.)
          ./crates/tezzeret/protocol
          # The tests check themselves against it.
          ./docs/cosmic-tiling-rules.md
        ];
      };
      commonArgs = {
        inherit src;
        pname = "tezzeret";
        version = "0.1.0";
        strictDeps = true;
      };
      cargoArtifacts = craneLib.buildDepsOnly commonArgs;
      tezzeret = craneLib.buildPackage (commonArgs
        // {
          inherit cargoArtifacts;
          meta.mainProgram = "tezzeret";
        });
      poke = craneLib.buildPackage (commonArgs
        // {
          inherit cargoArtifacts;
          pname = "poke";
          cargoExtraArgs = "--locked --example poke";
          doCheck = false;
          installPhaseCommand = "install -D target/release/examples/poke $out/bin/poke";
        });
    in {
      packages = {
        default = tezzeret;
        inherit tezzeret;
      };

      checks = {
        inherit tezzeret;
        clippy = craneLib.cargoClippy (commonArgs
          // {
            inherit cargoArtifacts;
            cargoClippyExtraArgs = "--all-targets -- --deny warnings";
          });
        fmt = craneLib.cargoFmt {inherit src;};
        e2e =
          pkgs.runCommand "tezzeret-e2e" {
            nativeBuildInputs = with pkgs; [river foot grim];
            FONTCONFIG_FILE = pkgs.makeFontsConf {fontDirectories = [pkgs.dejavu_fonts];};
            TEZZERET_BIN = "${tezzeret}/bin/tezzeret";
            POKE_BIN = "${poke}/bin/poke";
          } ''
            export HOME=$TMPDIR
            mkdir dev && cp ${./dev/e2e.sh} dev/e2e.sh
            bash dev/e2e.sh $out
          '';
      };

      devShells.default = craneLib.devShell {
        packages = with pkgs; [rust-analyzer river foot grim];
      };
    });
}
