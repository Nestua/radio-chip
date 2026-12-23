#!/bin/bash
# The model's prediction for the cable link of docs/r1-bringup.md, step 5: our own test frames with
# white noise and 10 ppm between the oscillators, through the same receiver program that reads
# the board. One line per point: rate, SNR, frames sent, frames with a good FCS, loss, and the
# mean of the SNR the receiver itself reads on the frames that came.
#   tools/sdr/predict.sh <rcap> <frames> <rate Mb/s> <first SNR dB> <step dB> <points>
set -euo pipefail
[ $# = 6 ] || { echo "usage: predict.sh <rcap> <frames> <rate> <first SNR> <step> <points>" >&2; exit 2; }
for ((k = 0; k < $6; k++)); do
    snr=$(awk -v a="$4" -v s="$5" -v k="$k" 'BEGIN { printf "%.2f", a + s * k }')
    "$1" cable "$snr" "$2" "$3" 10 | "$1" listen 20000000 5180000000 | awk -v n="$2" -v r="$3" -v s="$snr" '
        /FCS good/ { good++; if ($4 != "-") { sum += $4; read++ } }
        END { printf "%2d %6.2f %6d %6d %7.4f %6s\n", r, s, n, good, 1 - good / n, read ? sprintf("%.1f", sum / read) : "-" }'
done
