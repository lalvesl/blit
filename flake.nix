{
  inputs.fenix = {
    url = "github:nix-community/fenix";
    inputs.nixpkgs.follows = "nixpkgs";
  };
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { fenix, nixpkgs, ... }:
    let
      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      runtimeLibs = pkgs: with pkgs; [
        fontconfig
        libxkbcommon
        wayland
        libx11
        libxcursor
        libxi
        libxrandr
        vulkan-loader
      ];
      crossTargets = [
        "aarch64-linux-android"
        "aarch64-apple-ios"
        "aarch64-apple-darwin"
        "x86_64-pc-windows-gnu"
        "x86_64-pc-windows-msvc"
      ];
    in {
      devShells = forAllSystems (system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          hostToolchain = fenix.packages.${system}.combine [
            (fenix.packages.${system}.complete.withComponents [
              "cargo"
              "clippy"
              "rust-src"
              "rustc"
              "rustfmt"
            ])
            # the browser build, see web/build.sh
            fenix.packages.${system}.targets.wasm32-unknown-unknown.latest.rust-std
          ];
          crossToolchain = fenix.packages.${system}.combine (
            [ hostToolchain ]
            ++ map (target: fenix.packages.${system}.targets.${target}.latest.rust-std) crossTargets
          );
          shell = toolchain: pkgs.mkShell ({
            packages = [
              toolchain
              # the cli must match the wasm-bindgen crate version in Cargo.lock
              pkgs.wasm-bindgen-cli
              pkgs.binaryen
              pkgs.mononoki
              pkgs.dejavu_fonts.minimal
              pkgs.font-awesome
              pkgs.noto-fonts-color-emoji
              fenix.packages.${system}.rust-analyzer
            ] ++ pkgs.lib.optionals pkgs.stdenv.isLinux [
              pkgs.pkg-config
              pkgs.fontconfig
            ];
            BLIT_TEST_FONT = "${pkgs.mononoki}/share/fonts/opentype/mononoki-Regular.otf";
            # the fallback, icon and emoji fonts add about 11 MB to the devShell closure (emoji is 10 MB)
            # the icon font file name carries the Font Awesome major version, update it on a version bump
            BLIT_TEST_FALLBACK_FONT = "${pkgs.dejavu_fonts.minimal}/share/fonts/truetype/DejaVuSans.ttf";
            BLIT_TEST_ICON_FONT = "${pkgs.font-awesome}/share/fonts/opentype/Font Awesome 7 Free-Solid-900.otf";
            BLIT_TEST_EMOJI_FONT = "${pkgs.noto-fonts-color-emoji}/share/fonts/noto/NotoColorEmoji.ttf";
          } // pkgs.lib.optionalAttrs pkgs.stdenv.isLinux {
            VK_ADD_DRIVER_FILES = "${pkgs.mesa}/share/vulkan/icd.d";
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          });
        in {
          default = shell hostToolchain;
          cross = shell crossToolchain;
        });

      # on-demand integration tests, see rfcs/0016-nix-test-apps.md
      apps.x86_64-linux =
        let
          system = "x86_64-linux";
          pkgs = nixpkgs.legacyPackages.${system};
          # the sdk licence is accepted for these apps only, nothing else uses this instance
          androidPkgs = import nixpkgs {
            inherit system;
            config.android_sdk.accept_license = true;
            config.allowUnfree = true;
          };
          fenixPkgs = fenix.packages.${system};
          hostToolchain = fenixPkgs.combine [
            (fenixPkgs.complete.withComponents [ "cargo" "clippy" "rust-src" "rustc" "rustfmt" ])
            fenixPkgs.targets.wasm32-unknown-unknown.latest.rust-std
          ];
        in import ./nix/apps.nix {
          inherit pkgs androidPkgs hostToolchain;
          androidToolchain = fenixPkgs.combine [
            hostToolchain
            fenixPkgs.targets.aarch64-linux-android.latest.rust-std
            fenixPkgs.targets.x86_64-linux-android.latest.rust-std
          ];
          runtimeLibs = runtimeLibs pkgs;
        };
    };
}
