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
    in {
      devShells = forAllSystems (system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          crossTargets = [
            "aarch64-linux-android"
            "aarch64-apple-ios"
            "aarch64-apple-darwin"
            "x86_64-pc-windows-gnu"
            "x86_64-pc-windows-msvc"
          ];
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
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (with pkgs; [
              fontconfig
              libxkbcommon
              wayland
              libx11
              libxcursor
              libxi
              libxrandr
              vulkan-loader
            ]);
          });
        in {
          default = shell hostToolchain;
          cross = shell crossToolchain;
        });
    };
}
