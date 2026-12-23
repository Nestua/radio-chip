#!/bin/bash
# e200.sh against stand-ins for libiio's programs: what it would run, and what it refuses. No radio, no network.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); t=$(mktemp -d); trap 'rm -r "$t"' EXIT; mkdir "$t/bin"
for p in iio_attr iio_info; do printf '#!/bin/bash\necho "%s $*" >> "$LOG"\n' $p > "$t/bin/$p"; done
printf '#!/bin/bash\necho "iio_readdev $*" >> "$LOG"\nhead -c "${GIVE:-400}" /dev/zero\n' > "$t/bin/iio_readdev"
printf '#!/bin/bash\necho "iio_writedev $*" >> "$LOG"\ncat > /dev/null\n' > "$t/bin/iio_writedev"
printf '#!/bin/bash\necho "rcap $* $(wc -c | tr -d " ")" >> "$LOG"\n' > "$t/bin/rcap"
chmod +x "$t"/bin/*; export PATH="$t/bin:$PATH" LOG="$t/log" RCAP="$t/bin/rcap"
bad=0; n=0
runs() { : > "$LOG"; if ! "$here/e200.sh" 10.0.0.1 "$@" > /dev/null 2>&1; then echo "FAIL: $* refused"; bad=1; fi; n=$((n+1)); }
refuses() { : > "$LOG"; if "$here/e200.sh" 10.0.0.1 "$@" > /dev/null 2>&1; then echo "FAIL: $* accepted"; bad=1; fi
            if [ -s "$LOG" ]; then echo "FAIL: $* touched the board"; bad=1; fi; n=$((n+1)); }
says() { grep -qxF -- "$1" "$LOG" || { echo "FAIL: not run: $1"; cat "$LOG"; bad=1; }; n=$((n+1)); }
u="-u ip:10.0.0.1"
runs setup 20000000 5180000000 40
says "iio_attr $u -i -c ad9361-phy voltage0 sampling_frequency 20000000"
says "iio_attr $u -o -c ad9361-phy altvoltage0 frequency 5180000000"
says "iio_attr $u -o -c ad9361-phy altvoltage1 frequency 5180000000"
says "iio_attr $u -i -c ad9361-phy voltage0 hardwaregain 40"
head -1 "$LOG" | grep -q "hardwaregain -89.75" || { echo "FAIL: setup does not mute first"; bad=1; }
runs setup 10000000 2437000000; says "iio_attr $u -i -c ad9361-phy voltage0 gain_control_mode slow_attack"
refuses setup 20e6 5180000000; refuses setup 20000000
runs record 100 "$t/a.ci16"; says "iio_readdev $u -b 100 -s 100 cf-ad9361-lpc voltage0 voltage1"
refuses record 100 "$t/a.ci16"
if GIVE=396 "$here/e200.sh" 10.0.0.1 record 100 "$t/b.ci16" 2> /dev/null; then echo "FAIL: a short block accepted"; bad=1; fi
runs live 10000000 5180000000; says "rcap listen 10000000 5180000000 0 400"
refuses send "$t/a.ci16" 30
export WIRED=yes
runs send "$t/a.ci16" 30; says "iio_writedev $u -c -b 100 cf-ad9361-dds-core-lpc voltage0 voltage1"
says "iio_attr $u -o -c ad9361-phy voltage0 hardwaregain -30"
tail -1 "$LOG" | grep -q "altvoltage1 powerdown 1" || { echo "FAIL: send does not mute at its end"; bad=1; }
refuses send "$t/none" 30; refuses send "$t/a.ci16" -5; refuses send "$t/a.ci16" 90; refuses dance
[ $bad = 0 ] && echo "e200.sh: $n checks pass"; exit $bad
