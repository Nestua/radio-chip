foreach l [glob /P/lib/sg13g2_stdcell_typ_1p20V_25C.lib /work/macros/*typ*.lib] { read_liberty $l }
read_db /R/3_place.odb
read_sdc /R/3_place.sdc
source /P/setRC.tcl
repair_clock_inverters
set a [list -sink_clustering_enable -repair_clock_nets]
if {$::env(MARGS) ne ""} { foreach x [split $::env(MARGS) " "] { lappend a $x } }
puts "ARGS $a"
clock_tree_synthesis {*}$a
set_propagated_clock [all_clocks]
estimate_parasitics -placement
puts "== wns"; report_worst_slack -max; report_worst_slack -min; report_tns
puts "== skew"; report_clock_skew
foreach c {u_data.u_n.u_track} {
  puts "== from $c"; report_checks -path_delay max -from [get_cells $c] -format full_clock_expanded
  puts "== to $c"; report_checks -path_delay max -to [get_cells $c] -format full_clock_expanded
}
foreach i [[ord::get_db_block] getInsts] { if {[[$i getMaster] getName] eq "viterbi"} { set v [$i getName] } }
puts "== from $v"; report_checks -path_delay max -from [get_cells $v] -format full_clock_expanded
puts "== to $v"; report_checks -path_delay max -to [get_cells $v] -format full_clock_expanded
exit
