// Drives the counter: resets it, runs 20 clocks, and prints each count.
#include <cstdio>
#include "Vcounter.h"

int main() {
    Vcounter counter;
    counter.reset = 1;
    counter.clk = 0;
    counter.eval();
    counter.clk = 1;
    counter.eval();
    counter.reset = 0;
    for (int i = 0; i < 20; i++) {
        counter.clk = 0;
        counter.eval();
        counter.clk = 1;
        counter.eval();
        std::printf("%d\n", counter.count);
    }
    return 0;
}
