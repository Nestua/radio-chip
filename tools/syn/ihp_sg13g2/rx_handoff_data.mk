# The config.mk of the silicon probe's runs of rx_handoff with rx_data (ten macros;
# docs/gates/silicon_probe.md, 2026-11-28 and 29), as run for HL1 at 1c3f336 (every product
# and the soft pass's clip in modules of their own, a hold margin of 0.2 ns). To repeat it,
# as tools/syn/ihp_sg13g2/rx_data_sram.mk describes, with the workdir's rx_handoff_data/
# holding this file as config.mk, rx_handoff_data_macros.tcl as macros.tcl and
# rx_handoff_data_io.tcl as io.tcl, rx_handoff_data.sv beside ram_1w1r_ihp.sv, and the
# third macro (RM_IHPSG13_2P_512x32_c2_bm_bist) in macros/. The other runs change the seed;
# the runs before HL had HOLD_SLACK_MARGIN = 0.1 and fewer files of hw/rtl/lib/;
# HG3 and HK add: export SETUP_MOVE_SEQUENCE = unbuffer,sizeup,swap,clone,split
export DESIGN_NAME = rx_handoff_data
export DESIGN_NICKNAME = rx_handoff_data
export PLATFORM = ihp-sg13g2
export SYNTH_HDL_FRONTEND = slang
export SDC_FILE = /work/rx_handoff_data/constraint.sdc
export CORE_UTILIZATION = 40
export PLACE_DENSITY ?= 0.60
export TNS_END_PERCENT = 100
export SYNTH_MEMORY_MAX_BITS = 16384
export ADDITIONAL_LEFS = /work/macros/RM_IHPSG13_2P_64x32_c2.lef /work/macros/RM_IHPSG13_2P_64x22_c2_bm_bist.lef /work/macros/RM_IHPSG13_2P_512x32_c2_bm_bist.lef
export ADDITIONAL_GDS = /work/macros/RM_IHPSG13_2P_64x32_c2.gds /work/macros/RM_IHPSG13_2P_64x22_c2_bm_bist.gds /work/macros/RM_IHPSG13_2P_512x32_c2_bm_bist.gds
export ADDITIONAL_TYP_LIBS = /work/macros/RM_IHPSG13_2P_64x32_c2_typ_1p20V_25C.lib /work/macros/RM_IHPSG13_2P_64x22_c2_bm_bist_typ_1p20V_25C.lib /work/macros/RM_IHPSG13_2P_512x32_c2_bm_bist_typ_1p20V_25C.lib
export ADDITIONAL_SLOW_LIBS = /work/macros/RM_IHPSG13_2P_64x32_c2_slow_1p08V_125C.lib /work/macros/RM_IHPSG13_2P_64x22_c2_bm_bist_slow_1p08V_125C.lib /work/macros/RM_IHPSG13_2P_512x32_c2_bm_bist_slow_1p08V_125C.lib
export ADDITIONAL_FAST_LIBS = /work/macros/RM_IHPSG13_2P_64x32_c2_fast_1p32V_m55C.lib /work/macros/RM_IHPSG13_2P_64x22_c2_bm_bist_fast_1p32V_m55C.lib /work/macros/RM_IHPSG13_2P_512x32_c2_bm_bist_fast_1p32V_m55C.lib
export MACRO_PLACEMENT_TCL = /work/rx_handoff_data/macros.tcl
export IO_CONSTRAINTS = /work/rx_handoff_data/io.tcl
export VERILOG_FILES = /repo/hw/rtl/gen/rx_front_rom_pkg.sv /repo/hw/rtl/gen/fft64_rom_pkg.sv /repo/hw/rtl/gen/rx_channel_pkg.sv /repo/hw/rtl/gen/rx_symbol_pkg.sv /repo/hw/rtl/gen/rx_track_pkg.sv /repo/hw/rtl/round_sat.sv /work/ram_1w1r_ihp.sv /repo/hw/rtl/fft64.sv /repo/hw/rtl/div_serial.sv /repo/hw/rtl/div_share.sv /repo/hw/rtl/lib/add_alone.sv /repo/hw/rtl/lib/mul_alone.sv /repo/hw/rtl/rx_chan_slice.sv /repo/hw/rtl/rx_channel_n.sv /repo/hw/rtl/rx_channel.sv /repo/hw/rtl/cordic_iter.sv /repo/hw/rtl/cordic_share.sv /repo/hw/rtl/lib/absmul_alone.sv /repo/hw/rtl/lib/addround_alone.sv /repo/hw/rtl/lib/shclip_alone.sv /repo/hw/rtl/lib/sum_alone.sv /repo/hw/rtl/lib/abssub_alone.sv /repo/hw/rtl/nco_table.sv /repo/hw/rtl/rx_sym_slice.sv /repo/hw/rtl/rx_symbol_n.sv /repo/hw/rtl/rx_symbol.sv /repo/hw/rtl/rx_track.sv /repo/hw/rtl/rx_deint.sv /repo/hw/rtl/viterbi.sv /repo/hw/rtl/conv_encoder.sv /repo/hw/rtl/rx_signal.sv /repo/hw/rtl/rx_octets.sv /repo/hw/rtl/rx_data.sv /repo/hw/rtl/lib/smul_alone.sv /repo/hw/rtl/dc_estimate.sv /repo/hw/rtl/rx_handoff.sv /work/rx_handoff_data.sv
export GPL_RANDOM_SEED = 1
export HOLD_SLACK_MARGIN = 0.2
