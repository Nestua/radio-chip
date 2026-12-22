foreach l [concat [glob /P/lib/sg13g2_stdcell_typ_1p20V_25C.lib] [glob /work/macros/*typ*.lib]] { read_liberty $l }
read_db /R/3_place.odb
read_sdc /R/3_place.sdc
source /P/setRC.tcl
set_dont_use $::env(DU)
repair_clock_inverters
clock_tree_synthesis -sink_clustering_enable -repair_clock_nets -macro_clustering_size 2 -macro_clustering_max_diameter 500 {*}[split $::env(CTSX) " "]
set_propagated_clock [all_clocks]
estimate_parasitics -placement
detailed_placement
estimate_parasitics -placement
puts "== before"; report_worst_slack -max; report_tns
repair_timing -setup -setup_margin 0.3 -repair_tns 100 -match_cell_footprint {*}[expr {$::env(SEQ) eq "" ? "" : [list -sequence $::env(SEQ)]}]
puts "== after repair"; report_worst_slack -max; report_tns
detailed_placement
estimate_parasitics -placement
puts "== legalised"; report_worst_slack -max; report_tns
report_checks -path_delay max -format full
puts "REP DONE"
exit
