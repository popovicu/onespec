// A link requirement of Verilator's runtime library. Built without
// VL_TIME_CONTEXT, as the Bazel Central Registry's is, the runtime asks the
// program for the simulation time by calling sc_time_stamp(), and linking
// fails without one. Only SystemVerilog that reads the time ($time, timing
// controls) calls it; no module here does, and testbenches count clock
// edges themselves, so the time is always 0.
double sc_time_stamp() { return 0; }
