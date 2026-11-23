// The UART of uart.rs, written by hand in SystemVerilog against its
// contract: STATUS reads how many bytes were written to DATA, mod 256,
// which count shows too; DATA reads the rx input.

module uart_device (
    input  logic clk,
    input  logic reset,
    input  logic read,
    input  logic write,
    input  logic [7:0] offset,
    input  logic [7:0] wdata,
    output logic [7:0] rdata,
    input  logic tick,
    input  logic [7:0] p_rx,
    output logic [7:0] p_count
);
    import uart_contract::*;

    wire unused = &{1'b0, read, wdata, tick};

    always_comb begin
        case (offset)
            DATA: rdata = p_rx;
            STATUS: rdata = p_count;
            default: rdata = 8'h0;
        endcase
    end

    always_ff @(posedge clk) begin
        if (reset) p_count <= '0;
        else if (write && offset == DATA) p_count <= p_count + 8'd1;
    end
endmodule
