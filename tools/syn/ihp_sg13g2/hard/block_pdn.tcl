# The power grid of a block hardened as a macro (R0-08d, Q30: the founder, 2026-12-21), for
# the whole to connect from above: the rails on Metal1, a ring and stripes on Metal4 and
# Metal5, and the supply pins on those two. The block routes its signals up to Metal4
# (MAX_ROUTING_LAYER), so the whole keeps Metal5 and the top metals over it for its own grid.
add_global_connection -net {VDD} -pin_pattern {^VDD$} -power
add_global_connection -net {VSS} -pin_pattern {^VSS$} -ground
global_connect
set_voltage_domain -name {CORE} -power {VDD} -ground {VSS}
define_pdn_grid -name {grid} -voltage_domains {CORE} -pins {Metal4 Metal5}
add_pdn_stripe -grid {grid} -layer {Metal1} -width {0.44} -pitch {7.56} -offset {0} -followpins
add_pdn_ring -grid {grid} -layers {Metal4 Metal5} -widths {3.0} -spacings {2.0} -core_offsets {4.5}
add_pdn_stripe -grid {grid} -layer {Metal4} -width {2.0} -pitch {40.0} -offset {10.0} -extend_to_core_ring
add_pdn_stripe -grid {grid} -layer {Metal5} -width {2.0} -pitch {40.0} -offset {10.0} -extend_to_core_ring
add_pdn_connect -grid {grid} -layers {Metal1 Metal4}
add_pdn_connect -grid {grid} -layers {Metal4 Metal5}
