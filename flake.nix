{
  description = "Daisy Tracker - FastTracker-style MIDI sequencer in Rust";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, rust-overlay, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        overlays = [ (import rust-overlay) ];
        pkgs = import nixpkgs {
          inherit system overlays;
        };

        rustToolchain = pkgs.rust-bin.stable.latest.default.override {
          extensions = [ "rust-src" "rust-analyzer" ];
        };

      in {
        devShells.default = pkgs.mkShell {
          buildInputs = with pkgs; [
            # Rust toolchain
            rustToolchain
            cargo
            rustc

            # ALSA libraries (required for midir)
            alsa-lib
            pkg-config

            # Development tools
            rust-analyzer
            clippy
            rustfmt

            # MIDI testing tools
            python3
            alsa-utils  # aconnect, aplaymidi
          ];

          shellHook = ''
            echo "🦀 Daisy Tracker Development Environment"
            echo "Rust: $(rustc --version)"
            echo ""
            echo "Commands:"
            echo "  cargo run              # Run the tracker"
            echo "  cargo build --release  # Build optimized binary"
            echo "  cargo test             # Run tests"
            echo ""
          '';

          # Required for ALSA
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
            pkgs.alsa-lib
          ];
        };
      }
    );
}
