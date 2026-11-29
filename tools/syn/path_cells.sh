#!/bin/bash
# Runs on the build server after blk_paths.sh / probe_run.sh paths wrote the report.
# The first (worst) path of a kept run's final report: cells by type, rebuffer count, instance prefixes.
# usage: path_cells.sh <run>
f=/data/radio-chip/asic-$1/paths_6_final.out
[ -f "$f" ] || f=/data/radio-chip/asic-$1-keep/paths_6_final.out
awk '/^Startpoint/{n++} n==1' "$f" > /tmp/p1_$1.txt
grep -E "^(Startpoint|Endpoint)" /tmp/p1_$1.txt
echo "-- cell types on the path"
grep -oE "\(sg13g2_[a-z0-9_]+\)" /tmp/p1_$1.txt | sort | uniq -c | sort -rn | head -14
echo "-- rebuffer / split / clone cells: $(grep -cE 'rebuffer|split|clone' /tmp/p1_$1.txt)"
echo "-- instance prefixes (hierarchy up to the cell)"
grep -E "^ +[0-9.-]+ +[0-9.-]+ [v^] " /tmp/p1_$1.txt | awk '{print $4}' | sed -E 's#/[A-Z0-9_]+$##; s#[._][^._/]*$##' | sort | uniq -c | sort -rn | head -12
echo "-- path, pin by pin (delay, time, pin)"
grep -E "^ +[0-9.-]+ +[0-9.-]+ [v^] " /tmp/p1_$1.txt | awk '{printf "%s %s %s %s\n",$1,$2,$4,$5}' | head -80
