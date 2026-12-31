#!/bin/sh
# make -C hw ram_asic: the test of `make ram` on the memory bodies of the open ASIC flow (the SRAMs as
# models of cells_sim.v), one build for each way a memory is made there.
# Usage, from hw/: ram_asic.sh <verilator and its flags> -- <sources>
# A shape is <depth of h> <depth of c> <width of c> [<define>]. h: two 512-word macros, flip-flops.
# c: two banks of 64-word macros (rx_search's ring is the 81 x 44), a 512-word macro, the five
# mixes of 64-word macros, flip-flops by RAM_MID_FLOPS. The
# 9-bit address of h at depth 513 is the one width warning let through. Every build is made anew, whatever
# is in its directory (--no-skip-identical, make -B): a restored file may have an old time.
set -eu
verilator=
while [ "$1" != -- ]; do verilator="$verilator $1"; shift; done
shift
mkdir -p obj_dir/ram_asic
one() {
    d=obj_dir/ram_asic/$1_$2_$3${4:+_mid}; h=$1; c=$2; w=$3; def=${4:-}; shift 3; [ -z "$def" ] || shift
    # shellcheck disable=SC2086
    $verilator --no-skip-identical -MAKEFLAGS -B -Wno-WIDTHEXPAND $def -GHD="$h" -GCD="$c" -GCW="$w" -CFLAGS "-DC_DEPTH=$c -DC_WIDTH=$w" \
        --Mdir "$d" --top-module ram_bank $src tb/tb_ram.cpp -o sim_ram > "$d.log" 2>&1 || { cat "$d.log"; return 1; }
    r=0; out=$("$d/sim_ram" 2>&1) || r=1
    echo "h $h, c $c x $w $def: $out"; return $r
}
src="$*"; pids=
while read -r h c w def; do
    # shellcheck disable=SC2086
    one "$h" "$c" "$w" $def & pids="$pids $!"
done <<'SHAPES'
512 72 64
512 81 44
512 128 54
512 81 44 +define+RAM_MID_FLOPS
513 72 26
512 64 22
512 64 26
512 64 44
512 64 54
512 64 64
512 72 26 +define+RAM_MID_FLOPS
SHAPES
bad=0; for p in $pids; do wait "$p" || bad=1; done
exit $bad
