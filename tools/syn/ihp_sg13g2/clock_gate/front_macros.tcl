# MACRO_PLACEMENT_TCL for rx_front alone (run fg2; trees up to 2026-12-31, whose det_a had the two u_s_mem). The front's four SRAMs in a row along the bottom edge, their pins towards the logic: where the
# flow's own macro placer put them in fg1. In fb6 and fb7 it put two of them 80 um apart, pins to
# pins (docs/gates/rx_front.md, 2026-12-22).
place_macro -macro_name {u_det.u_s_mem.u_b.g_macro512.u_m} -location {58.16 58.90} -orientation R180
place_macro -macro_name {u_decide.u_hist.u_b.g_macro512.u_m} -location {823.28 58.90} -orientation MX
place_macro -macro_name {u_decide.u_hist.u_a.g_macro512.u_m} -location {1588.88 58.90} -orientation R180
place_macro -macro_name {u_det.u_s_mem.u_a.g_macro512.u_m} -location {2354.48 58.90} -orientation MX
