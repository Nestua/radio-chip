# Clones each clock gate that drives more than $::env(CTS_SPLIT_GATES) flip-flops, one clone per group of
# neighbours (recursive bisection of the placed flip-flops along the longer side), before the
# clock tree step (PRE_CTS_TCL). The clones share the original's CLK and GATE nets: the logic is unchanged.
# $::env(CTS_SPLIT_FOR), "<gate> <n> ...": groups of at most n for these gates (the name as it is, or with * and ?):
# a net whose few ends lie all over the chip needs small groups, each else pulls a tree of its own across it.
proc sg_bisect {pts max} {
  if {[llength $pts] <= $max} { return [list $pts] }
  set xs [lsort -integer [lmap p $pts {lindex $p 0}]]
  set ys [lsort -integer [lmap p $pts {lindex $p 1}]]
  set k [expr {[lindex $xs end]-[lindex $xs 0] >= [lindex $ys end]-[lindex $ys 0] ? 0 : 1}]
  set s [lsort -integer -index $k $pts]
  set h [expr {[llength $s]/2}]
  return [concat [sg_bisect [lrange $s 0 [expr {$h-1}]] $max] [sg_bisect [lrange $s $h end] $max]]
}
proc split_gates {max} {
  set block [ord::get_db_block]
  set gates {}
  foreach i [$block getInsts] { if {[string match "sg13g2_*lgcp_*" [[$i getMaster] getName]]} { lappend gates $i } }
  set cut 0; set new 0; set moved 0
  set for {}; if {[info exists ::env(CTS_SPLIT_FOR)]} { set for $::env(CTS_SPLIT_FOR) }
  if {[llength $for] % 2} { error "CTS_SPLIT_FOR: not pairs of a gate and a number: $for" }
  foreach {pat k} $for { if {![string is integer -strict $k] || $k < 1} { error "CTS_SPLIT_FOR: $pat: not a group size: $k" } }
  foreach g $gates {
    set net [[$g findITerm GCLK] getNet]
    if {$net eq "NULL"} { continue }
    set pts {}; set n 0; set skip 0
    foreach t [$net getITerms] {
      if {[$t isOutputSignal]} { continue }
      set b [[$t getInst] getBBox]
      lappend pts [list [$b xMin] [$b yMin] $n]; set term($n) $t; incr n
    }
    set m $max
    foreach {pat k} $for {
      if {$pat eq [$g getName] || [string match $pat [$g getName]]} { set m $k; set hit($pat) 1; puts "SPLIT [$g getName]: $n sinks, groups of $k" }
    }
    if {$n <= $m} { continue }
    incr cut
    set first 1
    foreach grp [sg_bisect $pts $m] {
      set sx 0; set sy 0; set c [llength $grp]
      foreach p $grp { incr sx [lindex $p 0]; incr sy [lindex $p 1] }
      set x [expr {$sx/$c}]; set y [expr {$sy/$c}]
      if {$first} { $g setLocation $x $y; set first 0; continue }
      set nm "cgsplit_$new"; incr new
      set ci [odb::dbInst_create $block [$g getMaster] $nm]
      $ci setLocation $x $y; $ci setPlacementStatus PLACED
      foreach pin {CLK GATE} { [$ci findITerm $pin] connect [[$g findITerm $pin] getNet] }
      foreach pt [[$g getMaster] getMTerms] {
        set pn [$pt getName]
        if {[$pt getSigType] in {POWER GROUND}} { set o [[$g findITerm $pn] getNet]; if {$o ne "NULL"} { [$ci findITerm $pn] connect $o } }
      }
      set nn [odb::dbNet_create $block "${nm}_gclk"]; $nn setSigType CLOCK
      [$ci findITerm GCLK] connect $nn
      foreach p $grp { set t $term([lindex $p 2]); $t disconnect; $t connect $nn; incr moved }
    }
  }
  foreach {pat k} $for { if {![info exists hit($pat)]} { puts "SPLIT no gate $pat in this netlist" } }
  puts "SPLIT max $max: $cut gates of [llength $gates] split, $new clones, $moved pins moved"
}
if {[info exists ::env(CTS_SPLIT_GATES)] && $::env(CTS_SPLIT_GATES) ne ""} { split_gates $::env(CTS_SPLIT_GATES) }

# With $::env(CTS_JOIN_SINGLE) um: after the clock tree step, takes out each buffer in front of the clock gates that
# drives nothing but another buffer, where the joined wire stays under that length (corner to corner of the two
# cells). The step puts them in to even out its levels; they switch every cycle. The flow has no hook between the
# step and the placement of its cells, so the command is wrapped.
proc join_single {um clock} {
  set block [ord::get_db_block]; set far [expr {$um * [$block getDbUnitsPerMicron]}]
  set nets [list [$block findNet $clock]]; set bufs {}
  while {[llength $nets]} {
    set net [lindex $nets 0]; set nets [lrange $nets 1 end]
    foreach t [$net getITerms] {
      set i [$t getInst]
      if {[$t isOutputSignal] || ![string match "sg13g2_buf_*" [[$i getMaster] getName]]} { continue }
      set o [[$i findITerm X] getNet]
      if {$o ne "NULL"} { lappend bufs $i; lappend nets $o }
    }
  }
  set out 0
  foreach i $bufs {
    set in [[$i findITerm A] getNet]; set o [[$i findITerm X] getNet]; set l {}
    foreach t [$o getITerms] { if {![$t isOutputSignal]} { lappend l $t } }
    if {[llength $l] != 1} { continue }
    set next [[lindex $l 0] getInst]; set d [$in getFirstOutput]
    if {$d eq "NULL" || ![string match "sg13g2_buf_*" [[$next getMaster] getName]]} { continue }
    set a [[$d getInst] getBBox]; set b [$next getBBox]
    if {abs([$a xMin]-[$b xMin]) + abs([$a yMin]-[$b yMin]) > $far} { continue }
    [lindex $l 0] disconnect; [lindex $l 0] connect $in
    odb::dbInst_destroy $i; odb::dbNet_destroy $o; incr out
  }
  puts "JOIN $um um: [llength $bufs] buffers in front of the gates, $out with one buffer behind taken out"
}
if {[info exists ::env(CTS_JOIN_SINGLE)] && $::env(CTS_JOIN_SINGLE) ne ""} {
  rename clock_tree_synthesis cts_step
  proc clock_tree_synthesis {args} { cts_step {*}$args; join_single $::env(CTS_JOIN_SINGLE) clk }
}

# $::env(CTS_HOLD_EXTRA), "<pin> <ns> ...": more hold margin at these clock pins than HOLD_SLACK_MARGIN gives, for a
# hardened block whose clock is late inside: its inputs must hold longest, and most of the margin the repair
# leaves after the global route is gone in the finished layout. It stays in the run's SDC, so the flow's own hold
# figures (6_finish.rpt, paths_summary.txt, blk_paths.sh) are that much too low there; corner.sh takes it off.
if {[info exists ::env(CTS_HOLD_EXTRA)]} {
  foreach {pin ns} $::env(CTS_HOLD_EXTRA) {
    set p [get_pins -quiet $pin]
    if {![llength $p]} { puts "HOLD no pin $pin in this netlist"; continue }
    set_clock_uncertainty -hold $ns $p; puts "HOLD $ns ns more at $pin"
  }
}
