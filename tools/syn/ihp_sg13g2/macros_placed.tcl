# Appended by rx_all.sh as the last part of the whole's macro placement: every macro of the netlist has
# its place, else the flow stops here. The scripts before go by instance names and pass over a name they do
# not find (an SRAM in a hardened block, a store in flip-flops); one renamed in the RTL would be passed over
# the same way and left to the flow's own placer (co33's first start, 2026-12-29).
set lost {}
foreach inst [$block getInsts] {
  if {[[$inst getMaster] isBlock] && ![$inst isPlaced]} { lappend lost [$inst getName] }
}
if {[llength $lost]} { error "macros without a place: [join $lost {, }]" }
