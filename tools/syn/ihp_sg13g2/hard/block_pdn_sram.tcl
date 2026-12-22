
# Appended to block_pdn.tcl for a block with SRAM macros (block.sh): their supply pins are
# Metal4 straps, met by the block's horizontal Metal5 stripes that cross them.
add_global_connection -net {VDD} -pin_pattern {^VDD!$} -power
add_global_connection -net {VDD} -pin_pattern {^VDDARRAY!$} -power
add_global_connection -net {VSS} -pin_pattern {^VSS!$} -ground
global_connect
define_pdn_grid -name {sram} -voltage_domains {CORE} -macro -cells {RM_IHPSG13_.*} -grid_over_boundary
add_pdn_connect -grid {sram} -layers {Metal4 Metal5}
