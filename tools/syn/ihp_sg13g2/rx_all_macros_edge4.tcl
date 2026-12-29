# As rx_all_macros_edge2.tcl, with detector A's store of sums (R0-08c, #157: two 512-word
# macros) in the top row beside the front's two histories, and rx_symbol's two slots on the
# left edge in its place: in ra1 (edge2 with detector A's two on the left edge) the
# threshold's paths into the waiver and dc_block -> det_a led the whole at the clock tree
# (silicon_probe.md, 2026-12-16).
#   top:    detector A's two, rx_decide's two histories, rx_handoff's history, pins down (R0)
#   bottom: rx_chan's three and the deinterleaver's four, pins up (MX)
#   left:   rx_symbol's two slots, pins right (R90)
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
proc row {y top o names widths heights x0 x1 g} {
  set w [expr {([llength $widths] - 1) * $g}]
  foreach wi $widths { set w [expr {$w + $wi}] }
  set x [expr {($x0 + $x1 - $w) / 2.0}]
  foreach n $names wi $widths hi $heights {
    pm $n $x [expr {$top ? $y - $hi : $y}] $o; set x [expr {$x + $wi + $g}]
  }
}
row [expr {$y0 + $e}] 0 MX [list \
  {u_data.u_n.u_chan.g_slice\[0\].u_slice.u_hs.g_macros.g22\[0\].u_m} {u_data.u_n.u_chan.g_slice\[0\].u_slice.u_hs.g_macros.g22\[1\].u_m} \
  {u_data.u_n.u_chan.u_g.g_macros.g22\[0\].u_m} \
  {u_data.u_n.u_deint.u_bank0.g_macros.g32\[0\].u_m} {u_data.u_n.u_deint.u_bank0.g_macros.g22\[0\].u_m} \
  {u_data.u_n.u_deint.u_bank1.g_macros.g32\[0\].u_m} {u_data.u_n.u_deint.u_bank1.g_macros.g22\[0\].u_m}] \
  [list $w22 $w22 $w22 $w32 $w22 $w32 $w22] [list $h $h $h $h $h $h $h] $x0 $x1 $g
row [expr {$y1 - $e}] 1 R0 [list \
  {u_front.u_det.u_s_mem.g_two.u_a.g_macro512.u_m} {u_front.u_det.u_s_mem.g_two.u_b.g_macro512.u_m} \
  {u_front.u_decide.u_hist.g_two.u_a.g_macro512.u_m} {u_front.u_decide.u_hist.g_two.u_b.g_macro512.u_m} \
  {u_ho.u_n.g_slice\[0\].u_slice.u_hist.g_macro512.u_m}] \
  [list $w512 $w512 $w512 $w512 $w512] [list $h512 $h512 $h512 $h512 $h512] $x0 $x1 $g
set vc [expr {($y0 + $y1 - 2 * $w32 - $g) / 2.0}]
pm {u_data.u_n.u_sym.g_slice\[0\].u_slice.g_slot\[0\].u_slot.g_macros.g32\[0\].u_m} [expr {$x0 + $e}] $vc R90
pm {u_data.u_n.u_sym.g_slice\[0\].u_slice.g_slot\[1\].u_slot.g_macros.g32\[0\].u_m} [expr {$x0 + $e}] [expr {$vc + $w32 + $g}] R90
