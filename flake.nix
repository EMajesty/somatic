{
  description = "Somatic (somati.cc) — Visual development environment for DIY MIDI controllers";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };

        runtimeLibs = with pkgs; [
          alsa-lib
          libGL
          libxkbcommon
          wayland
          xorg.libX11
          xorg.libXcursor
          xorg.libXi
          xorg.libXrandr
        ];

        nativeBuildInputs = with pkgs; [
          pkg-config
          rustc
          cargo
          rustfmt
          clippy
        ];

        buildInputs = runtimeLibs;
      in
      {
        devShells.default = pkgs.mkShell {
          inherit nativeBuildInputs buildInputs;

          packages = with pkgs; [
            rust-analyzer
            kicad-small
          ];

          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
          RUST_BACKTRACE = "1";
          RUST_LOG = "somatic=info";

          shellHook = ''
            echo "Somatic dev environment ready (rustc $(rustc --version), kicad-cli $(kicad-cli --version 2>/dev/null || echo unavailable))"
          '';
        };

        packages.default = pkgs.rustPlatform.buildRustPackage {
          pname = "somatic";
          version = "0.2.0";
          src = self;
          cargoLock.lockFile = ./Cargo.lock;
          inherit nativeBuildInputs buildInputs;
          nativeCheckInputs = [ pkgs.kicad-small ];

          postFixup = pkgs.lib.optionalString pkgs.stdenv.isLinux ''
            patchelf --add-rpath "${pkgs.lib.makeLibraryPath runtimeLibs}" $out/bin/somatic
          '';

          meta = with pkgs.lib; {
            description = "Open-source visual development environment for DIY MIDI controllers";
            homepage = "https://somati.cc";
            license = with licenses; [ mit asl20 ];
            mainProgram = "somatic";
          };
        };

        formatter = pkgs.nixpkgs-fmt;
      });
}
