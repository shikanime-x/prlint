{
  inputs = {
    devenv = {
      url = "github:cachix/devenv";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    devlib = {
      url = "github:shikanime-labs/devlib";
      inputs = {
        devenv.follows = "devenv";
        flake-parts.follows = "flake-parts";
        git-hooks.follows = "git-hooks";
        nixpkgs.follows = "nixpkgs";
        treefmt-nix.follows = "treefmt-nix";
      };
    };

    mk-shell-bin = {
      url = "github:rrbutani/nix-mk-shell-bin";
    };

    nix2container = {
      url = "github:nlewo/nix2container";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    flake-parts = {
      url = "github:hercules-ci/flake-parts";
      inputs.nixpkgs-lib.follows = "nixpkgs";
    };

    git-hooks = {
      url = "github:cachix/git-hooks.nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    nixpkgs.url = "github:nixos/nixpkgs/nixpkgs-unstable";

    treefmt-nix = {
      url = "github:numtide/treefmt-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  nixConfig = {
    extra-substituters = [
      "https://cachix.cachix.org"
      "https://devenv.cachix.org"
      "https://shikanime.cachix.org"
      "https://shikanime-labs.cachix.org"
      "https://shikanime-studio.cachix.org"
      "https://nix-community.cachix.org"
    ];
    extra-trusted-public-keys = [
      "cachix.cachix.org-1:eWNHQldwUO7G2VkjpnjDbWwy4KQ/HNxht7H4SSoMckM="
      "devenv.cachix.org-1:w1cLUi8dv3hnoSPGAuibQv+f9TZLr6cv/Hm9XgU50cw="
      "shikanime.cachix.org-1:OrpjVTH6RzYf2R97IqcTWdLRejF6+XbpFNNZJxKG8Ts="
      "shikanime-labs.cachix.org-1:ZaVsINKHNJYGzOvNLqwQn3siqkGiFmHyZB5ywqUqpcU="
      "shikanime-studio.cachix.org-1:KxV6aDFU81wzoR9u6pF1uq0dQbUuKbodOSP8/EJHXO0="
      "nix-community.cachix.org-1:mB9FSh9qf2dCimDSUo8Zy7bkq5CX+/rkCWyvRCYg3Fs="
    ];
  };

  outputs =
    inputs@{
      devenv,
      devlib,
      flake-parts,
      git-hooks,
      treefmt-nix,
      ...
    }:
    flake-parts.lib.mkFlake { inherit inputs; } {
      imports = [
        devenv.flakeModule
        devlib.flakeModule
        git-hooks.flakeModule
        treefmt-nix.flakeModule
      ];
      perSystem = { config, pkgs, ... }: {
        devenv.shells.default = {
          devenv.root = builtins.getEnv "PWD";
          imports = [
            devlib.devenvModules.git
            devlib.devenvModules.nix
            devlib.devenvModules.rust
            devlib.devenvModules.shell
          ];
          git-hooks.hooks.clippy =
            let
              toolchain = config.devenv.shells.default.languages.rust.toolchainPackage;
              vendored = pkgs.rustPlatform.importCargoLock { lockFile = ./Cargo.lock; };
              cargoConfig = pkgs.writeText "config.toml" ''
                [source.crates-io]
                replace-with = "vendored-sources"

                [source.vendored-sources]
                directory = "${vendored}"
              '';
            in
            {
              settings.offline = true;
              package = pkgs.writeShellScriptBin "cargo-clippy" ''
                export PATH="${toolchain}/bin:$PATH"
                export CARGO_HOME="$(mktemp -d)"
                ln -s ${cargoConfig} "$CARGO_HOME/config.toml"
                exec ${toolchain}/bin/cargo-clippy "$@"
              '';
            };
        };
      };
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
    };
}
