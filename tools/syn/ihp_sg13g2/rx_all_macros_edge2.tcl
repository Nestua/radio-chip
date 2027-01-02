# As rx_all_macros_edge.tcl (every macro on the top or the bottom edge of the core, pins
# towards the core), with the three history macros together: in eb1 to eb4 rx_handoff's
# was at the bottom left and rx_decide's two at the top right, and dc_block's output
# register -> det_a (5 mm apart in eb2, the one read) was the worst path or within
# 0.03 ns of it in all four (silicon_probe.md, 2026-12-08).
#   top:    rx_decide's two histories, rx_handoff's history, rx_symbol's two slots, pins
#           down (R0)
#   bottom: rx_chan's three and the deinterleaver's four, pins up (MX) ; one of them above the row in a narrow core
#   left:   detector A's one and rx_latch's one, between the four of rx_search's ring, pins
#           right (R90)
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
  # an SRAM inside a hardened block (rx_all.sh's HARD) is not in the whole: the row closes up
  global block
  set nn {}; set ww {}; set hh {}
  foreach n $names wi $widths hi $heights {
    if {[$block findInst [string map {\\ {}} $n]] eq "NULL" && [$block findInst $n] eq "NULL"} {
      if {[info exists ::env(HARD_CELLS)]} continue
      error "row: no SRAM $n in the whole, and no hardened block to hold it"
    }
    lappend nn $n; lappend ww $wi; lappend hh $hi
  }
  if {[llength $nn] == 0} { return }
  if {[llength $nn] < [llength $names]} { puts "row: [expr {[llength $names] - [llength $nn]}] of [llength $names] SRAMs not in the whole" }
  set names $nn; set widths $ww; set heights $hh
  set w [expr {([llength $widths] - 1) * $g}]
  foreach wi $widths { set w [expr {$w + $wi}] }
  set x [expr {($x0 + $x1 - $w) / 2.0}]
  foreach n $names wi $widths hi $heights {
    pm $n $x [expr {$top ? $y - $hi : $y}] $o; set x [expr {$x + $wi + $g}]
  }
}
# The bottom row is 4.28 mm wide. In a core too narrow for it (R0-19: the whole at 55 %, 4.06 mm) the
# channel's gains, one macro, stand over the channel's second store, the row's second place, twice the gap
# above it for the wires of the store's pins. Not over the first: the strip left between the gains and the
# left column can come out too narrow for a supply strap (co55). The right edge is not free: the hardened
# blocks' column.
set ug {u_data.u_n.u_chan.u_g.g_macros.g22\[0\].u_m}
set bn [list \
  {u_data.u_n.u_chan.g_slice\[0\].u_slice.u_hs.g_macros.g22\[0\].u_m} {u_data.u_n.u_chan.g_slice\[0\].u_slice.u_hs.g_macros.g22\[1\].u_m} $ug \
  {u_data.u_n.u_deint.u_bank0.g_macros.g32\[0\].u_m} {u_data.u_n.u_deint.u_bank0.g_macros.g22\[0\].u_m} \
  {u_data.u_n.u_deint.u_bank1.g_macros.g32\[0\].u_m} {u_data.u_n.u_deint.u_bank1.g_macros.g22\[0\].u_m}]
