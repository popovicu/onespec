// The device of stdin.rs in SystemVerilog: DATA reads the simulator's
// standard input, a byte at a time, and 0 at its end; STATUS reads 1
// while a byte is waiting. Simulation only: it reads with $fgetc.

module stdin_device (
    input  logic clk,
    input  logic reset,
    input  logic read,
    input  logic write,
    input  logic [7:0] offset,
    input  logic [7:0] wdata,
    output logic [7:0] rdata,
    input  logic tick
);
    import stdin_contract::*;

    localparam int STDIN = 32'h8000_0000;

    wire unused = &{1'b0, reset, write, wdata, tick};

    // The next byte, or all ones at the end.
    logic [8:0] waiting;
    initial waiting = 9'($fgetc(STDIN));

    always_comb begin
        case (offset)
            DATA: rdata = waiting[8] ? 8'h0 : waiting[7:0];
            STATUS: rdata = {7'h0, !waiting[8]};
            default: rdata = 8'h0;
        endcase
    end

    // Taken: the byte after it waits next.
    always_ff @(posedge clk) begin
        if (read && offset == DATA && !waiting[8]) waiting <= 9'($fgetc(STDIN));
    end
endmodule
