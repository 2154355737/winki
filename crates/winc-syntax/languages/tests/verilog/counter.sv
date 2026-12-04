module counter(input logic clock, output logic [7:0] count);
    initial count = 8'h00;
    initial begin
        #1ns $display("counter enabled");
        #2.5ps $finish;
    end
    always_ff @(posedge clock)
        count <= count + 1'b1; // Increment on the rising edge.
endmodule
