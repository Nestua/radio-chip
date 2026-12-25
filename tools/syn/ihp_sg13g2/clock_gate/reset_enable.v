// Yosys techmap for synth.sh: `clockgate` takes a flip-flop's enable only when the enable stands over the
// synchronous reset ($_SDFFCE_), and leaves on the free clock those whose reset acts without it ($_SDFFE_: `if
// (!rst_n) ... else if (en)`). The two are the same flip-flop once the enable is also raised by the reset.
module \$_SDFFE_PP0P_ (input D, C, R, E, output Q);
    \$_SDFFCE_PP0P_ _TECHMAP_REPLACE_ (.D(D), .C(C), .R(R), .E(E | R), .Q(Q));
endmodule
module \$_SDFFE_PP0N_ (input D, C, R, E, output Q);
    \$_SDFFCE_PP0N_ _TECHMAP_REPLACE_ (.D(D), .C(C), .R(R), .E(E & ~R), .Q(Q));
endmodule
module \$_SDFFE_PP1P_ (input D, C, R, E, output Q);
    \$_SDFFCE_PP1P_ _TECHMAP_REPLACE_ (.D(D), .C(C), .R(R), .E(E | R), .Q(Q));
endmodule
module \$_SDFFE_PP1N_ (input D, C, R, E, output Q);
    \$_SDFFCE_PP1N_ _TECHMAP_REPLACE_ (.D(D), .C(C), .R(R), .E(E & ~R), .Q(Q));
endmodule
module \$_SDFFE_PN0P_ (input D, C, R, E, output Q);
    \$_SDFFCE_PN0P_ _TECHMAP_REPLACE_ (.D(D), .C(C), .R(R), .E(E | ~R), .Q(Q));
endmodule
module \$_SDFFE_PN0N_ (input D, C, R, E, output Q);
    \$_SDFFCE_PN0N_ _TECHMAP_REPLACE_ (.D(D), .C(C), .R(R), .E(E & R), .Q(Q));
endmodule
module \$_SDFFE_PN1P_ (input D, C, R, E, output Q);
    \$_SDFFCE_PN1P_ _TECHMAP_REPLACE_ (.D(D), .C(C), .R(R), .E(E | ~R), .Q(Q));
endmodule
module \$_SDFFE_PN1N_ (input D, C, R, E, output Q);
    \$_SDFFCE_PN1N_ _TECHMAP_REPLACE_ (.D(D), .C(C), .R(R), .E(E & R), .Q(Q));
endmodule
