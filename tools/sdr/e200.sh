#!/bin/bash
# The AntSDR E200 (AD9361, the libiio firmware it leaves the factory with) from a computer, with libiio's own
# programs. docs/r1-bringup.md says when to use which command. NOT YET RUN ON A BOARD: only against stand-ins.
#
#   e200.sh <ip> info                                  what the board says of itself
#   e200.sh <ip> setup <rate Hz> <carrier Hz> [gain]   both directions; gain: a number (dB) or slow_attack
#   e200.sh <ip> mute                                  the transmitter's LO off, full attenuation
#   e200.sh <ip> record <samples> <file.ci16>          one block, whole inside the board's memory
#   e200.sh <ip> live <rate Hz> <carrier Hz>           the receiver on samples as they come (rcap listen)
#   e200.sh <ip> send <file.ci16> <attenuation dB>     repeats the file until Ctrl-C, then mutes
#
# `send` transmits. It asks for WIRED=yes: a cable with attenuators between the boards, no antenna. On the air
# only after the channel and the power are agreed. RCAP: rcap's path (default: the release build).
set -euo pipefail
[ $# -ge 2 ] || { sed -n 2,16p "$0"; exit 2; }
uri=ip:$1; cmd=$2; shift 2
rcap=${RCAP:-$(cd "$(dirname "$0")/../.." && pwd)/target/release/rcap}
phy=ad9361-phy; rx=cf-ad9361-lpc; tx=cf-ad9361-dds-core-lpc
rxa() { iio_attr -u "$uri" -i -c $phy "$@"; }
txa() { iio_attr -u "$uri" -o -c $phy "$@"; }
whole() { case ${2:-} in ''|*[!0-9]*) echo "e200: $1 must be a whole number, not '${2:-}'" >&2; exit 2 ;; esac; }
mute() { txa voltage0 hardwaregain -89.75; txa altvoltage1 powerdown 1; }
case $cmd in
info)
    iio_info -u "$uri" | grep -iE "library|backend|context|model|serial|fw_version|iio:device" || true
    rxa voltage0 sampling_frequency; txa altvoltage0 frequency; rxa voltage0 rssi ;;
setup)
    whole rate "${1:-}"; whole carrier "${2:-}"; gain=${3:-slow_attack}
    mute
    rxa voltage0 sampling_frequency "$1"
    rxa voltage0 rf_bandwidth "$1"; txa voltage0 rf_bandwidth "$1"
    txa altvoltage0 frequency "$2"; txa altvoltage1 frequency "$2"
    case $gain in
        slow_attack|fast_attack) rxa voltage0 gain_control_mode "$gain" ;;
        *) whole gain "$gain"; rxa voltage0 gain_control_mode manual; rxa voltage0 hardwaregain "$gain" ;;
    esac ;;
mute) mute ;;
record)
    whole samples "${1:-}"; [ -n "${2:-}" ] || { echo "e200: no file" >&2; exit 2; }
    [ ! -e "$2" ] || { echo "e200: $2 exists" >&2; exit 2; }
    iio_readdev -u "$uri" -b "$1" -s "$1" $rx voltage0 voltage1 > "$2"
    got=$(($(wc -c < "$2") / 4)); [ "$got" = "$1" ] || { echo "e200: $got samples of $1" >&2; exit 1; } ;;
live)
    whole rate "${1:-}"; whole carrier "${2:-}"
    iio_readdev -u "$uri" -b 262144 $rx voltage0 voltage1 | "$rcap" listen "$1" "$2" 0 ;;
send)
    [ "${WIRED:-}" = yes ] || { echo "e200: send transmits: WIRED=yes says the boards are on a cable with attenuators" >&2; exit 2; }
    [ -s "${1:-}" ] || { echo "e200: no samples in '${1:-}'" >&2; exit 2; }
    whole attenuation "${2:-}"; [ "$2" -le 89 ] || { echo "e200: attenuation is 0 to 89 dB" >&2; exit 2; }
    n=$(($(wc -c < "$1") / 4))
    trap mute EXIT; trap 'exit 0' INT TERM
    txa altvoltage1 powerdown 0; txa voltage0 hardwaregain "-$2"
    echo "e200: $n samples, repeated, $2 dB below full power; Ctrl-C ends" >&2
    iio_writedev -u "$uri" -c -b "$n" $tx voltage0 voltage1 < "$1" ;;
*) echo "e200: no command '$cmd'" >&2; exit 2 ;;
esac