set bw [list $w22 $w22 $w22 $w32 $w22 $w32 $w22]
set wb [expr {6 * $g}]
foreach w $bw { set wb [expr {$wb + $w}] }
if {$wb + 2 * $e > $x1 - $x0} {
  set bn [lreplace $bn 2 2]; set bw [lreplace $bw 2 2]; set wb [expr {$wb - $w22 - $g}]
  # Narrower still (at 65 %, 3.7 mm): the small one of the deinterleaver's first bank over its large one.
  set ub {u_data.u_n.u_deint.u_bank0.g_macros.g22\[0\].u_m}
  set two [expr {$wb + 2 * $e > $x1 - $x0}]
  if {$two} { set bn [lreplace $bn 3 3]; set bw [lreplace $bw 3 3]; set wb [expr {$wb - $w22 - $g}] }
  set xb [expr {($x0 + $x1 - $wb) / 2.0}]
  pm $ug [expr {$xb + $w22 + $g}] [expr {$y0 + $e + $h + 2 * $g}] MX
  if {$two} { pm $ub [expr {$xb + 2 * ($w22 + $g)}] [expr {$y0 + $e + $h + 2 * $g}] MX }
}
row [expr {$y0 + $e}] 0 MX $bn $bw [lrepeat [llength $bw] $h] $x0 $x1 $g
# Detector A's windows (R0-19: the products, the powers and the sums S in one memory of
# 512 x 32) have no room in either row (the top one is 3.6 mm of the core's 4.8, the bottom
# one 4.3): the macro stands on the left edge, pins towards the core (R90 turns the pins
# from the bottom side to the right), and beside it the one of rx_latch's line of C, which
# detector A writes; two of the four of rx_search's ring (64 x 22) stand below them and two
# above; the column is centred. Until 2026-12-31 six macros of detector A stood
# there, and the line was flip-flops.
set col {}
foreach {n w} [list {u_front.u_search.u_ring.g_banks.g_bank\[0\].u_b.g_macros.g22\[0\].u_m} $w22 {u_front.u_search.u_ring.g_banks.g_bank\[0\].u_b.g_macros.g22\[1\].u_m} $w22 \
    {u_front.u_det.u_mem.g_macro512.u_m} $w512 {u_front.u_latch.u_cline.g_macro512.u_m} $w512 \
    {u_front.u_search.u_ring.g_banks.g_bank\[1\].u_b.g_macros.g22\[0\].u_m} $w22 {u_front.u_search.u_ring.g_banks.g_bank\[1\].u_b.g_macros.g22\[1\].u_m} $w22] {
  # (Not there in a hardened front: rx_all.sh's HARD.)
  if {[$block findInst [string map {\\ {}} $n]] eq "NULL" && [$block findInst $n] eq "NULL"} continue
  lappend col $n $w
}
proc colh {col g} { set t [expr {-$g}]; foreach {n w} $col { set t [expr {$t + $w + $g}] }; return $t }
# In a core too low for the column and the bottom row in one corner (R0-19: the whole at 60 %, 3.9 mm)
# the latch's line goes from the column to the top edge, left of the three histories.
set gd 0.0
set ts 0.0
if {[colh $col $g] + 2 * ($e + $h + $g) > $y1 - $y0} {
  set cl {u_front.u_latch.u_cline.g_macro512.u_m}
  set i [lsearch -exact $col $cl]
  if {$i >= 0} {
    set col [lreplace $col $i [expr {$i + 1}]]
    # (in a core narrower than some 3.67 mm the four stand that much right of the middle)
    set xcl [expr {($x0 + $x1 - 3 * $w512 - 2 * $g) / 2.0 - $g - $w512}]
    if {$xcl < $x0 + $e} { set ts [expr {$x0 + $e - $xcl}] }
    pm $cl [expr {$xcl + $ts}] [expr {$y1 - $e - $h512}] R0
  }
  # Detector A's memory 100 um further from its neighbours, as far as there is room: at 40 um the router
  # left its last violations at the memory's upper edge in co58 and co61
  # (the top edge's memories are $h512 high, and the line's pins look down on the column: in co63 the column
  # ended 12 um under them).
  set gd [expr {max(0.0, min(100.0, ($y1 - $y0 - [colh $col $g] - 2 * ($e + $h512 + $g)) / 2.0))}]
}
row [expr {$y1 - $e}] 1 R0 [list \
  {u_front.u_decide.u_hist.g_two.u_a.g_macro512.u_m} {u_front.u_decide.u_hist.g_two.u_b.g_macro512.u_m} \
  {u_ho.u_n.g_slice\[0\].u_slice.u_hist.g_macro512.u_m} \
  {u_data.u_n.u_sym.g_slice\[0\].u_slice.g_slot\[0\].u_slot.g_macros.g32\[0\].u_m} {u_data.u_n.u_sym.g_slice\[0\].u_slice.g_slot\[1\].u_slot.g_macros.g32\[0\].u_m}] \
  [list $w512 $w512 $w512 $w32 $w32] [list $h512 $h512 $h512 $h $h] [expr {$x0 + $ts}] [expr {$x1 + $ts}] $g
set hc [expr {[colh $col $g] + 2 * $gd}]
if {$hc + 2 * ($e + $h + $g) > $y1 - $y0} { error "the core is too low for the left column of SRAMs" }
set yc [expr {($y0 + $y1 - $hc) / 2.0}]
foreach {n w} $col {
  set d [expr {$n eq {u_front.u_det.u_mem.g_macro512.u_m} ? $gd : 0.0}]
  pm $n [expr {$x0 + $e}] [expr {$yc + $d}] R90
  set yc [expr {$yc + $w + $g + 2 * $d}]
}
