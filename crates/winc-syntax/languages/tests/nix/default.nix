{ pkgs ? import <nixpkgs> {} }:
# comment
let
  name = "world ${pkgs.lib.version}";
  script = ''
    echo ''${var} ${name}
  '';
  services.nginx."a b".enable = name == "x";
in pkgs.mkShell { buildInputs = [ ./path/to ]; }
