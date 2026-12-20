{ pkgs }:
let
  src = ../numerics/worker.f90;
  flags = "-static -O2 -std=f2018 -fno-fast-math -ffp-contract=off -fcheck=bounds -L${pkgs.glibc.static}/lib";
in
pkgs.runCommand "prio-numerics" {
  nativeBuildInputs = [ pkgs.gfortran ];
  dontStrip = true;
} ''
  mkdir -p "$out/bin"
  gfortran ${flags} ${src} -o "$out/bin/prio-numerics"
  {
    gfortran --version
    gfortran -dumpmachine
    echo '${flags}'
    echo 'runtime: static'
    sha256sum ${src} "$out/bin/prio-numerics"
  } > "$out/build-record"
''
