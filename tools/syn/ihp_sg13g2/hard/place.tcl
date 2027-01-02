# Appended to the whole's macro placement by rx_all.sh's HARD (R0-08d, Q30): each hardened
# block in the middle of the core, side by side and centred, in the order below (HARD_PLACE=row),
# or in a column on the right edge (HARD_PLACE=column), HARD_GAP um apart, 80 by default
# (twice the SRAM rows' gap, room for the halo's cut rows and the wires between). The SRAMs
# stay on the edges (MACROS_TCL), so the blocks sit among the logic they talk to.
set hard {}
foreach i {u_data.u_n.u_sym u_data.u_n.u_track u_data.u_n.u_vit u_front} {
  set inst [$block findInst $i]
  if {$inst ne "NULL"} { lappend hard $inst }
}
set gh [expr {[info exists ::env(HARD_GAP)] && $::env(HARD_GAP) ne "" ? double($::env(HARD_GAP)) : 80.0}]
if {[info exists ::env(HARD_PLACE)] && $::env(HARD_PLACE) eq "column"} {
  # A column on the right edge, the widest block at the bottom, over the SRAM row. Three blocks
  # in a row across the middle are a wall 4.4 mm wide in a 6 mm core: in mk1 it cut the front
  # in two (rx_decide's registers over 2.5 mm, -2.38 ns after the clock tree).
  set hard [lsort -decreasing -command {apply {{a b} {
    expr {[[$a getMaster] getWidth] - [[$b getMaster] getWidth]}}}} $hard]
  set y [expr {$y0 + $e + $h + 160.0}]
  foreach inst $hard {
    set w [expr {[[$inst getMaster] getWidth] / double($dbu)}]
    set hh [expr {[[$inst getMaster] getHeight] / double($dbu)}]
    if {$y + $hh > $y1 - $e} {
      # No room over the last one (the three are 3.56 mm with gaps of 160: the whole at 70 %): beside it,
      # on the side of the core, their middles at one height. (The room is counted to the top edge, not
      # to the memories on it: with the gap of 80 in that core the last one overlaps one of them.)
      set px [expr {$px - $gh - $w}]
      pm [$inst getName] $px [expr {$py - $hh / 2.0}] R0
      continue
    }
    set px [expr {$x1 - 100.0 - $w}]
    set py [expr {$y + $hh / 2.0}]
    pm [$inst getName] $px $y R0
    set y [expr {$y + $hh + $gh}]
  }
} else {
  set wsum [expr {([llength $hard] - 1) * $gh}]
  foreach inst $hard { set wsum [expr {$wsum + [[$inst getMaster] getWidth] / double($dbu)}] }
  set x [expr {($x0 + $x1 - $wsum) / 2.0}]
  foreach inst $hard {
    set w [expr {[[$inst getMaster] getWidth] / double($dbu)}]
    set hh [expr {[[$inst getMaster] getHeight] / double($dbu)}]
    pm [$inst getName] $x [expr {($y0 + $y1 - $hh) / 2.0}] R0
    set x [expr {$x + $w + $gh}]
  }
}
