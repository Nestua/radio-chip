# Pin positions for rx_data in the silicon probe (IO_CONSTRAINTS; docs/gates/silicon_probe.md,
# 2026-11-28). rx_age is the input age passed through (a register of rx_handoff since
# 2026-12-22; before, a subtraction of two input buses, which the pin placer once stretched
# over 1.6 mm). The two buses are one group on the left edge, bit by bit, so that the wire
# between them stays short. Every other pin is left to the placer.
set age_pins {}
for {set i 0} {$i < 16} {incr i} {
  lappend age_pins "age\[$i\]" "rx_age\[$i\]"
}
set_io_pin_constraint -group -order -region left:* -pin_names $age_pins
