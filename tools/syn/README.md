# The silicon probe: how to get an answer fast

The scripts here take G3-passed blocks through the open ASIC flow (OpenROAD-flow-scripts, IHP
SG13G2, 160 MHz) for timing and area. The evidence is in `docs/gates/silicon_probe.md`; this
file is the working practice, learnt from the runs of 2026-11-25 to 30. A day was lost more
than once to runs that were larger, slower or later-read than the question needed.

## The rule: the smallest run that answers the question

| Question | Run | Time |
|---|---|---|
| Does this path close after my change? | The block alone (`ihp_sg13g2/blocks.sh`, `front_blocks.sh`, `front_mem_blocks.sh` with `ONLY=`) | 20 to 60 min; 1 h 30 with macros |
| Does the block still close with its neighbours? | The whole (`rx_front`, `rx_handoff_data`, `rx_all`), once, as the last check | 2 to 5 h |
| Would another setting of the flow or of the constraints help? | Re-time a kept final database with the changed SDC | 1 to 2 min |

1. **A path inside one block is fixed and checked on that block alone.** The whole is run
   to confirm, not to find out. A path that fails in the whole and not in the block alone
   is still fixed in the block: aim for a margin alone of 0.5 ns or more, because the same
   path is 0.2 to 1.2 ns slower in the whole (entries of 2026-11-30).
2. **Threads follow the count of runs.** The server has 32. Detailed routing is most of a
   large run's time and uses every thread it is given. One or two runs: `PROBE_CORES=16`.
   Three or four: 8. The front took 2 h 50 min in two runs of sixteen threads, 3 h 50 min
   in two runs of eight and 5 h in seven runs of six; the whole receiver took 9 h 50 min
   with 8, beside at most two front runs of eight.
