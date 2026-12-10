# on-demand integration tests, see rfcs/0016-nix-test-apps.md
{
  pkgs,
  androidPkgs,
  hostToolchain,
  androidToolchain,
  runtimeLibs,
}:
let
  inherit (pkgs) lib;
  script =
    {
      name,
      files,
      inputs ? [ ],
      toolchain ? hostToolchain,
      extra ? "",
    }:
    pkgs.writeShellApplication {
      inherit name;
      runtimeInputs =
        [
          toolchain
          checkColors
          pkgs.coreutils
          pkgs.gawk
          pkgs.findutils
          pkgs.gnugrep
          pkgs.gnused
          pkgs.git
          pkgs.procps
          pkgs.jq
          pkgs.gcc
          pkgs.pkg-config
        ]
        ++ inputs;
      text = ''
        APP_NAME="${name}"
        export BLIT_TEST_FONT="${pkgs.mononoki}/share/fonts/opentype/mononoki-Regular.otf"
        export BLIT_TEST_FALLBACK_FONT="${pkgs.dejavu_fonts.minimal}/share/fonts/truetype/DejaVuSans.ttf"
        export BLIT_TEST_ICON_FONT="${pkgs.font-awesome}/share/fonts/opentype/Font Awesome 7 Free-Solid-900.otf"
        export BLIT_TEST_EMOJI_FONT="${pkgs.noto-fonts-color-emoji}/share/fonts/noto/NotoColorEmoji.ttf"
        export PKG_CONFIG_PATH="${lib.makeSearchPathOutput "dev" "lib/pkgconfig" (with pkgs; [ fontconfig freetype expat zlib bzip2 libpng brotli ])}"
        export LD_LIBRARY_PATH="${lib.makeLibraryPath runtimeLibs}"
        export VK_ADD_DRIVER_FILES="${pkgs.mesa}/share/vulkan/icd.d"
        ${extra}
        ${builtins.readFile ./prelude.sh}
        ${lib.concatMapStrings builtins.readFile files}
      '';
    };
  app = program: description: {
    type = "app";
    program = lib.getExe program;
    meta.description = description;
  };
  descriptions = {
    test = "clippy, cargo test and the wasm32 clippy of blit-web";
    test-wasm = "web example in headless chromium: first frame, one click";
    test-x11 = "desktop demo under Xvfb";
    test-wayland = "desktop demo under headless sway";
    build-android = "APK of examples/android";
    test-android = "the APK in a headless emulator";
  };
  checkColors = pkgs.writeShellApplication {
    name = "check-colors";
    runtimeInputs = [ pkgs.imagemagick ];
    text = builtins.readFile ./check-colors.sh;
  };
  python = pkgs.python3.withPackages (ps: [ ps.websockets ]);

  sdk = androidPkgs.androidenv.composeAndroidPackages {
    platformVersions = [ "34" ];
    buildToolsVersions = [ "34.0.0" ];
    includeNDK = true;
    includeCmake = false;
    includeEmulator = true;
    includeSystemImages = true;
    systemImageTypes = [ "google_apis" ];
    abiVersions = [ "x86_64" ];
  };
  androidHome = "${sdk.androidsdk}/libexec/android-sdk";
  androidExtra = ''
    export ANDROID_HOME="${androidHome}"
    export ANDROID_SDK_ROOT="$ANDROID_HOME"
    ANDROID_NDK_ROOT="$(echo "$ANDROID_HOME"/ndk/*)"
    export ANDROID_NDK_ROOT ANDROID_NDK_HOME="$ANDROID_NDK_ROOT"
    cmdline_tools="$(echo "$ANDROID_HOME"/cmdline-tools/*/bin)"
    export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$cmdline_tools:$PATH"
  '';

  tests = {
    test = script {
      name = "test";
      files = [ ./test.sh ];
      toolchain = hostToolchain;
    };
    test-wasm = script {
      name = "test-wasm";
      files = [ ./test-wasm.sh ];
      inputs = [
        pkgs.wasm-bindgen-cli
        pkgs.binaryen
        pkgs.chromium
        pkgs.gzip
        python
      ];
    };
    test-x11 = script {
      name = "test-x11";
      files = [ ./test-x11.sh ];
      inputs = [
        pkgs.xvfb
        pkgs.xwininfo
        pkgs.imagemagick
      ];
    };
    test-wayland = script {
      name = "test-wayland";
      files = [ ./test-wayland.sh ];
      inputs = [
        pkgs.sway
        pkgs.grim
        pkgs.imagemagick
      ];
    };
    build-android = script {
      name = "build-android";
      files = [ ./build-android.sh ];
      toolchain = androidToolchain;
      inputs = [
        pkgs.cargo-apk
        pkgs.jdk17_headless
      ];
      extra = androidExtra;
    };
    test-android = script {
      name = "test-android";
      files = [ ./build-android.sh ./test-android.sh ];
      toolchain = androidToolchain;
      inputs = [
        pkgs.cargo-apk
        pkgs.jdk17_headless
        pkgs.imagemagick
      ];
      extra = androidExtra;
    };
  };
in
lib.mapAttrs (name: program: app program descriptions.${name}) tests
