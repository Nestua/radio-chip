# Hand placement of the twelve SRAM macros of rx_all.sv with every macro on the top or the
# bottom edge of the core (silicon probe, 2026-12-08; rx_all.sh with MACROS_TCL set to this
# file's name). rx_all_macros.tcl has the three 512 x 32 history macros (685 x 220 um) at
# mid height on the left and the right edge, with rows on both sides of each: 250 to 310
# nets a run then have pins on both sides of one of the three, and the detailed router
# took the five read round the macro (525 to 823 um routed for 242 to 331 um between the
# pins; silicon_probe.md, 2026-12-08). Here a macro has the core's edge behind it and its pins
# towards the core:
#   bottom: the five of rx_data's bottom row and rx_handoff's history at their left, pins up (MX)
#   top:    the four of rx_data's top row and rx_decide's two histories at their right,
#           pins down (R0)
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
  {u_ho.u_n.g_slice\[0\].u_slice.u_hist.g_macro512.u_m} \
  {u_data.u_n.u_chan.g_slice\[0\].u_slice.u_hs.g_macros.g22\[0\].u_m} {u_data.u_n.u_chan.g_slice\[0\].u_slice.u_hs.g_macros.g22\[1\].u_m} \
  {u_data.u_n.u_chan.u_g.g_macros.g22\[0\].u_m} \
  {u_data.u_n.u_deint.u_bank0.g_macros.g32\[0\].u_m} {u_data.u_n.u_deint.u_bank0.g_macros.g22\[0\].u_m}] \
  [list $w512 $w22 $w22 $w22 $w32 $w22] [list $h512 $h $h $h $h $h] $x0 $x1 $g
row [expr {$y1 - $e}] 1 R0 [list \
  {u_data.u_n.u_sym.g_slice\[0\].u_slice.g_slot\[0\].u_slot.g_macros.g32\[0\].u_m} {u_data.u_n.u_sym.g_slice\[0\].u_slice.g_slot\[1\].u_slot.g_macros.g32\[0\].u_m} \
  {u_data.u_n.u_deint.u_bank1.g_macros.g32\[0\].u_m} {u_data.u_n.u_deint.u_bank1.g_macros.g22\[0\].u_m} \
  {u_front.u_decide.u_hist.g_two.u_a.g_macro512.u_m} {u_front.u_decide.u_hist.g_two.u_b.g_macro512.u_m}] \
  [list $w32 $w32 $w32 $w22 $w512 $w512] [list $h $h $h $h $h512 $h512] $x0 $x1 $g
