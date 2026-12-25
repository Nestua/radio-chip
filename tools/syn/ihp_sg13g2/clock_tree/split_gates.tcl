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
