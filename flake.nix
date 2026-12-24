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

      # The shell is a cargo workspace of its own, see its Cargo.toml.
      shellVendor = craneLib.vendorCargoDeps {
        cargoLock = ./shell/Cargo.lock;
        overrideVendorGitCheckout = packages: checkout:
          if pkgs.lib.any (p: p.name == "amane") packages
          then
            checkout.overrideAttrs (old: {
              patches =
                (old.patches or [])
                ++ [
                  # Copying something after the last mouse was unplugged ended
                  # the shell, which is what a KVM switch does. Not reported
                  # upstream yet (https://github.com/MystiaFin/amane); drop it
                  # once a rev we pin keeps its data device with the seat.
                  ./shell/patches/amane-keep-data-device.patch
                ];
            })
          else checkout;
      };
      shellArgs = {
        src = pkgs.lib.fileset.toSource {
          root = ./shell;
          fileset = pkgs.lib.fileset.unions [./shell/Cargo.toml ./shell/Cargo.lock ./shell/src ./shell/examples ./shell/config.example.toml];
        };
        cargoVendorDir = shellVendor;
        strictDeps = true;
        nativeBuildInputs = [pkgs.pkg-config pkgs.makeWrapper];
        buildInputs = with pkgs; [fontconfig freetype expat wayland libxkbcommon vulkan-loader libpulseaudio linux-pam];
      };
      shellArtifacts = craneLib.buildDepsOnly shellArgs;
      # Looked for at run time only.
      shellLibraries = pkgs.lib.makeLibraryPath [pkgs.vulkan-loader pkgs.wayland];
      tezzeret-shell = craneLib.buildPackage (shellArgs
        // {
          cargoArtifacts = shellArtifacts;
          # An rpath and not LD_LIBRARY_PATH, which every app it starts would get.
          postFixup = ''
            patchelf --add-rpath ${shellLibraries} $out/bin/tezzeret-shell
            wrapProgram $out/bin/tezzeret-shell --suffix PATH : ${pkgs.lib.makeBinPath (with pkgs; [bash coreutils grim slurp wl-clipboard])}
          '';
          meta.mainProgram = "tezzeret-shell";
        });
      shellExamples = craneLib.buildPackage (shellArgs
        // {
          cargoArtifacts = shellArtifacts;
          pname = "tezzeret-shell-examples";
          cargoExtraArgs = "--locked --examples";
          doCheck = false;
          installPhaseCommand = "install -Dt $out/bin target/release/examples/tray";
        });
    in {
      packages = {
        default = tezzeret;
        inherit tezzeret tezzeret-shell river;
      };

      checks = {
        inherit tezzeret;
        clippy = craneLib.cargoClippy (commonArgs
          // {
            inherit cargoArtifacts;
            cargoClippyExtraArgs = "--all-targets -- --deny warnings";
          });
        fmt = craneLib.cargoFmt {inherit src;};
        inherit tezzeret-shell;
        shell-clippy = craneLib.cargoClippy (shellArgs
          // {
            cargoArtifacts = shellArtifacts;
            cargoClippyExtraArgs = "--all-targets -- --deny warnings";
          });
        shell-fmt = craneLib.cargoFmt {inherit (shellArgs) src;};
        shell-e2e =
          pkgs.runCommand "tezzeret-shell-e2e" {
            nativeBuildInputs = [river pkgs.dbus pkgs.wl-clipboard pkgs.libnotify] ++ testTools;
            FONTCONFIG_FILE = pkgs.makeFontsConf {fontDirectories = [pkgs.dejavu_fonts pkgs.nerd-fonts.symbols-only];};
            VK_DRIVER_FILES = "${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json";
            TEZZERET_BIN = "${tezzeret}/bin/tezzeret";
            POKE_BIN = "${examples}/bin/poke";
            PANEL_BIN = "${examples}/bin/panel";
            SHELL_BIN = "${tezzeret-shell}/bin/tezzeret-shell";
            TRAY_BIN = "${shellExamples}/bin/tray";
          } ''
            export HOME=$TMPDIR
            dbus-run-session --config-file=${pkgs.dbus}/share/dbus-1/session.conf bash ${./dev/shell-e2e.sh} $out
          '';
        e2e = e2e river;
        e2e-river-0_5 = e2e pkgs.river;
      };

      devShells = {
        default = craneLib.devShell {
          packages = [pkgs.rust-analyzer river] ++ testTools;
        };
        # For shell/. Cargo gets Amane with our patches from here too.
        shell = craneLib.devShell {
          inputsFrom = [tezzeret-shell];
          packages = [pkgs.rust-analyzer river] ++ testTools;
          LD_LIBRARY_PATH = shellLibraries;
          shellHook = ''
            root=$(git rev-parse --show-toplevel)/shell
            mkdir -p $root/.cargo && ln -sfn ${shellVendor}/config.toml $root/.cargo/config.toml
          '';
        };
      };
    });
}
