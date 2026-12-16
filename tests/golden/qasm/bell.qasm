OPENQASM 3.0;
// Exported by QCDesigner. Qubit order: the top wire of the circuit is q[0], the next wire q[1], and so on.
include "stdgates.inc";

qubit[2] q;

h q[0];
cx q[0], q[1];
