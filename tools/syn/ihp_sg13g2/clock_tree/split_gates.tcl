# Clones each clock gate that drives more than $::env(CTS_SPLIT_GATES) flip-flops, one clone per group of
# neighbours (recursive bisection of the placed flip-flops along the longer side), before the
# clock tree step (PRE_CTS_TCL). The clones share the original's CLK and GATE nets: the logic is unchanged.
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
  foreach g $gates {
    set net [[$g findITerm GCLK] getNet]
    if {$net eq "NULL"} { continue }
    set pts {}; set n 0; set skip 0
    foreach t [$net getITerms] {
      if {[$t isOutputSignal]} { continue }
      set b [[$t getInst] getBBox]
      lappend pts [list [$b xMin] [$b yMin] $n]; set term($n) $t; incr n
    }
    if {$n <= $max} { continue }
    incr cut
    set first 1
    foreach grp [sg_bisect $pts $max] {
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
  puts "SPLIT max $max: $cut gates of [llength $gates] split, $new clones, $moved pins moved"
}
if {[info exists ::env(CTS_SPLIT_GATES)] && $::env(CTS_SPLIT_GATES) ne ""} { split_gates $::env(CTS_SPLIT_GATES) }

# Moves the clock gates on the free clock together, one group in each square of $::env(CTS_GATHER_GATES) um, before
# the clock tree step. The tree in front of them never stops: it then ends at fewer places. The nets behind
# them, which stop, get longer. The step puts every gate where it likes, so it finds them fixed, and they are
# set free after it (the command is wrapped: the flow has no hook between it and the placement).
proc gather_gates {um clock} {
  set block [ord::get_db_block]; set g [expr {round($um * [$block getDbUnitsPerMicron])}]
  set sq [dict create]; set n 0; set d 0.0; set ::gathered {}
  foreach t [[$block findNet $clock] getITerms] {
    set i [$t getInst]
    if {![string match "sg13g2_*lgcp_*" [[$i getMaster] getName]]} { continue }
    set b [$i getBBox]; dict lappend sq "[expr {[$b xMin]/$g}] [expr {[$b yMin]/$g}]" $i; incr n
  }
  dict for {k l} $sq {
    set x 0; set y 0; set len [llength $l]
    foreach i $l { set b [$i getBBox]; incr x [$b xMin]; incr y [$b yMin] }
    set x [expr {$x/$len}]; set y [expr {$y/$len}]
    # side by side: the step takes sinks at one point for one and leaves the others without a clock
    set c [expr {int(ceil(sqrt($len/2.0)))}]; set j 0
    foreach i $l {
      set b [$i getBBox]; set m [$i getMaster]
      set d [expr {$d + abs([$b xMin]-$x) + abs([$b yMin]-$y)}]
      $i setLocation [expr {$x + ($j % $c - $c/2) * ([$m getWidth] + 960)}] [expr {$y + ($j / $c - $c) * [$m getHeight]}]
      $i setPlacementStatus FIRM; lappend ::gathered $i; incr j
    }
  }
  puts "GATHER $um um: $n gates at [dict size $sq] places, moved [format %.0f [expr {$d/$n/[$block getDbUnitsPerMicron]}]] um on average"
  rename clock_tree_synthesis clock_tree_synthesis_step
  proc clock_tree_synthesis {args} {
    clock_tree_synthesis_step {*}$args
    foreach i $::gathered { $i setPlacementStatus PLACED }
    set lost 0
    foreach i [[ord::get_db_block] getInsts] {
      if {![regexp {^sg13g2_(s?dfr|s?lgcp)} [[$i getMaster] getName]]} { continue }
      set net [[$i findITerm CLK] getNet]
      if {$net eq "NULL" || ([$net getFirstOutput] eq "NULL" && [llength [$net getBTerms]] == 0)} { incr lost }
    }
    if {$lost} { error "gather_gates: $lost gates or flip-flops without a clock after the clock tree step" }
    puts "GATHER: every gate and flip-flop has a clock"
  }
}
if {[info exists ::env(CTS_GATHER_GATES)] && $::env(CTS_GATHER_GATES) ne ""} { gather_gates $::env(CTS_GATHER_GATES) clk }
