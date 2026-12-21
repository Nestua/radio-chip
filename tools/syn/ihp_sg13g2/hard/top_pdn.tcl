# The whole's power grid with hardened blocks (R0-08d, Q30): the platform's grid
# (platforms/ihp-sg13g2/pdn.tcl, as every run of the whole had it), and a grid over each
# hardened block connecting its Metal4/Metal5 ring and stripes (block_pdn.tcl) to TopMetal1.
# HARD_CELLS (from the environment) names the blocks' cells.
source $::env(PLATFORM_DIR)/pdn.tcl
add_global_connection -net {VDD} -inst_pattern {.*} -pin_pattern {^VDD$} -power
add_global_connection -net {VSS} -inst_pattern {.*} -pin_pattern {^VSS$} -ground
global_connect
define_pdn_grid -name {hard} -voltage_domains {CORE} -macro -cells $::env(HARD_CELLS) -grid_over_boundary
add_pdn_connect -grid {hard} -layers {Metal4 TopMetal1}
add_pdn_connect -grid {hard} -layers {Metal5 TopMetal1}