3. **Read a run early and stop it.** `probe_run.sh status` prints the worst slack after
   placement, after the clock tree (about 40 min into a front run) and after global
   routing. They are estimates and decide nothing by themselves, but they rank variants and
   have named the failing place every time. After the clock tree, `probe_run.sh paths <run>
   cts` names the endpoints. A variant clearly worse than its siblings is stopped
   (`probe_run.sh stop`), not waited for. Of the three estimates the one after the clock
   tree has been nearest the final slack (within 0.3 ns in the front's runs); the one
   after global routing is 0 to 0.9 ns below it (0 to 0.24 in `co25`, `co27` and `co28`).
4. **Several seeds at once, never one after another.** One seed says little here: the
   front's final slack moved by 0.5 ns between seeds and trees with the same logic. Start
   the seeds together (`GPL_RANDOM_SEED=2` and so on as arguments of `probe_run.sh start`).
5. **While runs are in flight, the next piece of work goes on.** Journal drafts, the next
   block's change and its gates do not wait for the server.

## What a result is worth

- "Closes" is written of the runs that were made: their seeds, the typical corner, no
  sign-off. A margin under 0.2 ns in the whole has not held from one seed to the next.
- The corner: the probe on IHP 130 nm closes at the typical corner (1.2 V, 25 °C) and
  no other; the slow and fast corners are read, with `ihp_sg13g2/corner.sh`, not closed.
  Sign-off at real corners belongs to the product's node (the founder, 2026-12-14). At
  the slow corner the whole of 2026-12 fails by 3.1 to 3.6 ns, about 102 to 107 MHz.
- A run from a tree that is not the commit's is named as such in the journal.
- Setup and hold both: a larger `HOLD_SLACK_MARGIN` buys hold at the macros' pins with
  setup margin elsewhere. Runs with memory macros ask 0.3 ns (the founder, 2026-12-02;
  `rx_all.sh` and `front_mem_blocks.sh` set it); 0.2 failed at a macro's pins in single
  seeds. The `.mk` files are the configs as run, with 0.2.
- The ports' clock: `rx_all.sh` takes `OUT_CLOCK_LATENCY` and `IN_CLOCK_LATENCY` (ns), the
  clock that whatever is beyond the outputs and the inputs has. Both are 2.0 unless given
  (the founder, 2026-12-05; every run of the whole started since 2026-12-03 12:52 UTC was
  given 2.0 to both), and an empty value asks for the port's ideal edge. To repeat an
  earlier run give `IN_CLOCK_LATENCY=` (empty), and for `w1` to `w3` also
  `OUT_CLOCK_LATENCY=`. With the ideal edge the tree's 2 ns is
  counted against the outputs, and the hold repair delayed the inputs read by 3.1 to
  3.8 ns. The 2.0 is an assumption about what is beyond the ports, not a measurement.
- The macros of the whole: `rx_all.sh` takes `MACROS_TCL`, `rx_all_macros_edge2.tcl`
  unless given: every macro on the top or the bottom edge of the core, pins towards
  the core, the three history macros side by side. A macro with rows on both sides
  gets nets across it (250 to 310 a run at the three history macros when they stood at
  mid height); the detailed router took the five read round the macro, two to three
  times the distance between their pins. With the default four seeds closed at +0.27 to +0.34 ns
  (`docs/gates/silicon_probe.md`, 2026-12-08). Macros that one block's register feeds
  go on one edge together: with `rx_handoff`'s history and `rx_decide`'s at opposite
  corners two seeds of four failed from `dc_block` to `det_a` (5 mm apart in the one
  read).
- `rx_decide`'s two history macros in the placement before
  (`MACROS_TCL=rx_all_macros.tcl`): `rx_all.sh` places the pair with its pins facing
  across a channel of `DECIDE_CHANNEL` µm, 240 unless given; empty is back to back, as
  `rx_all_macros.tcl` has it and every run before 2026-12-06 had. Back to back the
  block's multipliers lay on both sides of the pair in three runs and its products
  failed; across 240 they stayed together and the products closed in both seeds
  run (`docs/gates/silicon_probe.md`, 2026-12-06 and 12-07), and with the next tree a
  tenth to a fifth of them lay below the pair in four seeds and three failed
  (2026-12-08).
- The clock tree of a netlist with clock gates and hardened blocks: `rx_all.sh` takes `SHORT_TREE=1`, no
  delay buffers for the blocks' inner delay and the gates of more than 64 flip-flops
  cloned: 23 to 29 mW less on the whole for 0.12 to 0.17 ns of slack; `HARD_GAP` (um) is
  the space between the blocks, 160 where 80 left shorts (`docs/gates/silicon_probe.md`, 2026-12-24).
  With it the tree is built from `sg13g2_buf_8` (`CTS_BUF`), not the flow's `sg13g2_buf_16`:
  6 to 12 mW less again (2026-12-26).
  `hard/block.sh` does the same for the blocks: 2 to 8 mW less on the whole (2026-12-26).
- The repair's setup margin: `rx_all.sh` takes `SETUP_SLACK_MARGIN` (ns), 0.3 unless
  given, empty for the flow's zero. The flow's last setup repair works against the
  estimate after global routing, and the final report has differed from it by 0.3 ns
  down and 0.6 ns up at single endpoints. With 0.3 two seeds went from −0.03 and
  +0.07 ns to +0.25 and +0.10 ns on the same placements, for 0.02 mm² and 13 to
  26 min (2026-12-07). A path the repair cannot bring up in the estimate is not helped (seed 2's
  `det_a` `p1` → `pp3`).

## Commands (on the build server, `/data/radio-chip`)

```
tools/probe_run.sh start <run> <template> <src> [VAR=value ...]   # PROBE_CORES=16 in front
tools/probe_run.sh status [run ...]
tools/probe_run.sh paths <run> [place|cts|grt|final]
tools/probe_run.sh stop <run>
tools/probe_run.sh keep <run>                # reports, logs, final database
tools/blk_paths.sh <run> <top>               # slack by kind of path, the worst paths
ihp_sg13g2/corner.sh <run> <typ|slow|fast> [top]  # a kept run (top rx_all unless given) re-timed at one corner (cells only); BLOCK_LIBS="<dir> ..." adds the hardened blocks' pins (hard/corner_lib.sh writes the views)
ihp_sg13g2/switching/power.sh <results> <top> <stimulus> <mode>...    # power from the routed netlist's own switching
ihp_sg13g2/clock_gate/synth.sh <run> <top> <least flip-flops> <out>   # synthesis with clock gates; clock_gate/g3.sh tests it
```

The header of `probe_run.sh` has the details; the set-up of each family of runs is in
`ihp_sg13g2/` beside the script that starts it.
