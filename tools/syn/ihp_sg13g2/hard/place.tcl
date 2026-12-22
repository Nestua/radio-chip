# Appended to the whole's macro placement by rx_all.sh's HARD (R0-08d, Q30): each hardened
# block in the middle of the core, side by side and centred, in the order below, 80 um apart
# (twice the SRAM rows' gap, room for the halo's cut rows and the wires between). The SRAMs
# stay on the edges (MACROS_TCL), so the blocks sit among the logic they talk to.
set hard {}
foreach i {u_data.u_n.u_sym u_data.u_n.u_track u_data.u_n.u_vit u_front} {
  set inst [$block findInst $i]
  if {$inst ne "NULL"} { lappend hard $inst }
}
set gh 80.0 ; set wsum [expr {([llength $hard] - 1) * $gh}]
foreach inst $hard { set wsum [expr {$wsum + [[$inst getMaster] getWidth] / double($dbu)}] }
set x [expr {($x0 + $x1 - $wsum) / 2.0}]
foreach inst $hard {
  set w [expr {[[$inst getMaster] getWidth] / double($dbu)}]
  set hh [expr {[[$inst getMaster] getHeight] / double($dbu)}]
  pm [$inst getName] $x [expr {($y0 + $y1 - $hh) / 2.0}] R0
  set x [expr {$x + $w + $gh}]
}
