# Pin positions for rx_handoff_data in the silicon probe (IO_CONSTRAINTS;
# docs/gates/silicon_probe.md, 2026-11-28). rx_age = adc_count - end_stamp now starts at
# rx_handoff's registers; its 16 output pins are kept together in bit order on one edge so
# that the borrow chain is not stretched by the pin placer (rx_data_io.tcl has the case).
# Every other pin is left to the placer.
set age_pins {}
for {set i 0} {$i < 16} {incr i} { lappend age_pins "rx_age\[$i\]" }
set_io_pin_constraint -group -order -region left:* -pin_names $age_pins
