# As rx_all_macros_edge2.tcl with the rows behind every macro blocked (ec1 to ec4 had 15 to
# 29 nets of rx_data's logic across the deinterleaver's macros); ed1, one seed
# (silicon_probe.md, 2026-12-08).
# rx_all_macros_edge2.tcl: as rx_all_macros_edge.tcl (every macro on the top or the bottom
# edge of the core, pins towards the core), with the three history macros together: in eb1 to eb4 rx_handoff's
# was at the bottom left and rx_decide's two at the top right, and dc_block's output
# register -> det_a (5 mm apart in eb2, the one read) was the worst path or within
# 0.03 ns of it in all four (silicon_probe.md, 2026-12-08).
#   top:    rx_decide's two histories, rx_handoff's history, rx_symbol's two slots, pins
#           down (R0)
#   bottom: rx_chan's three and the deinterleaver's four, pins up (MX)
set block [ord::get_db_block]
set dbu [$block getDbUnitsPerMicron]
set core [$block getCoreArea]
set x0 [expr {[$core xMin] / double($dbu)}]
set y0 [expr {[$core yMin] / double($dbu)}]
set x1 [expr {[$core xMax] / double($dbu)}]
set y1 [expr {[$core yMax] / double($dbu)}]
set h 74.87 ; set w22 526.03 ; set w32 702.83 ; set e 40.0
proc pm {name x y o} {
  place_macro -macro_name $name -location [list $x $y] -orientation $o
}
set g 40.0
set w512 685.49 ; set h512 219.77
# One row of macros, centred: at the bottom edge (top 0) every macro starts at y; at the
# top edge (top 1) every macro ends at y.
proc row {y top o names widths heights x0 x1 g {back ""}} {
  set w [expr {([llength $widths] - 1) * $g}]
  foreach wi $widths { set w [expr {$w + $wi}] }
  set x [expr {($x0 + $x1 - $w) / 2.0}]
  foreach n $names wi $widths hi $heights {
    pm $n $x [expr {$top ? $y - $hi : $y}] $o
    if {$back ne ""} {
      # No cell behind the macro: a placement blockage from its back to the core's edge.
      set blk [ord::get_db_block]; set u [$blk getDbUnitsPerMicron]
      set ya [expr {$top ? $y : $back}]; set yb [expr {$top ? $back : $y}]
      odb::dbBlockage_create $blk [expr {int(($x - 20.5) * $u)}] [expr {int($ya * $u)}] \
        [expr {int(($x + $wi + 20.5) * $u)}] [expr {int($yb * $u)}]
    }
    set x [expr {$x + $wi + $g}]
  }
}
row [expr {$y0 + $e}] 0 MX [list \
  {u_data.u_n.u_chan.g_slice\[0\].u_slice.u_hs.g_macros.g22\[0\].u_m} {u_data.u_n.u_chan.g_slice\[0\].u_slice.u_hs.g_macros.g22\[1\].u_m} \
  {u_data.u_n.u_chan.u_g.g_macros.g22\[0\].u_m} \
  {u_data.u_n.u_deint.u_bank0.g_macros.g32\[0\].u_m} {u_data.u_n.u_deint.u_bank0.g_macros.g22\[0\].u_m} \
  {u_data.u_n.u_deint.u_bank1.g_macros.g32\[0\].u_m} {u_data.u_n.u_deint.u_bank1.g_macros.g22\[0\].u_m}] \
  [list $w22 $w22 $w22 $w32 $w22 $w32 $w22] [list $h $h $h $h $h $h $h] $x0 $x1 $g $y0
row [expr {$y1 - $e}] 1 R0 [list \
  {u_front.u_decide.u_hist.g_two.u_a.g_macro512.u_m} {u_front.u_decide.u_hist.g_two.u_b.g_macro512.u_m} \
  {u_ho.u_n.g_slice\[0\].u_slice.u_hist.g_macro512.u_m} \
  {u_data.u_n.u_sym.g_slice\[0\].u_slice.g_slot\[0\].u_slot.g_macros.g32\[0\].u_m} {u_data.u_n.u_sym.g_slice\[0\].u_slice.g_slot\[1\].u_slot.g_macros.g32\[0\].u_m}] \
  [list $w512 $w512 $w512 $w32 $w32] [list $h512 $h512 $h512 $h $h] $x0 $x1 $g $y1
