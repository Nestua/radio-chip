// rvec rx-front-rom — generated from radio_phy::rx_front_fixed, do not edit.
// Regenerate: make -C hw vectors

`default_nettype none

package rx_front_rom_pkg;
    // Formats of FixedRxConfig::default().
    localparam int Z_BITS    = 12;
    localparam int TAP_BITS  = 8;
    localparam int CORR_BITS = 20;
    localparam int Y_BITS    = 13;
    localparam int CORDIC_IN_BITS = 35;
    localparam int CORDIC_ITERS   = 16;
    localparam int CORDIC_BITS    = 18;
    localparam int ANGLE_BITS     = 16;
    localparam int NCO_PHASE_BITS = 22;
    localparam int NCO_LUT_BITS   = 9;
    localparam int NCO_AMP_BITS   = 11;
    localparam int DET_BITS       = 13;
    localparam int DC_FRAC        = 10;
    localparam int DC_SHIFT       = 7;
    localparam int STF_PERIOD     = 16;
    localparam int AUTOCORR_LEN   = 48;
    localparam int DET_RUN        = 8;
    // Detector A's threshold θ² = theta/2^THETA_SHIFT, theta a THETA_BITS-bit input of
    // det_a (a register the MAC writes, Q18); THETA_NUM its reset value.
    localparam int THETA_BITS     = 10;
    localparam int THETA_NUM      = 185;
    localparam int THETA_SHIFT    = 10;
    // Energy rise (R0-08c): the power of the last RISE_SHORT samples times
    // RISE_LONG/RISE_SHORT·2^RHO_SHIFT at least RHO_NUM times that of the RISE_LONG
    // ending RISE_GAP before them; waived for the RISE_WAIVER - 1 samples after an event.
    localparam int RHO_NUM        = 1624;
    localparam int RHO_SHIFT      = 10;
    localparam int RISE_SHORT     = 64;
    localparam int RISE_GAP       = 16;
    localparam int RISE_LONG      = 128;
    localparam int RISE_WAIVER    = 264;
    // The fewest samples between two of the front's events, A's or B's (Q25).
    localparam int EVENT_GAP      = 8;
    // Provisional latch: COARSE_LEN lag-16 products ending LATCH_LAG samples back.
    localparam int LATCH_LAG      = 24;
    localparam int COARSE_LEN     = 96;
    // LTF search: positions from SEARCH_OFFSET after the opening event to SEARCH_LEN
    // after the latest; SEARCH_W = GI_LEN - back-off energy positions (RxConfig::new);
    // a decision's result DECISION_LATENCY samples after its acceptance.
    localparam int LTF_SYMBOL_LEN   = 64;
    localparam int GI_LEN           = 16;
    localparam int SEARCH_OFFSET    = 24;
    localparam int SEARCH_LEN       = 240;
    localparam int SEARCH_W         = 12;
    localparam int DECISION_LATENCY = 64;
    localparam int HISTORY          = 512;
    // The decision: samples of the coarse and fine sums at EST_BITS; the fine sum's
    // FINE_LEN lag-64 products from FINE_GUARD into GI2; the taps' energy E_L.
    localparam int EST_BITS         = 12;
    localparam int GI2_LEN          = 32;
    localparam int FINE_GUARD       = 4;
    localparam int FINE_LEN         = 88;
    localparam int LTF_TAP_ENERGY   = 507834;

    // LTF taps t(k), k = 0..32 (t(64 - k) = conj(t(k)); t(0), t(32) real): ltf_taps().
    function automatic logic signed [7:0] ltf_tap_re(input int k);
        case (k)
             0: ltf_tap_re = 8'sd124;
             1: ltf_tap_re = -8'sd4;
             2: ltf_tap_re = 8'sd31;
             3: ltf_tap_re = 8'sd77;
             4: ltf_tap_re = 8'sd17;
             5: ltf_tap_re = 8'sd47;
             6: ltf_tap_re = -8'sd91;
             7: ltf_tap_re = -8'sd30;
             8: ltf_tap_re = 8'sd77;
             9: ltf_tap_re = 8'sd42;
            10: ltf_tap_re = 8'sd1;
            11: ltf_tap_re = -8'sd108;
            12: ltf_tap_re = 8'sd19;
            13: ltf_tap_re = 8'sd46;
            14: ltf_tap_re = -8'sd18;
            15: ltf_tap_re = 8'sd94;
            16: ltf_tap_re = 8'sd49;
            17: ltf_tap_re = 8'sd29;
            18: ltf_tap_re = -8'sd45;
            19: ltf_tap_re = -8'sd104;
            20: ltf_tap_re = 8'sd65;
            21: ltf_tap_re = 8'sd55;
            22: ltf_tap_re = -8'sd48;
            23: ltf_tap_re = -8'sd45;
            24: ltf_tap_re = -8'sd28;
            25: ltf_tap_re = -8'sd96;
            26: ltf_tap_re = -8'sd101;
            27: ltf_tap_re = 8'sd59;
            28: ltf_tap_re = -8'sd2;
            29: ltf_tap_re = -8'sd73;
            30: ltf_tap_re = 8'sd73;
            31: ltf_tap_re = 8'sd10;
            32: ltf_tap_re = -8'sd124;
            default: ltf_tap_re = '0;
        endcase
    endfunction
    function automatic logic signed [7:0] ltf_tap_im(input int k);
        case (k)
             0: ltf_tap_im = 8'sd0;
             1: ltf_tap_im = -8'sd95;
             2: ltf_tap_im = -8'sd88;
             3: ltf_tap_im = 8'sd65;
             4: ltf_tap_im = 8'sd22;
             5: ltf_tap_im = -8'sd69;
             6: ltf_tap_im = -8'sd44;
             7: ltf_tap_im = -8'sd84;
             8: ltf_tap_im = -8'sd20;
             9: ltf_tap_im = 8'sd3;
            10: ltf_tap_im = -8'sd91;
            11: ltf_tap_im = -8'sd37;
            12: ltf_tap_im = -8'sd46;
            13: ltf_tap_im = -8'sd12;
            14: ltf_tap_im = 8'sd127;
            15: ltf_tap_im = -8'sd3;
            16: ltf_tap_im = -8'sd49;
            17: ltf_tap_im = 8'sd78;
            18: ltf_tap_im = 8'sd31;
            19: ltf_tap_im = 8'sd52;
            20: ltf_tap_im = 8'sd73;
            21: ltf_tap_im = 8'sd11;
            22: ltf_tap_im = 8'sd64;
            23: ltf_tap_im = -8'sd17;
            24: ltf_tap_im = -8'sd119;
            25: ltf_tap_im = -8'sd13;
            26: ltf_tap_im = -8'sd16;
            27: ltf_tap_im = -8'sd59;
            28: ltf_tap_im = 8'sd43;
            29: ltf_tap_im = 8'sd91;
            30: ltf_tap_im = 8'sd84;
            31: ltf_tap_im = 8'sd77;
            32: ltf_tap_im = 8'sd0;
            default: ltf_tap_im = '0;
        endcase
    endfunction

    // CORDIC arctangent table: round(atan(2^-i) 2^A / 2pi), cordic_table().
    function automatic logic signed [15:0] cordic_atan(input int i);
        case (i)
              0: cordic_atan = 16'sd8192;
              1: cordic_atan = 16'sd4836;
              2: cordic_atan = 16'sd2555;
              3: cordic_atan = 16'sd1297;
              4: cordic_atan = 16'sd651;
              5: cordic_atan = 16'sd326;
              6: cordic_atan = 16'sd163;
              7: cordic_atan = 16'sd81;
              8: cordic_atan = 16'sd41;
              9: cordic_atan = 16'sd20;
             10: cordic_atan = 16'sd10;
             11: cordic_atan = 16'sd5;
             12: cordic_atan = 16'sd3;
             13: cordic_atan = 16'sd1;
             14: cordic_atan = 16'sd1;
             15: cordic_atan = 16'sd0;
            default: cordic_atan = '0;
        endcase
    endfunction

    // NCO quarter-wave table, cos part: nco_table().
    function automatic logic signed [10:0] nco_cos(input int i);
        case (i)
              0: nco_cos = 11'sd1023;
              1: nco_cos = 11'sd1023;
              2: nco_cos = 11'sd1023;
              3: nco_cos = 11'sd1022;
              4: nco_cos = 11'sd1022;
              5: nco_cos = 11'sd1021;
              6: nco_cos = 11'sd1020;
              7: nco_cos = 11'sd1019;
              8: nco_cos = 11'sd1018;
              9: nco_cos = 11'sd1017;
             10: nco_cos = 11'sd1015;
             11: nco_cos = 11'sd1014;
             12: nco_cos = 11'sd1012;
             13: nco_cos = 11'sd1010;
             14: nco_cos = 11'sd1008;
             15: nco_cos = 11'sd1006;
             16: nco_cos = 11'sd1003;
             17: nco_cos = 11'sd1001;
             18: nco_cos = 11'sd998;
             19: nco_cos = 11'sd995;
             20: nco_cos = 11'sd992;
             21: nco_cos = 11'sd989;
             22: nco_cos = 11'sd986;
             23: nco_cos = 11'sd983;
             24: nco_cos = 11'sd979;
             25: nco_cos = 11'sd975;
             26: nco_cos = 11'sd971;
             27: nco_cos = 11'sd967;
             28: nco_cos = 11'sd963;
             29: nco_cos = 11'sd959;
             30: nco_cos = 11'sd954;
             31: nco_cos = 11'sd950;
             32: nco_cos = 11'sd945;
             33: nco_cos = 11'sd940;
             34: nco_cos = 11'sd935;
             35: nco_cos = 11'sd930;
             36: nco_cos = 11'sd925;
             37: nco_cos = 11'sd919;
             38: nco_cos = 11'sd914;
             39: nco_cos = 11'sd908;
             40: nco_cos = 11'sd902;
             41: nco_cos = 11'sd896;
             42: nco_cos = 11'sd890;
             43: nco_cos = 11'sd884;
             44: nco_cos = 11'sd877;
             45: nco_cos = 11'sd871;
             46: nco_cos = 11'sd864;
             47: nco_cos = 11'sd858;
             48: nco_cos = 11'sd851;
             49: nco_cos = 11'sd844;
             50: nco_cos = 11'sd836;
             51: nco_cos = 11'sd829;
             52: nco_cos = 11'sd822;
             53: nco_cos = 11'sd814;
             54: nco_cos = 11'sd806;
             55: nco_cos = 11'sd799;
             56: nco_cos = 11'sd791;
             57: nco_cos = 11'sd783;
             58: nco_cos = 11'sd775;
             59: nco_cos = 11'sd766;
             60: nco_cos = 11'sd758;
             61: nco_cos = 11'sd750;
             62: nco_cos = 11'sd741;
             63: nco_cos = 11'sd732;
             64: nco_cos = 11'sd723;
             65: nco_cos = 11'sd714;
             66: nco_cos = 11'sd705;
             67: nco_cos = 11'sd696;
             68: nco_cos = 11'sd687;
             69: nco_cos = 11'sd678;
             70: nco_cos = 11'sd668;
             71: nco_cos = 11'sd659;
             72: nco_cos = 11'sd649;
             73: nco_cos = 11'sd639;
             74: nco_cos = 11'sd629;
             75: nco_cos = 11'sd619;
             76: nco_cos = 11'sd609;
             77: nco_cos = 11'sd599;
             78: nco_cos = 11'sd589;
             79: nco_cos = 11'sd579;
             80: nco_cos = 11'sd568;
             81: nco_cos = 11'sd558;
             82: nco_cos = 11'sd547;
             83: nco_cos = 11'sd537;
             84: nco_cos = 11'sd526;
             85: nco_cos = 11'sd515;
             86: nco_cos = 11'sd504;
             87: nco_cos = 11'sd493;
             88: nco_cos = 11'sd482;
             89: nco_cos = 11'sd471;
             90: nco_cos = 11'sd460;
             91: nco_cos = 11'sd449;
             92: nco_cos = 11'sd437;
             93: nco_cos = 11'sd426;
             94: nco_cos = 11'sd415;
             95: nco_cos = 11'sd403;
             96: nco_cos = 11'sd391;
             97: nco_cos = 11'sd380;
             98: nco_cos = 11'sd368;
             99: nco_cos = 11'sd356;
            100: nco_cos = 11'sd345;
            101: nco_cos = 11'sd333;
            102: nco_cos = 11'sd321;
            103: nco_cos = 11'sd309;
            104: nco_cos = 11'sd297;
            105: nco_cos = 11'sd285;
            106: nco_cos = 11'sd273;
            107: nco_cos = 11'sd261;
            108: nco_cos = 11'sd249;
            109: nco_cos = 11'sd236;
            110: nco_cos = 11'sd224;
            111: nco_cos = 11'sd212;
            112: nco_cos = 11'sd200;
            113: nco_cos = 11'sd187;
            114: nco_cos = 11'sd175;
            115: nco_cos = 11'sd163;
            116: nco_cos = 11'sd150;
            117: nco_cos = 11'sd138;
            118: nco_cos = 11'sd125;
            119: nco_cos = 11'sd113;
            120: nco_cos = 11'sd100;
            121: nco_cos = 11'sd88;
            122: nco_cos = 11'sd75;
            123: nco_cos = 11'sd63;
            124: nco_cos = 11'sd50;
            125: nco_cos = 11'sd38;
            126: nco_cos = 11'sd25;
            127: nco_cos = 11'sd13;
            default: nco_cos = '0;
        endcase
    endfunction

    // NCO quarter-wave table, sin part: nco_table().
    function automatic logic signed [10:0] nco_sin(input int i);
        case (i)
              0: nco_sin = 11'sd0;
              1: nco_sin = 11'sd13;
              2: nco_sin = 11'sd25;
              3: nco_sin = 11'sd38;
              4: nco_sin = 11'sd50;
              5: nco_sin = 11'sd63;
              6: nco_sin = 11'sd75;
              7: nco_sin = 11'sd88;
              8: nco_sin = 11'sd100;
              9: nco_sin = 11'sd113;
             10: nco_sin = 11'sd125;
             11: nco_sin = 11'sd138;
             12: nco_sin = 11'sd150;
             13: nco_sin = 11'sd163;
             14: nco_sin = 11'sd175;
             15: nco_sin = 11'sd187;
             16: nco_sin = 11'sd200;
             17: nco_sin = 11'sd212;
             18: nco_sin = 11'sd224;
             19: nco_sin = 11'sd236;
             20: nco_sin = 11'sd249;
             21: nco_sin = 11'sd261;
             22: nco_sin = 11'sd273;
             23: nco_sin = 11'sd285;
             24: nco_sin = 11'sd297;
             25: nco_sin = 11'sd309;
             26: nco_sin = 11'sd321;
             27: nco_sin = 11'sd333;
             28: nco_sin = 11'sd345;
             29: nco_sin = 11'sd356;
             30: nco_sin = 11'sd368;
             31: nco_sin = 11'sd380;
             32: nco_sin = 11'sd391;
             33: nco_sin = 11'sd403;
             34: nco_sin = 11'sd415;
             35: nco_sin = 11'sd426;
             36: nco_sin = 11'sd437;
             37: nco_sin = 11'sd449;
             38: nco_sin = 11'sd460;
             39: nco_sin = 11'sd471;
             40: nco_sin = 11'sd482;
             41: nco_sin = 11'sd493;
             42: nco_sin = 11'sd504;
             43: nco_sin = 11'sd515;
             44: nco_sin = 11'sd526;
             45: nco_sin = 11'sd537;
             46: nco_sin = 11'sd547;
             47: nco_sin = 11'sd558;
             48: nco_sin = 11'sd568;
             49: nco_sin = 11'sd579;
             50: nco_sin = 11'sd589;
             51: nco_sin = 11'sd599;
             52: nco_sin = 11'sd609;
             53: nco_sin = 11'sd619;
             54: nco_sin = 11'sd629;
             55: nco_sin = 11'sd639;
             56: nco_sin = 11'sd649;
             57: nco_sin = 11'sd659;
             58: nco_sin = 11'sd668;
             59: nco_sin = 11'sd678;
             60: nco_sin = 11'sd687;
             61: nco_sin = 11'sd696;
             62: nco_sin = 11'sd705;
             63: nco_sin = 11'sd714;
             64: nco_sin = 11'sd723;
             65: nco_sin = 11'sd732;
             66: nco_sin = 11'sd741;
             67: nco_sin = 11'sd750;
             68: nco_sin = 11'sd758;
             69: nco_sin = 11'sd766;
             70: nco_sin = 11'sd775;
             71: nco_sin = 11'sd783;
             72: nco_sin = 11'sd791;
             73: nco_sin = 11'sd799;
             74: nco_sin = 11'sd806;
             75: nco_sin = 11'sd814;
             76: nco_sin = 11'sd822;
             77: nco_sin = 11'sd829;
             78: nco_sin = 11'sd836;
             79: nco_sin = 11'sd844;
             80: nco_sin = 11'sd851;
             81: nco_sin = 11'sd858;
             82: nco_sin = 11'sd864;
             83: nco_sin = 11'sd871;
             84: nco_sin = 11'sd877;
             85: nco_sin = 11'sd884;
             86: nco_sin = 11'sd890;
             87: nco_sin = 11'sd896;
             88: nco_sin = 11'sd902;
             89: nco_sin = 11'sd908;
             90: nco_sin = 11'sd914;
             91: nco_sin = 11'sd919;
             92: nco_sin = 11'sd925;
             93: nco_sin = 11'sd930;
             94: nco_sin = 11'sd935;
             95: nco_sin = 11'sd940;
             96: nco_sin = 11'sd945;
             97: nco_sin = 11'sd950;
             98: nco_sin = 11'sd954;
             99: nco_sin = 11'sd959;
            100: nco_sin = 11'sd963;
            101: nco_sin = 11'sd967;
            102: nco_sin = 11'sd971;
            103: nco_sin = 11'sd975;
            104: nco_sin = 11'sd979;
            105: nco_sin = 11'sd983;
            106: nco_sin = 11'sd986;
            107: nco_sin = 11'sd989;
            108: nco_sin = 11'sd992;
            109: nco_sin = 11'sd995;
            110: nco_sin = 11'sd998;
            111: nco_sin = 11'sd1001;
            112: nco_sin = 11'sd1003;
            113: nco_sin = 11'sd1006;
            114: nco_sin = 11'sd1008;
            115: nco_sin = 11'sd1010;
            116: nco_sin = 11'sd1012;
            117: nco_sin = 11'sd1014;
            118: nco_sin = 11'sd1015;
            119: nco_sin = 11'sd1017;
            120: nco_sin = 11'sd1018;
            121: nco_sin = 11'sd1019;
            122: nco_sin = 11'sd1020;
            123: nco_sin = 11'sd1021;
            124: nco_sin = 11'sd1022;
            125: nco_sin = 11'sd1022;
            126: nco_sin = 11'sd1023;
            127: nco_sin = 11'sd1023;
            default: nco_sin = '0;
        endcase
    endfunction

    // Detector B (Q22): taps q_k = (b_tap_re(k), b_tap_im(k)), DETECTOR_B_TAPS; fire when
    // 2^THETA_B_BITS·Σ_(p<MATCHED_PERIODS)|m(n−16p)|² ≥ theta_b·B_TAP_ENERGY·E(n), theta_b
    // a THETA_B_BITS-bit input (a register the MAC writes), THETA_B_NUM its reset value.
    localparam int THETA_B_BITS    = 10;
    localparam int THETA_B_NUM     = 410;
    localparam int B_TAP_ENERGY    = 100;
    localparam int MATCHED_PERIODS = 4;
    function automatic int b_tap_re(input int k);
        case (k)
             0: b_tap_re = 1;
             1: b_tap_re = -3;
             2: b_tap_re = 0;
             3: b_tap_re = 3;
             4: b_tap_re = 2;
             5: b_tap_re = 3;
             6: b_tap_re = 0;
             7: b_tap_re = -3;
             8: b_tap_re = 1;
             9: b_tap_re = 0;
            10: b_tap_re = -2;
            11: b_tap_re = 0;
            12: b_tap_re = 0;
            13: b_tap_re = 0;
            14: b_tap_re = -2;
            15: b_tap_re = 0;
            default: b_tap_re = 0;
        endcase
    endfunction
    function automatic int b_tap_im(input int k);
        case (k)
             0: b_tap_im = 1;
             1: b_tap_im = 0;
             2: b_tap_im = -2;
             3: b_tap_im = 0;
             4: b_tap_im = 0;
             5: b_tap_im = 0;
             6: b_tap_im = -2;
             7: b_tap_im = 0;
             8: b_tap_im = 1;
             9: b_tap_im = -3;
            10: b_tap_im = 0;
            11: b_tap_im = 3;
            12: b_tap_im = 2;
            13: b_tap_im = 3;
            14: b_tap_im = 0;
            15: b_tap_im = -3;
            default: b_tap_im = 0;
        endcase
    endfunction
endpackage

`default_nettype wire
