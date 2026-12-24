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
      # What river 0.6 will be: the first with river-workspace-v1, so panels can
      # show workspaces (https://codeberg.org/river/river/pulls/1572). Drop it
      # for pkgs.river once nixpkgs has 0.6.
      river = pkgs.river.overrideAttrs {
        version = "0.6.0-dev";
        src = pkgs.fetchFromCodeberg {
          owner = "river";
          repo = "river";
          rev = "e133fed0f340c05274dda344b1fd41f22e6974f5";
          hash = "sha256-72tGrlC1T+ziDINxsfhRVnhBF7/3Apx1jevbpDT4KU8=";
        };
      };
      testTools = with pkgs; [foot grim wlr-randr];
      e2e = river:
        pkgs.runCommand "tezzeret-e2e" {
          nativeBuildInputs = [river] ++ testTools;
          FONTCONFIG_FILE = pkgs.makeFontsConf {fontDirectories = [pkgs.dejavu_fonts];};
          TEZZERET_BIN = "${tezzeret}/bin/tezzeret";
          POKE_BIN = "${examples}/bin/poke";
          PANEL_BIN = "${examples}/bin/panel";
          LOCKER_BIN = "${examples}/bin/locker";
        } ''
          export HOME=$TMPDIR
          mkdir dev && cp ${./dev/e2e.sh} dev/e2e.sh
          bash dev/e2e.sh $out
        '';
      examples = craneLib.buildPackage (commonArgs
        // {
          inherit cargoArtifacts;
          pname = "tezzeret-examples";
          cargoExtraArgs = "--locked --examples";
          doCheck = false;
          installPhaseCommand = "install -Dt $out/bin target/release/examples/{poke,panel,locker}";
        });
    in {
      packages = {
        default = tezzeret;
        inherit tezzeret river;
      };

      checks = {
        inherit tezzeret;
        clippy = craneLib.cargoClippy (commonArgs
          // {
            inherit cargoArtifacts;
            cargoClippyExtraArgs = "--all-targets -- --deny warnings";
          });
        fmt = craneLib.cargoFmt {inherit src;};
        e2e = e2e river;
        e2e-river-0_5 = e2e pkgs.river;
      };

      devShells.default = craneLib.devShell {
        packages = [pkgs.rust-analyzer river] ++ testTools;
      };
    });
}
